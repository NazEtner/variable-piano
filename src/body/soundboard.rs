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
    /// 左右の重みの補正（`equalize` で一度だけ求める）
    eq_l: [f32; N_MODES],
    eq_r: [f32; N_MODES],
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
            eq_l: [1.0; N_MODES],
            eq_r: [1.0; N_MODES],
            fir_len,
            fir_l: vec![0.0; fir_len].into_boxed_slice(),
            fir_r: vec![0.0; fir_len].into_boxed_slice(),
            history: vec![0.0; fir_len * 2].into_boxed_slice(),
            pos: 0,
            radiation_l: [DcBlocker::default(); 2],
            radiation_r: [DcBlocker::default(); 2],
        };
        sb.configure(0.5);
        sb.equalize();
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
            self.wl[m] = amp * rng.bipolar().signum() * self.eq_l[m];
            self.wr[m] = amp * rng.bipolar().signum() * self.eq_r[m];
            // 白色入力に対する出力パワー（共振器 1/(1−r²)·(1−r)² ≈ (1−r)/2）
            let w2 = 0.5 * (self.wl[m] * self.wl[m] + self.wr[m] * self.wr[m]);
            power += w2 * (1.0 - r) * (1.0 - r) / (1.0 - r * r);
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

    /// 重なり合うモードが打ち消し合ってできる、1/3 オクターブ幅の山と谷をならす。
    ///
    /// モードの符号は乱数なので、隣どうしが重なる帯域では足し合ったり打ち消し合ったりして、
    /// 1/3 オクターブでならしても数 dB の山や谷が残る（種を変えると場所が変わり、曲の平均
    /// スペクトルでは帯域ごとに 5〜10 dB 違った）。全部の鍵が同じ響板を通るので、それがどの音にも
    /// 同じ色として付く。この種では 3.8 kHz あたりに 4〜5 dB の広い谷があり、曲の平均スペクトルで
    /// 3.15 kHz → 4 kHz が約 10 dB 落ちて（弦の音だけなら約 3 dB）、高域が崖のように聞こえた。
    ///
    /// 実際の応答（符号つきの和）を 1/3 オクターブでならし、補正前に打ち消し合いがなかった場合
    /// （パワーの和）をならしたものに近づくよう、各モードの重みを直す（3 回くり返すと ±1 dB ほどに
    /// 収まる）。1/3 オクターブより細かい凸凹（響板らしさ）は残る。
    /// モードの並びは響板サイズによらず（周波数が一様に縮むだけ）、補正は重みの倍率として持つので、
    /// ここで一度だけ求めればよい（`configure` は音声スレッドで呼ばれるので、そこでは計算しない）
    fn equalize(&mut self) {
        use num_complex::Complex32;
        const PER_OCT: usize = 96;
        const HALF_WIN: usize = PER_OCT / 6; // ±1/6 オクターブ = 1/3 オクターブ幅
        const F_LO: f32 = 60.0;
        let fs = self.fs;
        let f_top = (0.45 * fs).min(20_000.0);
        let n_grid = ((f_top / F_LO).log2() * PER_OCT as f32) as usize + 1;
        let grid_f = |k: usize| F_LO * 2f32.powf(k as f32 / PER_OCT as f32);
        let smooth = |v: &[f64]| -> Vec<f64> {
            let mut acc = vec![0.0f64; v.len() + 1];
            for (k, x) in v.iter().enumerate() {
                acc[k + 1] = acc[k] + x;
            }
            (0..v.len())
                .map(|k| {
                    let (a, b) = (k.saturating_sub(HALF_WIN), (k + HALF_WIN + 1).min(v.len()));
                    (acc[b] - acc[a]) / (b - a) as f64
                })
                .collect()
        };
        // 目標: 補正前の重みで、打ち消し合いがない場合の応答（重みを変えると、符号つきの和も
        // パワーの和も同じだけ変わるので、両者の比ではなく、この決まった目標に合わせる）
        let mut target: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        for _ in 0..3 {
            for side in 0..2 {
                let w = if side == 0 { self.wl } else { self.wr };
                // 各周波数での、符号つきの和のパワーと、パワーの和
                let mut coh = vec![0.0f64; n_grid];
                let mut inc = vec![0.0f64; n_grid];
                for (k, (c, i)) in coh.iter_mut().zip(inc.iter_mut()).enumerate() {
                    let (sn, cs) = (-TAU * grid_f(k) / fs).sin_cos();
                    let q = Complex32::new(cs, sn);
                    let mut sum = Complex32::new(0.0, 0.0);
                    let mut pow = 0.0f32;
                    for m in 0..N_MODES {
                        let p = Complex32::new(self.pr[m], self.pi[m]);
                        // 複素共振器の虚部の伝達関数: b·r·sinθ·q / ((1 − p q)(1 − p̄ q))
                        let h = q * (self.input[m] * self.pi[m] * w[m]) / ((1.0 - p * q) * (1.0 - p.conj() * q));
                        sum += h;
                        pow += h.norm_sqr();
                    }
                    *c = sum.norm_sqr() as f64;
                    *i = pow as f64;
                }
                let coh = smooth(&coh);
                if target[side].is_empty() {
                    target[side] = smooth(&inc);
                }
                let inc = &target[side];
                let eq = if side == 0 { &mut self.eq_l } else { &mut self.eq_r };
                for m in 0..N_MODES {
                    let f = self.pi[m].atan2(self.pr[m]) * fs / TAU;
                    let k = (((f / F_LO).max(1.0).log2() * PER_OCT as f32).round() as usize).min(n_grid - 1);
                    let g = (inc[k] / coh[k].max(1e-30)).sqrt() as f32;
                    eq[m] *= g.clamp(0.5, 2.0);
                }
            }
            // 直した重みで作り直す
            let size = self.size;
            self.size = f32::NAN;
            self.configure(size);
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
