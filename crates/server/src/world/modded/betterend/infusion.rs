//! The infusion ritual (`InfusionRitual`): eight pedestals around an infusion pedestal turn what lies on them into
//! something new.

use calcite_data::{RecipeData, recipes};
use calcite_data::library_recipes::InfusionRecipe;
use calcite_items::{ItemStack, write_particle_of_stack};
use calcite_nbt::{Compound, Tag};

use super::events::EndEvent;
use super::pedestal::{Pedestal, RING, Ritual, is_infusion_pedestal};
use super::super::super::Level;
use super::super::super::block_entities::{Data, bool_or, int_or};
use super::super::super::blocks::Pos;
use super::super::super::cooking::crafted;

const RECIPE: &str = "recipe";
const PROGRESS: &str = "progress";
const TIME: &str = "time";
const INFUSION: &str = "betterend:infusion";
const PARTICLE_HEIGHT: f64 = 1.25;
const TARGET_HEIGHT: f64 = 1.5;
const PARTICLE_SPEED: f32 = 0.5;

#[derive(Clone, Debug, PartialEq)]
pub struct InfusionRitual {
    /// Which places around it had a pedestal when it last looked.
    catalysts: [bool; 8],
    /// It hasn't been in a level yet.
    fresh: bool,
    /// It looks again on its next tick.
    dirty: bool,
    has_recipe: bool,
    /// What the recipe it works on makes, unknown right after loading.
    result: Option<ItemStack>,
    progress: i32,
    time: i32,
}

impl Default for InfusionRitual {
    fn default() -> InfusionRitual {
        InfusionRitual { catalysts: [false; 8], fresh: true, dirty: false, has_recipe: false, result: None, progress: 0, time: 0 }
    }
}

impl InfusionRitual {
    pub fn load(&mut self, tag: &Compound) {
        if tag.contains_key(RECIPE) {
            self.has_recipe = bool_or(tag, RECIPE, false);
            self.progress = int_or(tag, PROGRESS, 0);
            self.time = int_or(tag, TIME, 0);
        }
        (self.fresh, self.dirty) = (false, true);
    }

    pub fn save(&self) -> Compound {
        let mut tag = Compound::new();
        if self.has_recipe {
            tag.insert(RECIPE.to_owned(), Tag::Byte(1));
            tag.insert(PROGRESS.to_owned(), Tag::Int(self.progress));
            tag.insert(TIME.to_owned(), Tag::Int(self.time));
        }
        tag
    }

    fn valid(&self) -> bool {
        self.catalysts.iter().all(|present| *present)
    }
}

fn catalyst([x, y, z]: Pos, [dx, dz]: [i32; 2]) -> Pos {
    [x + dx, y, z - dz]
}

impl Level {
    fn infusion(&mut self, pos: Pos) -> Option<&mut InfusionRitual> {
        match self.block_entity_mut(pos).map(|entity| &mut entity.data) {
            Some(Data::Pedestal(pedestal)) => match &mut pedestal.ritual {
                Ritual::Infusion(ritual) => Some(ritual),
                _ => None,
            },
            _ => None,
        }
    }

    /// `InfusionPedestalEntity.setLevel`.
    pub(in crate::world) fn pedestal_joined(&mut self, pos: Pos) {
        if self.infusion(pos).is_some_and(|ritual| ritual.fresh) {
            self.configure_infusion(pos);
        }
    }

    /// `InfusionRitual.configure`.
    fn configure_infusion(&mut self, pos: Pos) {
        let catalysts = RING.map(|place| matches!(self.block_entity_mut(catalyst(pos, place)).map(|entity| &entity.data), Some(Data::Pedestal(_))));
        if let Some(ritual) = self.infusion(pos) {
            (ritual.catalysts, ritual.fresh, ritual.dirty) = (catalysts, false, false);
        }
    }

