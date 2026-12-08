//! 共鳴弦（docs/DESIGN.md §3.3-6）。
//!
//! ダンパーが上がっている弦（サステインペダル中の全弦、押さえているだけの鍵）は、
//! 駒を通じて鳴っている音に共鳴する。88 鍵 × 低次の数本の部分音を
//! 共振器の列として持ち、駒の力の総和で揺らす。ダンパーが下りている弦は強く減衰させる。
//! ハーフペダルでは、ダンパーの上がり具合に応じて減衰と揺らされやすさをその間にする。
//! 発音中のボイスと同じ鍵はボイス自身が鳴らしているので除く。

use std::f32::consts::TAU;

use crate::patch::Patch;
use crate::physics::{damping, dispersion};

const LOWEST: u8 = 21;
const N_KEYS: usize = 88;
const N_PARTIALS: usize = 6;
const N: usize = N_KEYS * N_PARTIALS;
const DAMPED_T60: f32 = 0.08;
/// これ以下のエネルギーで、ダンパーも下りていれば計算を止める
const SILENCE: f32 = 1e-14;

pub struct Sympathetic {
    pr: Box<[f32; N]>,
    pi: Box<[f32; N]>,
    zr: Box<[f32; N]>,
    zi: Box<[f32; N]>,
    input: Box<[f32; N]>,
    n_active: [usize; N_KEYS],
    /// 計算する部分音の数（ダンパーが下りて静かになった鍵は 0）。最高音域はダンパーがなく
    /// いつも上がっているので、静かな鍵を飛ばさないと共鳴弦全体を毎サンプル計算し続けることになる
    n_run: [usize; N_KEYS],
    any_lifted: bool,
    energy: f32,
}

impl Sympathetic {
    pub fn new() -> Self {
        Self {
            pr: Box::new([0.0; N]),
            pi: Box::new([0.0; N]),
            zr: Box::new([0.0; N]),
            zi: Box::new([0.0; N]),
            input: Box::new([0.0; N]),
            n_active: [0; N_KEYS],
            n_run: [0; N_KEYS],
            any_lifted: false,
            energy: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.zr.fill(0.0);
        self.zi.fill(0.0);
        self.energy = 0.0;
    }

    fn is_running(&self) -> bool {
        self.any_lifted || self.energy > SILENCE
    }

    /// `lift[note]`: ダンパーが上がっている度合い 0…1、`sounding[note]`: ボイスが鳴らしている鍵
    pub fn update(&mut self, patch: &Patch, fs: f32, lift: &[f32; 128], sounding: &[bool; 128]) {
        self.any_lifted = patch.resonance > 0.0 && lift.iter().any(|&l| l > 0.0);
        if !self.is_running() {
            return;
        }
        let limit = (0.45 * fs).min(18_000.0);
        let sigma_damped = damping::sigma_from_t60(DAMPED_T60);
        let mut energy = 0.0;
        for key in 0..N_KEYS {
            let note = LOWEST as usize + key;
            let f1 = patch.hz(note as u8);
            let b = 10f32.powf(patch.log_b_for(note as u8));
            // 鳴っている鍵はボイス自身が鳴らすので、ここでは止めておく
            let lifted = if sounding[note] { 0.0 } else { lift[note].clamp(0.0, 1.0) };
            let free = lifted > 0.0;
            // ダンパーの効き方はボイスと同じく、当たり方の 3 乗
            let contact = 1.0 - lifted;
            let sigma_free = damping::sigma_from_t60(damping::fundamental_t60(patch.decay, f1));
            let sigma_damper = sigma_damped * contact * contact * contact;
            let base = key * N_PARTIALS;
            let mut n_act = 0;
            for h in 0..N_PARTIALS {
                let f = f1 * dispersion::partial_ratio(h + 1, b, patch.clamp);
                if f >= limit {
                    break;
                }
                let i = base + h;
                let sigma = damping::mode_sigma(sigma_free, patch.hf_damp, f) + sigma_damper;
                let r = (-sigma / fs).exp();
                let (s, c) = (TAU * f / fs).sin_cos();
                self.pr[i] = r * c;
                self.pi[i] = r * s;
                // 鳴っている鍵とダンパーが下りた弦は揺らさない。
                // (1 − r) で正規化して、ちょうど一致したときの応答を有限に保つ
                self.input[i] = if free {
                    patch.resonance * 0.3 * lifted * (1.0 - r) / (h + 1) as f32
                } else {
                    0.0
                };
                n_act = h + 1;
            }
            for h in n_act..self.n_active[key] {
                self.zr[base + h] = 0.0;
                self.zi[base + h] = 0.0;
            }
            self.n_active[key] = n_act;
            let mut key_energy = 0.0;
            for h in 0..n_act {
                let i = base + h;
                key_energy += self.zr[i] * self.zr[i] + self.zi[i] * self.zi[i];
            }
            if free || key_energy > SILENCE / N_KEYS as f32 {
                self.n_run[key] = n_act;
            } else {
                self.n_run[key] = 0;
                self.zr[base..base + n_act].fill(0.0);
                self.zi[base..base + n_act].fill(0.0);
                key_energy = 0.0;
            }
            energy += key_energy;
        }
        self.energy = energy;
    }

    /// `bridge` の駒の力で揺らし、共鳴弦の音を `out` に足す
    pub fn render(&mut self, bridge: &[f32], out: &mut [f32]) {
        if !self.is_running() {
            return;
        }
        for (x, o) in bridge.iter().zip(out.iter_mut()) {
            let mut acc = 0.0;
            for key in 0..N_KEYS {
                let base = key * N_PARTIALS;
                for i in base..base + self.n_run[key] {
                    let (a, b) = (self.zr[i], self.zi[i]);
                    self.zr[i] = self.pr[i] * a - self.pi[i] * b + self.input[i] * x;
                    self.zi[i] = self.pr[i] * b + self.pi[i] * a;
                    acc += self.zi[i];
                }
            }
            *o += acc;
        }
    }
}

impl Default for Sympathetic {
    fn default() -> Self {
        Self::new()
    }
}
