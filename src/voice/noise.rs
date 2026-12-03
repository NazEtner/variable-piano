//! 打鍵・ダンパー・離鍵の雑音（docs/DESIGN.md §3.3-6）。
//! 指数減衰するローパスノイズの短いバースト。

use crate::util::filters::OnePoleLp;
use crate::util::rng::Rng;

const SILENCE: f32 = 1e-7;

pub struct NoiseBurst {
    rng: Rng,
    level: f32,
    decay: f32,
    lp: OnePoleLp,
    norm: f32,
}

impl NoiseBurst {
    pub fn new(seed: u32) -> Self {
        Self {
            rng: Rng::new(seed),
            level: 0.0,
            decay: 0.0,
            lp: OnePoleLp::default(),
            norm: 1.0,
        }
    }

    /// `level`: 振幅, `tau`: 減衰の時定数 [s], `cutoff`: ローパス [Hz]
    pub fn trigger(&mut self, level: f32, tau: f32, cutoff: f32, fs: f32) {
        if level <= SILENCE {
            return;
        }
        self.level = self.level.max(level);
        self.decay = (-1.0 / (tau * fs)).exp();
        self.lp.set_cutoff(cutoff, fs);
        // 1 次ローパス後のホワイトノイズの RMS を 1 に戻す
        let a = 1.0 - (-std::f32::consts::TAU * cutoff / fs).exp();
        self.norm = ((2.0 - a) / a).sqrt();
    }

    pub fn stop(&mut self) {
        self.level = 0.0;
        self.lp.reset();
    }

    pub fn is_done(&self) -> bool {
        self.level == 0.0
    }

    #[inline]
    pub fn sample(&mut self) -> f32 {
        if self.level == 0.0 {
            return 0.0;
        }
        let x = self.lp.process(self.rng.bipolar()) * self.norm * self.level;
        self.level *= self.decay;
        if self.level < SILENCE {
            self.level = 0.0;
            self.lp.reset();
        }
        x
    }
}
