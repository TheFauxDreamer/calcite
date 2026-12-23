use calcite_ai::{
    BlazeAttackGoal, BlazeHover, BlazeView, HurtByTargetGoal, LookAtPlayerGoal, MoveTowardsRestrictionGoal, NearestAttackableTargetGoal, Prey,
    RandomLookAroundGoal, RandomStrollGoal,
};
use calcite_data::entity_data_ids::BLAZE_DATA_FLAGS_ID;
use calcite_pathfinding::PathType;
use calcite_protocol::play::EntityValue;

use super::super::MobState;
use super::super::view::MobCtx;
use super::super::voice::{Voice, sound_id};
use super::NetherCtx;
use super::fireball::{Fireball, SMALL_FIREBALL};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;

pub const BLAZE: &str = "minecraft:blaze";
pub const CLASS_NAME: &str = "Blaze";
pub const EXPERIENCE: i32 = 10;
const CHARGED: u8 = 1;
const SHOOT_EVENT: i32 = 1018;
const FALL_DRAG: f64 = 0.6;
const RESTRICTION_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 1.0;
const STROLL_PROBABILITY: f32 = 0.0;
const LOOK_DISTANCE: f32 = 8.0;
const FIREBALL_LIFT: f64 = 0.5;

#[derive(Default)]
pub struct Blaze {
    pub hover: BlazeHover,
    /// Friends & Foes' `BlazeEntityMixin`: the wildfire that summoned it, saved as `WildfireUuid`.
    pub wildfire: Option<u128>,
}

pub fn constructed(mob: &mut MobState) {
    let malus = &mut mob.navigation.malus;
    malus.set(PathType::Water, -1.0);
    malus.set(PathType::Lava, 8.0);
    malus.set(PathType::FireInNeighbor, 0.0);
    malus.set(PathType::Fire, 0.0);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(4, Box::new(BlazeAttackGoal::default()));
    goals.add_goal(5, Box::new(MoveTowardsRestrictionGoal::new(RESTRICTION_SPEED)));
    goals.add_goal(7, Box::new(RandomStrollGoal::water_avoiding_with(STROLL_SPEED, STROLL_PROBABILITY)));
    goals.add_goal(8, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(8, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(&[])));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
}

pub fn voice(voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Ambient => "minecraft:entity.blaze.ambient",
        Voice::Hurt => "minecraft:entity.blaze.hurt",
        Voice::Death => "minecraft:entity.blaze.death",
        Voice::Eat | Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn charged(data: &SynchedData) -> bool {
    data.byte(BLAZE_DATA_FLAGS_ID) & CHARGED != 0
}

pub fn slow_fall(entity: &mut Entity) {
    let [dx, dy, dz] = entity.body.delta;
    if !entity.body.on_ground && dy < 0.0 {
        entity.body.delta = [dx, dy * FALL_DRAG, dz];
    }
}

pub fn custom_server_ai_step(ctx: &mut MobCtx<'_>) {
    let Some(NetherCtx::Blaze(blaze)) = ctx.nether.as_mut() else {
        return;
    };
    let mut hover = blaze.hover;
    let lifted = hover.custom_server_ai_step(ctx);
    if let Some(NetherCtx::Blaze(blaze)) = ctx.nether.as_mut() {
        blaze.hover = hover;
    }
    if lifted {
        ctx.me.body.needs_sync = true;
    }
}

impl BlazeView for MobCtx<'_> {
    fn silent(&self) -> bool {
        self.data.boolean(SILENT)
    }

    fn set_charged(&mut self, charged: bool) {
        let flags = self.data.byte(BLAZE_DATA_FLAGS_ID);
        let flags = if charged { flags | CHARGED } else { flags & !CHARGED };
        self.synched.push((BLAZE_DATA_FLAGS_ID, EntityValue::Byte(flags)));
    }

    fn shoot_sound(&mut self) {
        self.effects.push(Effect::LevelEvent(SHOOT_EVENT, self.me.body.block_position(), 0));
    }

    fn shoot_small_fireball(&mut self, direction: [f64; 3]) {
        let [x, y, z] = self.me.body.position;
        let middle = y + f64::from(self.me.size.height) * 0.5;
        let fireball = Fireball::new(SMALL_FIREBALL, [x, middle + FIREBALL_LIFT, z], direction, self.me.body.rotation);
        self.effects.extend(fireball.map(|fireball| Effect::Fireball(Box::new(fireball))));
    }
}
