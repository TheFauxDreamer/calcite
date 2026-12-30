use super::LAYERS;

pub(super) const CORNERS: usize = 25;
pub(super) const CORNER_SIDE: usize = 5;

pub(super) type Layers = [f32; LAYERS];

#[derive(Clone)]
pub(super) struct Corners {
    pub(super) known: bool,
    pub(super) below: [Layers; CORNERS],
    pub(super) above: [Layers; CORNERS],
    pub(super) low: [Layers; CORNERS],
    pub(super) high: [Layers; CORNERS],
}

impl Corners {
    pub(super) fn unknown() -> Corners {
        Corners {
            known: false,
            below: [[0.0; LAYERS]; CORNERS],
            above: [[0.0; LAYERS]; CORNERS],
            low: [[f32::NEG_INFINITY; LAYERS]; CORNERS],
            high: [[f32::INFINITY; LAYERS]; CORNERS],
        }
    }

    pub(super) fn forget(&mut self) {
        if self.known {
            self.known = false;
            self.unbound();
        }
    }

    fn unbound(&mut self) {
        self.low = [[f32::NEG_INFINITY; LAYERS]; CORNERS];
        self.high = [[f32::INFINITY; LAYERS]; CORNERS];
    }

    pub(super) fn set(&mut self, column: usize, rows: &[f32], top: f32) {
        let layers = rows.len();
        self.below[column][..layers].copy_from_slice(rows);
        self.above[column][..layers - 1].copy_from_slice(&rows[1..]);
        self.above[column][layers - 1] = top;
    }

    pub(super) fn finish(&mut self) {
        self.known = true;
        let mut comparable = true;
        for column in 0..CORNERS {
            for layer in 0..LAYERS {
                let (below, above) = (self.below[column][layer], self.above[column][layer]);
                comparable &= !below.is_nan() & !above.is_nan();
                self.low[column][layer] = if below < above { below } else { above };
                self.high[column][layer] = if below < above { above } else { below };
            }
        }
        if !comparable {
            self.unbound();
        }
    }
}

#[derive(Clone)]
pub(super) struct Rows {
    pub(super) values: [Layers; LAYERS],
    pub(super) low: Layers,
    pub(super) high: Layers,
}

impl Rows {
    pub(super) fn unknown() -> Rows {
        Rows { values: [[0.0; LAYERS]; LAYERS], low: [f32::NEG_INFINITY; LAYERS], high: [f32::INFINITY; LAYERS] }
    }

    pub(super) fn set(&mut self, values: &[f32]) {
        *self = Rows::unknown();
        let (cells, _) = values.as_chunks::<LAYERS>();
        for (layer, cell) in cells.iter().enumerate() {
            self.values[layer] = *cell;
            if cell.iter().all(|value| !value.is_nan()) {
                self.low[layer] = cell.iter().copied().fold(f32::INFINITY, f32::min);
                self.high[layer] = cell.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            }
        }
    }
}

pub(super) struct Band {
    pub(super) layers: usize,
    pub(super) corners: Vec<Corners>,
    pub(super) rows: Vec<Rows>,
}
