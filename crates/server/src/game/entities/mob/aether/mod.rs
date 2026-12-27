//! The Aether's mobs, behind one arm of `MobKind`: Calcite's own files dispatch here with a line each.

pub mod aechor_plant;
pub mod aerbunny;
pub mod aerwhale;
pub mod boss;
pub mod cloud_minion;
pub mod cockatrice;
pub mod cube;
pub mod fire_minion;
pub mod mimic;
pub mod moa;
pub mod mount;
mod names;
pub mod queen;
pub mod sentry;
pub mod sheepuff;
pub mod slider;
pub mod sun_spirit;
pub mod swet;
pub mod valkyrie;
pub mod whirlwind;
pub mod winged;
pub mod worn;
pub mod zephyr;

use calcite_data::attribute_ids::GRAVITY;
use calcite_nbt::{Compound, Tag};
use calcite_random::{LegacyRandom, RandomSource};

use super::ageable::Animal;
use super::hurt::Place as HurtPlace;
use super::interact::{Interacted, Interactor};
use super::voice::{Voice, sound_id};
use super::view::MobCtx;
use super::{MobKind, MobState, mob_mut, state};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::effect::Heard;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::{Body, Footstep, Physique, Place, StepSound};
use crate::game::sounds::NEUTRAL;
use crate::game::spawning::SpawnView;
use crate::physics::Dimensions;
use aerbunny::Aerbunny;
use aerwhale::Aerwhale;
use boss::Boss;
use cloud_minion::CloudMinion;
use cockatrice::Cockatrice;
use moa::Moa;
use mount::{Mount, Rider};
use queen::Queen;
use sentry::Sentry;
use sheepuff::Sheepuff;
use slider::Slider;
use sun_spirit::SunSpirit;
use swet::Swet;
use valkyrie::Valkyrie;
use whirlwind::Whirlwind;
use winged::Winged;
use zephyr::Zephyr;

pub const GRASS: &str = "aether:aether_grass_block";
const GRASS_VALUE: f32 = 10.0;
const DARKNESS: f32 = 0.5;
const STEP_VOLUME: f32 = 0.15;
const SLOW_FALL: f64 = -0.5;
/// How fast a `FlyingMob` moves itself.
const AIR_SPEED: f32 = 0.02;
const FLAP_VOLUME: f32 = 0.15;
const FLAP_TICKS: i32 = 15;
const PITCH_SPREAD: f32 = 0.2;
const SHOT_PITCH_SPREAD: f32 = 0.4;
const SHOT_PITCH: f32 = 0.8;
const NEEDLE_DROP: f64 = 0.1_f32 as f64;
/// What a mob's kill is worth that doesn't say otherwise.
const EXPERIENCE: i32 = 5;

pub enum Aether {
    Phyg(Winged),
    FlyingCow(Winged),
    Sheepuff(Sheepuff),
    Aerbunny(Aerbunny),
    Moa(Box<Moa>),
    Aerwhale(Aerwhale),
    CloudMinion(CloudMinion),
    Zephyr(Zephyr),
    AechorPlant,
    Cockatrice(Cockatrice),
    Mimic,
    FireMinion,
    Sentry(Sentry),
    Swet(Box<Swet>),
    Whirlwind(Whirlwind),
    Valkyrie(Box<Valkyrie>),
    Slider(Box<Slider>),
    Queen(Box<Queen>),
    SunSpirit(Box<SunSpirit>),
}

/// What an Aether mob does to others, which the game applies after its turn.
pub enum AetherEffect {
    /// An aerbunny gets on a player's head, or off whatever it rides.
    RidePlayer(crate::messages::ConnectionId),
    /// A player fed a baby moa, whose client doesn't know to swing the hand.
    MoaFed { player: u128, main_hand: bool },
    /// A player struck something living; `weighed` once their weapon was held against what they punch for.
    Attacked { player: u128, weighed: bool },
    SlipLeash,
    HailQueen,
    /// One of the Aether's projectiles hit someone.
    ShotHit(Box<crate::game::aether_shots::ShotHit>),
    /// A crystal breaks at a wall.
    ShotShatters([f64; 3]),
    ShotCallsLightning { at: [f64; 3], owner: Option<u128> },
    /// Kingbdogz's hammer hit someone, or the ground.
    HammerLands(Option<crate::game::entities::members::Member>),
    MinionShoots(Box<cloud_minion::MinionShot>),
    ShootsNeedle(Needle),
    /// A mimic bit someone.
    MimicBit(i32),
    /// Something living pushed a sentry.
    SentryTouched(i32),
    /// A player's hand on a swet.
    SwetOffered(u128),
    SwetSwallows(i32),
    /// A swet leapt for the last time.
    SwetBursts,
    WhirlwindDrops,
    /// Those about a whirlwind, by entity id.
    WhirlwindDraws(Vec<i32>),
    ValkyrieSpeaks(valkyrie::Speech),
    /// The Slider runs into those about it.
    SliderCollides,
    SliderCrushes(Vec<[i32; 3]>),
    /// A projectile, by entity id, that did a boss no harm.
    TurnsBack(i32),
    RoomChanges(boss::RoomChange),
    DungeonWon(Box<boss::Triumph>),
    /// A message for one player alone.
    Tells(u128, Tag),
    /// Messages for those about a boss, and the voice it says them in.
    Announces(Vec<Tag>, Option<boss::Voice>),
    /// A crystal that a boss throws, and whom it is after, by entity id.
    ShootsCrystal(crate::game::entities::projectile::Throwable, Option<i32>),
    /// A player's hand on the Valkyrie Queen.
    QueenMet(u128),
    /// The Valkyrie Queen struck someone, by entity id.
    QueenStruck(i32),
    /// A player's hand on the Sun Spirit.
    SunSpeaks(u128),
    SunScorches(Vec<[i32; 3]>),
    SunBurns,
    /// The ice crystals, by entity id, that touch the Sun Spirit.
    IceTouches(Vec<i32>),
    CallsMinion { at: [f64; 3], target: i32 },
    /// The Sun Spirit is dead.
    DayEnds,
    Evaporates(Vec<[i32; 3]>),
    /// A fox is at a berry bush.
    PicksBlueBerries([i32; 3]),
    /// So many flames about a Phoenix arrow.
    PhoenixBurns([f64; 3], usize),
    /// Someone's Shield of Repulsion turned a projectile away.
    Repelled(crate::game::entities::members::Member),
    /// The water and lava about a mob freezes, by the accessory in a slot.
    WornFreezes { slot: usize, block: [i32; 3] },
}

/// A poison needle that a mob shoots.
pub struct Needle {
    pub from: [f64; 3],
    pub direction: [f64; 3],
    pub power: f32,
    pub uncertainty: f32,
}

pub fn aether(entity: &Entity) -> Option<&Aether> {
    match &state(entity)?.kind {
        MobKind::Aether(aether) => Some(aether),
        _ => None,
    }
}

