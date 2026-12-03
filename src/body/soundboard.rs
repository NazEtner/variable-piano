//! 響板・筐体（docs/DESIGN.md §3.3-2）。
//!
//! 弦と響板はどちらも線形なので、計算順序を入れ替えても結果は同じ。
//! ここでは響板を全ボイス共通のフィルタとして、駒の力の総和に 1 回だけかける
//! （ボイスごとに励振信号へ畳み込む commuted synthesis と等価で、ボイス数に依らず安い）。
//! ハンマーが非線形（§3.3-3）でも、響板が線形である限りこの入れ替えは成り立つ。
//!
//! 響板の応答 = 密な減衰モード列 + 短い帯域ノイズ（初期の拡散成分）。
//! 左右で異なる「マイク位置」の重みを使うので、ここで自然なステレオになる。
//!
//! 打鍵音（ハンマーの反作用、鍵が棚板に当たる音など）はアクションと枠を伝わって入るので、
//! 駒とは別の入力点として、モードごとに別の重みで入れる。同じ点に入れると、ハンマーの反作用と
//! 弦が駒を押す力は符号が逆なので、打鍵直後の低い成分が打ち消し合ってしまう
//! （高音の打鍵の「ゴン」が実録音より 15〜25 dB 小さかった）。

use std::f32::consts::{PI, TAU};

use crate::physics::damping::sigma_from_t60;
use crate::util::filters::{DcBlocker, OnePoleLp};
use crate::util::rng::Rng;

pub const N_MODES: usize = 384;
/// 初期の拡散成分（FIR）の長さ [s]。サンプルレートに依らず同じ時間だけ鳴るよう、タップ数は fs から決める
const FIR_SECONDS: f32 = PROTO_LEN as f32 / PROTO_FS;
/// 拡散成分の原型を作るサンプルレートと長さ
const PROTO_FS: f32 = 48_000.0;
const PROTO_LEN: usize = 512;
/// 響板が空気へ音を出す効率は低域で落ちる（板の寸法より波長が長いと前後で打ち消す）。
/// その折れ点 [Hz]（中くらいの響板で）
const RADIATION_CUTOFF: f32 = 120.0;
/// 初期の拡散成分の大きさ（モードの部分は 0.8）
const DIFFUSE_GAIN: f32 = 0.15;

pub struct Soundboard {
    fs: f32,
    size: f32,
    pr: [f32; N_MODES],
    pi: [f32; N_MODES],
    zr: [f32; N_MODES],
    zi: [f32; N_MODES],
    input: [f32; N_MODES],
    /// 枠からの入力点での重み（駒の入力点 `input` とはモードごとに違う）
    input_frame: [f32; N_MODES],
    wl: [f32; N_MODES],
    wr: [f32; N_MODES],
    /// FIR のタップ数
    fir_len: usize,
    fir_l: Box<[f32]>,
    fir_r: Box<[f32]>,
    /// 2 倍長のリングバッファ（どの位置からでも fir_len 個が連続して読める）
    history: Box<[f32]>,
    pos: usize,
    /// 低域の放射効率（1 次のハイパスを 2 段: 12 dB/oct）
    radiation_l: [DcBlocker; 2],
    radiation_r: [DcBlocker; 2],
}

impl Soundboard {
    pub fn new(fs: f32) -> Self {
        let fir_len = ((FIR_SECONDS * fs).round() as usize).max(1);
        let mut sb = Self {
            fs,
            size: f32::NAN,
            pr: [0.0; N_MODES],
            pi: [0.0; N_MODES],
            zr: [0.0; N_MODES],
            zi: [0.0; N_MODES],
            input: [0.0; N_MODES],
            input_frame: [0.0; N_MODES],
            wl: [0.0; N_MODES],
            wr: [0.0; N_MODES],
            fir_len,
            fir_l: vec![0.0; fir_len].into_boxed_slice(),
            fir_r: vec![0.0; fir_len].into_boxed_slice(),
            history: vec![0.0; fir_len * 2].into_boxed_slice(),
            pos: 0,
            radiation_l: [DcBlocker::default(); 2],
            radiation_r: [DcBlocker::default(); 2],
        };
        sb.configure(0.5);
        sb
    }

