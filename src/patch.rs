//! DSP が読むパラメータのスナップショット（プラグインの枠組みから切り離した素の値）。

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    /// C4 での log₁₀ B（−6 … +3）
    pub log_b: f32,
    /// 鍵盤位置による B の変化を、実際のピアノに対してどれだけ付けるか（0 = 全鍵同じ B）
    pub stiffness_tracking: f32,
    /// 端条件 0（ピン）… 1（固定）
    pub clamp: f32,
    /// 打点 x₀/L（0.02 … 0.5）
    pub strike_pos: f32,
    /// フェルトの硬さ 0 … 1
    pub hardness: f32,
    /// ハンマー質量の倍率
    pub hammer_mass: f32,
    /// C4 での基音の T60 [s]
    pub decay: f32,
    /// 周波数依存損失の係数
    pub hf_damp: f32,
    /// ダンパーの T60 [s]
    pub release: f32,
    /// 1 鍵あたりの弦の本数（1 … 3）
    pub unison: usize,
    /// 弦どうしのずれ [cent]
    pub detune_cents: f32,
    /// 駒の結合 0 … 1
    pub bridge_coupling: f32,
    /// 水平偏波の量 0 … 1
    pub polarization: f32,
    /// 張力変調 0 … 1（0.25 で実際の弦程度）
    pub tension_mod: f32,
    /// 響板サイズ 0 … 1
    pub body_size: f32,
    /// 響板を通した音の割合 0 … 1
    pub body_mix: f32,
    /// 共鳴弦 0 … 1
    pub resonance: f32,
    /// 打鍵音・ダンパー音 0 … 1
    pub noise: f32,
    /// 出力ゲイン（線形）
    pub gain: f32,
}

impl Patch {
    /// 鍵 `note` の log₁₀ B
    pub fn log_b_for(&self, note: u8) -> f32 {
        self.log_b + self.stiffness_tracking * crate::physics::dispersion::key_log_b_offset(note)
    }
}

impl Default for Patch {
    fn default() -> Self {
        Self {
            log_b: -3.5,
            stiffness_tracking: 1.0,
            clamp: 0.0,
            strike_pos: 0.125,
            hardness: 0.5,
            hammer_mass: 1.0,
            decay: 20.0,
            hf_damp: 0.1,
            release: 0.15,
            unison: 3,
            detune_cents: 0.2,
            bridge_coupling: 0.25,
            polarization: 0.3,
            tension_mod: 0.25,
            body_size: 0.5,
            body_mix: 0.7,
            resonance: 0.3,
            noise: 0.3,
            gain: 1.0,
        }
    }
}
