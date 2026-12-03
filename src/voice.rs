//! 1 鍵ぶんの発音体（docs/DESIGN.md §2, §3.3-1〜5）。
//!
//! 1 ボイス = 1 鍵 = 1〜3 本の弦（各弦に垂直・水平の 2 偏波）。
//! 全オシレータのモード列を共通の駒で結合し、ハンマーをサンプル単位で衝突させる。

pub mod hammer;
pub mod modes;
pub mod noise;
pub mod tension;

use std::f32::consts::{PI, TAU};

use crate::patch::Patch;
use crate::physics::{bridge, damping, dispersion, string_props::StringProps};
use crate::util::rng::hash_bipolar;
use hammer::Hammer;
use modes::{ModeBank, MAX_MODES, MAX_OSC, MAX_STRINGS};
use noise::NoiseBurst;
use tension::TensionMod;

/// 水平偏波が駒に伝える力の割合（垂直 = 1）
const HORIZONTAL_COUPLING: f32 = 0.35;
/// 出力の正規化目標（最強打でもピークが 1 を超えにくい大きさ）
const OUTPUT_LEVEL: f32 = 0.042;
/// 駒への損失率のスケール（無次元アドミタンスの大きさ）
const BRIDGE_ADMITTANCE_SCALE: f32 = 0.006;
/// 弦 1 本あたりのハンマー質量 = 全質量 / 本数^HAMMER_MASS_SPLIT。
/// 1（等分）だと軽すぎて mf から明るく、第 2 倍音が基音より強くなる。0（全質量）だと
/// 接触時間が弦の反射で決まってしまい、強く弾いても明るくならない。実録音に合わせた値
const HAMMER_MASS_SPLIT: f32 = 0.3;
/// 弦ごとのハンマーの当たる速さのばらつき（割合）
const HAMMER_UNEVENNESS: f32 = 0.2;
/// 中音域より下で駒の結合を弱める傾き（f₁ の比のべき）
const BASS_COUPLING_SLOPE: f32 = 0.5;
/// ハンマーのフェルトが弦に当たる幅 [m]
const HAMMER_WIDTH: f32 = 0.01;
/// 弦ごとの打点のずれ（打点に対する割合）
const STRIKE_SPREAD: f32 = 0.04;
/// 出力への寄与がこれ（約 −114 dB）を下回ったモードは計算しない
const LIVE_MODE_THRESHOLD: f32 = 2e-6;

pub struct Voice {
    pub note: u8,
    active: bool,
    key_down: bool,
    damped: bool,
    /// 発音順（ボイススティール用）
    pub age: u64,

    props: StringProps,
    n_strings: usize,
    use_pol: bool,
    /// ハンマーが水平偏波にも入れる力の割合（打撃方向のわずかなずれ）
    pol_excite: f32,
    modes: ModeBank,
    /// まだエネルギーが残っているモード数（打鍵で MAX_MODES に戻る）
    n_live: usize,
    /// strike() の途中（まだ弦が揺れていないので n_live を縮めない）
    striking: bool,
    hammer: Hammer,
    tension: TensionMod,

    /// 弦ごとの打点でのモード形（ハンマーの幅で平均した sin(nπx₀)）
    phi: [[f32; MAX_MODES]; MAX_STRINGS],
    /// ハンマー力を各モードに入れる係数 β（弦ごと、複素）
    beta_re: [[f32; MAX_STRINGS]; MAX_MODES],
    beta_im: [[f32; MAX_STRINGS]; MAX_MODES],
    /// 打点のコンプライアンス（1 サンプル後の変位 / 力）
    hammer_compliance: [f32; MAX_STRINGS],

    /// ハンマー力 [N] → 出力単位
    out_gain: f32,
    knock_gain: f32,

    thump: NoiseBurst,
    damper_noise: NoiseBurst,
    release_knock: NoiseBurst,

    peak: f32,
    quiet_blocks: u32,
}