pub fn aether_mut(entity: &mut Entity) -> Option<&mut Aether> {
    match &mut super::state_mut(entity)?.kind {
        MobKind::Aether(aether) => Some(aether),
        _ => None,
    }
}

impl Aether {
    /// The mob for an entity type's name, if it is one of the Aether's here.
    pub fn of_type(name: &str) -> Option<Aether> {
        Some(match name {
            winged::PHYG => Aether::Phyg(Winged::default()),
            winged::FLYING_COW => Aether::FlyingCow(Winged::default()),
            sheepuff::SHEEPUFF => Aether::Sheepuff(Sheepuff::default()),
            aerbunny::AERBUNNY => Aether::Aerbunny(Aerbunny::default()),
            moa::MOA => Aether::Moa(Box::default()),
            aerwhale::AERWHALE => Aether::Aerwhale(Aerwhale::default()),
            cloud_minion::CLOUD_MINION => Aether::CloudMinion(CloudMinion::default()),
            zephyr::ZEPHYR => Aether::Zephyr(Zephyr::default()),
            aechor_plant::AECHOR_PLANT => Aether::AechorPlant,
            cockatrice::COCKATRICE => Aether::Cockatrice(Cockatrice::default()),
            mimic::MIMIC => Aether::Mimic,
            fire_minion::FIRE_MINION => Aether::FireMinion,
            sentry::SENTRY => Aether::Sentry(Sentry::default()),
            swet::BLUE_SWET | swet::GOLDEN_SWET => Aether::Swet(Box::default()),
            whirlwind::WHIRLWIND => Aether::Whirlwind(Whirlwind::new(false)),
            whirlwind::EVIL_WHIRLWIND => Aether::Whirlwind(Whirlwind::new(true)),
            valkyrie::VALKYRIE => Aether::Valkyrie(Box::default()),
            slider::SLIDER => Aether::Slider(Box::default()),
            queen::VALKYRIE_QUEEN => Aether::Queen(Box::default()),
            sun_spirit::SUN_SPIRIT => Aether::SunSpirit(Box::default()),
            _ => return None,
        })
    }

    /// The constructor's part after the mob's own: navigation, controls and goals.
    pub fn constructed(mob: &mut MobState) {
        let MobKind::Aether(aether) = &mob.kind else {
            return;
        };
        match aether {
            Aether::Phyg(_) => winged::constructed(mob, false),
            Aether::FlyingCow(_) => winged::constructed(mob, true),
            Aether::Sheepuff(_) => sheepuff::constructed(mob),
            Aether::Aerbunny(_) => aerbunny::constructed(mob),
            Aether::Moa(_) => moa::constructed(mob),
            Aether::Aerwhale(_) => aerwhale::constructed(mob),
            Aether::CloudMinion(_) => {}
            Aether::Zephyr(_) => zephyr::constructed(mob),
            Aether::AechorPlant => aechor_plant::constructed(mob),
            Aether::Cockatrice(_) => cockatrice::constructed(mob),
            Aether::Mimic => mimic::constructed(mob),
            Aether::FireMinion => fire_minion::constructed(mob),
            Aether::Sentry(_) => sentry::constructed(mob),
            Aether::Swet(_) => swet::constructed(mob),
            Aether::Whirlwind(_) => whirlwind::constructed(mob),
            Aether::Valkyrie(_) => valkyrie::constructed(mob),
            Aether::Slider(_) => slider::constructed(mob),
            Aether::Queen(_) => queen::constructed(mob),
            Aether::SunSpirit(_) => sun_spirit::constructed(mob),
        }
    }

    pub fn animal(&self) -> Option<&Animal> {
        match self {
            Aether::Phyg(winged) | Aether::FlyingCow(winged) => Some(&winged.animal),
            Aether::Sheepuff(sheepuff) => Some(&sheepuff.animal),
            Aether::Aerbunny(aerbunny) => Some(&aerbunny.animal),
            Aether::Moa(moa) => Some(&moa.animal),
            _ => None,
        }
    }

    pub fn animal_mut(&mut self) -> Option<&mut Animal> {
        match self {
            Aether::Phyg(winged) | Aether::FlyingCow(winged) => Some(&mut winged.animal),
            Aether::Sheepuff(sheepuff) => Some(&mut sheepuff.animal),
            Aether::Aerbunny(aerbunny) => Some(&mut aerbunny.animal),
            Aether::Moa(moa) => Some(&mut moa.animal),
            _ => None,
        }
    }

    pub fn mount(&self) -> Option<&Mount> {
        match self {
            Aether::Phyg(winged) | Aether::FlyingCow(winged) => Some(&winged.mount),
            Aether::Moa(moa) => Some(&moa.mount),
            Aether::Swet(swet) => Some(&swet.mount),
            _ => None,
        }
    }

    pub fn mount_mut(&mut self) -> Option<&mut Mount> {
        match self {
            Aether::Phyg(winged) | Aether::FlyingCow(winged) => Some(&mut winged.mount),
            Aether::Moa(moa) => Some(&mut moa.mount),
            Aether::Swet(swet) => Some(&mut swet.mount),
            _ => None,
        }
    }

    /// Where the mob keeps what it knows of its rider, if it asks.
    pub fn rider_mut(&mut self) -> Option<&mut Option<Rider>> {
        match self {
            Aether::Aerwhale(whale) => Some(&mut whale.rider),
            _ => self.mount_mut().map(|mount| &mut mount.rider),
        }
    }

    /// What a valkyrie keeps of its flight.
    pub fn flight_mut(&mut self) -> Option<&mut valkyrie::Flight> {
        match self {
            Aether::Valkyrie(valkyrie) => Some(&mut valkyrie.flight),
            Aether::Queen(queen) => Some(&mut queen.flight),
            _ => None,
        }
    }

    /// What the mob holds against those who hurt it, if it goes for whoever hurt it most.
    pub fn aggro_mut(&mut self) -> Option<&mut calcite_ai::Aggro> {
        match self {
            Aether::Slider(slider) => Some(&mut slider.aggro),
            _ => self.flight_mut().map(|flight| &mut flight.aggro),
        }
    }

    pub fn boss(&self) -> Option<&Boss> {
        match self {
            Aether::Slider(slider) => Some(&slider.boss),
            Aether::Queen(queen) => Some(&queen.boss),
            Aether::SunSpirit(spirit) => Some(&spirit.boss),
            _ => None,
        }
    }

    pub fn boss_mut(&mut self) -> Option<&mut Boss> {
        match self {
            Aether::Slider(slider) => Some(&mut slider.boss),
            Aether::Queen(queen) => Some(&mut queen.boss),
            Aether::SunSpirit(spirit) => Some(&mut spirit.boss),
            _ => None,
        }
    }

