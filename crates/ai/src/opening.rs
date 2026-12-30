use calcite_random::{LegacyRandom, RandomSource};

use crate::combat::Prey;
use crate::mob::{PlayerGlimpse, Threats};
use crate::targeting::within;

pub(crate) const IDLE_LIMIT: i32 = 100;
pub(crate) const STRIKE_COOLDOWN: i64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact {
    Target,
    Hurt,
    Panicked,
    InLove,
    Young,
    Burning,
    SunOnHead,
    Afloat,
    Swelling,
    Walled,
    Walking,
}

pub trait Bystander {
    fn holds(&self, fact: Fact) -> bool;

    fn idle_ticks(&self) -> i32;

    fn game_time(&self) -> i64;

    fn position(&self) -> [f64; 3];

    fn players(&self) -> &[PlayerGlimpse];

    fn nearest_player_sqr(&self) -> f64;

    fn follow_range(&self) -> f64;

    fn tempt_range(&self) -> f64;

    fn mob_griefing(&self) -> bool;

    fn bright_outside(&self) -> bool;

    fn shaded(&self) -> bool;

    fn sections_to_village(&self) -> i32;

    fn prey_within(&self, prey: Prey, range: f64) -> bool;

    fn threat_within(&self, threats: Threats, inflate: [f64; 3]) -> bool;

    fn player_within(&self, range: f64) -> bool {
        within(range, self.nearest_player_sqr())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Opening {
    #[default]
    Ask,
    When(Fact),
    Chance(f32),
    Roll { adult: u16, baby: u16 },
    ShadedRoll(u16),
    Stroll { bound: u16, tires: bool },
    Shun { threats: Threats, reach: [f32; 2] },
    Tempted { calm_down: i32 },
    Strike { last: i64 },
    Dig { wait: i32 },
    Look,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Declined,
    Worn,
    Consult,
    Opened,
}

fn rolls(random: &mut LegacyRandom, bound: u16) -> Answer {
    if bound > 0 && random.next_int_bounded(i32::from(bound)) != 0 { Answer::Declined } else { Answer::Consult }
}

impl Opening {
    pub fn roll(bound: i32) -> Opening {
        match u16::try_from(bound.max(0)) {
            Ok(bound) => Opening::Roll { adult: bound, baby: bound },
            Err(_) => Opening::Ask,
        }
    }

    pub(crate) fn answer(self, around: &dyn Bystander, random: &mut LegacyRandom) -> Answer {
        let when = |open: bool, answer: Answer| if open { answer } else { Answer::Declined };
        match self {
            Opening::Ask => Answer::Opened,
            Opening::When(fact) => when(around.holds(fact), Answer::Opened),
            Opening::Chance(chance) => when(random.next_float() < chance, Answer::Consult),
            Opening::Roll { adult, baby } => rolls(random, if around.holds(Fact::Young) { baby } else { adult }),
            Opening::ShadedRoll(bound) if around.shaded() => rolls(random, bound),
            Opening::ShadedRoll(_) => Answer::Declined,
            Opening::Stroll { tires: true, .. } if around.idle_ticks() >= IDLE_LIMIT => Answer::Declined,
            Opening::Stroll { bound, .. } => rolls(random, bound),
            Opening::Shun { threats, reach: [across, up] } => {
                let (across, up) = (f64::from(across), f64::from(up));
                when(around.threat_within(threats, [across, up, across]), Answer::Opened)
            }
            Opening::Tempted { calm_down } if calm_down > 0 => Answer::Worn,
            Opening::Tempted { .. } => when(around.player_within(around.tempt_range()), Answer::Consult),
            Opening::Strike { last } if around.game_time() - last < STRIKE_COOLDOWN => Answer::Declined,
            Opening::Strike { .. } if around.holds(Fact::Target) => Answer::Opened,
            Opening::Strike { .. } => Answer::Worn,
            Opening::Dig { wait } if around.mob_griefing() => {
                if wait > 0 { Answer::Worn } else { Answer::Opened }
            }
            Opening::Dig { .. } => Answer::Declined,
            Opening::Look => Answer::Consult,
        }
    }

    pub(crate) fn worn(self, game_time: i64) -> Opening {
        match self {
            Opening::Tempted { calm_down } => Opening::Tempted { calm_down: calm_down - 1 },
            Opening::Dig { wait } => Opening::Dig { wait: wait - 1 },
            Opening::Strike { .. } => Opening::Strike { last: game_time },
            other => other,
        }
    }
}
