//! 減衰（docs/DESIGN.md §2「減衰」）。
//!
//! ```text
//! σ_n = 6.91 / T60₁ + HFdamp · 30 · (f_n / 5 kHz)²  (+ ダンパー)
//! r_n = exp(−σ_n / fs)
//! ```

/// T60 [s] → 振幅の減衰率 σ [1/s]（60 dB = ln(1000) ≈ 6.91）
#[inline]
pub fn sigma_from_t60(t60: f32) -> f32 {
    6.907_755 / t60.max(1e-4)
}

/// 鍵盤位置でスケールした基音の T60。`decay` は C4 での値。
pub fn fundamental_t60(decay: f32, f1: f32) -> f32 {
    (decay * (261.6 / f1).powf(0.5)).clamp(0.2, 90.0)
}

/// モード固有の損失率 σ_n（ダンパー・駒への損失を除く）
#[inline]
pub fn mode_sigma(sigma1: f32, hf_damp: f32, f_n: f32) -> f32 {
    let x = f_n * (1.0 / 5000.0);
    sigma1 + hf_damp * 30.0 * x * x
}