    /// Which of its data a boss's name is.
    pub fn boss_name_slot(&self) -> Option<u8> {
        match self {
            Aether::Slider(_) => Some(slider::BOSS_NAME),
            Aether::Queen(_) => Some(queen::BOSS_NAME),
            Aether::SunSpirit(_) => Some(sun_spirit::BOSS_NAME),
            _ => None,
        }
    }

    /// The anger of a `NeutralMob`.
    pub fn anger(&self) -> Option<&super::fauna::Anger> {
        match self {
            Aether::Valkyrie(valkyrie) => Some(&valkyrie.anger),
            _ => None,
        }
    }

    pub fn anger_mut(&mut self) -> Option<&mut super::fauna::Anger> {
        match self {
            Aether::Valkyrie(valkyrie) => Some(&mut valkyrie.anger),
            _ => None,
        }
    }

    /// Whether the mob is a `FlyingMob`, which never lands from a fall and climbs nothing.
    pub fn flies(&self) -> bool {
        matches!(self, Aether::Aerwhale(_) | Aether::CloudMinion(_) | Aether::Zephyr(_))
    }

    pub fn max_cluster_size(&self) -> Option<i32> {
        match self {
            Aether::Aerwhale(_) => Some(aerwhale::MAX_CLUSTER_SIZE),
            Aether::Whirlwind(_) => Some(1),
            _ => None,
        }
    }

    pub fn winged(&self) -> bool {
        matches!(self, Aether::Phyg(_) | Aether::FlyingCow(_))
    }

    /// How much of its movement speed a ridden mount steers at, where it isn't a mount's usual.
    pub fn steering_share(&self) -> Option<f32> {
        match self {
            Aether::FlyingCow(_) => Some(winged::COW_STEERING),
            Aether::Swet(_) => Some(swet::STEERING_SHARE),
            _ => None,
        }
    }

    /// The mob's name in its sounds.
    fn sound_name(&self) -> &'static str {
        match self {
            Aether::Phyg(_) => "phyg",
            Aether::FlyingCow(_) => "flying_cow",
            Aether::Sheepuff(_) => "sheepuff",
            Aether::Aerbunny(_) => "aerbunny",
            Aether::Moa(_) => "moa",
            Aether::Aerwhale(_) => "aerwhale",
            Aether::CloudMinion(_) => "cloud_minion",
            Aether::Zephyr(_) => "zephyr",
            Aether::AechorPlant => "aechor_plant",
            Aether::Cockatrice(_) => "cockatrice",
            Aether::Mimic => "mimic",
            Aether::FireMinion => "fire_minion",
            Aether::Sentry(_) => "sentry",
            Aether::Swet(_) => "swet",
            Aether::Whirlwind(_) => "whirlwind",
            Aether::Valkyrie(_) => "valkyrie",
            Aether::Slider(_) => "slider",
            Aether::Queen(_) => "valkyrie_queen",
            Aether::SunSpirit(_) => "sun_spirit",
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self {
            Aether::Phyg(_) => "Phyg",
            Aether::FlyingCow(_) => "FlyingCow",
            Aether::Sheepuff(_) => "Sheepuff",
            Aether::Aerbunny(_) => "Aerbunny",
            Aether::Moa(_) => "Moa",
            Aether::Aerwhale(_) => "Aerwhale",
            Aether::CloudMinion(_) => "CloudMinion",
            Aether::Zephyr(_) => "Zephyr",
            Aether::AechorPlant => "AechorPlant",
            Aether::Cockatrice(_) => "Cockatrice",
            Aether::Mimic => "Mimic",
            Aether::FireMinion => "FireMinion",
            Aether::Sentry(_) => "Sentry",
            Aether::Swet(_) => "Swet",
            Aether::Whirlwind(whirlwind) if whirlwind.evil => "EvilWhirlwind",
            Aether::Whirlwind(_) => "PassiveWhirlwind",
            Aether::Valkyrie(_) => "Valkyrie",
            Aether::Slider(_) => "Slider",
            Aether::Queen(_) => "ValkyrieQueen",
            Aether::SunSpirit(_) => "SunSpirit",
        }
    }

    pub fn voice(&self, voice: Voice) -> Option<u32> {
        if matches!((self, voice), (Aether::Aerbunny(_), Voice::Ambient | Voice::Step)) {
            return None;
        }
        match (self, voice) {
            (Aether::Aerwhale(_), Voice::Step) | (Aether::CloudMinion(_) | Aether::Whirlwind(_), _) => None,
            (Aether::AechorPlant | Aether::Mimic | Aether::FireMinion | Aether::Swet(_) | Aether::Valkyrie(_) | Aether::Queen(_) | Aether::SunSpirit(_), Voice::Ambient) => None,
            (Aether::Zephyr(_) | Aether::AechorPlant | Aether::Cockatrice(_) | Aether::Mimic | Aether::FireMinion | Aether::Sentry(_) | Aether::Swet(_) | Aether::Valkyrie(_) | Aether::Slider(_) | Aether::Queen(_) | Aether::SunSpirit(_), Voice::Step) => None,
            (Aether::Aerwhale(_), Voice::Hurt) => self.voice(Voice::Death),
            _ => winged::voice(self.sound_name(), voice),
        }
    }

    pub fn sound_volume(&self) -> Option<f32> {
        match self {
            Aether::FlyingCow(_) => Some(winged::COW_VOLUME),
            Aether::Aerwhale(_) => Some(aerwhale::VOLUME),
            Aether::Zephyr(_) => Some(zephyr::VOLUME),
            Aether::Sentry(_) => Some(cube::volume(sentry::SIZE)),
            Aether::Swet(swet) => Some(cube::volume(swet::size(swet.ridden()))),
            Aether::SunSpirit(_) => Some(sun_spirit::VOLUME),
            _ => None,
        }
    }

    pub fn step_sound(&self) -> StepSound {
        if let Aether::Slider(_) = self {
            return StepSound::Silent;
        }
        if self.animal().is_none() {
            return StepSound::Block;
        }
        self.voice(Voice::Step).map_or(StepSound::Silent, |sound| StepSound::Fixed { sound: sound.into(), volume: STEP_VOLUME, pitch: 1.0 })
    }

    pub fn saddle_sound(&self) -> Option<u32> {
        self.mount().and(self.animal())?;
        Some(sound_id(&format!("aether:entity.{}.saddle", self.sound_name())))
    }

