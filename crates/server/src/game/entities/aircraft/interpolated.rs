/// `InterpolatedFloat`: a value and its smoothed follower, each with what it was a tick ago.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interpolated {
    value: f32,
    last: f32,
    smooth: f32,
    last_smooth: f32,
    decay: f32,
}

impl Interpolated {
    pub fn new(steps: f32) -> Interpolated {
        Interpolated { value: 0.0, last: 0.0, smooth: 0.0, last_smooth: 0.0, decay: 1.0 / steps }
    }

    pub fn set_steps(&mut self, steps: f32) {
        self.decay = 1.0 / steps;
    }

    pub fn update(&mut self, value: f32) {
        self.last = self.value;
        self.value = value;
        self.last_smooth = self.smooth;
        self.smooth = self.smooth * (1.0 - self.decay) + value * self.decay;
    }

    /// `getSmooth()`.
    pub fn smooth(&self) -> f32 {
        self.smooth
    }

    /// `getSmooth(1.0f)`, which rounds on the way.
    pub fn smooth_now(&self) -> f32 {
        self.last_smooth + (self.smooth - self.last_smooth)
    }

    /// `get(1.0f)`.
    pub fn now(&self) -> f32 {
        self.last + (self.value - self.last)
    }

    /// Starts the follower at a value, as if it had been there for long.
    pub fn settle(&mut self, value: f32) {
        (self.value, self.last, self.smooth, self.last_smooth) = (value, value, value, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_follower_covers_its_share_of_the_way_each_tick() {
        let mut power = Interpolated::new(4.0);
        power.update(1.0);
        assert_eq!((power.now(), power.smooth()), (1.0, 0.25));
        power.update(1.0);
        assert_eq!(power.smooth(), 0.4375);
        power.set_steps(1.0);
        power.update(0.0);
        assert_eq!(power.smooth(), 0.0);
    }
}
