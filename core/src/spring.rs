//! Motion with a little weight to it: what a window or a shape follows instead of jumping.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub at: f64,
    pub to: f64,
    speed: f64,
    /// How quickly it answers, in radians a second.
    pull: f64,
    /// 1 stops dead on the spot. Less swings past it first.
    calm: f64,
}

impl Spring {
    pub const fn new(at: f64, pull: f64, calm: f64) -> Self { Spring { at, to: at, speed: 0.0, pull, calm } }

    pub fn feel(&mut self, pull: f64, calm: f64) { self.pull = pull; self.calm = calm; }
    pub fn jump(&mut self, at: f64) { self.at = at; self.to = at; self.speed = 0.0; }
    pub fn resting(&self) -> bool { self.at == self.to && self.speed == 0.0 }

    /// Small fixed steps, so a late frame lands in the same place as two prompt ones.
    pub fn step(&mut self, dt: f64) {
        if self.resting() { return; }
        let n = (dt.clamp(0.0, 0.1) * 480.0).ceil().max(1.0);
        let h = dt.clamp(0.0, 0.1) / n;
        for _ in 0..n as usize {
            self.speed += ((self.to - self.at) * self.pull * self.pull - 2.0 * self.calm * self.pull * self.speed) * h;
            self.at += self.speed * h;
        }
        let near = 0.002 * (1.0 + self.to.abs());
        if (self.to - self.at).abs() < near && self.speed.abs() < near * self.pull { self.jump(self.to); }
    }
}