    pub fn milk_sound(&self) -> Option<&'static str> {
        matches!(self, Aether::FlyingCow(_)).then_some("aether:entity.flying_cow.milk")
    }

    pub fn food_rule(&self) -> fn(u32) -> bool {
        match self {
            Aether::Phyg(_) => winged::phyg_eats,
            Aether::FlyingCow(_) => winged::cow_eats,
            Aether::Sheepuff(_) => sheepuff::eats,
            Aether::Aerbunny(_) => aerbunny::eats,
            _ => |_| false,
        }
    }

    pub fn dimensions(&self, adult: Dimensions, baby: bool, data: &SynchedData) -> Dimensions {
        match self {
            Aether::Moa(_) => moa::dimensions(adult, moa::height_factor(data, baby)),
            Aether::FlyingCow(_) => winged::cow_dimensions(adult, baby),
            Aether::Phyg(_) | Aether::Sheepuff(_) | Aether::Aerbunny(_) if baby => adult.scaled(super::ageable::DEFAULT_BABY_SCALE),
            Aether::AechorPlant => aechor_plant::dimensions(data),
            Aether::Swet(swet) => adult.scaled(swet.measured_size() as f32),
            _ => adult,
        }
    }

    pub fn baby_seat(&self) -> Option<f32> {
        matches!(self, Aether::FlyingCow(_)).then_some(winged::COW_BABY_SEAT)
    }

    /// How much of its height a mob stands at that isn't merely smaller.
    pub fn height_factor(&self, data: &SynchedData, baby: bool) -> Option<f32> {
        matches!(self, Aether::Moa(_)).then(|| moa::height_factor(data, baby))
    }

    pub fn walk_target(&self) -> fn(&dyn SpawnView, [i32; 3]) -> f32 {
        match self {
            _ if self.animal().is_some() => walk_target_value,
            _ if self.monster() => super::monster::walk_target_value,
            _ => |_, _| 0.0,
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        boss::save(self, data, put);
        match self {
            Aether::Slider(_) => slider::save(data, put),
            Aether::Queen(queen) => queen::save(queen, data, put),
            Aether::Sheepuff(_) => sheepuff::save(data, put),
            Aether::Aerbunny(_) => aerbunny::save(data, put),
            Aether::Moa(moa) => moa::save(moa, data, put),
            Aether::AechorPlant => aechor_plant::save(data, put),
            Aether::Sentry(sentry) => sentry::save(sentry, put),
            Aether::Swet(swet) => swet::save(swet, put),
            Aether::Whirlwind(whirlwind) => whirlwind::save(whirlwind, data, put),
            _ => {}
        }
    }

    /// Whether the mob is a `Monster`.
    pub fn monster(&self) -> bool {
        matches!(self, Aether::Cockatrice(_) | Aether::Mimic | Aether::FireMinion | Aether::Valkyrie(_) | Aether::Queen(_))
    }

    /// Whether the mob takes no leash, though it isn't a `Monster`.
    pub fn refuses_leash(&self) -> bool {
        matches!(self, Aether::Zephyr(_) | Aether::AechorPlant | Aether::Slider(_) | Aether::SunSpirit(_)) || self.cube()
    }

    /// Whether the mob is a `Slime`.
    pub fn cube(&self) -> bool {
        matches!(self, Aether::Sentry(_) | Aether::Swet(_))
    }

    /// `getSize` of a cube, which a frog weighs before it eats one.
    pub fn cube_size(&self) -> Option<i32> {
        match self {
            Aether::Sentry(_) => Some(sentry::SIZE),
            Aether::Swet(swet) => Some(swet::size(swet.ridden())),
            _ => None,
        }
    }

    /// `sanitizeScale`'s own part.
    pub fn sanitize_scale(&self, scale: f32) -> f32 {
        match self {
            Aether::AechorPlant => 1.0,
            Aether::Swet(swet) => swet.shrunk(scale),
            _ => scale,
        }
    }

    /// What killing the mob is worth, where it isn't an animal.
    pub fn experience(&self) -> Option<i32> {
        match self {
            _ if self.animal().is_some() => None,
            _ if self.boss().is_some() => Some(boss::EXPERIENCE),
            Aether::Aerwhale(_) | Aether::CloudMinion(_) | Aether::Sentry(_) | Aether::Whirlwind(_) => Some(0),
            _ => Some(EXPERIENCE),
        }
    }

    /// Whether the mob stands where it grew, is a stone or keeps to its course: nothing pushes it, and it doesn't jump.
    pub fn rooted(&self) -> bool {
        matches!(self, Aether::AechorPlant | Aether::Slider(_) | Aether::SunSpirit(_))
    }
}

/// `AetherAnimal.getWalkTargetValue`.
fn walk_target_value(level: &dyn SpawnView, pos @ [x, y, z]: [i32; 3]) -> f32 {
    if level.block([x, y - 1, z]).block().name() == GRASS {
        return GRASS_VALUE;
    }
    level.raw_brightness_at(pos, level.sky_darkening()) as f32 - DARKNESS
}

/// The mob's part of `mobInteract` before an animal's.
pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    let baby = state(entity)?.baby();
    if let Aether::Sheepuff(_) = aether(entity)? {
        return sheepuff::interact(entity, player);
    }
    if let Aether::Moa(_) = aether(entity)?
        && let Some(done) = moa::interact(entity, player)
    {
        return Some(done);
    }
    match aether(entity)? {
        Aether::Aerwhale(_) => return aerwhale::interact(player),
        Aether::AechorPlant => return aechor_plant::interact(entity, player),
        Aether::Swet(_) => return Some(swet::interact(entity, player)),
        Aether::Whirlwind(_) => return whirlwind::interact(entity, player),
        Aether::Valkyrie(_) => return Some(valkyrie::interact(player)),
        Aether::Queen(_) => return Some(queen::interact(entity, player)),
        Aether::SunSpirit(_) => return Some(sun_spirit::interact(entity, player)),
        _ => {}
    }
    let milk = aether(entity)?.milk_sound();
    if let Some(milked) = milk.and_then(|sound| super::cow::milk_with(baby, player, sound)) {
        return Some(milked);
    }
    let milked = milk.and_then(|sound| super::cow::milk_into_skyroot(baby, player, sound));
    let ridden = mount::mount(entity).and_then(|_| super::interact::ride(entity, player));
    match (milked, ridden) {
        (Some(milked), Some(ridden)) => Some(Interacted { swing: ridden.swing, held: milked.held, effects: milked.effects.into_iter().chain(ridden.effects).collect() }),
        (milked, ridden) => milked.or(ridden),
    }
}

/// `readAdditionalSaveData`'s own part.
pub fn load(mob: &mut MobState, tag: &Compound, data: &mut SynchedData, random: &mut LegacyRandom) {
    mount::load_old_saddle(mob, tag);
    match &mob.kind {
        MobKind::Aether(Aether::Sheepuff(_)) => sheepuff::load(tag, data),
        MobKind::Aether(Aether::Aerbunny(_)) => aerbunny::load(tag, data),
        MobKind::Aether(Aether::Moa(_)) => moa::load(mob, tag, data, random),
        MobKind::Aether(Aether::AechorPlant) => aechor_plant::load(tag, data),
        MobKind::Aether(Aether::Slider(_)) => slider::load(tag, data),
        _ => {}
    }
    if let MobKind::Aether(aether) = &mut mob.kind {
        boss::load(aether, tag, data);
    }
    match &mut mob.kind {
        MobKind::Aether(Aether::Sentry(sentry)) => sentry::load(sentry, tag),
        MobKind::Aether(Aether::Queen(queen)) => queen::load(queen, tag, data),
        MobKind::Aether(Aether::SunSpirit(spirit)) => sun_spirit::load(spirit, tag),
        MobKind::Aether(Aether::Swet(swet)) => swet::load(swet, tag, data),
        MobKind::Aether(Aether::Whirlwind(whirlwind)) => whirlwind::load(whirlwind, tag, data),
        _ => {}
    }
}

