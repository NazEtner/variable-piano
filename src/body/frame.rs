//! 枠・アクション・筐体の共振（打鍵音の「コッ」、docs/DESIGN.md §6）。
//!
//! ハンマーの衝撃（の反作用）はアクションと枠を伝わり、鍵・棚板・支柱・フレーム・筐体を鳴らす。
//! 衝撃の力をそのまま響板に入れると、響板の高域のモードは速く減衰する（弦の音色に合わせてある）ので、
//! 打鍵音の高い成分が数 ms で消え、「チッ」という一瞬の音になる。実録音の打鍵音は 1.5〜4 kHz が
//! 15 ms ほど同じ大きさで続き、そのあと約 120 ms かけて減る（「コッ」）。
//!
//! 共振は少ないと、どれも鋭い山になり（スペクトルの起伏が実録音の倍）、音程のある「カン」になる。
//! 板の共振は周波数によらずほぼ一定の間隔で並ぶので、ここでも等間隔（約 16 Hz）に並べ、
//! 隣どうしの帯域が重なり合うようにする。数が多いので響板と同じく全ボイスで共有する。
//!
//! 衝撃が入る場所は鍵によって違う。鍵盤の低音側・中央・高音側に入力点を置き、鍵の位置で配分する。
//! 入力点ごとにモードの重み（その点でのモード形）が違うので、打鍵音の色は音域で滑らかに変わる。
//!
//! 出力は響板の枠からの入力点に入れる。響板がこの響きを少し溜め込むので、実録音のように
//! 高い成分が打鍵から 15 ms ほど平らに続いてから減る（響板を通さずに出すと、打った直後から
//! 一本調子に減り、スペクトルの起伏も実録音の倍近くになった）。ただし響板の中低域のモードは長く
//! 鳴るので、そこに入れると 30〜60 ms 遅れて低い成分が膨らむ。そのため共振は 700 Hz より上に置き、
//! 低い「ゴン」は衝撃の直接の分と棚板の音に任せる。

use std::f32::consts::TAU;

use crate::physics::damping::sigma_from_t60;
use crate::util::rng::Rng;

pub const N_MODES: usize = 256;
/// 入力点の数（鍵盤の低音側・中央・高音側）
pub const N_DRIVES: usize = 3;
const F_LO: f32 = 700.0;
const F_HI: f32 = 4800.0;
/// 共振の長さ [s]。周波数によらずほぼ同じ（低いほど長くすると、実録音より低い「ボン」が長く、
/// 高い「コッ」が短くなった）
const T60: f32 = 0.12;

pub struct FrameBody {
    pr: [f32; N_MODES],
    pi: [f32; N_MODES],
    zr: [f32; N_MODES],
    zi: [f32; N_MODES],
    /// 入力点ごとのモードの重み（その点でのモード形 × 1 サンプルあたりの力の換算）
    w: [[f32; N_MODES]; N_DRIVES],
    /// 発音していない間は計算を省く
    active: bool,
}

impl FrameBody {
    pub fn new(fs: f32) -> Self {
        let mut b = Self {
            pr: [0.0; N_MODES],
            pi: [0.0; N_MODES],
            zr: [0.0; N_MODES],
            zi: [0.0; N_MODES],
            w: [[0.0; N_MODES]; N_DRIVES],
            active: false,
        };
        // 乱数の種は固定（いつも同じ楽器）
        let mut rng = Rng::new(0x6a3d_f00d);
        let step = (F_HI - F_LO) / N_MODES as f32;
        // 1 サンプルあたりの力として入れるので、fs が高いほど 1 サンプルの重みを小さく
        let rate = 48_000.0 / fs;
        // モードの数で割って、全体の大きさが数によらないようにする
        let norm = rate / (N_MODES as f32).sqrt();
        for m in 0..N_MODES {
            let f = (F_LO + (m as f32 + 0.5 + 0.45 * rng.bipolar()) * step).min(0.45 * fs);
            let t60 = T60 * (1.0 + 0.3 * rng.bipolar());
            let r = (-sigma_from_t60(t60) / fs).exp();
            let (s, c) = (TAU * f / fs).sin_cos();
            b.pr[m] = r * c;
            b.pi[m] = r * s;
            // 2 kHz より上は弱める（平らだと、実録音の C6 より 2〜4 kHz が 9 dB 多かった）
            let tilt = 1.0 / (1.0 + (f / 2200.0).powi(4)).sqrt();
            for d in 0..N_DRIVES {
                // 入力点でのモード形: 大きさも符号もモードごとにばらばら
                b.w[d][m] = rng.bipolar() * norm * tilt;
            }
        }
        b
    }

    pub fn reset(&mut self) {
        self.zr.fill(0.0);
        self.zi.fill(0.0);
        self.active = false;
    }

    /// 鍵 `note` の衝撃を各入力点にどう配るか（隣の入力点との間を直線でつなぐ）
    pub fn drive_weights(note: u8) -> [f32; N_DRIVES] {
        let x = ((note as f32 - 21.0) / 87.0).clamp(0.0, 1.0) * (N_DRIVES - 1) as f32;
        let mut w = [0.0; N_DRIVES];
        for (d, wd) in w.iter_mut().enumerate() {
            *wd = (1.0 - (x - d as f32).abs()).max(0.0);
        }
        w
    }

    /// `input[d]`: 入力点 d への衝撃の力。共振の出力を `out` に足す。
    pub fn render(&mut self, input: &[[f32; crate::engine::BLOCK]; N_DRIVES], out: &mut [f32]) {
        let n = out.len();
        let any_input = input.iter().any(|x| x[..n].iter().any(|v| *v != 0.0));
        if !self.active && !any_input {
            return;
        }
        for i in 0..n {
            let (x0, x1, x2) = (input[0][i], input[1][i], input[2][i]);
            let mut y = 0.0;
            for m in 0..N_MODES {
                let (a, b) = (self.zr[m], self.zi[m]);
                let x = self.w[0][m] * x0 + self.w[1][m] * x1 + self.w[2][m] * x2;
                self.zr[m] = self.pr[m] * a - self.pi[m] * b + x;
                self.zi[m] = self.pr[m] * b + self.pi[m] * a;
                y += self.zi[m];
            }
            out[i] += y;
        }
        if !any_input {
            let e: f32 = self.zr.iter().zip(&self.zi).map(|(a, b)| a * a + b * b).sum();
            if e < 1e-14 {
                self.reset();
            }
        } else {
            self.active = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_then_stops() {
        let fs = 48_000.0;
        let mut f = FrameBody::new(fs);
        let mut input = [[0.0f32; crate::engine::BLOCK]; N_DRIVES];
        input[1][0] = 1.0;
        let mut out = [0.0f32; crate::engine::BLOCK];
        f.render(&input, &mut out);
        assert!(out.iter().any(|v| *v != 0.0));
        input[1][0] = 0.0;
        let mut last = 0.0;
        for _ in 0..(fs as usize / crate::engine::BLOCK) {
            let mut out = [0.0f32; crate::engine::BLOCK];
            f.render(&input, &mut out);
            last = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        }
        assert!(last < 1e-6, "still ringing after 1 s: {last}");
    }

    #[test]
    fn drive_weights_cross_fade() {
        assert_eq!(FrameBody::drive_weights(21), [1.0, 0.0, 0.0]);
        assert_eq!(FrameBody::drive_weights(108), [0.0, 0.0, 1.0]);
        let w = FrameBody::drive_weights(64);
        assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }
}
