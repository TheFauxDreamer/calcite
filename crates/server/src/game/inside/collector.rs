use calcite_data::BlockState;

const NO_STEP: i32 = -1;
const KINDS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsideEffect {
    Freeze,
    ClearFreeze,
    FireIgnite,
    LavaIgnite,
    Extinguish,
}

const APPLY_ORDER: [InsideEffect; KINDS] =
    [InsideEffect::Freeze, InsideEffect::ClearFreeze, InsideEffect::FireIgnite, InsideEffect::LavaIgnite, InsideEffect::Extinguish];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deferred {
    FireHurt(f32),
    LavaHurt,
    DestroyPowderSnow([i32; 3]),
    DrainCauldron([i32; 3], BlockState),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Effect(InsideEffect),
    Deferred(Deferred),
}

pub struct Collector {
    in_step: [bool; KINDS],
    before: [Vec<Deferred>; KINDS],
    after: [Vec<Deferred>; KINDS],
    finals: Vec<Action>,
    last_step: i32,
    pending: bool,
}

impl Default for Collector {
    fn default() -> Collector {
        Collector { in_step: [false; KINDS], before: Default::default(), after: Default::default(), finals: Vec::new(), last_step: NO_STEP, pending: false }
    }
}

impl Collector {
    pub fn advance_step(&mut self, step: i32) {
        if self.last_step != step {
            self.last_step = step;
            self.flush_step();
        }
    }

    pub fn apply(&mut self, effect: InsideEffect) {
        self.pending = true;
        self.in_step[effect as usize] = true;
    }

    pub fn run_before(&mut self, effect: InsideEffect, deferred: Deferred) {
        self.pending = true;
        self.before[effect as usize].push(deferred);
    }

    pub fn run_after(&mut self, effect: InsideEffect, deferred: Deferred) {
        self.pending = true;
        self.after[effect as usize].push(deferred);
    }

    pub fn finish(mut self) -> Vec<Action> {
        self.flush_step();
        self.finals
    }

    fn flush_step(&mut self) {
        if !std::mem::take(&mut self.pending) {
            return;
        }
        for effect in APPLY_ORDER {
            let index = effect as usize;
            self.finals.extend(self.before[index].drain(..).map(Action::Deferred));
            if std::mem::take(&mut self.in_step[index]) {
                self.finals.push(Action::Effect(effect));
            }
            self.finals.extend(self.after[index].drain(..).map(Action::Deferred));
        }
    }
}
