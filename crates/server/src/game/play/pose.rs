use calcite_physics::CollisionContext;

use crate::config::Poses;
use crate::physics::{Aabb, Dimensions, no_collision_at};
use crate::world::World;

const FIT_MARGIN: f64 = 1.0e-7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    Standing,
    FallFlying,
    Sleeping,
    Swimming,
    Crouching,
    SpinAttack,
}

impl Pose {
    pub fn id(self) -> i32 {
        match self {
            Pose::Standing => 0,
            Pose::FallFlying => 1,
            Pose::Sleeping => 2,
            Pose::Swimming => 3,
            Pose::SpinAttack => 4,
            Pose::Crouching => 5,
        }
    }

    pub fn dimensions(self, poses: &Poses, scale: f32) -> Dimensions {
        let unscaled = match self {
            Pose::Sleeping => return poses.sleeping,
            Pose::Standing => poses.standing,
            Pose::FallFlying => poses.fall_flying,
            Pose::Swimming => poses.swimming,
            Pose::Crouching => poses.crouching,
            Pose::SpinAttack => poses.spin_attack,
        };
        unscaled.scaled(scale)
    }
}

pub struct Stance {
    pub sleeping: bool,
    pub swimming: bool,
    pub fall_flying: bool,
    pub spin_attack: bool,
    pub shift_key_down: bool,
    pub flying: bool,
    pub spectator: bool,
    pub passenger: bool,
}

pub struct Surroundings<'a> {
    pub world: &'a World,
    pub level: usize,
    pub position: [f64; 3],
    pub poses: &'a Poses,
    pub scale: f32,
    pub context: &'a CollisionContext,
    pub colliders: &'a [Aabb],
}

pub fn player_pose(surroundings: &Surroundings, stance: &Stance) -> Option<Pose> {
    let size = |pose: Pose| pose.dimensions(surroundings.poses, surroundings.scale);
    let fits = |pose: Pose| {
        let area = size(pose).area(surroundings.position).deflate(FIT_MARGIN);
        no_collision_at(surroundings.world, surroundings.level, (area, surroundings.position), surroundings.context, surroundings.colliders)
    };
    let desired = if stance.sleeping {
        Pose::Sleeping
    } else if stance.swimming {
        Pose::Swimming
    } else if stance.fall_flying {
        Pose::FallFlying
    } else if stance.spin_attack {
        Pose::SpinAttack
    } else if stance.shift_key_down && !stance.flying {
        Pose::Crouching
    } else {
        Pose::Standing
    };
    let roomless = stance.spectator || stance.passenger;
    let covers_swimming = size(desired).width == size(Pose::Swimming).width && size(desired).height >= size(Pose::Swimming).height;
    if !roomless && covers_swimming && fits(desired) {
        return Some(desired);
    }
    if !fits(Pose::Swimming) {
        return None;
    }
    Some(if roomless || !covers_swimming && fits(desired) {
        desired
    } else if fits(Pose::Crouching) {
        Pose::Crouching
    } else {
        Pose::Swimming
    })
}
