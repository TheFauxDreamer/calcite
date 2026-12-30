use std::cell::Cell;

use calcite_data::{AttributeDefinition, attributes};
use calcite_java::{JavaHash, OpenHashMap, identifier_hash};

const ADD_VALUE: u8 = 0;
const ADD_MULTIPLIED_BASE: u8 = 1;
const ADD_MULTIPLIED_TOTAL: u8 = 2;
const OPERATIONS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ModifierKey(String);

impl JavaHash for ModifierKey {
    fn java_hash(&self) -> i32 {
        identifier_hash(&self.0)
    }
}

pub(super) struct Modifier {
    pub(super) id: String,
    pub(super) amount: f64,
    pub(super) operation: u8,
    pub(super) permanent: bool,
}

#[repr(C)]
pub(super) struct Instance {
    valued: Cell<Option<(u64, f64)>>,
    pub(super) base: f64,
    pub(super) syncable: bool,
    pub(super) to_sync: bool,
    pub(super) to_update: bool,
    modified: Option<Box<Modified>>,
}

#[derive(Default)]
struct Modified {
    modifiers: Vec<Modifier>,
    by_operation: [OpenHashMap<ModifierKey, f64>; OPERATIONS],
}

impl Instance {
    pub(super) fn new(base: f64, syncable: bool) -> Instance {
        Instance {
            base,
            syncable,
            to_sync: syncable,
            to_update: true,
            modified: None,
            valued: Cell::new(None),
        }
    }

    pub(super) fn modifiers(&self) -> &[Modifier] {
        self.modified.as_deref().map_or(&[], |modified| &modified.modifiers)
    }

    pub(super) fn dirty(&mut self) {
        self.to_sync |= self.syncable;
        self.to_update = true;
    }

    pub(super) fn is_settled(&self) -> bool {
        !self.to_sync && !self.to_update
    }

    pub(super) fn has_modifier(&self, id: &str) -> bool {
        self.modifiers().iter().any(|modifier| modifier.id == id)
    }

    pub(super) fn put(&mut self, modifier: Modifier) {
        self.valued.set(None);
        let modified = self.modified.get_or_insert_default();
        if let Some(operation) = modified.by_operation.get_mut(usize::from(modifier.operation)) {
            operation.insert(ModifierKey(modifier.id.clone()), modifier.amount);
        }
        match modified.modifiers.iter_mut().find(|old| old.id == modifier.id) {
            Some(old) => *old = modifier,
            None => modified.modifiers.push(modifier),
        }
    }

    pub(super) fn add_or_update(&mut self, id: &str, amount: f64, operation: u8) {
        let unchanged = self.modifiers().iter().any(|old| {
            old.id == id && old.amount.to_bits() == amount.to_bits() && old.operation == operation
        });
        if !unchanged {
            self.put(Modifier {
                id: id.to_owned(),
                amount,
                operation,
                permanent: false,
            });
            self.dirty();
        }
    }

    pub(super) fn remove(&mut self, id: &str) -> bool {
        let Some(modified) = self.modified.as_deref_mut() else {
            return false;
        };
        let Some(index) = modified.modifiers.iter().position(|modifier| modifier.id == id) else {
            return false;
        };
        let removed = modified.modifiers.remove(index);
        self.valued.set(None);
        if let Some(operation) = modified.by_operation.get_mut(usize::from(removed.operation)) {
            operation.remove(&ModifierKey(removed.id));
        }
        self.dirty();
        true
    }

    #[inline]
    pub(super) fn value(&self, id: usize) -> f64 {
        if let Some((base, value)) = self.valued.get()
            && base == self.base.to_bits()
        {
            return value;
        }
        let value = self.computed(&attributes()[id]);
        self.valued.set(Some((self.base.to_bits(), value)));
        value
    }

    fn computed(&self, definition: &AttributeDefinition) -> f64 {
        let Some(modified) = self.modified.as_deref() else {
            return definition.sanitize(self.base);
        };
        let amounts = |operation: u8| modified.by_operation[usize::from(operation)].values().copied();
        let mut base = self.base;
        for amount in amounts(ADD_VALUE) {
            base += amount;
        }
        let mut result = base;
        for amount in amounts(ADD_MULTIPLIED_BASE) {
            result += base * amount;
        }
        for amount in amounts(ADD_MULTIPLIED_TOTAL) {
            result *= 1.0 + amount;
        }
        definition.sanitize(result)
    }
}

#[derive(Default)]
pub(super) struct Instances {
    present: u64,
    list: Vec<Instance>,
}

impl Instances {
    #[inline]
    pub(super) fn holds(&self, id: usize) -> bool {
        self.present & 1u64 << id != 0
    }

    #[inline]
    fn rank(&self, id: usize) -> usize {
        (self.present & ((1u64 << id) - 1)).count_ones() as usize
    }

    #[inline]
    pub(super) fn get(&self, id: usize) -> Option<&Instance> {
        if !self.holds(id) {
            return None;
        }
        self.list.get(self.rank(id))
    }

    #[inline]
    pub(super) fn get_mut(&mut self, id: usize) -> Option<&mut Instance> {
        if !self.holds(id) {
            return None;
        }
        let rank = self.rank(id);
        self.list.get_mut(rank)
    }

    pub(super) fn get_or_insert_with(&mut self, id: usize, make: impl FnOnce() -> Instance) -> &mut Instance {
        let rank = self.rank(id);
        if !self.holds(id) {
            self.list.insert(rank, make());
            self.present |= 1u64 << id;
        }
        &mut self.list[rank]
    }

    pub(super) fn present(&self) -> impl Iterator<Item = (usize, &Instance)> {
        set_bits(self.present).zip(&self.list)
    }
}

pub(super) fn set_bits(mut bits: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let bit = (bits != 0).then(|| bits.trailing_zeros() as usize)?;
        bits &= bits - 1;
        Some(bit)
    })
}
