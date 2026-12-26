use calcite_data::item_interaction;
use crate::{EntryKind, LootEntry, LootFunction, LootPool, LootTable, NestedTable, SlotSource, loot_table};
use calcite_items::{ItemStack, Patch};
use crate::random::LootRandom;

use crate::conditions::test;
use crate::context::LootContext;
use crate::functions::apply_all;
use crate::numbers::{float, int};

enum Leaf<'t> {
    Item(u32),
    Items(&'t [u32]),
    Tables(&'t [NestedTable]),
    Dynamic(&'t str),
    Slots(&'t SlotSource),
    Empty,
}

struct Expanded<'t> {
    entry: &'t LootEntry,
    leaf: Leaf<'t>,
    modifiers: Vec<&'t [LootFunction]>,
}

impl Expanded<'_> {
    fn weight(&self, luck: f32) -> i32 {
        ((self.entry.weight as f32 + self.entry.quality as f32 * luck).floor() as i32).max(0)
    }
}

type Output<'o, 'c, R> = dyn FnMut(ItemStack, &mut LootContext<'c, R>) + 'o;

pub fn roll<R: LootRandom>(table: &LootTable, context: &mut LootContext<'_, R>) -> Vec<ItemStack> {
    let mut drops = Vec::new();
    roll_raw(table, context, &mut |stack, _| split_stacks(stack, &mut drops));
    drops
}

fn roll_raw<'c, R: LootRandom>(table: &LootTable, context: &mut LootContext<'c, R>, output: &mut Output<'_, 'c, R>) {
    let visit: *const LootTable = table;
    if context.visited.contains(&visit) {
        context.params.level.log_warn("Detected infinite loop in loot tables");
        return;
    }
    context.visited.push(visit);
    let mut held = crate::modifiers::any().then(Vec::new);
    for pool in &table.pools {
        roll_pool(pool, context, &mut |stack, context| {
            let stack = apply_all(&table.modifier, stack, context);
            match &mut held {
                Some(held) => held.push(stack),
                None => output(stack, context),
            }
        });
    }
    context.visited.pop();
    if let Some(held) = held {
        for stack in crate::modifiers::modified(&table.name, held, context) {
            output(stack, context);
        }
    }
}

fn split_stacks(stack: ItemStack, drops: &mut Vec<ItemStack>) {
    if !item_interaction(stack.item).enabled {
        return;
    }
    let max = stack.max_stack_size();
    if stack.count < max {
        drops.push(stack);
        return;
    }
    let mut count = stack.count;
    while count > 0 {
        let part = stack.copy_with_count(max.min(count));
        count -= part.count;
        drops.push(part);
    }
}

fn roll_pool<'c, R: LootRandom>(pool: &LootPool, context: &mut LootContext<'c, R>, output: &mut Output<'_, 'c, R>) {
    if pool.condition.as_ref().is_some_and(|condition| !test(condition, context)) {
        return;
    }
    let rolls = int(&pool.rolls, context);
    let rolls = rolls.wrapping_add((float(&pool.bonus_rolls, context) * context.luck()).floor() as i32);
    for _ in 0..rolls {
        let mut expanded = Vec::new();
        for entry in &pool.entries {
            expand(entry, context, &[], &mut |found, _| expanded.push(found));
        }
        let luck = context.luck();
        expanded.retain(|entry| entry.weight(luck) > 0);
        let total: i32 = expanded.iter().map(|entry| entry.weight(luck)).sum();
        if total == 0 || expanded.is_empty() {
            continue;
        }
        let chosen = if expanded.len() == 1 {
            &expanded[0]
        } else {
            let mut index = context.random.next_int_bounded(total);
            let Some(chosen) = expanded.iter().find(|entry| {
                index -= entry.weight(luck);
                index < 0
            }) else {
                continue;
            };
            chosen
        };
        create(chosen, context, &mut |stack, context| {
            let stack = apply_all(&pool.modifier, stack, context);
            output(stack, context);
        });
    }
}

