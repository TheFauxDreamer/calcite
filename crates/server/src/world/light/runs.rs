use super::worker::{LightCmd, LightDone};
use crate::world::chunk_map::{ChunkStatus, Step};
use crate::world::{Level, World};

pub type Announce = Box<dyn FnOnce() + Send>;

impl World {
    pub(in crate::world) fn start_waiting_light(&mut self) {
        for (index, level) in self.levels.iter_mut().enumerate() {
            if level.light.has_light_work() && level.light.running.is_empty() {
                let work = self.workers.sender();
                level.start_light_run(Vec::new(), Box::new(move || work.announce_light(index)));
            }
        }
    }
}

impl Level {
    pub(in crate::world) fn start_light_steps(&mut self, steps: Vec<Step>, announce: Announce) {
        for step in &steps {
            self.settle(step.pos);
            self.send_light(LightCmd::Step { pos: step.pos }, 0, true);
        }
        self.start_light_run(steps, announce);
    }

    fn start_light_run(&mut self, steps: Vec<Step>, announce: Announce) {
        self.publish_light_edits();
        self.light.queued = 0;
        self.light.has_work = false;
        self.light.worker().send(LightCmd::Run(announce));
        self.light.running.push_back(steps);
    }

    pub(in crate::world) fn light_announced(&mut self) {
        while !self.light.running.is_empty()
            && let Some(done) = self.light.worker().finished()
        {
            self.finish_light_run(done);
        }
    }

    pub(super) fn ask_light(&mut self, cmd: LightCmd) -> LightDone {
        self.light.worker().send(cmd);
        while !self.light.running.is_empty() {
            let done = self.light.worker().receive();
            self.finish_light_run(done);
        }
        self.light.worker().receive()
    }

    pub(in crate::world) fn finish_light_runs(&mut self) {
        while !self.light.running.is_empty() {
            let done = self.light.worker().receive();
            self.finish_light_run(done);
        }
    }

    fn finish_light_run(&mut self, done: LightDone) {
        let steps = self.light.running.pop_front().unwrap_or_default();
        let queued_since = self.light.has_work;
        self.apply_light_done(done);
        self.light.has_work |= queued_since;
        for step in steps {
            self.set_status(step.pos, ChunkStatus::Light);
            self.step_finished(step);
        }
    }
}
