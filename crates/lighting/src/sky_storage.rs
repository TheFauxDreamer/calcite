use crate::data_layer::DataLayer;
use crate::hash::NodeMap;
use crate::pos::{block_to_section, node_x, node_y, node_z, section_offset, section_y, zero_node};
use crate::storage::{LayerStorage, NewLayer, SectionStorage};

const FULL: u8 = 15;

#[derive(Clone, Copy, Default)]
struct Column {
    top: i32,
    stored: i32,
}

pub(crate) struct SkyLayer {
    columns: NodeMap<Column>,
    lowest_y: i32,
    gaps: usize,
}

impl SkyLayer {
    pub(crate) fn new() -> SkyLayer {
        SkyLayer { columns: NodeMap::default(), lowest_y: i32::MAX, gaps: 0 }
    }

    fn top(&self, column: i64) -> i32 {
        self.columns.get(&column).map_or(self.lowest_y, |column| column.top)
    }

    fn change_column(&mut self, column: i64, change: impl FnOnce(&mut Column)) {
        let lowest_y = self.lowest_y;
        let known = self.columns.entry(column).or_insert(Column { top: lowest_y, stored: 0 });
        let had_gap = known.has_gap(lowest_y);
        change(known);
        let has_gap = known.has_gap(lowest_y);
        self.gaps = self.gaps - usize::from(had_gap) + usize::from(has_gap);
        if known.stored == 0 {
            self.columns.remove(&column);
            self.gaps -= usize::from(has_gap);
        }
    }

    fn lower_bottom(&mut self, y: i32) {
        self.lowest_y = y;
        self.gaps = self.columns.values().filter(|column| column.has_gap(y)).count();
    }
}

impl Column {
    fn has_gap(self, lowest_y: i32) -> bool {
        self.stored != self.top - lowest_y
    }
}

impl LayerStorage for SkyLayer {
    fn create_data_layer(storage: &mut SectionStorage<Self>, section: i64) -> NewLayer {
        if storage.queued.contains_key(&section) {
            return NewLayer::Queued;
        }
        let top = storage.kind.top(zero_node(section));
        if top != storage.kind.lowest_y && section_y(section) < top {
            let mut above = section_offset(section, 0, 1, 0);
            loop {
                if let Some(layer) = storage.layer(above) {
                    return NewLayer::Fresh(layer.repeat_first_plane());
                }
                assert!(section_y(above) < top, "a sky column below its top section has a stored section above");
                above = section_offset(above, 0, 1, 0);
            }
        }
        let fill = if storage.light_on_in_section(section) { FULL } else { 0 };
        NewLayer::Fresh(DataLayer::filled(fill))
    }

    fn on_node_added(storage: &mut SectionStorage<Self>, section: i64) {
        let y = section_y(section);
        let sky = &mut storage.kind;
        if sky.lowest_y > y {
            sky.lower_bottom(y);
        }
        sky.change_column(zero_node(section), |column| {
            column.top = column.top.max(y + 1);
            column.stored += 1;
        });
    }

    fn on_node_removed(storage: &mut SectionStorage<Self>, section: i64) {
        let column = zero_node(section);
        let mut y = section_y(section);
        if storage.kind.top(column) != y + 1 {
            storage.kind.change_column(column, |column| column.stored -= 1);
            return;
        }
        let mut top = section;
        while !storage.storing(top) && storage.has_light_data_at_or_below(y) {
            y -= 1;
            top = section_offset(top, 0, -1, 0);
        }
        let top = if storage.storing(top) { y + 1 } else { storage.kind.lowest_y };
        storage.kind.change_column(column, |column| {
            column.top = top;
            column.stored -= 1;
        });
    }

    fn has_gaps(&self) -> bool {
        self.gaps > 0
    }
}

impl SectionStorage<SkyLayer> {
    pub(crate) fn has_light_data_at_or_below(&self, section_y: i32) -> bool {
        section_y >= self.kind.lowest_y
    }

    pub(crate) fn is_above_data(&self, section: i64) -> bool {
        let top = self.kind.top(zero_node(section));
        top == self.kind.lowest_y || section_y(section) >= top
    }

    pub(crate) fn top_section_y(&self, column: i64) -> i32 {
        self.kind.top(column)
    }

    pub(crate) fn bottom_section_y(&self) -> i32 {
        self.kind.lowest_y
    }

    pub(crate) fn light_value(&self, node: i64) -> u8 {
        let top = self.kind.top(zero_node(block_to_section(node)));
        sky_light_value(node, [top, self.kind.lowest_y], |section| self.layer(section))
    }

    pub(crate) fn column_bounds(&self, column: i64) -> [i32; 2] {
        [self.kind.top(column), self.kind.lowest_y]
    }
}

pub(crate) fn sky_light_value<'l>(node: i64, [top, lowest_y]: [i32; 2], layer: impl Fn(i64) -> Option<&'l DataLayer>) -> u8 {
    let mut section = block_to_section(node);
    let mut y = section_y(section);
    if top == lowest_y || y >= top {
        return FULL;
    }
    let mut local_y = node_y(node) & 15;
    let layer = loop {
        if let Some(layer) = layer(section) {
            break layer;
        }
        local_y = 0;
        y += 1;
        if y >= top {
            return FULL;
        }
        section = section_offset(section, 0, 1, 0);
    };
    layer.get(node_x(node) & 15, local_y, node_z(node) & 15)
}