/// `getMaxFallDistance`, for the mobs that drop further than others once they are off the ground.
pub fn max_fall_distance(kind: usize, data: &SynchedData, on_ground: bool) -> Option<i32> {
    let name = calcite_data::entity_types()[kind].name;
    if on_ground || !name.starts_with("aether:") {
        return None;
    }
    match name {
        winged::PHYG | winged::FLYING_COW | moa::MOA => Some(winged::FALL_DISTANCE),
        cockatrice::COCKATRICE => Some(cockatrice::FALL_DISTANCE),
        sheepuff::SHEEPUFF if sheepuff::puffed(data) => Some(sheepuff::FALL_DISTANCE),
        _ => None,
    }
}

/// `calculateFallDamage` of a mob that takes none.
pub fn lands_softly(entity: &Entity) -> bool {
    matches!(aether(entity), Some(Aether::Sheepuff(_))) && sheepuff::puffed(&entity.data)
}

/// The loot table a mob drops from in its type's place.
pub fn death_table(entity: &Entity) -> Option<String> {
    match aether(entity)? {
        Aether::Sheepuff(_) => sheepuff::death_table(entity),
        _ => None,
    }
}

/// `finalizeSpawn`'s own part, before a mob's.
pub fn finalize_spawn(entity: &mut Entity, random: &mut impl calcite_random::RandomSource) {
    match aether(entity) {
        Some(Aether::Sheepuff(_)) => sheepuff::set_color(&mut entity.data, sheepuff::random_color(random)),
        Some(Aether::Moa(_)) => moa::finalize_spawn(entity),
        _ => {}
    }
}

/// `finalizeSpawn` of a mob that leaves a mob's own out. Whether it did.
pub fn finalize_spawn_alone(entity: &mut Entity) -> bool {
    match aether(entity) {
        Some(Aether::AechorPlant) => aechor_plant::finalize_spawn(entity),
        Some(Aether::Whirlwind(_)) => whirlwind::finalize_spawn(entity),
        Some(Aether::Slider(_)) => slider::finalize_spawn(entity),
        Some(Aether::Queen(_)) => queen::finalize_spawn(entity),
        Some(Aether::SunSpirit(_)) => sun_spirit::finalize_spawn(entity),
        _ => return false,
    }
    true
}

/// The constructor's part that the mob's data has.
pub fn constructed_data(entity: &mut Entity) {
    match aether(entity) {
        Some(Aether::AechorPlant) => aechor_plant::constructed_data(&mut entity.data),
        Some(Aether::SunSpirit(_)) => sun_spirit::constructed_data(&mut entity.data),
        _ => {}
    }
}

/// The constructor's part once the mob is whole.
pub fn constructed_last(entity: &mut Entity) {
    boss::constructed(entity);
    if let Some(Aether::Slider(_)) = aether(entity) {
        slider::constructed_last(entity);
    }
}

/// `getBreedOffspring`'s own part.
pub fn pass_on(child: &mut Entity, (mother, father): (&SynchedData, &SynchedData), random: &mut LegacyRandom) {
    if let Some(Aether::Sheepuff(_)) = aether(child) {
        let color = super::sheep::mixed_dye(sheepuff::color(mother), sheepuff::color(father), random);
        sheepuff::set_color(&mut child.data, color);
    }
}

/// `EntityUtil.checkSlowFallDistance`: what sinks slowly has not fallen far.
pub fn check_slow_fall(body: &mut Body) {
    if body.delta[1] > SLOW_FALL && body.fall_distance > 1.0 {
        body.fall_distance = 1.0;
    }
}

/// A share of the mob's gravity, no faster than the limit. Asking for the attribute sends it, as `getAttribute` does.
fn fall_speed(entity: &mut Entity, share: f64, limit: f64) -> f64 {
    let attributes = &mut super::mob_mut(&mut entity.behavior).living.attributes;
    attributes.ensure(GRAVITY);
    (attributes.value(GRAVITY) * share).max(limit)
}

/// Whether `getTarget` finds the mob someone.
fn targets(entity: &Entity, place: &HurtPlace, players: &[calcite_ai::PlayerGlimpse]) -> bool {
    place.store.is_some_and(|store| super::hostility::checked_target(entity, (store, players), place.world.difficulty).is_some())
}

/// What the mobs do in `tick` before `super.tick`.
pub fn tick_start(entity: &mut Entity, place: &HurtPlace, players: &[calcite_ai::PlayerGlimpse], effects: &mut Vec<Effect>) {
    boss::tick_start(entity, effects);
    match aether(entity) {
        Some(Aether::Slider(_)) => slider::tick_start(entity),
        Some(Aether::Queen(_)) => queen::tick_start(entity),
        Some(Aether::Whirlwind(_)) => {
            let targeting = targets(entity, place, players);
            whirlwind::ai_step_start(entity, targeting, effects);
        }
        Some(Aether::Aerwhale(_)) => aerwhale::tick_start(&mut entity.data),
        Some(Aether::Sentry(_)) => sentry::tick_start(entity, players),
        Some(Aether::Swet(_)) => {
            swet::tick_start(entity, effects);
            mount::tick_start(entity);
        }
        Some(_) => mount::tick_start(entity),
        None => {}
    }
}

/// What the mobs do in `tick` after `super.tick`.
pub fn tick_end(entity: &mut Entity, place: &HurtPlace, players: &[calcite_ai::PlayerGlimpse], effects: &mut Vec<Effect>) {
    if crate::modded::aether::present() {
        worn::tick(entity, effects);
        worn::armor_tick(entity, place, effects);
    }
    let Some(winged) = aether(entity).map(Aether::winged) else {
        return;
    };
    mount::tick_end(entity);
    if winged {
        winged::tick_end(entity);
    }
    match aether(entity) {
        Some(Aether::Sheepuff(_)) => sheepuff::tick_end(entity),
        Some(Aether::Aerbunny(_)) => aerbunny::tick_end(entity, effects),
        Some(Aether::Moa(_)) => moa::tick_end(entity, effects),
        Some(Aether::CloudMinion(_)) => cloud_minion::tick_end(entity, effects),
        Some(Aether::Cockatrice(_)) => cockatrice::tick_end(entity, effects),
        Some(Aether::Swet(_)) => swet::tick_end(entity, effects),
        Some(Aether::Whirlwind(_)) => whirlwind::tick_end(entity, effects),
        Some(Aether::Valkyrie(_)) => valkyrie::tick_end(entity),
        Some(Aether::Slider(_)) => slider::tick_end(entity, place, players, effects),
        Some(Aether::Queen(_)) => {
            valkyrie::tick_end(entity);
            let targeting = targets(entity, place, players);
            queen::tick_end(entity, place, targeting, effects);
        }
        Some(Aether::SunSpirit(_)) => sun_spirit::tick_end(entity, place, effects),
        Some(Aether::AechorPlant) => {
            let targeting = targets(entity, place, players);
            aechor_plant::tick_end(entity, place, targeting, effects);
        }
        _ => {}
    }
}

