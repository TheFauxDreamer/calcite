use std::collections::HashMap;
use std::mem::{Discriminant, discriminant};

use crate::definition::{AdvancementDefinition, Key, Trigger};

#[derive(Default)]
pub struct Listeners {
    pub by_kind: HashMap<Discriminant<Trigger>, Vec<Key>>,
    pub tick: Vec<Key>,
    pub recipe_unlocked: HashMap<Box<str>, Vec<Key>>,
    pub recipe_crafted: HashMap<Box<str>, Vec<Key>>,
    pub crafter_recipe_crafted: HashMap<Box<str>, Vec<Key>>,
    pub inventory_changed: Vec<Key>,
    pub location: Vec<Key>,
    pub consume_item: Vec<Key>,
    pub fishing_rod_hooked: Vec<Key>,
    pub shot_crossbow: Vec<Key>,
    pub used_totem: Vec<Key>,
    pub filled_bucket: Vec<Key>,
    pub item_used_on_block: Vec<Key>,
    pub allay_drop_item_on_block: Vec<Key>,
    pub placed_block: Vec<Key>,
    pub any_block_use: Vec<Key>,
    pub default_block_use: Vec<Key>,
    pub killed_entity: Vec<Key>,
    pub killed_by_entity: Vec<Key>,
    pub enchanted_item: Vec<Key>,
    pub brewed_potion: Vec<Key>,
    pub slept_in_bed: Vec<Key>,
    pub bee_nest_destroyed: Vec<Key>,
    pub used_ender_eye: Vec<Key>,
    pub slide_down_block: Vec<Key>,
    pub item_durability_changed: Vec<Key>,
    pub bred_animals: Vec<Key>,
    pub started_riding: Vec<Key>,
    pub using_item: Vec<Key>,
    pub avoid_vibration: Vec<Key>,
    pub hero_of_the_village: Vec<Key>,
    pub voluntary_exile: Vec<Key>,
    pub kill_mob_near_sculk_catalyst: Vec<Key>,
    pub construct_beacon: Vec<Key>,
    pub enter_block: Vec<Key>,
    pub changed_dimension: Vec<Key>,
    pub nether_travel: Vec<Key>,
    pub target_hit: Vec<Key>,
    pub generates_container_loot: Vec<Key>,
    pub player_hurt_entity: Vec<Key>,
    pub entity_hurt_player: Vec<Key>,
    pub channeled_lightning: Vec<Key>,
    pub spear_mobs: Vec<Key>,
    pub interacted_with_entity: Vec<Key>,
    pub sheared_equipment: Vec<Key>,
    pub tame_animal: Vec<Key>,
    pub summoned_entity: Vec<Key>,
    pub thrown_item_picked_up_by_entity: Vec<Key>,
    pub thrown_item_picked_up_by_player: Vec<Key>,
    pub killed_by_arrow: Vec<Key>,
    pub villager_trade: Vec<Key>,
    pub lightning_strike: Vec<Key>,
    pub tame_glare: Vec<Key>,
    pub zombie_horse_trap: Vec<Key>,
    pub hide_and_seek: Vec<Key>,
    pub incubated: Vec<Key>,
    pub lore_entry: Vec<Key>,
    pub portal_on: Vec<Key>,
    pub portal_travel: Vec<Key>,
    pub infusion_finished: Vec<Key>,
    pub levitation: Vec<Key>,
    pub fall_from_height: Vec<Key>,
    pub ride_entity_in_lava: Vec<Key>,
    pub fall_after_explosion: Vec<Key>,
    pub effects_changed: Vec<Key>,
    pub cured_zombie_villager: Vec<Key>,
}

impl Listeners {
    pub fn new(definitions: &[AdvancementDefinition]) -> Listeners {
        let mut listeners = Listeners::default();
        for (advancement, definition) in definitions.iter().enumerate() {
            for (criterion, entry) in definition.criteria.iter().enumerate() {
                listeners.add((advancement as u16, criterion), &entry.trigger);
            }
        }
        listeners
    }

