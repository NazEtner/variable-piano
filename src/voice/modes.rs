//! 駒で結合した減衰複素位相子の束（docs/DESIGN.md §2, §3.3-1, §3.3-5）。
//!
//! オシレータ j（= 弦 × 偏波）のモード n は
//!
//! ```text
//! S_n      = Σ_j u_j z_{j,n}                    （駒にかかる力の和）
//! z_{j,n} ← p_{j,n} z_{j,n} − u_j · Y_n · S_n   （p = r e^{iω}）
//! ```
//!
//! と更新する。Y_n は駒のアドミタンス（実部 ≥ 0）。弦がそろって動く対称モードだけが
//! 駒へエネルギーを逃がすので、うなりと二段減衰（prompt sound / aftersound）が出る。
//! 配列は SoA（オシレータごとにモード方向へ連続）なので、内側のループは自動ベクトル化される。

pub const MAX_MODES: usize = 96;
pub const MAX_STRINGS: usize = 3;
/// 弦 × 2 偏波。垂直偏波が 0..n_str、水平偏波が n_str..2·n_str に並ぶ
pub const MAX_OSC: usize = MAX_STRINGS * 2;

pub struct ModeBank {
    pub zr: [[f32; MAX_MODES]; MAX_OSC],
    pub zi: [[f32; MAX_MODES]; MAX_OSC],
    pr: [[f32; MAX_MODES]; MAX_OSC],
    pi: [[f32; MAX_MODES]; MAX_OSC],
    /// 現在の ω [rad/sample]（0 = 未設定）
    omega: [[f32; MAX_MODES]; MAX_OSC],
    /// オシレータが駒に伝える力の割合
    pub u: [f32; MAX_OSC],
    /// 1 サンプルあたりの駒結合 Y_n
    yr: [f32; MAX_MODES],
    yi: [f32; MAX_MODES],
    /// 出力（駒の力）への重み
    pub w: [f32; MAX_MODES],
    sr: [f32; MAX_MODES],
    si: [f32; MAX_MODES],
    pub n_active: usize,
    pub n_osc: usize,
}

impl ModeBank {
    pub fn new() -> Self {
        Self {
            zr: [[0.0; MAX_MODES]; MAX_OSC],
            zi: [[0.0; MAX_MODES]; MAX_OSC],
            pr: [[0.0; MAX_MODES]; MAX_OSC],
            pi: [[0.0; MAX_MODES]; MAX_OSC],
            omega: [[0.0; MAX_MODES]; MAX_OSC],
            u: [1.0; MAX_OSC],
            yr: [0.0; MAX_MODES],
            yi: [0.0; MAX_MODES],
            w: [0.0; MAX_MODES],
            sr: [0.0; MAX_MODES],
            si: [0.0; MAX_MODES],
            n_active: 0,
            n_osc: 0,
        }
    }

    /// 全モードの状態を `r` 倍する（弦の振幅をそろって変える）
    pub fn scale(&mut self, r: f32) {
        for j in 0..MAX_OSC {
            for z in self.zr[j].iter_mut().chain(self.zi[j].iter_mut()) {
                *z *= r;
            }
        }
    }

    pub fn clear(&mut self) {
        for j in 0..MAX_OSC {
            self.zr[j].fill(0.0);
            self.zi[j].fill(0.0);
        }
    }

    /// オシレータ `from` 以降の状態を消す（弦の本数・偏波の構成が変わったとき）
    pub fn clear_osc_from(&mut self, from: usize) {
        for j in from..MAX_OSC {
            self.zr[j].fill(0.0);
            self.zi[j].fill(0.0);
        }
    }

    /// 有効なモード数・オシレータ数を設定する。範囲外になった状態は消す（ナイキスト超えのミュート）。
    pub fn set_active(&mut self, n_active: usize, n_osc: usize) {
        if n_active < self.n_active {
            for j in 0..MAX_OSC {
                self.zr[j][n_active..].fill(0.0);
                self.zi[j][n_active..].fill(0.0);
            }
        }
        if n_osc < self.n_osc {
            self.clear_osc_from(n_osc);
        }
        self.n_active = n_active;
        self.n_osc = n_osc;
    }

    /// 出力への寄与が `threshold` を超えている最も高いモードの番号 + 1。
    /// 高次モードほど速く減衰するので、これより上は計算を省ける
    /// （モード間でエネルギーは移らないので、一度消えたモードは打ち直すまで鳴らない）。
    pub fn live_modes(&self, threshold: f32) -> usize {
        let thr2 = threshold * threshold;
        for k in (0..self.n_active).rev() {
            let mut e = 0.0;
            for j in 0..self.n_osc {
                e += self.zr[j][k] * self.zr[j][k] + self.zi[j][k] * self.zi[j][k];
            }
            if e * self.w[k] * self.w[k] > thr2 {
                return k + 1;
            }
        }
        0
    }