    pub fn reset(&mut self) {
        self.zr.fill(0.0);
        self.zi.fill(0.0);
        self.history.fill(0.0);
        for f in self.radiation_l.iter_mut().chain(&mut self.radiation_r) {
            f.reset();
        }
    }

    /// 響板サイズ 0…1 から応答を作り直す（値が変わったときだけ）。
    /// 乱数の種は固定なので、同じサイズなら常に同じ響板になる。
    pub fn configure(&mut self, size: f32) {
        if (size - self.size).abs() < 1e-3 {
            return;
        }
        self.size = size;
        let fs = self.fs;
        let scale = crate::voice::body_size_scale(size);
        // 大きい板ほど長く鳴る。全体の 2.5 倍は実録音に合わせた値: 短いと打鍵直後に部分音の間を
        // 埋める響き（実録音では 0.2〜0.3 s 続く）が出ず、弦の音だけを直接拾ったような音になる
        let t60_scale = (0.6 + 0.8 * size) * 2.5;
        let mut rng = Rng::new(0x5eed_b0a2);
        for f in self.radiation_l.iter_mut().chain(&mut self.radiation_r) {
            f.set_cutoff(RADIATION_CUTOFF * scale, fs);
        }

        let (f_lo, f_hi) = (70.0 * scale, 7000.0 * scale);
        let mut power = 0.0;
        for m in 0..N_MODES {
            let x = (m as f32 + 0.5 + 0.4 * rng.bipolar()) / N_MODES as f32;
            let f = (f_lo * (f_hi / f_lo).powf(x)).min(0.45 * fs);
            // 低域は Q 高め、高域は低め。隣のモードとの間隔（約 1.2%）より帯域幅を広くして、
            // 高域でモードが重なり合うようにする（隙間があると特定の倍音だけが削られる）
            let q = 30.0 - 18.0 * x + 4.0 * rng.bipolar();
            let sigma = PI * f / q;
            let t60 = 6.907_755 / sigma * t60_scale;
            let r = (-sigma_from_t60(t60) / fs).exp();
            let (s, c) = (TAU * f / fs).sin_cos();
            self.pr[m] = r * c;
            self.pi[m] = r * s;
            // 放射効率: 低域は弱く、200 Hz あたりから平ら、高域でゆるく落ちる
            let lo = (f / (200.0 * scale)).min(1.0);
            let hi = 1.0 / (1.0 + (f / (4000.0 * scale)).powi(2));
            let amp = lo * hi * (0.6 + 0.4 * rng.uniform());
            self.input[m] = 1.0 - r;
            self.wl[m] = amp * rng.bipolar().signum();
            self.wr[m] = amp * rng.bipolar().signum();
            // 白色入力に対する出力パワー（共振器 1/(1−r²)·(1−r)² ≈ (1−r)/2）
            power += amp * amp * (1.0 - r) * (1.0 - r) / (1.0 - r * r);
        }
        // モード列全体で、白色入力の利得をおおよそ 1 に。白色ノイズのパワーは帯域幅（fs）に
        // 比例するので、48 kHz のときの値に揃える（そうしないと fs で響板の音量が変わる）
        let rate = fs / 48_000.0;
        let norm = 0.8 / (power * rate).max(1e-12).sqrt();
        for m in 0..N_MODES {
            self.input[m] *= norm;
        }
        // 枠からの入力点: モード形の値は入力点で変わるので、大きさと符号をモードごとに振り直す
        // （平均のパワーは駒の入力点と同じ。上の乱数列を変えないよう別の種を使う）。
        // 初期の拡散成分（FIR）には入れない（駒の入力と同じ FIR を通すと、そこでまた打ち消し合う）
        let mut frame_rng = Rng::new(0x0f4a_3e11);
        for m in 0..N_MODES {
            let g = (2.0 * frame_rng.uniform()).sqrt() * frame_rng.bipolar().signum();
            self.input_frame[m] = self.input[m] * g;
        }

        // 初期の拡散成分: 指数減衰する帯域ノイズ。
        // ノイズの並びがサンプルレートで変わると周波数特性の凸凹も変わってしまうので、
        // 常に 48 kHz で原型を作り、それを fs に合わせて補間する（どの fs でも同じ響板になる）
        let tau = 0.006 * (0.5 + size);
        let mut lp_l = OnePoleLp::default();
        let mut lp_r = OnePoleLp::default();
        lp_l.set_cutoff(5000.0 * scale, PROTO_FS);
        lp_r.set_cutoff(5000.0 * scale, PROTO_FS);
        let mut proto_l = [0.0f32; PROTO_LEN];
        let mut proto_r = [0.0f32; PROTO_LEN];
        let mut el = 0.0;
        let mut er = 0.0;
        for i in 0..PROTO_LEN {
            let env = (-(i as f32) / (tau * PROTO_FS)).exp();
            proto_l[i] = lp_l.process(rng.bipolar()) * env;
            proto_r[i] = lp_r.process(rng.bipolar()) * env;
            el += proto_l[i] * proto_l[i];
            er += proto_r[i] * proto_r[i];
        }
        // 連続時間で同じインパルス応答 h(t) にするため、1 タップあたりの値は 48 kHz / fs 倍。
        // 短いノイズの周波数特性は 1/τ（約 170 Hz）ごとにばらつき、この種では 1.4〜2.9 kHz が
        // 平均より 8 dB ほど高かった。全部の鍵が同じ響板を通るので、どの音も鼻にかかった音色に
        // なっていた。モードの部分（ほぼ平ら）を主にし、この成分は小さく保つ
        let (gl, gr) = (DIFFUSE_GAIN / el.max(1e-12).sqrt() / rate, DIFFUSE_GAIN / er.max(1e-12).sqrt() / rate);
        let step = PROTO_FS / fs;
        for i in 0..self.fir_len {
            let t = i as f32 * step;
            let j = t as usize;
            let frac = t - j as f32;
            let at = |p: &[f32; PROTO_LEN], j: usize| p.get(j).copied().unwrap_or(0.0);
            self.fir_l[i] = gl * (at(&proto_l, j) + frac * (at(&proto_l, j + 1) - at(&proto_l, j)));
            self.fir_r[i] = gr * (at(&proto_r, j) + frac * (at(&proto_r, j + 1) - at(&proto_r, j)));
        }
    }

