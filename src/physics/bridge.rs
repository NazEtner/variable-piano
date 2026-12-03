//! 駒のアドミタンス（docs/DESIGN.md §3.3-1）。
//!
//! 駒を「少数の共振モード + 抵抗」で近似する。弦の特性インピーダンスで正規化した
//! 無次元アドミタンス ŷ(ω) を返す。各項の実部は常に非負（受動的）なので、
//! これを結合に使っても系は発散しない。

use num_complex::Complex32;

/// (周波数 Hz, Q, 実部の山の高さ)
const BRIDGE_MODES: [(f32, f32, f32); 6] = [
    (110.0, 8.0, 1.2),
    (230.0, 10.0, 1.0),
    (420.0, 12.0, 0.8),
    (750.0, 12.0, 0.7),
    (1400.0, 10.0, 0.5),
    (2600.0, 8.0, 0.35),
];
const BRIDGE_RESISTANCE: f32 = 0.45;

/// 正規化した駒アドミタンス ŷ(f)。`size_scale` は響板サイズによる周波数の倍率。
pub fn admittance(f: f32, size_scale: f32) -> Complex32 {
    let mut y = Complex32::new(BRIDGE_RESISTANCE, 0.0);
    for &(fm, q, a) in &BRIDGE_MODES {
        let fm = fm * size_scale;
        // a · (i f fm/Q) / (fm² − f² + i f fm/Q) : f = fm で実数 a
        let c = f * fm / q;
        let den = Complex32::new(fm * fm - f * f, c);
        y += Complex32::new(0.0, a * c) / den;
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passive() {
        let mut f = 20.0;
        while f < 20_000.0 {
            assert!(admittance(f, 1.0).re > 0.0);
            f *= 1.1;
        }
    }
}