    /// ω [rad/sample], r（1 サンプルの減衰）
    ///
    /// 鳴っている最中に周波数が変わったら（Stiffness の操作や張力変調）、
    /// モードのエネルギー ½mω²|z|² が変わらないように振幅を ω_old/ω_new 倍する。
    /// そうしないと、剛体側へ動かしたときに高次モードの駒への力（∝ ω²）が急に膨らむ。
    #[inline]
    pub fn set_mode(&mut self, osc: usize, k: usize, omega: f32, r: f32) {
        let old = self.omega[osc][k];
        if old > 0.0 && old != omega {
            let g = old / omega;
            self.zr[osc][k] *= g;
            self.zi[osc][k] *= g;
        }
        self.omega[osc][k] = omega;
        let (s, c) = omega.sin_cos();
        self.pr[osc][k] = r * c;
        self.pi[osc][k] = r * s;
    }

    #[inline]
    pub fn pole(&self, osc: usize, k: usize) -> (f32, f32) {
        (self.pr[osc][k], self.pi[osc][k])
    }

    #[inline]
    pub fn set_coupling(&mut self, k: usize, yr: f32, yi: f32) {
        self.yr[k] = yr;
        self.yi[k] = yi;
    }

    /// 1 サンプル進め、駒にかかる力（出力）を返す。
    #[inline]
    pub fn step(&mut self) -> f32 {
        let n = self.n_active;
        if n == 0 {
            return 0.0;
        }
        let sr = &mut self.sr[..n];
        let si = &mut self.si[..n];
        sr.fill(0.0);
        si.fill(0.0);
        for j in 0..self.n_osc {
            let u = self.u[j];
            for k in 0..n {
                sr[k] += u * self.zr[j][k];
                si[k] += u * self.zi[j][k];
            }
        }

        let mut out = 0.0;
        let w = &self.w[..n];
        for k in 0..n {
            out += w[k] * si[k];
        }

        // YS = Y · S（S の配列を上書きして使い回す）
        let yr = &self.yr[..n];
        let yi = &self.yi[..n];
        for k in 0..n {
            let (a, b) = (sr[k], si[k]);
            sr[k] = yr[k] * a - yi[k] * b;
            si[k] = yr[k] * b + yi[k] * a;
        }

        for j in 0..self.n_osc {
            let u = self.u[j];
            let zr = &mut self.zr[j][..n];
            let zi = &mut self.zi[j][..n];
            let pr = &self.pr[j][..n];
            let pi = &self.pi[j][..n];
            for k in 0..n {
                let (a, b) = (zr[k], zi[k]);
                zr[k] = pr[k] * a - pi[k] * b - u * sr[k];
                zi[k] = pr[k] * b + pi[k] * a - u * si[k];
            }
        }
        out
    }
}

impl Default for ModeBank {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bank(n_osc: usize, coupling: f32) -> ModeBank {
        let mut m = ModeBank::new();
        m.set_active(1, n_osc);
        for j in 0..n_osc {
            m.set_mode(j, 0, 0.05 + 0.0001 * j as f32, 0.99999);
        }
        m.w[0] = 1.0;
        m.set_coupling(0, coupling, 0.0);
        m
    }

    #[test]
    fn coupling_only_damps() {
        // 結合しても発散しない
        let mut m = bank(6, 0.01);
        for j in 0..6 {
            m.zr[j][0] = 1.0;
        }
        for _ in 0..100_000 {
            m.step();
        }
        for j in 0..6 {
            assert!(m.zr[j][0].abs() <= 1.0 && m.zi[j][0].abs() <= 1.0);
        }
    }

    #[test]
    fn symmetric_mode_decays_faster() {
        // 同相（対称）に揺らしたほうが逆相より速く減衰する = 二段減衰の素
        let energy = |m: &ModeBank| m.zr[0][0].powi(2) + m.zi[0][0].powi(2);
        let mut sym = bank(2, 0.001);
        sym.zr[0][0] = 1.0;
        sym.zr[1][0] = 1.0;
        let mut anti = bank(2, 0.001);
        anti.zr[0][0] = 1.0;
        anti.zr[1][0] = -1.0;
        for _ in 0..2000 {
            sym.step();
            anti.step();
        }
        assert!(energy(&sym) < energy(&anti) * 0.5);
    }
}