/// `aiStep`'s own part after a mob's.
pub fn ai_step_end(entity: &mut Entity, place: &HurtPlace, players: &[calcite_ai::PlayerGlimpse], effects: &mut Vec<Effect>) {
    match aether(entity) {
        Some(Aether::Aerwhale(_)) => aerwhale::ai_step_end(entity),
        Some(Aether::Zephyr(_)) => zephyr::ai_step_end(entity, (place.world, place.level), effects),
        Some(Aether::Swet(_)) => {
            if let Some(store) = place.store {
                swet::ai_step_end(entity, (store, players));
            }
        }
        Some(Aether::Whirlwind(_)) => {
            if let Some(store) = place.store {
                whirlwind::ai_step_end(entity, place, (store, players), effects);
            }
        }
        _ => {}
    }
}

/// Whether what the mob does ends its thoughts before it moves, for it changes how the mob itself moves.
pub fn halts_turn(effect: &Effect) -> bool {
    matches!(effect, Effect::Aether(effect) if matches!(**effect, AetherEffect::SwetSwallows(_) | AetherEffect::SwetBursts | AetherEffect::SliderCollides | AetherEffect::SliderCrushes(_)))
}

/// `travel` of a mob that has its own. Whether it did.
pub fn travel(entity: &mut Entity, place: &Place, physique: &Physique, input: [f32; 3]) -> bool {
    match aether(entity) {
        Some(Aether::Aerwhale(_)) => aerwhale::travel(entity, place, physique, input),
        Some(Aether::CloudMinion(_) | Aether::Zephyr(_)) => super::flight::travel_flying(entity, place, physique, input, AIR_SPEED),
        Some(Aether::Swet(_)) => swet::travel(entity, place, physique, input),
        Some(Aether::Valkyrie(_) | Aether::Queen(_)) => {
            valkyrie::before_travel(entity);
            return false;
        }
        _ => return false,
    }
    true
}

/// `hurtServer`'s own part before a mob's. How much hurts it, if anything does.
pub fn before_hurt(entity: &mut Entity, source: &DamageSource, amount: f32, place: &HurtPlace, effects: &mut Vec<Effect>) -> Option<f32> {
    match aether(entity) {
        Some(Aether::CloudMinion(_) | Aether::Whirlwind(_)) => return None,
        Some(Aether::AechorPlant) => aechor_plant::before_hurt(entity),
        Some(Aether::Mimic) => return mimic::before_hurt(entity, source, effects).then_some(amount),
        Some(Aether::FireMinion) => return Some(amount + fire_minion::extra_damage(source)),
        Some(Aether::Slider(_)) => return slider::before_hurt(entity, source, place, effects).then_some(amount),
        Some(Aether::Queen(_)) => return queen::before_hurt(entity, source, place, effects).then_some(amount),
        _ => {}
    }
    Some(amount)
}

/// `hurtServer`'s own part after a mob's, of one that was hurt.
pub fn hurt(entity: &mut Entity, source: &DamageSource) {
    if let Some(Aether::Aerbunny(_)) = aether(entity) {
        aerbunny::hurt(entity, source);
    }
}

/// `hurtServer`'s own part after a mob's, whether or not the mob was hurt. Whether it was, by its own account.
pub fn after_hurt(entity: &mut Entity, source: &DamageSource, hurt: (f32, bool), effects: &mut Vec<Effect>) -> bool {
    if slider::is_slider(entity) {
        return slider::after_hurt(entity, source, hurt, effects);
    }
    if valkyrie::flies(entity) {
        valkyrie::after_hurt(entity, source, hurt, effects);
    }
    match aether(entity) {
        Some(Aether::Queen(_)) => return queen::after_hurt(entity, source, hurt.1, effects),
        Some(Aether::SunSpirit(_)) => sun_spirit::after_hurt(entity, source, hurt.1, effects),
        _ => {}
    }
    hurt.1
}

/// `die`'s own part before a mob's.
pub fn died(entity: &mut Entity, source: &DamageSource, place: &HurtPlace, effects: &mut Vec<Effect>) {
    let last_words = match aether(entity) {
        Some(Aether::Slider(_)) => {
            entity.body.delta = [0.0; 3];
            Vec::new()
        }
        Some(Aether::Queen(_)) => queen::last_words(entity),
        Some(Aether::SunSpirit(_)) => {
            sun_spirit::dies(entity);
            sun_spirit::last_words()
        }
        _ => Vec::new(),
    };
    boss::died(entity, source, place, last_words, effects);
    match aether(entity) {
        Some(Aether::Valkyrie(_)) => valkyrie::died(entity, source, effects),
        Some(Aether::SunSpirit(_)) => effects.push(sun_spirit::day_ends()),
        _ => {}
    }
}

/// `customServerAiStep`'s own part.
pub fn custom_server_ai_step(mob: &mut MobCtx<'_>) {
    valkyrie::custom_server_ai_step(mob);
    boss::custom_server_ai_step(mob);
    slider::custom_server_ai_step(mob);
    sun_spirit::custom_server_ai_step(mob);
}

/// `isNoGravity`, of the mobs that never fall.
pub fn weightless(entity: &Entity) -> bool {
    slider::is_slider(entity) || sun_spirit::is_sun_spirit(entity)
}

/// Whether the mob moves through liquids as through air.
pub fn unaffected_by_fluids(entity: &Entity) -> bool {
    slider::is_slider(entity) || queen::is_queen(entity) && !state(entity).is_some_and(|mob| mob.living.jumping)
}

/// `ignoreExplosion`.
pub fn ignores_explosions(entity: &Entity) -> bool {
    slider::is_slider(entity) || sun_spirit::is_sun_spirit(entity)
}

/// `knockback`, of the mobs that take none.
pub fn refuses_knockback(entity: &Entity) -> bool {
    slider::is_slider(entity) || sun_spirit::is_sun_spirit(entity)
}

/// `EntityListener.onEffectApply`: the Sun Spirit takes no effect, and some no Inebriation.
pub fn unaffected(entity: &Entity, effect: usize) -> bool {
    if sun_spirit::is_sun_spirit(entity) {
        return true;
    }
    use crate::modded::aether::effects::{is_inebriation, remedy};
    let immune = || match aether(entity) {
        Some(Aether::AechorPlant | Aether::Cockatrice(_)) => true,
        Some(Aether::Moa(_)) => moa::player_grown(&entity.data),
        _ => state(entity).is_some_and(|mob| remedy().is_some_and(|remedy| mob.living.effects.has(remedy))),
    };
    is_inebriation(effect) && immune()
}

