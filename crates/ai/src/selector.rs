use calcite_random::LegacyRandom;

use crate::flags::{Flag, Flags};
use crate::opening::{Answer, Bystander, Opening};

pub trait Goal<C: ?Sized> {
    fn flags(&self) -> Flags;

    fn trace_name(&self) -> &'static str {
        let name = std::any::type_name::<Self>();
        let name = name.split('<').next().unwrap_or(name);
        name.rsplit("::").next().unwrap_or(name)
    }

    fn can_use(&mut self, mob: &mut C) -> bool;

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.can_use(mob)
    }

    fn is_interruptable(&self) -> bool {
        true
    }

    fn start(&mut self, _mob: &mut C) {}

    fn stop(&mut self, _mob: &mut C) {}

    fn requires_update_every_tick(&self) -> bool {
        false
    }

    fn tick(&mut self, _mob: &mut C) {}

    fn opening(&self) -> Opening {
        Opening::Ask
    }

    fn reclaim(&mut self, _opening: Opening) {}

    fn misses(&self, _around: &dyn Bystander) -> bool {
        false
    }

    fn persists(&self, _around: &dyn Bystander) -> bool {
        false
    }

    fn only_gazes(&self) -> bool {
        false
    }

    fn gaze(&mut self) -> Option<[f64; 2]> {
        None
    }

    fn panics(&self) -> bool {
        false
    }

    fn breaks_doors(&self) -> bool {
        false
    }

    fn springs_trap(&self) -> bool {
        false
    }

    fn weapon_goal(&self) -> bool {
        false
    }

    fn shy(&self) -> bool {
        false
    }

    fn halts_hopping_on_stop(&self) -> bool {
        false
    }

    fn held_entity(&self) -> Option<i32> {
        None
    }

    fn debug_name(&self) -> &'static str {
        short_type_name(std::any::type_name::<Self>())
    }
}

pub(crate) fn short_type_name(full: &'static str) -> &'static str {
    let plain = full.split('<').next().unwrap_or(full);
    plain.rsplit("::").next().unwrap_or(plain)
}

pub fn reduced_tick_delay(ticks: i32) -> i32 {
    ticks.div_euclid(2) + i32::from(ticks.rem_euclid(2) != 0)
}

pub fn adjusted_tick_delay(every_tick: bool, ticks: i32) -> i32 {
    if every_tick { ticks } else { reduced_tick_delay(ticks) }
}

struct Wrapped<G: ?Sized> {
    opening: Opening,
    goal: Box<G>,
    priority: i32,
    flags: Flags,
}

const MOST_GOALS: usize = u32::BITS as usize;

fn bits(mut mask: u32) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let index = (mask != 0).then(|| mask.trailing_zeros() as usize)?;
        mask &= mask - 1;
        Some(index)
    })
}

fn without(mask: u32, index: usize) -> u32 {
    let low = (1 << index) - 1;
    (mask & low) | ((mask >> 1) & !low)
}

#[repr(C)]
pub struct GoalSelector<G: ?Sized> {
    goals: Vec<Wrapped<G>>,
    retired: Vec<Box<G>>,
    running: u32,
    eager: u32,
    gazing: u32,
    worn: u32,
    disabled: Flags,
    learned: bool,
    surveyed: bool,
    locked: [Option<u8>; 4],
}

impl<G: ?Sized> Default for GoalSelector<G> {
    fn default() -> GoalSelector<G> {
        GoalSelector {
            goals: Vec::new(),
            retired: Vec::new(),
            running: 0,
            eager: 0,
            gazing: 0,
            worn: 0,
            disabled: Flags::NONE,
            learned: false,
            surveyed: false,
            locked: [None; 4],
        }
    }
}

impl<G: ?Sized> GoalSelector<G> {
    pub fn add_goal(&mut self, priority: i32, goal: Box<G>) {
        assert!(self.goals.len() < MOST_GOALS, "a selector holds at most {MOST_GOALS} goals");
        self.goals.push(Wrapped { opening: Opening::Ask, goal, priority, flags: Flags::NONE });
        self.learned = false;
        self.surveyed = false;
    }

    fn learn<C: ?Sized>(&mut self)
    where
        G: Goal<C>,
    {
        if self.learned {
            return;
        }
        (self.eager, self.gazing) = (0, 0);
        for (index, wrapped) in self.goals.iter_mut().enumerate() {
            wrapped.flags = wrapped.goal.flags();
            self.eager |= u32::from(wrapped.goal.requires_update_every_tick()) << index;
            self.gazing |= u32::from(wrapped.goal.only_gazes()) << index;
        }
        self.learned = true;
    }

    fn reclaim<C: ?Sized>(&mut self)
    where
        G: Goal<C>,
    {
        for index in bits(std::mem::take(&mut self.worn)) {
            let wrapped = &mut self.goals[index];
            wrapped.goal.reclaim(wrapped.opening);
        }
        self.surveyed = false;
    }