impl Voice {
    pub fn new() -> Self {
        Self {
            note: 0,
            active: false,
            key_down: false,
            damped: true,
            age: 0,
            props: StringProps::new(60, 0.5, 1.0),
            n_strings: 1,
            use_pol: false,
            pol_excite: 0.0,
            modes: ModeBank::new(),
            n_live: MAX_MODES,
            striking: false,
            hammer: Hammer::default(),
            tension: TensionMod::default(),
            phi: [[0.0; MAX_MODES]; MAX_STRINGS],
            beta_re: [[0.0; MAX_STRINGS]; MAX_MODES],
            beta_im: [[0.0; MAX_STRINGS]; MAX_MODES],
            hammer_compliance: [0.0; MAX_STRINGS],
            out_gain: 0.0,
            knock_gain: 0.0,
            thump: NoiseBurst::new(1),
            damper_noise: NoiseBurst::new(2),
            release_knock: NoiseBurst::new(3),
            peak: 0.0,
            quiet_blocks: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn is_key_down(&self) -> bool {
        self.key_down
    }

    pub fn is_damped(&self) -> bool {
        self.damped
    }

    /// 直近ブロックのピーク（ボイススティールの優先度に使う）
    pub fn loudness(&self) -> f32 {
        self.peak
    }

    pub fn kill(&mut self) {
        self.active = false;
        self.key_down = false;
        self.damped = true;
        self.modes.clear();
        self.hammer.stop();
        self.tension.reset();
        self.thump.stop();
        self.damper_noise.stop();
        self.release_knock.stop();
        self.peak = 0.0;
    }

    /// 打鍵。同じ鍵が鳴っていれば状態を残したまま叩き直す。
    pub fn strike(&mut self, note: u8, velocity: f32, age: u64, patch: &Patch, fs: f32, sustain: bool) {
        if !self.active || self.note != note {
            self.kill();
            self.note = note;
        }
        self.active = true;
        self.key_down = true;
        self.age = age;
        self.quiet_blocks = 0;
        self.n_live = MAX_MODES;
        self.striking = true;
        self.props = StringProps::new(note, patch.hardness, patch.hammer_mass);
        self.update_coeffs(patch, fs, sustain);

        self.hammer.configure(
            self.n_strings,
            self.props.hammer_mass / (self.n_strings as f32).powf(HAMMER_MASS_SPLIT),
            self.props.felt_k,
            self.props.felt_p,
            self.props.felt_alpha,
            fs,
        );
        // ハンマーの面は 3 本の弦に完全に平らには当たらない。弦ごとの当たり方の違いが
        // 弦どうしの逆相の動きになり、駒へ逃げにくい「後に長く残る音」（aftersound）を作る
        let v0 = hammer_velocity(velocity);
        for s in 0..self.n_strings {
            let y = self.string_displacement(s);
            let unevenness = 1.0 + HAMMER_UNEVENNESS * hash_bipolar(self.note as u32, 32 + s as u32);
            self.hammer.start(s, y, v0 * unevenness);
        }
        // β と打点コンプライアンスはハンマーが動いているときだけ計算するので、もう一度
        self.update_coeffs(patch, fs, sustain);
        self.striking = false;

        let v2 = velocity * velocity;
        self.thump.trigger(patch.noise * 0.06 * v2, 0.012, 900.0, fs);
    }

    /// 離鍵。ペダルが踏まれていればダンパーは降りない。
    pub fn release(&mut self, patch: &Patch, fs: f32) {
        if !self.key_down {
            return;
        }
        self.key_down = false;
        self.release_knock.trigger(patch.noise * 0.02, 0.008, 300.0, fs);
    }

    /// 32 サンプルごとの係数再計算（§2: 係数は 32 サンプルごと）
    pub fn update_coeffs(&mut self, patch: &Patch, fs: f32, sustain: bool) {
        // --- ダンパー ---
        let damped = !(self.key_down || sustain);
        if damped && !self.damped {
            // ダンパーが弦に触れた瞬間の擦れ音
            let level = patch.noise * 0.05 * (self.peak / (2.0 * OUTPUT_LEVEL)).sqrt().min(1.0);
            self.damper_noise.trigger(level, 0.06, 1500.0, fs);
        }
        self.damped = damped;

        let p = &self.props;
        let f1 = p.f1;
        let log_b = patch.log_b_for(self.note);
        let b = 10f32.powf(log_b);
        let clamp = patch.clamp;

        // --- 弦と偏波の構成 ---
        let n_str = patch.unison.clamp(1, MAX_STRINGS);
        let use_pol = patch.polarization > 1e-3;
        if (n_str, use_pol) != (self.n_strings, self.use_pol) {
            // 水平偏波の並び位置が変わるので、ずれる部分の状態は捨てる
            self.modes.clear_osc_from(n_str.min(self.n_strings));
        }
        self.n_strings = n_str;
        self.use_pol = use_pol;
        self.pol_excite = if use_pol { 0.2 * patch.polarization } else { 0.0 };
        let n_osc = if use_pol { 2 * n_str } else { n_str };

        // 弦ごとのデチューン（cent）。鍵ごとに決まった小さなばらつきを足す
        let d = patch.detune_cents;
        let mut cents = [0.0f32; MAX_OSC];
        for s in 0..n_str {
            let base = match n_str {
                1 => 0.0,
                2 => [-0.5, 0.5][s] * d,
                _ => [-1.0, 0.0, 1.0][s] * d,
            };
            let jitter = 0.15 * d * hash_bipolar(self.note as u32, s as u32);
            cents[s] = base + jitter;
            if use_pol {
                // 水平偏波は駒の支え方が違うのでわずかに音程がずれる
                cents[n_str + s] = cents[s] + 0.4 * patch.polarization;
            }
        }
        let mut detune = [1.0f32; MAX_OSC];
        let mut max_detune = 1.0f32;
        for j in 0..n_osc {
            detune[j] = 2f32.powf(cents[j] / 1200.0);
            max_detune = max_detune.max(detune[j]);
        }

        // --- 張力変調（§3.3-4）---
        let eps = self.tension.update(
            &self.modes,
            n_str,
            use_pol,
            patch.tension_mod,
            p,
        );

        // --- 有効なモード数（ナイキスト超えはミュート）---
        let limit = (0.45 * fs).min(18_000.0);
        let mut n_act = 0;
        let mut ratio_t = [0.0f32; MAX_MODES];
        let mut ratio_e = [0.0f32; MAX_MODES];
        for k in 0..MAX_MODES {
            let (t, e) = dispersion::ratio_sq_terms(k + 1, b, clamp);
            if f1 * (t + e).sqrt() * max_detune >= limit {
                break;
            }
            ratio_t[k] = t;
            ratio_e[k] = e;
            n_act = k + 1;
        }
        if !self.hammer.is_active() && !self.striking {
            self.n_live = self.n_live.min(self.modes.live_modes(LIVE_MODE_THRESHOLD));
        }
        let n_act = n_act.min(self.n_live);
        self.modes.set_active(n_act, n_osc);

        // --- 減衰 ---
        let sigma1 = damping::sigma_from_t60(damping::fundamental_t60(patch.decay, f1));
        let sigma_damper = if damped {
            damping::sigma_from_t60(patch.release)
        } else {
            0.0
        };

        // --- 各オシレータのモード係数 ---
        for (j, &det) in detune.iter().enumerate().take(n_osc) {
            let s = j % n_str;
            let horizontal = j >= n_str;
            self.modes.u[j] = if horizontal { HORIZONTAL_COUPLING } else { 1.0 };
            // 水平偏波は内部損失がやや小さい（後に長く残る成分）
            let sig_scale = if horizontal { 0.8 } else { 1.0 };
            for k in 0..n_act {
                let ratio = (ratio_t[k] * (1.0 + eps[s]) + ratio_e[k]).sqrt() * det;
                let f = f1 * ratio;
                let sigma = damping::mode_sigma(sigma1 * sig_scale, patch.hf_damp, f) + sigma_damper;
                self.modes.set_mode(j, k, TAU * f / fs, (-sigma / fs).exp());
            }
        }

        // --- 駒の結合（§3.3-1）---
        let size_scale = body_size_scale(patch.body_size);
        // 駒への逃げやすさは中音域で最大。高音は短い弦が駒の硬い部分に、
        // 低音は重い低音駒につながっているので、どちらも逃げにくい（実録音の減衰に合わせた）
        let rel = f1 / 261.6;
        let register = if rel > 1.0 { rel.powf(-1.2) } else { rel.powf(BASS_COUPLING_SLOPE) };
        let y_scale = 2.0 * f1 / fs * patch.bridge_coupling * BRIDGE_ADMITTANCE_SCALE * register;
        let sum_u2: f32 = self.modes.u[..n_osc].iter().map(|u| u * u).sum();
        for k in 0..n_act {
            let f = f1 * (ratio_t[k] + ratio_e[k]).sqrt();
            let y = bridge::admittance(f, size_scale) * y_scale;
            // 安定のため、対称モードに加わる減衰が 1 サンプルで 20% を超えないようにする
            let mag = y.norm() * sum_u2;
            let y = if mag > 0.2 { y * (0.2 / mag) } else { y };
            self.modes.set_coupling(k, y.re, y.im);
        }

        // --- 出力（駒にかかる力）の重み ---
        // 弦の端の力 = M ω_n² / (nπ) · q_n （理想弦なら T·nπ/L·q_n に一致）
        let w1 = 2.0 * PI * f1;
        let f_ref = p.tension * p.wavenumber() / w1; // 1 m/s で打ったときの目安 [N]
        // ハンマーは弦の本数で等分している。打鍵直後は全弦が同相なので和は本数に比例し、
        // 持続部ではほぼ本数に依らない。その間をとって 1/√本数 で正規化する
        self.out_gain = OUTPUT_LEVEL * stiffness_compensation(log_b) * register_gain(self.note) / f_ref
            / (n_str as f32).sqrt();
        self.knock_gain = 0.02 * patch.noise * self.out_gain;
        // 打点（x₀）はアグラフ側の端 x = 0 から測り、駒は反対側の端 x = L にある。
        // そこでのモード n の傾きは cos(nπ) = (−1)ⁿ 倍になる。この符号がないと、打撃が
        // 駒まで伝わる時間（C4 で約 1.7 ms）がなくなり、打鍵の瞬間に鋭い山が出る
        for k in 0..n_act {
            let w = TAU * f1 * (ratio_t[k] + ratio_e[k]).sqrt();
            let sign = if k % 2 == 0 { -1.0 } else { 1.0 };
            self.modes.w[k] = sign * p.mass * w * w / ((k + 1) as f32 * PI) * self.out_gain;
        }

        // --- 縦振動（ファントム部分音）---
        self.tension.configure_longitudinal(p, patch.tension_mod, limit, fs, self.out_gain);

        // --- ハンマー（§3.3-3）---
        // 弦ごとに打点が少しずれ（弦の高さやハンマーの面の傾き）、ハンマーには幅がある。
        // そのため、打点の節にあたる部分音も完全には消えない
        let width = HAMMER_WIDTH / p.length;
        for s in 0..n_str {
            let x0 = patch.strike_pos * (1.0 + STRIKE_SPREAD * hash_bipolar(self.note as u32, 16 + s as u32));
            for k in 0..n_act {
                let half = 0.5 * (k + 1) as f32 * PI * width;
                let sinc = if half > 1e-6 { half.sin() / half } else { 1.0 };
                self.phi[s][k] = dispersion::mode_shape(k + 1, x0) * sinc;
            }
        }
        if self.hammer.is_active() {
            let dt = 1.0 / fs;
            let m = p.modal_mass();
            for s in 0..n_str.min(self.hammer.strings()) {
                let mut g = 0.0;
                for k in 0..n_act {
                    let (pr, pi) = self.modes.pole(s, k);
                    let omega = pi.atan2(pr); // rad/sample
                    let r = (pr * pr + pi * pi).sqrt();
                    // 力のインパルスを半サンプルの位置に入れる: φ·dt/(mω)·√r·e^{iω/2}
                    let mag = self.phi[s][k] * dt / (m * omega * fs) * r.sqrt();
                    let (sn, cs) = (0.5 * omega).sin_cos();
                    self.beta_re[k][s] = mag * cs;
                    self.beta_im[k][s] = mag * sn;
                    g += self.phi[s][k] * self.beta_im[k][s];
                }
                self.hammer_compliance[s] = g;
            }
        }
    }

    /// 打点での弦 s の変位
    fn string_displacement(&self, s: usize) -> f32 {
        let zi = &self.modes.zi[s][..self.modes.n_active];
        zi.iter().zip(&self.phi[s]).map(|(z, p)| z * p).sum()
    }

    /// 1 ブロックぶん合成する。`bridge` に駒の力（弦の音）、`body` に響板へ直接入る音を足す。
    pub fn render(&mut self, bridge: &mut [f32], body: &mut [f32]) {
        let mut peak = 0.0f32;
        let n_str = self.n_strings;
        let n_act = self.modes.n_active;
        for (out, body_out) in bridge.iter_mut().zip(body.iter_mut()) {
            let mut y = self.modes.step();

            // ハンマー: 自由に進めた弦の位置に対して接触力を陰的に解く
            if self.hammer.is_active() {
                let mut force_sum = 0.0;
                for s in 0..n_str.min(self.hammer.strings()) {
                    let y_free = self.string_displacement(s);
                    let f = self.hammer.contact(s, y_free, self.hammer_compliance[s]);
                    if f > 0.0 {
                        for k in 0..n_act {
                            self.modes.zr[s][k] += self.beta_re[k][s] * f;
                            self.modes.zi[s][k] += self.beta_im[k][s] * f;
                        }
                        if self.pol_excite > 0.0 {
                            let fh = f * self.pol_excite;
                            let h = n_str + s;
                            for k in 0..n_act {
                                self.modes.zr[h][k] += self.beta_re[k][s] * fh;
                                self.modes.zi[h][k] += self.beta_im[k][s] * fh;
                            }
                        }
                        force_sum += f;
                    }
                }
                self.hammer.advance();
                *body_out += force_sum * self.knock_gain;
            }

            y += self.tension.phantom(&self.modes, n_str);

            peak = peak.max(y.abs());
            *out += y;
            *body_out += self.thump.sample() + self.damper_noise.sample() + self.release_knock.sample();
        }
        self.peak = peak;

        // 発音の終了判定
        let threshold = if self.damped { 1e-4 } else { 1e-6 };
        let noise_done = self.thump.is_done() && self.damper_noise.is_done() && self.release_knock.is_done();
        if peak < threshold && !self.hammer.is_active() && noise_done {
            self.quiet_blocks += 1;
            if self.quiet_blocks > 8 {
                self.kill();
            }
        } else {
            self.quiet_blocks = 0;
        }
    }
}

impl Default for Voice {
    fn default() -> Self {
        Self::new()
    }
}

/// ベロシティ 0…1 → ハンマー速度 [m/s]（0.3 … 6 m/s）
pub fn hammer_velocity(velocity: f32) -> f32 {
    0.3 * (20f32.ln() * velocity.clamp(0.0, 1.0)).exp()
}

/// 剛体側では高次モードほど駒に大きな力をかけるので音量が上がる。その分を戻す
/// （弦の領域 B ≲ 1e-2 では 1、棒の領域でおよそ 1/2.1）
fn stiffness_compensation(log_b: f32) -> f32 {
    let x = ((log_b + 2.0) / 3.0).clamp(0.0, 1.0);
    let smooth = x * x * (3.0 - 2.0 * x);
    1.0 / (1.0 + 1.1 * smooth)
}

/// 音域ごとの音量の補正。実録音（Steinway B、mf）の C2 / C4 / C6 の音量差に合わせた。
/// 放射効率（響板）で低音の基音が弱まるぶんと、高音の短い接触で失われるぶんを戻す
fn register_gain(note: u8) -> f32 {
    let st = note as f32 - 60.0;
    let db = if st < 0.0 { 0.4 * (-st).min(24.0) } else { 0.1 * st };
    10f32.powf(db / 20.0)
}

/// Body（響板サイズ）0…1 → 周波数の倍率（大きいほど低い）
pub fn body_size_scale(size: f32) -> f32 {
    2f32.powf((0.5 - size) * 1.5)
}
