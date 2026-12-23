use calcite_random::RandomSource;

use crate::combat::CombatView;
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::selector::{Goal, adjusted_tick_delay};

const VEX_ROLL: i32 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spell {
    #[default]
    None,
    SummonVex,
    Fangs,
    Wololo,
    Disappear,
    Blindness,
    /// Friends & Foes' iceologer: an ice chunk over its target, shown as the evoker's fangs.
    IceChunk,
    /// Friends & Foes' iceologer: its target frozen, shown as the illusioner's blindness.
    Freeze,
}

impl Spell {
    /// `IllagerSpell.id`, as clients are shown it: a mod's spell shows as the vanilla one it names.
    pub fn id(self) -> i8 {
        match self {
            Spell::IceChunk => Spell::Fangs as i8,
            Spell::Freeze => Spell::Blindness as i8,
            spell => spell as i8,
        }
    }

    fn goal_name(self) -> &'static str {
        match self {
            Spell::None => "SpellcasterUseSpellGoal",
            Spell::SummonVex => "EvokerSummonSpellGoal",
            Spell::Fangs => "EvokerAttackSpellGoal",
            Spell::Wololo => "EvokerWololoSpellGoal",
            Spell::Disappear => "IllusionerMirrorSpellGoal",
            Spell::Blindness => "IllusionerBlindnessSpellGoal",
            Spell::IceChunk => "SummonIceChunkGoal",
            Spell::Freeze => "SlowTargetGoal",
        }
    }

    fn warmup(self) -> i32 {
        match self {
            Spell::Wololo => 40,
            _ => 20,
        }
    }

    fn casting_time(self) -> i32 {
        match self {
            Spell::SummonVex => 100,
            Spell::Fangs => 40,
            Spell::Wololo => 60,
            Spell::IceChunk => 30,
            Spell::None | Spell::Disappear | Spell::Blindness | Spell::Freeze => 20,
        }
    }

    fn interval(self) -> i32 {
        match self {
            Spell::SummonVex | Spell::Disappear => 340,
            Spell::Fangs => 100,
            Spell::Wololo => 140,
            Spell::Blindness => 180,
            Spell::IceChunk => 160,
            Spell::Freeze => 220,
            Spell::None => 0,
        }
    }
}

pub trait SpellcasterView: CombatView {
    fn spell_ticks(&self) -> i32;

    fn set_spell_ticks(&mut self, ticks: i32);

    fn set_spell(&mut self, spell: Spell);

    fn play_prepare_sound(&mut self, spell: Spell);

    fn play_cast_sound(&mut self);

    fn perform_spell(&mut self, spell: Spell);

    fn vexes_nearby(&self) -> usize;

    fn blue_sheep_nearby(&mut self) -> Vec<i32>;

    fn wololo_target(&self) -> Option<i32>;

    fn set_wololo_target(&mut self, sheep: Option<i32>);

    fn mob_griefing(&self) -> bool;

    fn invisible_by_effect(&self) -> bool;

    fn harder_than_normal(&self) -> bool;

    fn casting(&self) -> bool {
        self.spell_ticks() > 0
    }
}

fn look_at_glimpse<C: SpellcasterView>(mob: &mut C, id: i32) {
    let Some(target) = mob.glimpse(id) else {
        return;
    };
    let (body, controls) = mob.parts();
    let (y_max, x_max) = (body.max_head_y_rot() as f32, body.max_head_x_rot() as f32);
    controls.look.set_look_at_with([target.position[0], target.eye_y, target.position[2]], y_max, x_max);
}

pub struct SpellcasterCastingSpellGoal {
    name: &'static str,
}

impl SpellcasterCastingSpellGoal {
    pub fn evoker() -> SpellcasterCastingSpellGoal {
        SpellcasterCastingSpellGoal { name: "EvokerCastingSpellGoal" }
    }

    pub fn illusioner() -> SpellcasterCastingSpellGoal {
        SpellcasterCastingSpellGoal { name: "SpellcasterCastingSpellGoal" }
    }
}

