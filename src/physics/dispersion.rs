//! 硬い弦の分散関係（倍音の並び）。
//!
//! ```text
//! f_n / f₁ = √( (n² + B·k_n⁴) / (1 + B·k_1⁴) ),   k_n = n + 0.5·clamp
//! ```
//! 基音 f₁ を固定して正規化しているので、B を動かしても音高は変わらない。

/// 曲げ項の実効波数。clamp = 0 でピン支持、1 で固定端に近い系列。
#[inline]
pub fn bending_wavenumber(n: usize, clamp: f32) -> f32 {
    n as f32 + 0.5 * clamp
}

/// モード n の周波数比を「張力項」と「曲げ項」に分けて返す（どちらも f₁ 基準の 2 乗）。
///
/// 張力変調（§3.3-4）では張力項だけを補正するため、分けておく。
#[inline]
pub fn ratio_sq_terms(n: usize, b: f32, clamp: f32) -> (f32, f32) {
    let k1 = bending_wavenumber(1, clamp);
    let norm = 1.0 / (1.0 + b * k1.powi(4));
    let nf = n as f32;
    let kn = bending_wavenumber(n, clamp);
    (nf * nf * norm, b * kn.powi(4) * norm)
}

/// f_n / f₁
#[inline]
pub fn partial_ratio(n: usize, b: f32, clamp: f32) -> f32 {
    let (t, e) = ratio_sq_terms(n, b, clamp);
    (t + e).sqrt()
}

/// 実際のピアノで、鍵盤の位置によって B がどれだけ変わるか（C4 からの log₁₀ の差）。
///
/// 中音域から上は 2 オクターブで約 8 倍に増え、巻線の低音域では C4 より小さく、
/// 最低音域で再び大きくなる（Steinway の実測: C2 1.3e-4, C4 3.1e-4, C6 2.5e-3）。
pub fn key_log_b_offset(note: u8) -> f32 {
    let n = note as f32;
    if n >= 60.0 {
        0.0375 * (n - 60.0)
    } else if n >= 36.0 {
        0.016 * (n - 60.0)
    } else {
        -0.384 + 0.025 * (36.0 - n)
    }
}

/// 打点 x₀/L でのモード形 sin(nπx₀)
#[inline]
pub fn mode_shape(n: usize, x0: f32) -> f32 {
    (n as f32 * std::f32::consts::PI * x0).sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ideal_string_is_harmonic() {
        for n in 1..20 {
            assert!((partial_ratio(n, 0.0, 0.0) - n as f32).abs() < 1e-4);
        }
    }

    #[test]
    fn fundamental_is_fixed() {
        for &b in &[1e-6, 1e-3, 1.0, 1e3] {
            for &c in &[0.0, 0.5, 1.0] {
                assert!((partial_ratio(1, b, c) - 1.0).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn rigid_bar_tends_to_n_squared() {
        let b = 1e3;
        for n in 1..8 {
            let r = partial_ratio(n, b, 0.0);
            let expect = (n * n) as f32;
            assert!((r - expect).abs() / expect < 1e-2, "n={n} r={r}");
        }
    }

    #[test]
    fn key_tracking_matches_measured_piano() {
        let b = |n| 3.1e-4 * 10f32.powf(key_log_b_offset(n));
        assert!((b(36) / 1.3e-4 - 1.0).abs() < 0.1);
        assert!((b(84) / 2.5e-3 - 1.0).abs() < 0.1);
    }

    #[test]
    fn piano_stretch() {
        // B = 1e-4 で n = 10 は ~0.5% 伸びる
        let r = partial_ratio(10, 1e-4, 0.0);
        assert!(r > 10.0 && r < 10.1);
    }
}