    fn infusion_recipe<'a>(&self, pos: Pos, data: &'a RecipeData) -> Option<&'a InfusionRecipe> {
        let item = |pos: Pos| self.pedestal(pos).and_then(Pedestal::item).map(|stack| stack.item);
        let (input, catalysts) = (item(pos), RING.map(|place| item(catalyst(pos, place))));
        data.choose(data.mods.infusion.iter(), |recipe| recipe.recipe, |recipe| recipe.matches(input, catalysts))
    }

    /// `InfusionRitual.setChanged`.
    fn infusion_set_changed(&mut self, pos: Pos) {
        self.pedestal_set_changed(pos);
        for place in RING {
            self.pedestal_set_changed(catalyst(pos, place));
        }
    }

    fn set_infusion(&mut self, pos: Pos, recipe: Option<&InfusionRecipe>) {
        if let Some(ritual) = self.infusion(pos) {
            ritual.has_recipe = recipe.is_some();
            ritual.result = recipe.map(|recipe| crafted(&recipe.result));
            ritual.time = recipe.map_or(0, |recipe| recipe.time);
            ritual.progress = 0;
        }
        self.infusion_set_changed(pos);
    }

    /// `InfusionRitual.checkRecipe`: whether it works on something.
    fn check_infusion(&mut self, pos: Pos) -> bool {
        let Some((has_recipe, known, time)) = self.infusion(pos).filter(|ritual| ritual.valid()).map(|ritual| (ritual.has_recipe, ritual.result.is_some(), ritual.time)) else {
            return false;
        };
        let data = recipes();
        let recipe = self.infusion_recipe(pos, &data);
        match recipe {
            None if has_recipe => self.set_infusion(pos, None),
            Some(recipe) if !has_recipe || !known || recipe.time != time => self.set_infusion(pos, Some(recipe)),
            _ => {}
        }
        recipe.is_some()
    }

    /// `PedestalBlock.checkRitual`, for the pedestals around an infusion pedestal, and `InfusionPedestal`'s own.
    pub fn check_infusion_ritual(&mut self, pos: Pos) {
        let Some(center) = self.infusion_around(pos) else {
            return;
        };
        if self.infusion(center).is_some_and(|ritual| !ritual.valid()) {
            self.configure_infusion(center);
        }
        self.check_infusion(center);
    }

    fn infusion_around(&self, pos: Pos) -> Option<Pos> {
        if is_infusion_pedestal(self.block(pos)) {
            return Some(pos);
        }
        self.infusion_beside(pos)
    }

    fn infusion_beside(&self, [x, y, z]: Pos) -> Option<Pos> {
        RING.iter().map(|[dx, dz]| [x + dx, y, z + dz]).find(|around| is_infusion_pedestal(self.block(*around)))
    }

    /// `PedestalBlock.destroy`: the ritual a broken pedestal was part of looks around itself again.
    pub fn pedestal_destroyed(&mut self, pos: Pos) {
        if let Some(ritual) = self.infusion_beside(pos).and_then(|center| self.infusion(center)) {
            ritual.dirty = true;
        }
    }

    /// `InfusionPedestalEntity.tickEntity`.
    pub(in crate::world) fn tick_infusion(&mut self, pos: Pos) {
        if self.infusion(pos).is_some_and(|ritual| ritual.dirty) {
            self.configure_infusion(pos);
        }
        if !self.check_infusion(pos) {
            return;
        }
        let Some(ritual) = self.infusion(pos) else {
            return;
        };
        ritual.progress += 1;
        let finished = ritual.progress == ritual.time;
        let result = ritual.result.clone();
        self.forget_chunk_packet(pos);
        if !finished {
            return self.infusion_particles(pos);
        }
        self.take_pedestal_item(pos);
        for place in RING {
            self.take_pedestal_item(catalyst(pos, place));
        }
        self.set_pedestal_item(pos, result);
        self.end_event(EndEvent::Infused(pos));
        self.set_infusion(pos, None);
    }

    fn infusion_particles(&mut self, pos: Pos) {
        let point = |[x, y, z]: Pos, height: f64| [f64::from(x) + 0.5, f64::from(y) + height, f64::from(z) + 0.5];
        let target = point(pos, TARGET_HEIGHT);
        for place in RING {
            let from = catalyst(pos, place);
            let Some(stack) = self.pedestal(from).and_then(Pedestal::item) else {
                continue;
            };
            let mut particle = Vec::new();
            write_particle_of_stack(calcite_data::particle_id(INFUSION) as u32, stack, &mut particle);
            let position = point(from, PARTICLE_HEIGHT);
            let spread = [0, 1, 2].map(|axis| (target[axis] - position[axis]) as f32);
            self.end_event(EndEvent::Particles { particle, position, spread, speed: PARTICLE_SPEED, count: 0 });
        }
    }
}