pub(crate) fn contents<R: LootRandom>(entries: &[LootEntry], context: &mut LootContext<'_, R>) -> Vec<ItemStack> {
    let mut drops = Vec::new();
    for entry in entries {
        expand(entry, context, &[], &mut |found, context| create(&found, context, &mut |stack, _| split_stacks(stack, &mut drops)));
    }
    drops
}

fn expand<'t, 'c, R: LootRandom>(
    entry: &'t LootEntry,
    context: &mut LootContext<'c, R>,
    outer: &[&'t [LootFunction]],
    found: &mut impl FnMut(Expanded<'t>, &mut LootContext<'c, R>),
) -> bool {
    if entry.condition.as_ref().is_some_and(|condition| !test(condition, context)) {
        return false;
    }
    let mut modifiers = vec![&entry.modifier[..]];
    modifiers.extend_from_slice(outer);
    let leaf = match &entry.kind {
        EntryKind::Item(item) => Leaf::Item(*item),
        EntryKind::Dynamic(name) => Leaf::Dynamic(name),
        EntryKind::Slots(source) => Leaf::Slots(source),
        EntryKind::Tables { tables, expand: false } => Leaf::Tables(tables),
        EntryKind::Tables { tables, expand: true } => {
            for index in 0..tables.len() {
                found(Expanded { entry, leaf: Leaf::Tables(&tables[index..=index]), modifiers: modifiers.clone() }, context);
            }
            return true;
        }
        EntryKind::Tag { items, expand: false } => Leaf::Items(items),
        EntryKind::Empty => Leaf::Empty,
        EntryKind::Tag { items, expand: true } => {
            for item in items {
                found(Expanded { entry, leaf: Leaf::Item(*item), modifiers: modifiers.clone() }, context);
            }
            return true;
        }
        EntryKind::Alternatives(children) => return children.iter().any(|child| expand(child, context, &modifiers, found)),
        EntryKind::Sequence(children) => return children.iter().all(|child| expand(child, context, &modifiers, found)),
        EntryKind::Group(children) => {
            for child in children {
                expand(child, context, &modifiers, found);
            }
            return true;
        }
    };
    found(Expanded { entry, leaf, modifiers }, context);
    true
}

fn create<'c, R: LootRandom>(entry: &Expanded, context: &mut LootContext<'c, R>, output: &mut Output<'_, 'c, R>) {
    let mut emit = |stack: ItemStack, context: &mut LootContext<'c, R>| {
        let mut stack = stack;
        for modifiers in &entry.modifiers {
            stack = apply_all(modifiers, stack, context);
        }
        output(stack, context);
    };
    match entry.leaf {
        Leaf::Item(item) => emit(ItemStack::new(item, 1, Patch::default()), context),
        Leaf::Items(items) => {
            for item in items {
                emit(ItemStack::new(*item, 1, Patch::default()), context);
            }
        }
        Leaf::Tables(tables) => {
            for table in tables {
                match table {
                    NestedTable::Named(name) => {
                        if let Some(table) = loot_table(name) {
                            roll_raw(&table, context, &mut emit);
                        }
                    }
                    NestedTable::Inline(table) => roll_raw(table, context, &mut emit),
                }
            }
        }
        Leaf::Dynamic(name) => {
            let stacks: Vec<ItemStack> = context.params.dynamic.iter().filter(|(dynamic, _)| *dynamic == name).flat_map(|(_, stacks)| stacks.iter().cloned()).collect();
            for stack in stacks {
                emit(stack, context);
            }
        }
        Leaf::Slots(source) => {
            for stack in crate::slots::rolled_slot_copies(source, context.params, &mut *context.random).into_iter().filter(|stack| !stack.is_empty()) {
                emit(stack, context);
            }
        }
        Leaf::Empty => {}
    }
}
