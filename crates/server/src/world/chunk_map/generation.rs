use super::holders::around;
use super::rules::RULES;
use super::status::{ChunkStatus, Pyramid};
use super::step_queue::Rank;
use super::{ChunkMap, ChunkPos};
use crate::world::pos_hash::{PosMap, PosSet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Step {
    pub pos: ChunkPos,
    pub status: ChunkStatus,
    pub loading: bool,
}

impl Step {
    fn pyramid(&self) -> &'static Pyramid {
        if self.loading { &RULES.loading } else { &RULES.generation }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Demand {
    level: u8,
    needed: ChunkStatus,
    loaded: Option<ChunkStatus>,
}

impl ChunkMap {
    pub(super) fn plan(&mut self) {
        let requested = self.requests.len();
        let holders = &self.holders;
        self.requests.retain(|pos, &mut status| holders.get(pos).is_some_and(|holder| !holder.reached_at_least(status)));
        self.demand_stale |= self.requests.len() != requested;
        let candidates = if std::mem::take(&mut self.demand_stale) {
            self.demand = self.work_out_demand();
            let ranks = self.feature_ranks();
            self.queue.restart(ranks);
            self.demand.keys().copied().collect()
        } else {
            self.add_decided_demand();
            self.queue.take_woken()
        };
        let mut entries: Vec<(u8, ChunkPos)> = candidates
            .into_iter()
            .filter_map(|pos| {
                let demand = self.demand.get(&pos)?;
                let holder = self.holders.get(&pos)?;
                (holder.is_read() && !holder.busy && !holder.abandoned && !holder.reached_at_least(demand.needed)).then_some((demand.level, pos))
            })
            .collect();
        entries.sort_unstable();
        entries.dedup();
        self.plan_features(&entries);
        let mut reserved: PosSet<ChunkPos> = Default::default();
        for (_, pos) in entries {
            self.plan_next(pos, &mut reserved);
        }
    }

    fn plan_next(&mut self, pos: ChunkPos, reserved: &mut PosSet<ChunkPos>) {
        let holder = &self.holders[&pos];
        if holder.busy {
            return;
        }
        let Some(status) = holder.reached.map_or(Some(ChunkStatus::Empty), ChunkStatus::next) else {
            return;
        };
        if status == ChunkStatus::Features && self.queue.rank(pos).is_some() && self.wants_features(pos) {
            return;
        }
        let step = Step { pos, status, loading: holder.persisted_at_least(status) };
        if status == ChunkStatus::InitializeLight
            && !step.loading
            && let Some(unfinished) = around(pos, 1).find(|&other| other != pos && self.wants_features(other))
        {
            self.queue.wait_for(unfinished, pos);
            return;
        }
        let loaded = self.demand.get(&pos).and_then(|demand| demand.loaded);
        let gate = if loaded.is_some_and(|loaded| loaded >= status) { step.pyramid() } else { &RULES.generation };
        let touch = touch_radius(&step);
        match self.can_run(&step, gate) {
            Gate::Waiting(missing) => self.queue.wait_for(missing, pos),
            Gate::Blocked => {
                reserved.extend(around(pos, touch));
                self.queue.retry(pos);
            }
            Gate::Ready if around(pos, touch).any(|other| reserved.contains(&other)) => self.queue.retry(pos),
            Gate::Ready => {
                self.claim(&step);
                self.steps.push(step);
            }
        }
    }

    fn plan_features(&mut self, entries: &[(u8, ChunkPos)]) {
        let mut waiting: Vec<(Rank, ChunkPos)> = entries
            .iter()
            .filter(|(_, pos)| self.latest_status(*pos).and_then(ChunkStatus::next) == Some(ChunkStatus::Features) && self.wants_features(*pos))
            .filter_map(|&(_, pos)| Some((self.queue.rank(pos)?, pos)))
            .collect();
        waiting.sort_unstable();
        for (rank, pos) in waiting {
            let earlier = around(pos, 2).find(|&other| other != pos && self.queue.rank(other).is_some_and(|other| other < rank) && self.wants_features(other));
            if let Some(earlier) = earlier {
                self.queue.wait_for(earlier, pos);
                continue;
            }
            let step = Step { pos, status: ChunkStatus::Features, loading: false };
            match self.can_run(&step, &RULES.generation) {
                Gate::Waiting(missing) => self.queue.wait_for(missing, pos),
                Gate::Blocked => self.queue.retry(pos),
                Gate::Ready => {
                    self.claim(&step);
                    self.steps.push(step);
                }
            }
        }
    }

    fn feature_ranks(&self) -> PosMap<ChunkPos, Rank> {
        let mut ranks: PosMap<ChunkPos, Rank> = Default::default();
        for target in &self.pending_full {
            let (Some(holder), Some(&task)) = (self.holders.get(target), self.task_order.get(target)) else {
                continue;
            };
            for (place, pos) in (0u8..).zip(x_then_z(*target)) {
                if self.reached(pos, ChunkStatus::Features) {
                    continue;
                }
                let rank = (holder.level, task, place);
                let first = ranks.entry(pos).or_insert(rank);
                *first = rank.min(*first);
            }
        }
        ranks
    }

    pub fn rests_after(&self, pos: ChunkPos, step: Step) -> bool {
        let reached = if pos == step.pos { Some(step.status) } else { self.latest_status(pos) };
        let is_done = self.demand.get(&pos).is_none_or(|demand| reached.is_some_and(|reached| reached >= demand.needed));
        is_done && around(pos, 1).all(|other| other == step.pos || !self.wants_features(other))
    }

    fn wants_features(&self, pos: ChunkPos) -> bool {
        let wanted = self.demand.get(&pos).is_some_and(|demand| demand.needed >= ChunkStatus::Features);
        wanted
            && self.holders.get(&pos).is_some_and(|holder| {
                !holder.abandoned && !holder.reached_at_least(ChunkStatus::Features) && !holder.persisted_at_least(ChunkStatus::Features)
            })
    }

    fn work_out_demand(&mut self) -> PosMap<ChunkPos, Demand> {
        let mut targets: Vec<(u8, ChunkPos)> = self
            .pending_full
            .iter()
            .filter_map(|&pos| self.holders.get(&pos).map(|holder| (holder.level, pos)))
            .collect();
        targets.sort_unstable();
        let mut wanted: PosMap<ChunkPos, Demand> = Default::default();
        let requests: Vec<(ChunkPos, ChunkStatus)> = self.requests.iter().map(|(&pos, &status)| (pos, status)).collect();
        let requested = requests.into_iter().map(|(target, status)| (self.level(target), target, status));
        let full = targets.into_iter().map(|(level, target)| (level, target, ChunkStatus::Full));
        let all: Vec<(u8, ChunkPos, ChunkStatus)> = full.chain(requested).collect();
        let tasks: PosSet<(ChunkPos, ChunkStatus)> = all.iter().map(|&(_, target, status)| (target, status)).collect();
        self.needs_generation.retain(|task, _| tasks.contains(task));
        let mut full_gen: Vec<(u8, ChunkPos)> = Vec::new();
        for (level, target, status) in all {
            if !self.can_generate || !self.read_around(target, status) {
                continue;
            }
            let generating = self.needs_generation(target, status);
            if generating && status == ChunkStatus::Full {
                full_gen.push((level, target));
            } else {
                self.demand_steps(&mut wanted, (level, target, status), generating);
            }
        }
        if !full_gen.is_empty() {
            let accumulated = &RULES.generation.step_to(ChunkStatus::Full).accumulated;
            let radius = accumulated.radius();
            let mut horiz: PosMap<ChunkPos, (i32, u8)> =
                PosMap::with_capacity_and_hasher(full_gen.len() * 2, Default::default());
            for (level, (tx, tz)) in full_gen {
                for dx in -radius..=radius {
                    let dist = dx.abs();
                    let entry = horiz.entry((tx + dx, tz)).or_insert((dist, level));
                    if dist < entry.0 {
                        entry.0 = dist;
                    }
                    if level < entry.1 {
                        entry.1 = level;
                    }
                }
            }
            wanted.reserve(horiz.len() * 2);
            for ((x, tz), (min_dx, level)) in horiz {
                for dz in -radius..=radius {
                    let distance = min_dx.max(dz.abs());
                    let needed = if distance == 0 { ChunkStatus::Full } else { accumulated.at(distance).expect("dense pyramid") };
                    let pos = (x, tz + dz);
                    let entry = wanted.entry(pos).or_insert(Demand { level, needed, loaded: None });
                    if level < entry.level {
                        entry.level = level;
                    }
                    if needed > entry.needed {
                        entry.needed = needed;
                    }
                }
            }
            for &pos in wanted.keys() {
                self.request_read(pos);
            }
        }
        wanted
    }

    fn needs_generation(&mut self, target: ChunkPos, status: ChunkStatus) -> bool {
        if let Some(&decided) = self.needs_generation.get(&(target, status)) {
            return decided;
        }
        let decided = !self.loads_without_generation(target, status);
        self.needs_generation.insert((target, status), decided);
        decided
    }

    pub(super) fn note_decidable(&mut self, pos: ChunkPos) {
        let radius = RULES.loading.step_to(ChunkStatus::Full).accumulated.radius();
        for target in around(pos, radius) {
            if self.pending_full.contains(&target)
                && !self.needs_generation.contains_key(&(target, ChunkStatus::Full))
                && around(target, radius).all(|other| self.is_read(other))
            {
                self.decidable.push(target);
            }
        }
    }

    fn add_decided_demand(&mut self) {
        let mut demand = std::mem::take(&mut self.demand);
        for target in std::mem::take(&mut self.decidable) {
            let undecided = self.pending_full.contains(&target) && !self.needs_generation.contains_key(&(target, ChunkStatus::Full));
            if !self.can_generate || !undecided {
                continue;
            }
            let generating = self.needs_generation(target, ChunkStatus::Full);
            self.demand_steps(&mut demand, (self.level(target), target, ChunkStatus::Full), generating);
        }
        self.demand = demand;
    }

    fn read_around(&mut self, target: ChunkPos, status: ChunkStatus) -> bool {
        let loading = RULES.loading.step_to(status).accumulated.radius();
        for pos in around(target, loading) {
            self.request_read(pos);
        }
        around(target, loading).all(|pos| self.holders.get(&pos).is_some_and(|holder| holder.is_read()))
    }

    fn demand_steps(
        &mut self,
        wanted: &mut PosMap<ChunkPos, Demand>,
        (level, target, status): (u8, ChunkPos, ChunkStatus),
        generating: bool,
    ) {
        let pyramid = if generating { &RULES.generation } else { &RULES.loading };
        let accumulated = &pyramid.step_to(status).accumulated;
        for pos in around(target, accumulated.radius()) {
            let distance = distance(pos, target);
            let Some(needed) = (if distance == 0 { Some(status) } else { accumulated.at(distance) }) else {
                continue;
            };
            self.request_read(pos);
            let loaded = (!generating).then_some(needed);
            let entry = wanted.entry(pos).or_insert(Demand { level, needed: ChunkStatus::Empty, loaded: None });
            let raised = Demand { level: entry.level.min(level), needed: entry.needed.max(needed), loaded: entry.loaded.max(loaded) };
            if raised != *entry {
                *entry = raised;
                self.queue.wake(pos);
            }
        }
    }

    fn loads_without_generation(&self, target: ChunkPos, status: ChunkStatus) -> bool {
        let loading = &RULES.loading.step_to(status).accumulated;
        around(target, loading.radius()).all(|pos| {
            let distance = distance(pos, target);
            let needed = if distance == 0 { Some(status) } else { loading.at(distance) };
            needed.is_some_and(|needed| self.holders.get(&pos).is_some_and(|holder| holder.persisted_at_least(needed)))
        })
    }

    fn can_run(&mut self, planned: &Step, gate: &Pyramid) -> Gate {
        let (pos, status) = (planned.pos, planned.status);
        let step = gate.step_to(status);
        let reach = step.direct.radius().max(planned.pyramid().step_to(status).write_radius);
        let touch = touch_radius(planned);
        let near = touch.max(1).min(reach);
        let mut busy = false;
        for other in around(pos, near) {
            let distance = distance(pos, other);
            let Some(holder) = self.holders.get(&other) else {
                return Gate::Waiting(other);
            };
            let needed = if distance == 0 { None } else { step.direct.at(distance) };
            if !needed.is_none_or(|needed| holder.reached_at_least(needed)) {
                return Gate::Waiting(other);
            }
            busy |= distance <= touch && holder.busy;
        }
        if reach > near {
            let first = self.queue.checked(pos, status);
            let missing = around(pos, reach).enumerate().skip(first).find(|&(_, other)| {
                let distance = distance(pos, other);
                distance > near && step.direct.at(distance).is_some_and(|needed| !self.reached(other, needed))
            });
            self.queue.note_checked(pos, status, missing.map_or(usize::MAX, |(index, _)| index));
            if let Some((_, other)) = missing {
                return Gate::Waiting(other);
            }
        }
        if busy { Gate::Blocked } else { Gate::Ready }
    }

    fn claim(&mut self, step: &Step) {
        let radius = step.pyramid().step_to(step.status).write_radius;
        for other in around(step.pos, radius) {
            if let Some(holder) = self.holders.get_mut(&other) {
                holder.busy = true;
            }
        }
    }

    pub fn take_steps(&mut self) -> Vec<Step> {
        std::mem::take(&mut self.steps)
    }

    pub fn step_finished(&mut self, step: Step, persisted: ChunkStatus) {
        self.release(step);
        if let Some(holder) = self.holders.get_mut(&step.pos) {
            holder.reached = Some(step.status);
            holder.persisted = Some(persisted.max(step.status));
        }
        if step.status == ChunkStatus::Features {
            self.queue.drop_rank(step.pos);
        }
        self.queue.changed(step.pos);
        self.note_reached(step.pos, step.status);
    }

    pub(super) fn note_reached(&mut self, pos: ChunkPos, status: ChunkStatus) {
        if RULES.full_dependency(1).is_none_or(|needed| status >= needed) {
            self.dirty.extend(around(pos, 1));
        }
    }

    pub fn step_abandoned(&mut self, step: Step) {
        self.release(step);
        if let Some(holder) = self.holders.get_mut(&step.pos) {
            holder.abandoned = true;
        }
        self.queue.changed(step.pos);
    }

    fn release(&mut self, step: Step) {
        let pos = step.pos;
        let radius = step.pyramid().step_to(step.status).write_radius;
        for other in around(pos, radius) {
            if let Some(holder) = self.holders.get_mut(&other) {
                holder.busy = false;
            }
            self.queue.wake(other);
        }
    }
}

enum Gate {
    Waiting(ChunkPos),
    Blocked,
    Ready,
}

fn touch_radius(planned: &Step) -> i32 {
    let step = planned.pyramid().step_to(planned.status);
    let reads_lent_neighbours = planned.status == ChunkStatus::Biomes;
    let reads = if reads_lent_neighbours { 0 } else { step.direct.radius_of(ChunkStatus::NoiseBiomes) };
    step.write_radius.max(reads)
}

fn distance((x, z): ChunkPos, (other_x, other_z): ChunkPos) -> i32 {
    (x - other_x).abs().max((z - other_z).abs())
}

fn x_then_z((x, z): ChunkPos) -> impl Iterator<Item = ChunkPos> {
    (x - 1..=x + 1).flat_map(move |x| (z - 1..=z + 1).map(move |z| (x, z)))
}