/// Projectiles don't knock the Valkyrie Queen back.
pub fn stands_firm(entity: &Entity, source: &DamageSource) -> bool {
    matches!(aether(entity), Some(Aether::Queen(_))) && source.direct.as_ref().is_some_and(|direct| calcite_data::entity_is(direct.kind, "Projectile"))
}

/// `isFullyFrozen`'s own part: a stone doesn't freeze.
pub fn never_frozen(entity: &Entity) -> bool {
    slider::is_slider(entity)
}

/// `isPushable`'s own part.
pub fn unpushable(entity: &Entity) -> bool {
    slider::is_slider(entity)
}

/// `isNoGravity` of the bosses that never have any.
pub fn always_weightless(entity: &Entity) -> bool {
    slider::is_slider(entity) || sun_spirit::is_sun_spirit(entity)
}

/// Whether the Aether has mobs of the kind that others stand on.
pub fn may_be_stood_on(kind: usize) -> bool {
    calcite_data::entity_types()[kind].name == slider::SLIDER
}

/// `canBeCollidedWith`: a slider is a block while it sleeps.
pub fn can_be_stood_on(entity: &Entity) -> bool {
    slider::is_slider(entity) && !slider::awake(&entity.data)
}

/// No shield holds against what a slider does.
pub fn breaks_through_shields(source: &DamageSource) -> bool {
    source.causing.as_ref().is_some_and(|causing| calcite_data::entity_types()[causing.kind].name == slider::SLIDER)
}

/// `isInvulnerableTo` of a mob that leaves an entity's own out.
pub fn own_invulnerability(entity: &Entity, source: &DamageSource) -> Option<bool> {
    sun_spirit::is_sun_spirit(entity).then(|| sun_spirit::invulnerable_to(entity, source))
}

/// `isInvulnerableTo`'s own part: whoever carries an aerbunny can't hurt it.
pub fn invulnerable_to(entity: &Entity, source: &DamageSource) -> bool {
    if let Some(Aether::FireMinion) = aether(entity) {
        return fire_minion::spared(source);
    }
    aerbunny::is_aerbunny(entity) && entity.vehicle.is_some() && entity.vehicle == source.causing.as_ref().map(|causing| causing.entity_id)
}

/// `isInWall`'s own part: an aerbunny that rides is in no wall.
pub fn never_in_wall(entity: &Entity) -> bool {
    entity.vehicle.is_some() && aerbunny::is_aerbunny(entity)
}

/// `isPickable`'s own part.
pub fn out_of_reach(entity: &Entity) -> bool {
    entity.vehicle.is_some() && matches!(aether(entity), Some(Aether::Aerbunny(aerbunny)) if aerbunny.out_of_reach)
}

/// `jumpFromGround`'s own part before a mob's.
pub fn jumped_from_ground(entity: &mut Entity) {
    if mount::saddled_kind(entity) {
        mount::set_on_ground(&mut entity.data, false);
    }
}

/// `jumpFromGround`'s own part after a mob's.
pub fn jumped(entity: &mut Entity) {
    match aether(entity) {
        Some(Aether::Sheepuff(_)) => sheepuff::jumped(entity),
        Some(Aether::Cockatrice(_)) => cockatrice::jumped(&mut entity.data),
        Some(Aether::Valkyrie(_) | Aether::Queen(_)) => valkyrie::jumped(&mut entity.data),
        _ => {}
    }
}

/// `getFlyingSpeed`: how fast the mob moves itself through the air.
pub fn air_speed(entity: &Entity) -> Option<f32> {
    match aether(entity)? {
        Aether::Phyg(_) | Aether::FlyingCow(_) => Some(winged::air_speed(entity)),
        Aether::Aerbunny(_) => Some(aerbunny::air_speed(entity)),
        Aether::Moa(_) => Some(moa::air_speed(entity)),
        Aether::Swet(_) => Some(mount::air_speed(entity)),
        Aether::Valkyrie(_) | Aether::Queen(_) => Some(valkyrie::air_speed(entity)),
        _ => None,
    }
}

/// `getSpeed`, of a mob whose speed isn't what its move control sets.
pub fn speed(entity: &Entity) -> Option<f32> {
    matches!(aether(entity)?, Aether::Moa(_)).then(|| moa::speed(entity))
}

/// `canRide`, of the mobs that never do.
pub fn never_rides(entity: &Entity) -> bool {
    matches!(aether(entity), Some(Aether::CloudMinion(_) | Aether::Whirlwind(_) | Aether::Valkyrie(_) | Aether::Slider(_) | Aether::Queen(_)))
}

/// A cloud minion can't be hurt or push others.
pub fn is_cloud_minion(entity: &Entity) -> bool {
    matches!(aether(entity), Some(Aether::CloudMinion(_)))
}

/// The mob's own `getSpeed`, for this tick's navigation.
pub fn override_speed(entity: &mut Entity) {
    if let Some(speed) = speed(entity) {
        super::mob_mut(&mut entity.behavior).living.speed_override = Some(speed);
    }
}

/// `MountableMob.canJump`, of a mount that a rider in its saddle steers.
fn can_jump(entity: &Entity) -> bool {
    match aether(entity) {
        Some(Aether::Moa(_)) => moa::can_jump(entity),
        Some(Aether::Swet(_)) => entity.body.on_ground && swet::friendly(entity),
        _ => true,
    }
}

/// `canUseSlot`'s own part: only a moa that a player raised takes a saddle.
pub fn refuses_slot(entity: &Entity, slot: calcite_items::EquipmentSlot) -> bool {
    slot == calcite_items::EquipmentSlot::Saddle && matches!(aether(entity), Some(Aether::Moa(_))) && !moa::player_grown(&entity.data)
}

/// `getPassengerRidingPosition`: how far from its seat a rider sits, whichever way the mob is turned.
pub fn rider_offset(entity: &Entity) -> Option<[f64; 3]> {
    matches!(aether(entity)?, Aether::Moa(_)).then(|| moa::rider_offset(&entity.data))
}

/// Whether a group of the mob never spawns with babies.
pub fn spawns_grown(kind: &MobKind) -> bool {
    matches!(kind, MobKind::Aether(Aether::Moa(_)))
}

/// `Prey::Mod`'s candidates among the Aether's mobs.
pub fn mod_prey(store: &crate::game::entities::Entities, prey: &str, area: &crate::physics::Aabb) -> Vec<i32> {
    moa::prey(store, prey, area)
}

/// Whether the mob is rooted to its spot.
pub fn rooted(entity: &Entity) -> bool {
    aether(entity).is_some_and(Aether::rooted)
}

/// The entity event in which a mob appears, where it isn't a spawned mob's usual.
pub fn spawn_event(kind: usize) -> Option<u8> {
    (calcite_data::entity_types()[kind].name == mimic::MIMIC).then_some(mimic::SPAWN_EVENT)
}

