use super::PlayListener;
use crate::game::commands::Target;

impl PlayListener {
    pub(in crate::game) fn camera(&self) -> Option<Target> {
        self.camera
    }

    pub(in crate::game) fn point_camera(&mut self, target: Option<Target>) {
        self.camera = target;
    }

    pub fn snap_to_camera(&mut self, position: [f64; 3], rotation: [f32; 2]) {
        self.movement.body.snap_to(position, rotation);
    }

    pub fn wants_to_stop_riding(&self) -> bool {
        self.entity_data.shift_key_down() && self.aircraft.is_none()
    }
}
