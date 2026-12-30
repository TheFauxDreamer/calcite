use super::{Body, resting};
use crate::physics::{CollideMemo, InsideMemo, SupportMemo, WallMemo};
use crate::world::fluids::FluidMemo;

pub struct Memos {
    support: SupportMemo,
    collide: CollideMemo,
    wall: WallMemo,
    fluid: FluidMemo,
    inside: InsideMemo,
    rest: resting::RestMemo,
}

impl Body {
    pub fn lend_memos(&mut self) -> Memos {
        Memos {
            support: self.support_memo.take(),
            collide: self.collide_memo.take(),
            wall: self.wall_memo.take(),
            fluid: self.fluid_memo.take(),
            inside: self.inside_memo.take(),
            rest: self.rest_memo.take(),
        }
    }

    pub fn return_memos(&mut self, memos: Memos) {
        self.support_memo = memos.support;
        self.collide_memo = memos.collide;
        self.wall_memo = memos.wall;
        self.fluid_memo = memos.fluid;
        self.inside_memo = memos.inside;
        self.rest_memo = memos.rest;
    }
}