/// The move controls of the mobs that have their own.
pub fn steer(mob: &mut MobCtx<'_>) {
    match mob.aether.as_deref() {
        Some(Aether::Aerwhale(_)) => aerwhale::steer(mob),
        Some(Aether::Zephyr(_)) => zephyr::steer(mob),
        Some(Aether::Swet(_)) => swet::steer(mob),
        _ => {}
    }
}

/// `hasLineOfSight`'s own part.
pub fn within_sight(mob: &MobCtx<'_>, target: &calcite_ai::Glimpse) -> bool {
    !matches!(mob.aether.as_deref(), Some(Aether::AechorPlant)) || aechor_plant::within_sight(mob, target)
}

pub fn perform_ranged_attack(mob: &mut MobCtx<'_>, target: i32) {
    let Some(target) = calcite_ai::MobView::glimpse(mob, target) else {
        return;
    };
    match mob.aether.as_deref() {
        Some(Aether::AechorPlant) => aechor_plant::shoot(mob, &target),
        Some(Aether::Cockatrice(_)) => cockatrice::shoot(mob, &target),
        _ => {}
    }
}

/// `doHurtTarget`'s own part after a mob's.
pub fn hurt_target(mob: &mut MobCtx<'_>, target: i32) {
    match mob.aether.as_deref() {
        Some(Aether::Mimic) => mob.effects.push(mimic::bit(target)),
        Some(Aether::Valkyrie(_)) => mob.effects.push(valkyrie::struck(target)),
        Some(Aether::Queen(_)) => mob.effects.push(queen::struck(target)),
        _ => {}
    }
}

/// `push`'s own part of whoever the mob pushes against: a sentry blows up at anything living that isn't one.
pub fn push_touches(entity: &Entity, pushed: &[crate::game::entities::pushing::Pushee], crowd: &crate::game::entities::pushing::Crowd, effects: &mut Vec<Effect>) {
    if matches!(aether(entity), Some(Aether::Sentry(_))) {
        return;
    }
    let sentries = pushed.iter().filter(|other| crowd.store.get(other.id).is_some_and(|other| matches!(aether(other), Some(Aether::Sentry(_)))));
    effects.extend(sentries.map(|sentry| Effect::Aether(Box::new(AetherEffect::SentryTouched(sentry.id)))));
}

/// `Entity.playSound` in the mob's own turn.
fn own_sound(mob: &mut MobCtx<'_>, sound: &str, volume: f32, pitch: f32) {
    if !mob.data.boolean(SILENT) {
        let sound = Footstep { sound: sound_id(sound).into(), volume, pitch, position: mob.me.body.position };
        mob.effects.push(Effect::Sound(sound, mob.sound_source));
    }
}

/// `Entity.playSound`: nothing from a silent one.
fn entity_sound(entity: &Entity, sound: &str, volume: f32, pitch: f32) -> Option<Footstep> {
    (!entity.data.boolean(SILENT)).then(|| Footstep { sound: sound_id(sound).into(), volume, pitch, position: entity.body.position })
}

/// `getVoicePitch` of a grown mob.
fn voice_pitch(entity: &mut Entity) -> f32 {
    (entity.random.next_float() - entity.random.next_float()) * PITCH_SPREAD + 1.0
}

fn shot_pitch(mob: &mut MobCtx<'_>) -> f32 {
    1.0 / (mob.random.next_float() * SHOT_PITCH_SPREAD + SHOT_PITCH)
}

/// Where an arrow starts that the mob shoots.
fn needle_start(mob: &MobCtx<'_>) -> [f64; 3] {
    let [x, _, z] = mob.me.body.position;
    [x, calcite_ai::Controlled::eye_y(&mob.me) - NEEDLE_DROP, z]
}

fn shoot_needle(mob: &mut MobCtx<'_>, needle: Needle) {
    mob.effects.push(Effect::Aether(Box::new(AetherEffect::ShootsNeedle(needle))));
}

/// A bird's wing beats, which are heard now and then while it is aloft, even of a silent one.
fn flap(entity: &mut Entity, (sound, aloft): (&str, bool), effects: &mut Vec<Effect>, cooldown: impl FnOnce(&mut Aether) -> Option<&mut i32>) {
    let MobKind::Aether(aether) = &mut mob_mut(&mut entity.behavior).kind else {
        return;
    };
    let Some(cooldown) = cooldown(aether) else {
        return;
    };
    if *cooldown > 0 {
        *cooldown -= 1;
        return;
    }
    if !aloft {
        return;
    }
    *cooldown = FLAP_TICKS;
    let pitch = entity.random.next_float().clamp(0.7, 1.0) + entity.random.next_float().clamp(0.0, 0.3);
    let sound = Footstep { sound: sound_id(sound).into(), volume: FLAP_VOLUME, pitch, position: entity.body.position };
    effects.push(Effect::Heard(Heard { sound, source: NEUTRAL, entity: true, except: None }));
}

/// What the mob saves of where it is.
pub fn save_placed(entity: &Entity, put: &mut impl FnMut(&str, Tag)) {
    sun_spirit::save(entity, put);
}

impl crate::game::Game {
    /// `ThunderCrystal`, `IceCrystal` and `FireCrystal` as a boss throws them.
    pub(in crate::game) fn shoot_crystal(&mut self, level: usize, shooter: i32, throwable: crate::game::entities::projectile::Throwable, target: Option<i32>) {
        let Some((owner, [x, y, z], eye_height)) = self.entities[level].get(shooter).map(|entity| (entity.uuid, entity.body.position, f64::from(entity.size().eye_height))) else {
            return;
        };
        let Some(mut crystal) = calcite_data::entity_type_id(throwable.name()).and_then(|kind| crate::game::entities::create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        crate::game::entities::projectile::aether::throw(&mut crystal, ([x, y, z], eye_height), target);
        if let crate::game::entities::Behavior::Projectile(projectile) = &mut crystal.behavior {
            projectile.owner = Some(owner);
            projectile.owner_id = Some(shooter);
        }
        self.spawn_entity(level, crystal);
    }

    pub(in crate::game) fn shoot_needle(&mut self, level: usize, shooter: i32, needle: &Needle) {
        let Some(owner) = self.entities[level].get(shooter).map(|entity| entity.uuid) else {
            return;
        };
        let Some(mut entity) = crate::game::entities::create_entity(crate::game::entities::arrow::ArrowKind::PoisonNeedle.entity(), self.shared.next_entity_id()) else {
            return;
        };
        entity.body.set_position(needle.from);
        if let crate::game::entities::Behavior::Arrow(arrow) = &mut entity.behavior {
            arrow.owner = Some(owner);
            arrow.owner_id = Some(shooter);
        }
        crate::game::entities::projectile::shoot(&mut entity, needle.direction, needle.power, needle.uncertainty);
        self.spawn_entity(level, entity);
    }
}
