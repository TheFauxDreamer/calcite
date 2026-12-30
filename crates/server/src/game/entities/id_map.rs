use std::collections::VecDeque;

const PAGE_BITS: u32 = 6;
const PAGE: usize = 1 << PAGE_BITS;

pub struct IdMap<T> {
    first: u32,
    pages: VecDeque<Option<Box<Page<T>>>>,
}

struct Page<T> {
    held: u32,
    cells: [Option<T>; PAGE],
}

impl<T> Default for IdMap<T> {
    fn default() -> IdMap<T> {
        IdMap { first: 0, pages: VecDeque::new() }
    }
}

fn split(id: i32) -> (u32, usize) {
    let id = id as u32;
    (id >> PAGE_BITS, id as usize % PAGE)
}

impl<T> IdMap<T> {
    #[inline]
    pub fn get(&self, id: &i32) -> Option<&T> {
        let (page, cell) = split(*id);
        self.pages.get(page.wrapping_sub(self.first) as usize)?.as_deref()?.cells[cell].as_ref()
    }

    #[inline]
    pub fn get_mut(&mut self, id: &i32) -> Option<&mut T> {
        let (page, cell) = split(*id);
        self.pages.get_mut(page.wrapping_sub(self.first) as usize)?.as_deref_mut()?.cells[cell].as_mut()
    }

    #[inline]
    pub fn contains_key(&self, id: &i32) -> bool {
        self.get(id).is_some()
    }

    pub fn remove(&mut self, id: &i32) -> Option<T> {
        let (page, cell) = split(*id);
        let page = self.pages.get_mut(page.wrapping_sub(self.first) as usize)?.as_deref_mut()?;
        let removed = page.cells[cell].take();
        page.held -= u32::from(removed.is_some());
        removed
    }

    pub fn insert(&mut self, id: i32, value: T) -> Option<T> {
        let (page, cell) = split(id);
        let page = self.page(page);
        let replaced = page.cells[cell].replace(value);
        page.held += u32::from(replaced.is_none());
        replaced
    }

    pub fn iter(&self) -> impl Iterator<Item = (i32, &T)> {
        (self.first..).zip(&self.pages).filter_map(|(at, page)| Some((at, page.as_deref()?))).flat_map(|(at, page)| {
            let first = at << PAGE_BITS;
            (first..).zip(&page.cells).filter_map(|(id, held)| Some((id as i32, held.as_ref()?)))
        })
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.pages.iter().flatten().flat_map(|page| page.cells.iter().flatten())
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.pages.iter_mut().flatten().flat_map(|page| page.cells.iter_mut().flatten())
    }

    #[inline]
    fn page(&mut self, page: u32) -> &mut Page<T> {
        let known = page.wrapping_sub(self.first) as usize;
        if self.pages.get(known).is_none_or(Option::is_none) {
            self.open(page);
        }
        let at = (page - self.first) as usize;
        self.pages[at].get_or_insert_with(|| Box::new(Page { held: 0, cells: [const { None }; PAGE] }))
    }

    fn open(&mut self, page: u32) {
        for slot in &mut self.pages {
            if slot.as_ref().is_some_and(|page| page.held == 0) {
                *slot = None;
            }
        }
        while let Some(None) = self.pages.front() {
            self.pages.pop_front();
            self.first += 1;
        }
        if self.pages.is_empty() {
            self.first = page;
        }
        while page < self.first {
            self.pages.push_front(None);
            self.first -= 1;
        }
        let length = (page - self.first) as usize + 1;
        if self.pages.len() < length {
            self.pages.resize_with(length, || None);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::IdMap;

    #[test]
    fn holds_what_a_map_holds() {
        let (mut ids, mut known) = (IdMap::default(), BTreeMap::new());
        let mut state = 7_u32;
        for step in 0..20_000 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let id = (step / 8 + (state >> 16) % 700) as i32;
            if state >> 30 == 0 {
                assert_eq!(ids.insert(id, step), known.insert(id, step));
            } else {
                assert_eq!(ids.remove(&id), known.remove(&id));
            }
            assert_eq!(ids.get(&id), known.get(&id));
        }
        assert!(ids.iter().eq(known.iter().map(|(&id, value)| (id, value))));
        assert!(ids.values().eq(known.values()));
    }
}