    pub fn survey<C: ?Sized>(&mut self)
    where
        G: Goal<C>,
    {
        if self.surveyed {
            return;
        }
        self.reclaim::<C>();
        self.learn::<C>();
        for wrapped in &mut self.goals {
            wrapped.opening = wrapped.goal.opening();
        }
        self.surveyed = true;
    }

    pub fn overlooks<C: ?Sized>(&self, around: &dyn Bystander, random: &mut LegacyRandom) -> Option<u32>
    where
        G: Goal<C>,
    {
        if !self.surveyed || !self.retired.is_empty() {
            return None;
        }
        for index in bits(self.running) {
            let wrapped = &self.goals[index];
            if wrapped.flags.intersects(self.disabled) || !wrapped.goal.persists(around) {
                return None;
            }
        }
        let mut worn = 0;
        for (index, wrapped) in self.goals.iter().enumerate() {
            if self.is_running(index) || wrapped.flags.intersects(self.disabled) || !self.replaceable_for_all::<C>(index, |flag| self.holder(flag).filter(|&holder| self.is_running(holder))) {
                continue;
            }
            match wrapped.opening.answer(around, random) {
                Answer::Declined => {}
                Answer::Worn => worn |= 1 << index,
                Answer::Consult if wrapped.goal.misses(around) => {}
                Answer::Consult | Answer::Opened => return None,
            }
        }
        Some(worn)
    }

    pub fn wear(&mut self, worn: u32, game_time: i64) {
        for index in bits(worn) {
            let wrapped = &mut self.goals[index];
            wrapped.opening = wrapped.opening.worn(game_time);
        }
        self.worn |= worn;
    }

    pub fn remove_where<C: ?Sized>(&mut self, matches: impl Fn(&G) -> bool)
    where
        G: Goal<C>,
    {
        while let Some((goal, running)) = self.take_wrapped::<C>(&matches) {
            if running {
                self.retired.push(goal);
            }
        }
    }

    pub fn rests_between_checks(&self) -> bool {
        self.learned && self.retired.is_empty() && (self.running & self.eager & !self.gazing) == 0
    }

    pub fn gaze<C: ?Sized>(&mut self) -> Option<[f64; 2]>
    where
        G: Goal<C>,
    {
        bits(self.running & self.gazing).find_map(|index| self.goals[index].goal.gaze())
    }

