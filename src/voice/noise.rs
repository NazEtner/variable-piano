//! 打鍵・離鍵・ダンパーの雑音（docs/DESIGN.md §3.3-6）。
//!
//! どれも「ホワイトノイズに指数の包絡をかけたもの」にはしない。そう作ると、
//! どの鍵でも同じ「シャー」という音になり、作り物に聞こえる。
//!
//! - `Thud`: 鍵が棚板や前の止めに当たる音。ごく短いノイズで、Q の低い共振（鍵・棚板・枠）を
//!   数個揺らす。共振の周波数と強さは打つたびに少しずつ変わる。出力は響板へ入れるので、
//!   さらに響板のモードで色が付く。
//! - `DamperRub`: ダンパーのフェルトが、まだ揺れている弦に触れて擦る力。弦のモードに
//!   力として入れるので、その鍵の弦の音程と音色を持った短い「ジッ」になる（呼び出し側）。

use crate::util::filters::OnePoleLp;
use crate::util::rng::Rng;

use super::modes::MAX_STRINGS;

const SILENCE: f32 = 1e-7;
const THUD_MODES: usize = 4;

/// 木の打撃音の形
pub struct ThudShape {
    /// 共振の周波数 [Hz]、相対的な強さ
    pub modes: [(f32, f32); THUD_MODES],
    /// 共振の Q（低いほど「ゴツ」、高いほど「コーン」）
    pub q: f32,
    /// 励振ノイズの減衰の時定数 [s]（短いほど硬い当たり）
    pub excitation_tau: f32,
}

/// 鍵が棚板に当たる音（打鍵）。重く、低い
pub const KEYBED: ThudShape = ThudShape {
    modes: [(85.0, 1.0), (170.0, 0.8), (310.0, 0.55), (640.0, 0.3)],
    q: 4.0,
    excitation_tau: 0.0015,
};

/// 離した鍵が上の止めに戻る音。軽く、少し高い
pub const KEY_RETURN: ThudShape = ThudShape {
    modes: [(130.0, 0.6), (270.0, 0.9), (520.0, 0.6), (1100.0, 0.35)],
    q: 5.0,
    excitation_tau: 0.0008,
};

/// 短いノイズで Q の低い共振を数個揺らす打撃音
pub struct Thud {
    rng: Rng,
    pr: [f32; THUD_MODES],
    pi: [f32; THUD_MODES],
    zr: [f32; THUD_MODES],
    zi: [f32; THUD_MODES],
    /// 共振器への入力の重み（(1 − r) で正規化した強さ）
    gain: [f32; THUD_MODES],
    excitation: f32,
    excitation_decay: f32,
    /// 鳴り始めるまでのサンプル数
    delay: u32,
    active: bool,
}

impl Thud {
    pub fn new(seed: u32) -> Self {
        Self {
            rng: Rng::new(seed),
            pr: [0.0; THUD_MODES],
            pi: [0.0; THUD_MODES],
            zr: [0.0; THUD_MODES],
            zi: [0.0; THUD_MODES],
            gain: [0.0; THUD_MODES],
            excitation: 0.0,
            excitation_decay: 0.0,
            delay: 0,
            active: false,
        }
    }

    /// `level`: おおよその振幅、`delay`: 鳴り始めるまで [s]
    pub fn trigger(&mut self, level: f32, shape: &ThudShape, delay: f32, fs: f32) {
        if level <= SILENCE {
            return;
        }
        for (m, &(f, a)) in shape.modes.iter().enumerate() {
            // 毎回少しずつ違う当たり方になるよう、周波数 ±8%、強さ ±30% ばらつかせる
            let f = (f * (1.0 + 0.08 * self.rng.bipolar())).min(0.45 * fs);
            let a = a * (1.0 + 0.3 * self.rng.bipolar());
            let sigma = std::f32::consts::PI * f / shape.q;
            let r = (-sigma / fs).exp();
            let (s, c) = (std::f32::consts::TAU * f / fs).sin_cos();
            self.pr[m] = r * c;
            self.pi[m] = r * s;
            // 共振器の利得はおよそ 1 / (1 − r)。それを戻して、どの周波数でも同じ高さの山にする
            self.gain[m] = a * (1.0 - r);
        }
        // ノイズのパワーはサンプルレートに比例するので、1 サンプルの振幅を √(48 kHz / fs) 倍
        let tau = shape.excitation_tau;
        self.excitation = self.excitation.max(level * 12.0 * (48_000.0 / fs).sqrt());
        self.excitation_decay = (-1.0 / (tau * fs)).exp();
        self.delay = (delay * fs) as u32;
        self.active = true;
    }

    pub fn stop(&mut self) {
        self.active = false;
        self.excitation = 0.0;
        self.zr.fill(0.0);
        self.zi.fill(0.0);
    }

