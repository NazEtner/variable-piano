//! ハンマーと弦のサンプル単位の相互作用（docs/DESIGN.md §3.3-3）。
//!
//! フェルトの力 F = K·max(δ, 0)^p、ハンマーの運動 m_h·δ̈ = −F。
//! 硬いフェルトでは陽解法が発散するので、1 サンプル後の弦とハンマーの位置を
//!
//! ```text
//! δ = δ_free − C·F,   C = dt²/m_h + G   （G は打点のコンプライアンス）
//! ```
//!
//! と F の 1 次式で書き、F = K·(δ_free − C·F)^p を毎サンプル陰的に解く。
//! 左辺 − 右辺は F について単調増加かつ凹なので、F = 0 から始めた Newton 法は
//! 根を越えずに単調に収束する。
//!
//! フェルトは粘弾性体で、速く押し込むほど硬い（Stulov / Boutillon のヒステリシスモデル）:
//!
//! ```text
//! F = K·(δ^p + α·d(δ^p)/dt)
//! ```
//!
//! そのため強打ほど力の立ち上がりが鋭くなり、高い倍音が増える。押し戻されるときは力が小さく、
//! エネルギーの一部がフェルトで失われる。
//!
//! 複数弦は、弦ごとに独立した剛体のハンマーが当たるものとして解く（質量の分け方は呼び出し側）。

use super::modes::MAX_STRINGS;

/// 接触を打ち切る最大時間 [s]
const MAX_CONTACT_TIME: f64 = 0.03;
/// ハンマーがこれだけ離れて遠ざかっていれば終了 [m]
const RELEASE_GAP: f64 = 1.5e-3;

#[derive(Default)]
pub struct Hammer {
    active: bool,
    n: usize,
    /// ハンマー位置・速度（弦に向かう向きが +）
    y: [f64; MAX_STRINGS],
    v: [f64; MAX_STRINGS],
    /// 直近の弦の打点変位（接触力を入れた後）
    string_y: [f64; MAX_STRINGS],
    mass: f64,
    k: f64,
    p: f64,
    /// ヒステリシスの時定数 α [s] を dt で割ったもの
    a: f64,
    /// 前のサンプルの圧縮量^p（接触していなければ 0）
    compression_p: [f64; MAX_STRINGS],
    dt: f64,
    t: u32,
    max_t: u32,
}

impl Hammer {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn stop(&mut self) {
        self.active = false;
    }

    /// 弦 s に、現在の弦の位置 `string_y` から速度 `v0` で当たり始める
    pub fn start(&mut self, s: usize, string_y: f32, v0: f32) {
        self.active = true;
        self.t = 0;
        self.y[s] = string_y as f64;
        self.v[s] = v0 as f64;
        self.string_y[s] = string_y as f64;
        self.compression_p[s] = 0.0;
    }

    pub fn configure(&mut self, n: usize, mass_per_string: f32, k: f32, p: f32, alpha: f32, fs: f32) {
        self.n = n.min(MAX_STRINGS);
        self.mass = mass_per_string as f64;
        self.a = alpha as f64 * fs as f64;
        self.k = k as f64;
        self.p = p as f64;
        self.dt = 1.0 / fs as f64;
        self.max_t = (MAX_CONTACT_TIME * fs as f64) as u32;
    }

    pub fn strings(&self) -> usize {
        self.n
    }

    /// 弦 s との接触力 [N] を解き、ハンマーを 1 サンプル進める。
    ///
    /// `y_free`: 力を入れずに進めた弦の打点変位、`compliance`: 力 1 N で増える打点変位
    pub fn contact(&mut self, s: usize, y_free: f32, compliance: f32) -> f32 {
        let dt = self.dt;
        let y_free = y_free as f64;
        let c = dt * dt / self.mass + compliance as f64;
        let delta_free = self.y[s] + self.v[s] * dt - y_free;

        // F = K·[(1 + a)·δ^p − a·δ_prev^p]  （δ^p の時間微分を後退差分にしたもの）
        let (k, p, a) = (self.k, self.p, self.a);
        let memory = k * a * self.compression_p[s];
        let mut f = 0.0f64;
        if delta_free > 0.0 && k * (1.0 + a) * delta_free.powf(p) > memory {
            let k1 = k * (1.0 + a);
            let f_max = delta_free / c;
            for _ in 0..16 {
                let d = (delta_free - c * f).max(0.0);
                let dp1 = d.powf(p - 1.0);
                let h = f - k1 * dp1 * d + memory;
                let dh = 1.0 + k1 * p * c * dp1;
                let step = h / dh;
                f = (f - step).clamp(0.0, f_max);
                if step.abs() <= 1e-9 * (1.0 + f) {
                    break;
                }
            }
        }

        self.compression_p[s] = (delta_free - c * f).max(0.0).powf(p);
        self.v[s] -= f / self.mass * dt;
        self.y[s] += self.v[s] * dt;
        self.string_y[s] = y_free + compliance as f64 * f;
        f as f32
    }

    /// 1 サンプル経過。十分に離れたら（または時間切れで）終了する。
    pub fn advance(&mut self) {
        if !self.active {
            return;
        }
        self.t += 1;
        let separated = (0..self.n).all(|s| self.v[s] < 0.0 && self.y[s] < self.string_y[s] - RELEASE_GAP);
        if separated || self.t > self.max_t {
            self.active = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hammer_bounces_off_a_wall() {
        // 動かない壁（コンプライアンス 0）に当てると跳ね返る
        let mut h = Hammer::default();
        h.configure(1, 3e-3, 4.5e9, 2.5, 0.0, 48_000.0);
        h.start(0, 0.0, 2.0);
        let mut max_f = 0.0f32;
        for _ in 0..2000 {
            let f = h.contact(0, 0.0, 0.0);
            max_f = max_f.max(f);
            h.advance();
            if !h.is_active() {
                break;
            }
        }
        assert!(max_f > 1.0 && max_f.is_finite());
        assert!(h.v[0] < 0.0, "hammer should bounce back");
        // 陰解法は少しエネルギーを失う（数十サンプルしかない剛壁への衝突で 2 割弱。
        // 実際のフェルトもヒステリシスで同程度失うので許容する）。増えることはない
        assert!(h.v[0].abs() > 1.5 && h.v[0].abs() <= 2.0, "v = {}", h.v[0]);
    }
}
