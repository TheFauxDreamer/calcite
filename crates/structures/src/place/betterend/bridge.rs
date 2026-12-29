use calcite_data::BlockState;
use calcite_random::{LegacyRandom, RandomSource};
use calcite_worldgen::feature::betterend::ground::replaceable_or_plant;
use calcite_worldgen::feature::traits::fluid;
use calcite_worldgen::state;
use calcite_worldgen::template::TemplateLevel;

use super::view::View;
use crate::betterend::bridge::Bridge;
use crate::geometry::{BoundingBox, java_round};

const LANDING: f64 = 4.0;
const DECK_HALF_WIDTH: f64 = 1.5;
const LANDING_HALF_WIDTH: f64 = 2.5;
const PILLAR_SPACING: i64 = 8;
const PILLAR_DROP: i32 = 12;
const EROSION_CHANCE: f32 = 0.05;
const RAILING_GAP_CHANCE: f32 = 0.2;

/// The bridge's line and arch.
struct Span {
    from: [f64; 2],
    towards: [f64; 2],
    heights: [f64; 2],
    length: f64,
    rise: f64,
}

impl Span {
    fn new(bridge: &Bridge) -> Span {
        let middle = |[x, _, z]: [i32; 3]| [f64::from(x) + 0.5, f64::from(z) + 0.5];
        let (from, to) = (middle(bridge.start), middle(bridge.end));
        let towards = [to[0] - from[0], to[1] - from[1]];
        let length = (towards[0] * towards[0] + towards[1] * towards[1]).sqrt();
        Span { from, towards, heights: [f64::from(bridge.start[1]), f64::from(bridge.end[1])], length, rise: (length / 20.0).clamp(2.0, 5.0) }
    }

    fn length_squared(&self) -> f64 {
        self.towards[0] * self.towards[0] + self.towards[1] * self.towards[1]
    }

    /// How far along the bridge a column is, as a share, and how far beside it.
    fn along(&self, x: i32, z: i32) -> (f64, f64) {
        let [x, z] = [f64::from(x) + 0.5, f64::from(z) + 0.5];
        let share = ((x - self.from[0]) * self.towards[0] + (z - self.from[1]) * self.towards[1]) / self.length_squared();
        let share = share.clamp(0.0, 1.0);
        let dx = x - (self.from[0] + share * self.towards[0]);
        let dz = z - (self.from[1] + share * self.towards[1]);
        (share, (dx * dx + dz * dz).sqrt())
    }

    fn is_landing(&self, share: f64) -> bool {
        let along = share * self.length;
        along.min(self.length - along) < LANDING
    }

    fn is_deck(&self, x: i32, z: i32) -> bool {
        let (share, beside) = self.along(x, z);
        let half_width = if self.is_landing(share) { LANDING_HALF_WIDTH } else { DECK_HALF_WIDTH };
        beside <= half_width + 0.5
    }

    fn is_edge(&self, x: i32, z: i32) -> bool {
        [[x - 1, z], [x + 1, z], [x, z - 1], [x, z + 1]].iter().any(|&[x, z]| !self.is_deck(x, z))
    }

    fn deck_height(&self, share: f64) -> i32 {
        let [from, to] = self.heights;
        (from + share * (to - from) + self.rise * 4.0 * share * (1.0 - share) + 0.5).floor() as i32
    }
}

fn is_open(state: BlockState) -> bool {
    state.is_air() || replaceable_or_plant(state) || !fluid(state).is_empty()
}

fn brick(random: &mut LegacyRandom) -> BlockState {
    match random.next_float() {
        drawn if drawn < 0.1 => state!("betterend:end_stone_brick_weathered"),
        drawn if drawn < 0.25 => state!("betterend:end_stone_brick_cracked"),
        _ => state!("minecraft:end_stone_bricks"),
    }
}

pub fn place<L: TemplateLevel>(bridge: &Bridge, bb: BoundingBox, view: &mut View<L>) {
    let span = Span::new(bridge);
    if span.length_squared() < 1.0 {
        return;
    }
    for x in view.clip(0, bb.min_x, bb.max_x) {
        for z in view.clip(1, bb.min_z, bb.max_z) {
            if span.is_deck(x, z) {
                place_column(bridge, &span, view, [x, z]);
            }
        }
    }
}

fn place_column<L: TemplateLevel>(bridge: &Bridge, span: &Span, view: &mut View<L>, [x, z]: [i32; 2]) {
    let (share, beside) = span.along(x, z);
    let is_landing = span.is_landing(share);
    let deck = span.deck_height(share);
    let seed = i64::from(x).wrapping_mul(-7_046_029_254_386_353_131) ^ i64::from(z).wrapping_mul(-4_417_276_706_812_531_889);
    let mut random = LegacyRandom::new(bridge.seed ^ seed);
    let has_deck = random.next_float() >= EROSION_CHANCE;
    let has_underside = !has_deck || random.next_float() >= EROSION_CHANCE;
    let opens = |view: &View<L>, y: i32| is_open(view.block([x, y, z]));
    if !is_landing && !(opens(view, deck) && opens(view, deck + 1)) {
        return;
    }
    let is_placed = has_deck && (is_landing || opens(view, deck));
    if is_placed {
        view.set([x, deck, z], brick(&mut random));
    }
    if has_underside && opens(view, deck - 1) {
        view.set([x, deck - 1, z], brick(&mut random));
    }
    if is_landing {
        if opens(view, deck - 2) {
            view.set([x, deck - 2, z], brick(&mut random));
        }
        return;
    }
    if is_placed && span.is_edge(x, z) && random.next_float() >= RAILING_GAP_CHANCE && opens(view, deck + 1) {
        view.set([x, deck + 1, z], state!("minecraft:end_stone_brick_wall"));
    }
    if beside < 0.5 && java_round(share * span.length) % PILLAR_SPACING == 0 {
        let bottom = (deck - 1 - PILLAR_DROP).max(view.min_y());
        if let Some(ground) = (bottom..=deck - 2).rev().find(|&y| !opens(view, y)) {
            for y in (ground + 1..=deck - 2).rev() {
                view.set([x, y, z], brick(&mut random));
            }
        }
    }
}