    pub fn is_done(&self) -> bool {
        !self.active
    }

    #[inline]
    pub fn sample(&mut self) -> f32 {
        if !self.active {
            return 0.0;
        }
        if self.delay > 0 {
            self.delay -= 1;
            return 0.0;
        }
        let x = if self.excitation > SILENCE {
            let x = self.rng.bipolar() * self.excitation;
            self.excitation *= self.excitation_decay;
            x
        } else {
            self.excitation = 0.0;
            0.0
        };
        let mut out = 0.0;
        let mut energy = 0.0;
        for m in 0..THUD_MODES {
            let (a, b) = (self.zr[m], self.zi[m]);
            self.zr[m] = self.pr[m] * a - self.pi[m] * b + self.gain[m] * x;
            self.zi[m] = self.pr[m] * b + self.pi[m] * a;
            out += self.zi[m];
            energy += self.zr[m] * self.zr[m] + self.zi[m] * self.zi[m];
        }
        if self.excitation == 0.0 && energy < SILENCE * SILENCE {
            self.stop();
        }
        out
    }
}

/// ダンパーのフェルトが弦を擦る力の、時間の形（弦ごとに独立したノイズ）。
///
/// フェルトが降りて押しつけられるまでの立ち上がり（`attack`）と、弦が止まって擦れなくなる
/// までの減衰（`decay`）を持つ。フェルトは柔らかいので高い成分は少ない。
pub struct DamperRub {
    rng: Rng,
    lp: [OnePoleLp; MAX_STRINGS],
    /// 包絡 = level · (e^{−t/decay} − e^{−t/attack})
    slow: f32,
    fast: f32,
    slow_decay: f32,
    fast_decay: f32,
    norm: f32,
}

impl DamperRub {
    pub fn new(seed: u32) -> Self {
        Self {
            rng: Rng::new(seed),
            lp: [OnePoleLp::default(); MAX_STRINGS],
            slow: 0.0,
            fast: 0.0,
            slow_decay: 0.0,
            fast_decay: 0.0,
            norm: 1.0,
        }
    }

    pub fn trigger(&mut self, level: f32, attack: f32, decay: f32, cutoff: f32, fs: f32) {
        if level <= SILENCE {
            return;
        }
        self.slow = level;
        self.fast = level;
        self.slow_decay = (-1.0 / (decay * fs)).exp();
        self.fast_decay = (-1.0 / (attack * fs)).exp();
        for lp in &mut self.lp {
            lp.set_cutoff(cutoff, fs);
        }
        // 1 次ローパス後のホワイトノイズの RMS を 1 に戻す
        let a = 1.0 - (-std::f32::consts::TAU * cutoff / fs).exp();
        self.norm = ((2.0 - a) / a).sqrt();
    }

    pub fn stop(&mut self) {
        self.slow = 0.0;
        self.fast = 0.0;
        for lp in &mut self.lp {
            lp.reset();
        }
    }

    pub fn is_active(&self) -> bool {
        self.slow > 0.0
    }

    /// 1 サンプル進め、弦ごとの力（level を 1 とする単位）を `out[..n]` に書く
    #[inline]
    pub fn sample(&mut self, out: &mut [f32]) {
        let env = (self.slow - self.fast) * self.norm;
        for (o, lp) in out.iter_mut().zip(&mut self.lp) {
            *o = lp.process(self.rng.bipolar()) * env;
        }
        self.slow *= self.slow_decay;
        self.fast *= self.fast_decay;
        if self.slow < SILENCE {
            self.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thud_rings_out_and_stops() {
        let fs = 48_000.0;
        let mut t = Thud::new(7);
        t.trigger(0.1, &KEYBED, 0.01, fs);
        let x: Vec<f32> = (0..(fs as usize)).map(|_| t.sample()).collect();
        // 遅れの間は無音
        assert!(x[..470].iter().all(|v| *v == 0.0));
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.002 && peak < 0.1, "peak {peak}");
        assert!(t.is_done());
    }

    #[test]
    fn rub_rises_then_falls() {
        let fs = 48_000.0;
        let mut r = DamperRub::new(1);
        r.trigger(1.0, 0.002, 0.02, 3000.0, fs);
        let mut buf = [0.0f32; MAX_STRINGS];
        let mut rms = |r: &mut DamperRub, n: usize| {
            let mut e = 0.0;
            for _ in 0..n {
                r.sample(&mut buf);
                e += buf[0] * buf[0];
            }
            (e / n as f32).sqrt()
        };
        let first = rms(&mut r, 24); // 0.5 ms
        let mid = rms(&mut r, 480); // 〜10 ms
        let late = rms(&mut r, 4800); // 〜100 ms
        assert!(first < mid && late < mid);
        r.stop();
        assert!(!r.is_active());
    }
}