    fn add(&mut self, key: Key, trigger: &Trigger) {
        let by_recipe = |map: &mut HashMap<Box<str>, Vec<Key>>, recipes: &[Box<str>]| {
            for recipe in recipes {
                map.entry(recipe.clone()).or_default().push(key);
            }
        };
        if !matches!(trigger, Trigger::Impossible | Trigger::Unfired(_)) {
            self.by_kind.entry(discriminant(trigger)).or_default().push(key);
        }
        let list = match trigger {
            Trigger::RecipeUnlocked(recipes) => return by_recipe(&mut self.recipe_unlocked, recipes),
            Trigger::RecipeCrafted { recipes, .. } => return by_recipe(&mut self.recipe_crafted, recipes),
            Trigger::CrafterRecipeCrafted { recipes, .. } => return by_recipe(&mut self.crafter_recipe_crafted, recipes),
            Trigger::Impossible | Trigger::Unfired(_) => return,
            Trigger::Tick => &mut self.tick,
            Trigger::InventoryChanged(_) => &mut self.inventory_changed,
            Trigger::Location(_) => &mut self.location,
            Trigger::ConsumeItem(_) => &mut self.consume_item,
            Trigger::FishingRodHooked { .. } => &mut self.fishing_rod_hooked,
            Trigger::ShotCrossbow(_) => &mut self.shot_crossbow,
            Trigger::UsedTotem(_) => &mut self.used_totem,
            Trigger::FilledBucket(_) => &mut self.filled_bucket,
            Trigger::ItemUsedOnBlock(_) => &mut self.item_used_on_block,
            Trigger::AllayDropItemOnBlock(_) => &mut self.allay_drop_item_on_block,
            Trigger::PlacedBlock(_) => &mut self.placed_block,
            Trigger::AnyBlockUse(_) => &mut self.any_block_use,
            Trigger::DefaultBlockUse(_) => &mut self.default_block_use,
            Trigger::KilledEntity(_) => &mut self.killed_entity,
            Trigger::KilledByEntity(_) => &mut self.killed_by_entity,
            Trigger::EnchantedItem { .. } => &mut self.enchanted_item,
            Trigger::BrewedPotion(_) => &mut self.brewed_potion,
            Trigger::SleptInBed => &mut self.slept_in_bed,
            Trigger::BeeNestDestroyed { .. } => &mut self.bee_nest_destroyed,
            Trigger::UsedEnderEye(_) => &mut self.used_ender_eye,
            Trigger::SlideDownBlock(_) => &mut self.slide_down_block,
            Trigger::ItemDurabilityChanged { .. } => &mut self.item_durability_changed,
            Trigger::BredAnimals { .. } => &mut self.bred_animals,
            Trigger::StartedRiding => &mut self.started_riding,
            Trigger::UsingItem(_) => &mut self.using_item,
            Trigger::AvoidVibration => &mut self.avoid_vibration,
            Trigger::HeroOfTheVillage => &mut self.hero_of_the_village,
            Trigger::VoluntaryExile => &mut self.voluntary_exile,
            Trigger::KillMobNearSculkCatalyst(_) => &mut self.kill_mob_near_sculk_catalyst,
            Trigger::ConstructBeacon(_) => &mut self.construct_beacon,
            Trigger::EnterBlock(_) => &mut self.enter_block,
            Trigger::ChangedDimension { .. } => &mut self.changed_dimension,
            Trigger::NetherTravel(_) => &mut self.nether_travel,
            Trigger::TargetHit { .. } => &mut self.target_hit,
            Trigger::GeneratesContainerLoot(_) => &mut self.generates_container_loot,
            Trigger::PlayerHurtEntity { .. } => &mut self.player_hurt_entity,
            Trigger::EntityHurtPlayer(_) => &mut self.entity_hurt_player,
            Trigger::ChanneledLightning(_) => &mut self.channeled_lightning,
            Trigger::SpearMobs(_) => &mut self.spear_mobs,
            Trigger::InteractedWithEntity { .. } => &mut self.interacted_with_entity,
            Trigger::ShearedEquipment { .. } => &mut self.sheared_equipment,
            Trigger::TameAnimal(_) => &mut self.tame_animal,
            Trigger::SummonedEntity(_) => &mut self.summoned_entity,
            Trigger::ThrownItemPickedUpByEntity { .. } => &mut self.thrown_item_picked_up_by_entity,
            Trigger::ThrownItemPickedUpByPlayer { .. } => &mut self.thrown_item_picked_up_by_player,
            Trigger::KilledByArrow { .. } => &mut self.killed_by_arrow,
            Trigger::VillagerTrade { .. } => &mut self.villager_trade,
            Trigger::LightningStrike { .. } => &mut self.lightning_strike,
            Trigger::TameGlare(_) => &mut self.tame_glare,
            Trigger::ZombieHorseTrap { .. } => &mut self.zombie_horse_trap,
            Trigger::HideAndSeek { .. } => &mut self.hide_and_seek,
            Trigger::Incubated(_) => &mut self.incubated,
            Trigger::LoreEntry(_) => &mut self.lore_entry,
            Trigger::PortalOn => &mut self.portal_on,
            Trigger::PortalTravel => &mut self.portal_travel,
            Trigger::InfusionFinished => &mut self.infusion_finished,
            Trigger::Levitation { .. } => &mut self.levitation,
            Trigger::FallFromHeight(_) => &mut self.fall_from_height,
            Trigger::RideEntityInLava(_) => &mut self.ride_entity_in_lava,
            Trigger::FallAfterExplosion { .. } => &mut self.fall_after_explosion,
            Trigger::EffectsChanged { .. } => &mut self.effects_changed,
            Trigger::CuredZombieVillager { .. } => &mut self.cured_zombie_villager,
        };
        list.push(key);
    }
}