impl<C: SpellcasterView> Goal<C> for SpellcasterCastingSpellGoal {
    fn debug_name(&self) -> &'static str {
        self.name
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.spell_ticks() > 0
    }

    fn start(&mut self, mob: &mut C) {
        mob.stop_navigation();
    }

    fn stop(&mut self, mob: &mut C) {
        mob.set_spell(Spell::None);
    }

    fn tick(&mut self, mob: &mut C) {
        if let Some(target) = mob.target() {
            look_at_glimpse(mob, target);
        } else if let Some(sheep) = mob.wololo_target() {
            look_at_glimpse(mob, sheep);
        }
    }
}

pub struct SpellcasterUseSpellGoal {
    spell: Spell,
    warmup_delay: i32,
    next_attack_tick: i32,
    last_target: i32,
}

impl SpellcasterUseSpellGoal {
    pub fn new(spell: Spell) -> SpellcasterUseSpellGoal {
        SpellcasterUseSpellGoal { spell, warmup_delay: 0, next_attack_tick: 0, last_target: 0 }
    }

    fn living_target<C: SpellcasterView>(mob: &C) -> Option<i32> {
        mob.target().filter(|&id| mob.glimpse(id).is_some_and(|target| target.alive))
    }

    fn ready<C: SpellcasterView>(&self, mob: &C) -> bool {
        Self::living_target(mob).is_some() && !mob.casting() && mob.tick_count() >= self.next_attack_tick
    }

    fn pick_wololo_target<C: SpellcasterView>(&self, mob: &mut C) -> bool {
        if mob.target().is_some() || mob.casting() || mob.tick_count() < self.next_attack_tick || !mob.mob_griefing() {
            return false;
        }
        let sheep = mob.blue_sheep_nearby();
        if sheep.is_empty() {
            return false;
        }
        let picked = sheep[mob.random().next_int_bounded(sheep.len() as i32) as usize];
        mob.set_wololo_target(Some(picked));
        true
    }
}

impl<C: SpellcasterView> Goal<C> for SpellcasterUseSpellGoal {
    fn debug_name(&self) -> &'static str {
        self.spell.goal_name()
    }

    fn flags(&self) -> Flags {
        Flags::of(&[])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        match self.spell {
            Spell::Wololo => self.pick_wololo_target(mob),
            Spell::SummonVex => self.ready(mob) && mob.random().next_int_bounded(VEX_ROLL) + 1 > mob.vexes_nearby() as i32,
            Spell::Disappear => self.ready(mob) && !mob.invisible_by_effect(),
            Spell::Blindness => self.ready(mob) && mob.target().is_some_and(|target| target != self.last_target) && mob.harder_than_normal(),
            Spell::Fangs | Spell::None | Spell::IceChunk | Spell::Freeze => self.ready(mob),
        }
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        let casting = match self.spell {
            Spell::Wololo => mob.wololo_target().is_some(),
            _ => Self::living_target(mob).is_some(),
        };
        casting && self.warmup_delay > 0
    }

    fn start(&mut self, mob: &mut C) {
        self.warmup_delay = adjusted_tick_delay(false, self.spell.warmup());
        mob.set_spell_ticks(self.spell.casting_time());
        self.next_attack_tick = mob.tick_count() + self.spell.interval();
        mob.play_prepare_sound(self.spell);
        mob.set_spell(self.spell);
        if self.spell == Spell::Blindness
            && let Some(target) = mob.target()
        {
            self.last_target = target;
        }
    }

    fn stop(&mut self, mob: &mut C) {
        if self.spell == Spell::Wololo {
            mob.set_wololo_target(None);
        }
    }

    fn tick(&mut self, mob: &mut C) {
        self.warmup_delay -= 1;
        if self.warmup_delay == 0 {
            mob.perform_spell(self.spell);
            mob.play_cast_sound();
        }
    }
}