    /// `dry`: 弦の音（駒の力）、`input`: 駒から響板への入力（弦 + 共鳴弦）、`frame`: 枠からの入力（打鍵音など）。
    /// 出力 = gain · ((1 − mix)·dry + mix·響板)
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        dry: &[f32],
        input: &[f32],
        frame: &[f32],
        mix: f32,
        gain: f32,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let dry_gain = (1.0 - mix) * gain;
        let wet_gain = mix * gain;
        for i in 0..dry.len() {
            let (x, xf) = (input[i], frame[i]);

            let mut l = 0.0;
            let mut r = 0.0;
            for m in 0..N_MODES {
                let (a, b) = (self.zr[m], self.zi[m]);
                self.zr[m] = self.pr[m] * a - self.pi[m] * b + self.input[m] * x + self.input_frame[m] * xf;
                self.zi[m] = self.pr[m] * b + self.pi[m] * a;
                l += self.wl[m] * self.zi[m];
                r += self.wr[m] * self.zi[m];
            }

            let n = self.fir_len;
            self.pos = if self.pos == 0 { n - 1 } else { self.pos - 1 };
            self.history[self.pos] = x;
            self.history[self.pos + n] = x;
            let h = &self.history[self.pos..self.pos + n];
            for ((fl, fr), x) in self.fir_l.iter().zip(&self.fir_r).zip(h) {
                l += fl * x;
                r += fr * x;
            }

            // 弦の音も響板を通って空気に出るので、低域の放射効率は両方にかける
            let (mut l, mut r) = (dry_gain * dry[i] + wet_gain * l, dry_gain * dry[i] + wet_gain * r);
            for (fl, fr) in self.radiation_l.iter_mut().zip(&mut self.radiation_r) {
                l = fl.process(l);
                r = fr.process(r);
            }
            left[i] = l;
            right[i] = r;
        }
    }
}
