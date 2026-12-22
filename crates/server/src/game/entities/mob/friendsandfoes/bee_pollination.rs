//! Friends & Foes' `BeePollinateMoobloomGoal`, which `BeeEntityMixin` gives every bee at priority 3, right after its
//! tempt goal. A bee free to pollinate flies to the nearest adult moobloom within 32 blocks and hovers over it; after
//! 200 ticks close to it, it may leave with nectar, scattering hearts.
//!
//! The goal is a plain `Goal`, not one of the bee's own: none of the checks every bee goal makes first apply. Every
//! bee has it, so a bee draws from its random for it whether or not a moobloom is near.

use calcite_ai::{BeeView, Flag, Flags, Goal, MobView};
use calcite_random::RandomSource;

use super::super::view::MobCtx;
use super::moobloom::MOOBLOOM;
use crate::game::entities::entity::Behavior;
use crate::game::entities::tick::Effect;
use crate::physics::Aabb;

/// `findMoobloom`'s reach around the bee's box.
const SEARCH_REACH: f64 = 32.0;
const SPEED: f64 = 1.2f32 as f64;
const HOVER_SPEED: f64 = 0.9;
/// The moobloom's height, times this, above its feet.
const HOVER_HEIGHT: f64 = 1.5;
const SKIP_CHANCE: f32 = 0.5;
const KEEP_GOING_CHANCE: f32 = 0.2;
const GIVE_UP_TICKS: i32 = 600;
const POLLINATION_TICKS: i32 = 200;
const NEAR: f64 = 1.5;
const ARRIVED: f64 = 0.5;
const SOUND_CHANCE: f32 = 0.05;
const SOUND_GAP: i32 = 60;
const AFTER_POLLINATION_COOLDOWN: i32 = 200;
const HEARTS: usize = 7;
const HEART: &str = "minecraft:heart";
const HEART_SPREAD: f64 = 0.02;
const HEART_RISE: f64 = 0.5;
const HEART_SPEED: f32 = 1.0;

#[derive(Default)]
pub struct BeePollinateMoobloomGoal {
    moobloom: Option<i32>,
    running: bool,
    ticks: i32,
    pollination_ticks: i32,
    last_pollination_tick: i32,
}

/// Where the bee hovers: above the moobloom, by half its height again.
fn pollination_pos(mob: &MobCtx<'_>, moobloom: i32) -> Option<([f64; 3], f64)> {
    let entity = mob.store.get(moobloom)?;
    let [x, y, z] = entity.body.position;
    Some(([x, y + f64::from(entity.size().height) * HOVER_HEIGHT, z], y))
}

fn is_moobloom_kind(kind: usize) -> bool {
    calcite_data::entity_type_id(MOOBLOOM) == Some(kind)
}

fn adult(entity: &crate::game::entities::entity::Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if !mob.baby())
}

fn distance_sqr(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum()
}

impl BeePollinateMoobloomGoal {
    /// `findMoobloom`: of the mooblooms in reach, in the order the level lists them, the first of the nearest adults.
    fn find_moobloom(mob: &MobCtx<'_>) -> Option<i32> {
        let [x, y, z] = mob.me.body.position;
        let half = f64::from(mob.me.size.width) / 2.0;
        let area = Aabb::new([x - half, y, z - half], [x + half, y + f64::from(mob.me.size.height), z + half]).inflate([SEARCH_REACH; 3]);
        let mut nearest = None;
        let mut best = f64::MAX;
        for id in mob.store.search(&area) {
            let Some(entity) = mob.store.get(id).filter(|entity| is_moobloom_kind(entity.kind)) else {
                continue;
            };
            let distance = distance_sqr(mob.me.body.position, entity.body.position);
            if adult(entity) && distance < best {
                best = distance;
                nearest = Some(id);
            }
        }
        nearest
    }

    fn completed(&self) -> bool {
        self.pollination_ticks > POLLINATION_TICKS
    }

    /// `pollinate`: seven hearts about the bee, each with its own drift.
    fn hearts(mob: &mut MobCtx<'_>) {
        let [x, y, z] = mob.me.body.position;
        let (width, height) = (f64::from(mob.me.size.width), f64::from(mob.me.size.height));
        for _ in 0..HEARTS {
            let random = mob.random();
            let drift = [random.next_gaussian() * HEART_SPREAD, random.next_gaussian() * HEART_SPREAD, random.next_gaussian() * HEART_SPREAD];
            let at = [
                x + width * (2.0 * random.next_double() - 1.0),
                y + height * random.next_double() + HEART_RISE,
                z + width * (2.0 * random.next_double() - 1.0),
            ];
            mob.effects.push(Effect::particles(HEART, at, 1, drift.map(|value| value as f32), HEART_SPEED));
        }
    }
}

impl<'a> Goal<MobCtx<'a>> for BeePollinateMoobloomGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if mob.bee().flower_cooldown > 0 || mob.bee_angry() || mob.has_nectar() || mob.raining() {
            return false;
        }
        if mob.random().next_float() < SKIP_CHANCE || mob.bee().pollinating {
            return false;
        }
        let Some(moobloom) = Self::find_moobloom(mob) else {
            return false;
        };
        self.moobloom = Some(moobloom);
        if let Some((target, _)) = pollination_pos(mob, moobloom) {
            mob.move_to(target, SPEED);
        }
        true
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        // `BeeEntityMixin.hurtServer` cancels the goal when the bee is hurt, which ends it here.
        if std::mem::take(&mut mob.bee_mut().hurt_since_check) {
            self.running = false;
        }
        if !self.running || mob.bee_angry() || mob.raining() {
            return false;
        }
        if self.completed() {
            return mob.random().next_float() < KEEP_GOING_CHANCE;
        }
        self.moobloom.and_then(|moobloom| mob.store.get(moobloom)).is_some_and(|entity| !entity.removed && !crate::game::entities::mob::hurt::dead_or_dying(entity))
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        self.pollination_ticks = 0;
        self.ticks = 0;
        self.last_pollination_tick = 0;
        self.running = true;
        mob.bee_mut().hurt_since_check = false;
        mob.bee_mut().ticks_without_nectar = 0;
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        if self.completed() {
            Self::hearts(mob);
            mob.set_has_nectar(true);
        }
        self.running = false;
        mob.stop_navigation();
        mob.bee_mut().flower_cooldown = AFTER_POLLINATION_COOLDOWN;
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        self.ticks += 1;
        if self.ticks > GIVE_UP_TICKS {
            self.moobloom = None;
            return;
        }
        let Some((target, feet)) = self.moobloom.and_then(|moobloom| pollination_pos(mob, moobloom)) else {
            return;
        };
        let distance = distance_sqr(mob.me.body.position, target).sqrt();
        if distance >= ARRIVED {
            mob.controls().movement.set_wanted_position(target, HOVER_SPEED);
            let (body, controls) = mob.parts();
            controls.look.set_look_at(body, [target[0], feet, target[2]]);
        }
        if distance <= NEAR {
            self.pollination_ticks += 1;
            if mob.random().next_float() < SOUND_CHANCE && self.pollination_ticks > self.last_pollination_tick + SOUND_GAP {
                self.last_pollination_tick = self.pollination_ticks;
                mob.pollinate_sound();
            }
        }
    }
}
