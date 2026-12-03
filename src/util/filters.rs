//! 1 次の簡単なフィルタ。

/// 1 次ローパス  y += a (x − y)
#[derive(Clone, Copy, Debug, Default)]
pub struct OnePoleLp {
    a: f32,
    y: f32,
}

impl OnePoleLp {
    pub fn set_cutoff(&mut self, hz: f32, sample_rate: f32) {
        self.a = 1.0 - (-std::f32::consts::TAU * hz / sample_rate).exp();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.y += self.a * (x - self.y);
        self.y
    }

    pub fn reset(&mut self) {
        self.y = 0.0;
    }
}

/// DC 除去（1 次ハイパス）  y = x − x₋₁ + R·y₋₁
#[derive(Clone, Copy, Debug, Default)]
pub struct DcBlocker {
    r: f32,
    x1: f32,
    y1: f32,
}

impl DcBlocker {
    pub fn set_cutoff(&mut self, hz: f32, sample_rate: f32) {
        self.r = (-std::f32::consts::TAU * hz / sample_rate).exp();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}
