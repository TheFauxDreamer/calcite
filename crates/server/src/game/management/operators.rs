use calcite_java::json::JsonElement;

use super::{Answer, Call, name_and_id};
use crate::game::Game;
use crate::management::decode;
use crate::management::dto;
use crate::messages::Profile;

const MAX_LEVEL: i32 = 4;

struct Op {
    user: Profile,
    level: Option<u8>,
    bypasses: Option<bool>,
}

fn clamp_level(level: i32) -> u8 {
    level.clamp(0, MAX_LEVEL) as u8
}

impl Game {
    pub(super) fn answer_operator_method(&mut self, method: &str, call: &Call) -> Option<Answer> {
        Some(match method {
            "operators" => Ok(self.operators_json()),
            "operators/add" => self.operators_add(call),
            "operators/remove" => self.operators_remove(call),
            "operators/set" => self.operators_set(call),
            "operators/clear" => {
                call.log("Clear operator list");
                for op in self.shared.players.op_entries() {
                    self.mods_op_changed(op.user.id);
                }
                self.shared.players.clear_ops();
                Ok(self.operators_json())
            }
            _ => return None,
        })
    }

    fn operators_json(&self) -> JsonElement {
        let entries = self.shared.players.op_entries();
        JsonElement::Array(entries.iter().map(|op| dto::operator(op.user.id, &op.user.name, op.level, op.bypasses_player_limit)).collect())
    }

    fn requested_ops(&mut self, call: &Call) -> Result<Vec<Op>, crate::management::Failure> {
        let requests = call.param(|input| calcite_codec::json::list(input, decode::operator))?;
        Ok(requests
            .into_iter()
            .filter_map(|request| {
                let user = self.lookup_user(&request.player)?;
                Some(Op { user, level: request.level.map(clamp_level), bypasses: request.bypasses })
            })
            .collect())
    }

    fn make_op(&mut self, call: &Call, op: &Op) {
        call.log(&format!("Op '{}'", name_and_id(&op.user)));
        let level = op.level.unwrap_or(self.shared.properties.op_permission_level);
        self.mods_op_changed(op.user.id);
        self.shared.players.op_with(&op.user, level, op.bypasses);
        self.refresh_permission_level(op.user.id);
    }

    fn remove_op(&mut self, call: &Call, user: &Profile) {
        call.log(&format!("Deop '{}'", name_and_id(user)));
        self.mods_op_changed(user.id);
        if self.shared.players.deop(user.id) {
            self.refresh_permission_level(user.id);
        }
    }

    fn refresh_permission_level(&mut self, id: u128) {
        if let Some(connection) = self.connection_of(id) {
            self.send_player_permission_level(connection);
        }
    }

    fn operators_add(&mut self, call: &Call) -> Answer {
        for op in self.requested_ops(call)? {
            self.make_op(call, &op);
        }
        Ok(self.operators_json())
    }

    fn operators_remove(&mut self, call: &Call) -> Answer {
        let players = call.param(decode::players)?;
        for user in self.lookup_users(&players) {
            self.remove_op(call, &user);
        }
        Ok(self.operators_json())
    }

    fn operators_set(&mut self, call: &Call) -> Answer {
        let wanted = self.requested_ops(call)?;
        let current: Vec<Op> = self
            .shared
            .players
            .op_entries()
            .into_iter()
            .map(|entry| Op { user: entry.user, level: Some(entry.level), bypasses: Some(entry.bypasses_player_limit) })
            .collect();
        let same = |left: &Op, right: &Op| left.user == right.user && left.level == right.level && left.bypasses == right.bypasses;
        for op in current.iter().filter(|op| !wanted.iter().any(|other| same(op, other))) {
            self.remove_op(call, &op.user);
        }
        for op in wanted.iter().filter(|op| !current.iter().any(|other| same(op, other))) {
            self.make_op(call, op);
        }
        Ok(self.operators_json())
    }
}