    pub fn stop_retired<C: ?Sized>(&mut self, mob: &mut C)
    where
        G: Goal<C>,
    {
        if self.retired.is_empty() {
            return;
        }
        for mut goal in std::mem::take(&mut self.retired) {
            goal.stop(mob);
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (i32, bool, &G)> {
        self.goals.iter().enumerate().map(move |(index, wrapped)| (wrapped.priority, self.is_running(index), &*wrapped.goal))
    }

    pub fn running_where(&self, matches: impl Fn(&G) -> bool) -> bool {
        self.running().any(matches)
    }

    pub fn take_where<C: ?Sized>(&mut self, matches: impl Fn(&G) -> bool) -> Option<Box<G>>
    where
        G: Goal<C>,
    {
        self.take_wrapped::<C>(matches).map(|(goal, _)| goal)
    }

    fn take_wrapped<C: ?Sized>(&mut self, matches: impl Fn(&G) -> bool) -> Option<(Box<G>, bool)>
    where
        G: Goal<C>,
    {
        let index = self.goals.iter().position(|wrapped| matches(&wrapped.goal))?;
        self.reclaim::<C>();
        let running = self.is_running(index);
        let taken = self.goals.remove(index);
        for mask in [&mut self.running, &mut self.eager, &mut self.gazing] {
            *mask = without(*mask, index);
        }
        for holder in &mut self.locked {
            *holder = match *holder {
                Some(locked) if usize::from(locked) == index => None,
                Some(locked) if usize::from(locked) > index => Some(locked - 1),
                other => other,
            };
        }
        Some((taken.goal, running))
    }

    pub fn clear(&mut self) {
        self.goals.clear();
        (self.running, self.eager, self.gazing, self.worn) = (0, 0, 0, 0);
        self.locked = [None; 4];
    }

    pub fn take_stopped<C: ?Sized>(&mut self, matches: impl Fn(&G) -> bool, mob: &mut C) -> Option<Box<G>>
    where
        G: Goal<C>,
    {
        let index = self.goals.iter().position(|wrapped| matches(&wrapped.goal))?;
        self.reclaim::<C>();
        self.stop(index, mob);
        self.take_where::<C>(matches)
    }

    pub fn set_control_flag(&mut self, flag: Flag, enabled: bool) {
        self.disabled = self.disabled.with(flag, !enabled);
    }

    pub fn len(&self) -> usize {
        self.goals.len()
    }

    pub fn is_empty(&self) -> bool {
        self.goals.is_empty()
    }

    pub fn is_running(&self, index: usize) -> bool {
        self.running & (1 << index) != 0
    }

    pub fn running(&self) -> impl Iterator<Item = &G> {
        bits(self.running).map(move |index| &*self.goals[index].goal)
    }

    pub fn tick<C: ?Sized>(&mut self, mob: &mut C)
    where
        G: Goal<C>,
    {
        self.tick_traced(mob, |_| 0);
    }

    pub fn tick_traced<C: ?Sized>(&mut self, mob: &mut C, state: fn(&mut C) -> i64)
    where
        G: Goal<C>,
    {
        self.learn::<C>();
        self.reclaim::<C>();
        for index in bits(self.running) {
            let wrapped = &mut self.goals[index];
            if wrapped.flags.intersects(self.disabled) || !checked(wrapped.goal.as_mut(), (mob, state), "canContinueToUse", G::can_continue_to_use) {
                self.stop(index, mob);
            }
        }
        for flag in Flag::ALL {
            if self.holder(flag).is_some_and(|holder| !self.is_running(holder)) {
                self.locked[flag as usize] = None;
            }
        }
        for index in 0..self.goals.len() {
            let flags = self.goals[index].flags;
            if self.is_running(index) || flags.intersects(self.disabled) || !self.replaceable_for_all::<C>(index, |flag| self.holder(flag)) {
                continue;
            }
            if !checked(self.goals[index].goal.as_mut(), (mob, state), "canUse", G::can_use) {
                continue;
            }
            for flag in flags.iter() {
                if let Some(holder) = self.holder(flag) {
                    self.stop(holder, mob);
                }
                self.locked[flag as usize] = Some(index as u8);
            }
            if !self.is_running(index) {
                self.running |= 1 << index;
                let goal = &mut self.goals[index].goal;
                trace(&**goal, "start");
                goal.start(mob);
            }
        }
        self.tick_running_goals(mob, true);
    }

    pub fn tick_running_goals<C: ?Sized>(&mut self, mob: &mut C, force: bool)
    where
        G: Goal<C>,
    {
        self.learn::<C>();
        let due = if force { self.running } else { self.running & self.eager };
        for index in bits(due) {
            self.goals[index].goal.tick(mob);
        }
    }

    fn holder(&self, flag: Flag) -> Option<usize> {
        self.locked[flag as usize].map(usize::from)
    }

    fn replaceable_for_all<C: ?Sized>(&self, index: usize, holder: impl Fn(Flag) -> Option<usize>) -> bool
    where
        G: Goal<C>,
    {
        let Wrapped { priority, flags, .. } = &self.goals[index];
        flags.iter().all(|flag| match holder(flag) {
            Some(holder) => self.goals[holder].goal.is_interruptable() && *priority < self.goals[holder].priority,
            None => *priority < i32::MAX,
        })
    }

    fn stop<C: ?Sized>(&mut self, index: usize, mob: &mut C)
    where
        G: Goal<C>,
    {
        if self.is_running(index) {
            self.running &= !(1 << index);
            let goal = &mut self.goals[index].goal;
            trace(&**goal, "stop");
            goal.stop(mob);
        }
    }
}

thread_local! {
    static TRACED_MOB: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
}

static TRACING: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

pub fn tracing() -> bool {
    *TRACING.get_or_init(|| std::env::var_os("CALCITE_GOAL_TRACE").is_some())
}

pub fn trace_goals_of(mob: Option<(i32, i32)>) {
    if tracing() {
        TRACED_MOB.set(mob);
    }
}

pub fn trace_look((id, tick): (i32, i32), (cooldown, wanted): (i32, [f64; 3])) {
    if !tracing() {
        return;
    }
    let [x, y, z] = wanted.map(f64::to_bits);
    eprintln!("LOOKTRACE {id} {tick} {cooldown} {x:016x} {y:016x} {z:016x}");
}

pub fn trace_move((id, tick): (i32, i32), wanted: [f64; 3]) {
    if !tracing() {
        return;
    }
    let [x, y, z] = wanted.map(f64::to_bits);
    eprintln!("MOVETRACE {id} {tick} {x:016x} {y:016x} {z:016x}");
}

pub fn trace_turn((id, tick, state): (i32, i32, i64), rotations: [f32; 3], [position, motion]: [[f64; 3]; 2]) {
    if !tracing() {
        return;
    }
    let [x_rot, y_rot, y_head_rot] = rotations.map(f32::to_bits);
    let [x, y, z] = position.map(f64::to_bits);
    let [dx, dy, dz] = motion.map(f64::to_bits);
    eprintln!("TURNTRACE {id} {tick} {x_rot:08x} {y_rot:08x} {y_head_rot:08x} {x:016x} {y:016x} {z:016x} {dx:016x} {dy:016x} {dz:016x} {state}");
}

fn checked<C: ?Sized, G: Goal<C> + ?Sized>(goal: &mut G, (mob, state): (&mut C, fn(&mut C) -> i64), event: &str, check: fn(&mut G, &mut C) -> bool) -> bool {
    if let Some((id, tick)) = TRACED_MOB.get() {
        eprintln!("GOALTRACE {id} {tick} {event} {} {}", state(mob), goal.trace_name());
    }
    check(goal, mob)
}

fn trace<C: ?Sized, G: Goal<C> + ?Sized>(goal: &G, event: &str) {
    if let Some((id, tick)) = TRACED_MOB.get() {
        eprintln!("GOALTRACE {id} {tick} {event} {}", goal.trace_name());
    }
}
