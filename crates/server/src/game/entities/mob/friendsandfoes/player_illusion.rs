//! Friends & Foes' `MannequinMixin`: a totem of illusion's copies of its player, mannequins that go after 30 seconds,
//! when their player dies, or at any blow.

use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;

const IS_ILLUSION: &str = "FriendsAndFoesIsIllusion";
const TICKS_UNTIL_DESPAWN: &str = "FriendsAndFoesTicksUntilDespawn";
pub const MIRROR_MOVE: &str = "friendsandfoes:entity.player.mirror_move";
pub const LIFETIME: i32 = 600;
const CLOUD: &str = "minecraft:cloud";
const CLOUD_PARTICLES: usize = 16;
const CLOUD_SPEED: f32 = 0.1;

#[derive(Default)]
pub struct PlayerIllusion {
    pub is_illusion: bool,
    pub ticks_until_despawn: i32,
    /// `friendsandfoes$player`, by entity id, which no save keeps.
    pub player: Option<i32>,
}

impl PlayerIllusion {
    /// Every mannequin keeps these where F&F is, illusion or not.
    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        if !crate::modded::friendsandfoes::present() {
            return;
        }
        put(IS_ILLUSION, Tag::Byte(i8::from(self.is_illusion)));
        put(TICKS_UNTIL_DESPAWN, Tag::Int(self.ticks_until_despawn));
    }

    pub fn load(&mut self, tag: &Compound) {
        self.is_illusion = tag.boolean(IS_ILLUSION).unwrap_or(false);
        self.ticks_until_despawn = tag.int(TICKS_UNTIL_DESPAWN).unwrap_or(0);
    }
}

fn illusion_of(entity: &Entity) -> Option<&PlayerIllusion> {
    super::super::mannequin(entity).map(|mannequin| &mannequin.fnf).filter(|illusion| illusion.is_illusion)
}

/// `aiStep`, after the mannequin's own: an illusion runs out, or goes with its player.
pub fn ai_step(entity: &mut Entity, players: &[calcite_ai::PlayerGlimpse], effects: &mut Vec<Effect>) {
    if illusion_of(entity).is_none() {
        return;
    }
    let Some(mannequin) = super::super::mannequin_mut(entity) else {
        return;
    };
    let illusion = &mut mannequin.fnf;
    if illusion.ticks_until_despawn > 0 {
        illusion.ticks_until_despawn -= 1;
    }
    let player_gone = illusion.player.is_some_and(|id| !players.iter().any(|player| player.glimpse.id == id && player.glimpse.alive));
    if illusion.ticks_until_despawn == 0 || player_gone {
        discard(entity, effects);
    }
}

/// `hurtServer`: an illusion vanishes at any blow.
pub fn hurt(entity: &mut Entity, effects: &mut Vec<Effect>) -> Option<bool> {
    illusion_of(entity)?;
    discard(entity, effects);
    Some(false)
}

/// `discardIllusion`: a mirror sound, a puff of cloud, gone.
fn discard(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if let Some(voicing) = super::super::state(entity).map(super::super::MobState::voicing) {
        let sound = super::super::voice::sound_id(MIRROR_MOVE);
        effects.extend(super::super::voice::sound_effect(&entity.data, &mut entity.random, entity.body.position, sound, &voicing));
    }
    effects.extend(cloud_particles(entity));
    effects.push(Effect::Discard);
}

/// `ParticleSpawner.spawnParticles(entity, CLOUD, 16, 0.1)`.
pub fn cloud_particles(entity: &mut Entity) -> Vec<Effect> {
    let size = entity.size();
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    (0..CLOUD_PARTICLES)
        .map(|_| {
            let [x, y, z] = entity.body.position;
            let random = &mut entity.random;
            let at = [x + width * (2.0 * random.next_double() - 1.0), y + height * random.next_double() + 0.5, z + width * (2.0 * random.next_double() - 1.0)];
            let spread = [random.next_gaussian() * 0.02, random.next_gaussian() * 0.02, random.next_gaussian() * 0.02];
            Effect::particles(CLOUD, at, 1, spread.map(|axis| axis as f32), CLOUD_SPEED)
        })
        .collect()
}

/// `createIllusion`'s mannequin: the player's gear and face, as hale as them, at their place, facing a random way, an
/// illusion of theirs for 30 seconds.
pub fn dress(
    illusion: &mut Entity,
    (player, max_health, gear, profile): (i32, f32, &[(calcite_items::EquipmentSlot, calcite_items::ItemStack)], &crate::messages::Profile),
    (position, rotation): ([f64; 3], [f32; 2]),
) {
    use crate::game::entities::entity::Behavior;
    illusion.body.snap_to(position, rotation);
    illusion.body.head = rotation[0];
    let face = face_of(profile);
    let Entity { data, behavior, .. } = illusion;
    let Behavior::Mob(state) = behavior else {
        return;
    };
    for (slot, stack) in gear {
        state.equipment.set(*slot, Some(stack.clone()));
    }
    super::super::set_health(data, &state.living, max_health);
    if let super::super::MobKind::Mannequin(mannequin) = &mut state.kind {
        mannequin.fnf = PlayerIllusion { is_illusion: true, ticks_until_despawn: LIFETIME, player: Some(player) };
        if let Some(face) = face {
            mannequin.set_profile(data, face);
        }
    }
}

/// `ResolvableProfile.createResolved(player.getGameProfile())`: the player's name, uuid and skin.
fn face_of(profile: &crate::messages::Profile) -> Option<calcite_items::Value> {
    let mut tag = Compound::new();
    tag.insert("name".to_owned(), Tag::String(profile.name.clone()));
    tag.insert("id".to_owned(), Tag::from_uuid(profile.id));
    let properties = profile
        .properties
        .iter()
        .map(|property| {
            let mut entry = Compound::new();
            entry.insert("name".to_owned(), Tag::String(property.name.clone()));
            entry.insert("value".to_owned(), Tag::String(property.value.clone()));
            if let Some(signature) = &property.signature {
                entry.insert("signature".to_owned(), Tag::String(signature.clone()));
            }
            Tag::Compound(entry)
        })
        .collect();
    tag.insert("properties".to_owned(), Tag::List(properties));
    calcite_items::decode_component(&calcite_items::Stored, crate::game::entities::data::profile_component(), &Tag::Compound(tag)).into_result().ok()
}

/// `setAggressive`, `setLastHurtByMob` and `setLastHurtMob`: one after the player turns on the illusions.
pub fn set_on_illusions(pursuer: &mut Entity, (hurt_by_uuid, hurt_by): (u128, i32), hurt: i32) {
    let tick_count = pursuer.tick_count;
    super::super::set_aggressive(&mut pursuer.data, true);
    if let crate::game::entities::entity::Behavior::Mob(state) = &mut pursuer.behavior {
        state.combat.hurt_by_mob = Some(super::super::combat::HurtBy { uuid: hurt_by_uuid, id: Some(hurt_by), time: tick_count });
        state.combat.hurt_by_mob_stamp = tick_count;
        state.combat.hurt_mob = Some((hurt, tick_count));
    }
}
