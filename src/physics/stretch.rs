//! ストレッチチューニング（Railsback カーブ）。
//!
//! 硬い弦の部分音は整数倍より高い（f_n = n f₁ √(1 + B n²)）。調律師はオクターブを
//! 「下の音の第 2m 部分音 = 上の音の第 m 部分音」でうならないように合わせるので、
//! 1 オクターブが 1200 cent より少し広くなり、高音は高く、低音は低く調律される。
//!
//! 鍵の高さ q でのオクターブの広がり [cent]:
//!
//! ```text
//! s(q) = 1200·log₂( f_2m / (2·f_m) ) = 600·log₂( (1 + 4B·m²) / (1 + B·m²) )
//! ```
//!
//! m は合わせる部分音の番号で、中音域より上は 1（2 : 1）、低音ほど大きい
//! （低音は基音が弱く、調律師は 4 : 2・6 : 3 などの高い部分音で聞く）。
//! A4 を 0 として s(q)/12 を半音ごとに積み上げたものが、鍵ごとのずれになる。
//! B は鍵ごとの値（Stiffness と Stiffness Tracking）をそのまま使うので、弦が硬いほど大きくなる。

use crate::physics::dispersion::key_log_b_offset;

const REFERENCE: usize = 69;
/// 剛体側では部分音が整数倍から大きく外れ、「オクターブを部分音で合わせる」意味がなくなる。
/// 鍵の log₁₀ B がこの範囲で、ストレッチを 1 から 0 へ減らす（棒の領域では平均律）
const FADE_LOG_B: (f32, f32) = (-1.5, 0.0);
/// 1 オクターブの広がりの上限 [cent]（なめらかに頭打ち。実際のピアノは最高音域でも 20 cent 前後）
const MAX_OCTAVE_CENTS: f32 = 60.0;
/// m = 1 になる鍵（A3）。これより下では 1 オクターブ（12 半音）で m が 12/9 ずつ増える
const M_ONE_FROM: f32 = 57.0;
const M_SLOPE: f32 = 1.0 / 9.0;
const M_MAX: f32 = 5.0;

/// 鍵 0…127 のストレッチ [cent]。入力が変わったときだけ作り直す
#[derive(Clone, Copy, Debug)]
pub struct StretchTable {
    key: [f32; 3],
    cents: [f32; 128],
}

impl Default for StretchTable {
    fn default() -> Self {
        Self { key: [f32::NAN; 3], cents: [0.0; 128] }
    }
}

impl StretchTable {
    pub fn new(log_b: f32, tracking: f32, amount: f32) -> Self {
        let mut t = Self::default();
        t.refresh(log_b, tracking, amount);
        t
    }

    /// `log_b`: C4 での log₁₀ B、`tracking`: 鍵盤追従、`amount`: 0（平均律）… 1（標準）… 2
    pub fn refresh(&mut self, log_b: f32, tracking: f32, amount: f32) {
        let key = [log_b, tracking, amount];
        if key == self.key {
            return;
        }
        self.key = key;
        if amount == 0.0 {
            self.cents = [0.0; 128];
            return;
        }
        let mut s = [0.0f32; 128];
        for (q, s) in s.iter_mut().enumerate() {
            *s = amount * octave_cents(log_b + tracking * key_log_b_offset(q as u8), q as f32);
        }
        self.cents[REFERENCE] = 0.0;
        for k in REFERENCE + 1..128 {
            self.cents[k] = self.cents[k - 1] + (s[k - 1] + s[k]) / 24.0;
        }
        for k in (0..REFERENCE).rev() {
            self.cents[k] = self.cents[k + 1] - (s[k] + s[k + 1]) / 24.0;
        }
    }

    /// 高さ `pitch`（MIDI ノート番号の単位、端数可）でのずれ [cent]
    pub fn cents(&self, pitch: f32) -> f32 {
        let p = pitch.clamp(0.0, 127.0);
        let i = (p as usize).min(126);
        let frac = p - i as f32;
        self.cents[i] + frac * (self.cents[i + 1] - self.cents[i])
    }
}

/// 鍵の高さ `q` での 1 オクターブの広がり [cent]
fn octave_cents(log_b: f32, q: f32) -> f32 {
    let x = ((log_b - FADE_LOG_B.0) / (FADE_LOG_B.1 - FADE_LOG_B.0)).clamp(0.0, 1.0);
    let fade = 1.0 - x * x * (3.0 - 2.0 * x);
    if fade == 0.0 {
        return 0.0;
    }
    let bm2 = 10f32.powf(log_b) * m_for(q).powi(2);
    let s = 600.0 * ((1.0 + 4.0 * bm2) / (1.0 + bm2)).log2();
    fade * MAX_OCTAVE_CENTS * (s / MAX_OCTAVE_CENTS).tanh()
}

/// オクターブを合わせる部分音の番号 m（下の音の第 2m 部分音と上の音の第 m 部分音）
fn m_for(q: f32) -> f32 {
    (1.0 + (M_ONE_FROM - q) * M_SLOPE).clamp(1.0, M_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_amount_is_equal_temperament() {
        let t = StretchTable::new(-3.5, 1.0, 0.0);
        for k in 0..128 {
            assert_eq!(t.cents(k as f32), 0.0);
        }
    }

    /// 既定の弦で、実際のピアノの Railsback カーブの範囲に入る（A0 で −10〜−30 cent、C8 で +25〜+50 cent。
    /// この B の曲線では A0 −17、C7 +16、C8 +44 cent で、C8 はグランドピアノとしては高めの側）
    #[test]
    fn railsback_shape() {
        let t = StretchTable::new(-3.5, 1.0, 1.0);
        assert_eq!(t.cents(69.0), 0.0);
        let (a0, c4, c6, c8) = (t.cents(21.0), t.cents(60.0), t.cents(84.0), t.cents(108.0));
        assert!((-30.0..-10.0).contains(&a0), "A0 {a0}");
        assert!((-3.0..0.0).contains(&c4), "C4 {c4}");
        assert!((3.0..15.0).contains(&c6), "C6 {c6}");
        assert!((25.0..50.0).contains(&c8), "C8 {c8}");
        // 単調に増える
        for k in 1..128 {
            assert!(t.cents[k] >= t.cents[k - 1]);
        }
    }

    #[test]
    fn rigid_bar_is_equal_temperament() {
        let t = StretchTable::new(3.0, 0.0, 1.0);
        for k in 0..128 {
            assert_eq!(t.cents(k as f32), 0.0);
        }
    }

    /// Stiffness をどこに回しても、ずれは有限（鍵盤の両端で ±4 オクターブ × 上限）
    #[test]
    fn bounded_everywhere() {
        for i in 0..=90 {
            let t = StretchTable::new(-6.0 + 0.1 * i as f32, 1.0, 2.0);
            assert!(t.cents(108.0) <= 2.0 * MAX_OCTAVE_CENTS * 4.0 + 1.0);
            assert!(t.cents(21.0) >= -2.0 * MAX_OCTAVE_CENTS * 4.0 - 1.0);
        }
    }
}
