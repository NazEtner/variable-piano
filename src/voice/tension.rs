//! 張力変調（Kirchhoff–Carrier 近似）とファントム部分音（docs/DESIGN.md §3.3-4）。
//!
//! - 張力の増分 ΔT/T = (EA/T)·(π/L)²·Σ n²|z_n|²/4 を毎ブロック求め、張力項（n² 項）だけを補正する。
//!   強打の直後は音程が高く、減衰とともに下がっていく。曲げ項が支配的な剛体側では自然に効かなくなる。
//! - 駒にかかる縦方向の力 (EA/2)·(∂y/∂x)² を毎サンプル求め、縦振動のモード数本に通す。
//!   2 乗の項なので f_i + f_j の成分（ファントム部分音）が生まれる。

use std::f32::consts::TAU;

use super::modes::{ModeBank, MAX_STRINGS};
use crate::physics::damping::sigma_from_t60;
use crate::physics::string_props::StringProps;
use crate::util::filters::DcBlocker;

const N_LONGITUDINAL: usize = 4;
/// 縦振動モードの T60 [s]
const LONGITUDINAL_T60: f32 = 0.3;
/// 張力変調の上限（ΔT/T）
const MAX_EPS: f32 = 0.25;
/// Tension Mod = 1 のときの、実際の弦に対する倍率
const PITCH_SCALE: f32 = 4.0;
/// Tension Mod = 1 のときの縦方向の力の出力への混ぜ具合
const PHANTOM_SCALE: f32 = 0.25;

#[derive(Default)]
pub struct TensionMod {
    eps: [f32; MAX_STRINGS],
    enabled: bool,
    gain: f32,
    dc: DcBlocker,
    n_long: usize,
    pr: [f32; N_LONGITUDINAL],
    pi: [f32; N_LONGITUDINAL],
    input: [f32; N_LONGITUDINAL],
    zr: [f32; N_LONGITUDINAL],
    zi: [f32; N_LONGITUDINAL],
}

impl TensionMod {
    pub fn reset(&mut self) {
        self.eps = [0.0; MAX_STRINGS];
        self.dc.reset();
        self.zr = [0.0; N_LONGITUDINAL];
        self.zi = [0.0; N_LONGITUDINAL];
    }

    /// 弦ごとの ΔT/T を求める（ブロックの頭で 1 回）
    pub fn update(
        &mut self,
        modes: &ModeBank,
        n_str: usize,
        use_pol: bool,
        amount: f32,
        props: &StringProps,
    ) -> [f32; MAX_STRINGS] {
        let k = props.wavenumber();
        let factor = amount * PITCH_SCALE * props.ea / (4.0 * props.tension) * k * k;
        let n = modes.n_active;
        for s in 0..MAX_STRINGS {
            if s >= n_str || factor <= 0.0 || s >= modes.n_osc {
                self.eps[s] = 0.0;
                continue;
            }
            let mut e = 0.0;
            let mut add = |j: usize| {
                for m in 0..n {
                    let nn = (m + 1) as f32;
                    e += nn * nn * (modes.zr[j][m] * modes.zr[j][m] + modes.zi[j][m] * modes.zi[j][m]);
                }
            };
            add(s);
            if use_pol && n_str + s < modes.n_osc {
                add(n_str + s);
            }
            self.eps[s] = (factor * e).min(MAX_EPS);
        }
        self.eps
    }

    pub fn configure_longitudinal(&mut self, props: &StringProps, amount: f32, limit: f32, fs: f32, out_gain: f32) {
        self.enabled = amount > 1e-3;
        let k = props.wavenumber();
        self.gain = amount * PHANTOM_SCALE * 0.5 * props.ea * k * k * out_gain;
        self.dc.set_cutoff(20.0, fs);
        let r = (-sigma_from_t60(LONGITUDINAL_T60) / fs).exp();
        self.n_long = 0;
        for m in 0..N_LONGITUDINAL {
            let f = props.longitudinal_f1 * (m + 1) as f32;
            if f >= limit {
                break;
            }
            let (s, c) = (TAU * f / fs).sin_cos();
            self.pr[m] = r * c;
            self.pi[m] = r * s;
            // ピークでの利得がおおよそ 1 になるように
            self.input[m] = 2.0 * (1.0 - r);
            self.n_long = m + 1;
        }
        for m in self.n_long..N_LONGITUDINAL {
            self.zr[m] = 0.0;
            self.zi[m] = 0.0;
        }
    }

    /// 縦方向の力（ファントム部分音）を 1 サンプルぶん返す
    #[inline]
    pub fn phantom(&mut self, modes: &ModeBank, n_str: usize) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        let n = modes.n_active;
        let mut acc = 0.0;
        for s in 0..n_str.min(modes.n_osc) {
            let zi = &modes.zi[s][..n];
            let mut slope = 0.0;
            // 駒（x = L）での傾き: モード n は n·(−1)ⁿ 倍
            for (m, z) in zi.iter().enumerate() {
                let n = (m + 1) as f32;
                slope += if m % 2 == 0 { -n * z } else { n * z };
            }
            acc += slope * slope;
        }
        let x = self.dc.process(acc * self.gain);
        let mut out = x;
        for m in 0..self.n_long {
            let (a, b) = (self.zr[m], self.zi[m]);
            self.zr[m] = self.pr[m] * a - self.pi[m] * b + self.input[m] * x;
            self.zi[m] = self.pr[m] * b + self.pi[m] * a;
            out += self.zi[m];
        }
        out
    }
}
