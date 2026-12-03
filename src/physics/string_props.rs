//! 鍵ごとの弦とハンマーの物理量（Chaigne & Askenfelt の測定値を鍵盤全体に補間したもの）。
//!
//! 単位は SI（m, kg, N）。絶対値は「それらしい範囲」に入っていればよく、
//! 音量は最終的に `output_norm` で正規化する。

use std::f32::consts::PI;

/// 鋼の密度 [kg/m³] とヤング率 [Pa]
const STEEL_DENSITY: f32 = 7850.0;
const STEEL_YOUNG: f32 = 2.0e11;
/// フェルトのヒステリシスの時定数 [s]（0 = 使わない。実録音との比較では効果が小さかった）
const FELT_ALPHA: f32 = 0.0;
const FELT_P_EXTRA: f32 = 1.0;
const FELT_K_SCALE: f32 = 0.2;
/// 典型的な圧縮量 [m]（C4）。高音ほど弦が軽く力が小さいので、押し込み量も小さい
const FELT_REF_COMPRESSION: f32 = 3e-4;
const FELT_REF_SLOPE: f32 = 1.0;
/// C4 より低い音域での傾き。低音のフェルトは C4 から 1 対 1 で柔らかくするほどではない
/// （1 のままだと C2 の 5〜10 次が実録音より 10 dB 以上弱く、基音ばかりの丸い低音になる）
const FELT_REF_SLOPE_BASS: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
pub struct StringProps {
    /// 基音 [Hz]
    pub f1: f32,
    /// 弦長 [m]
    pub length: f32,
    /// 1 本の弦の質量 [kg]
    pub mass: f32,
    /// 張力 [N]（理想弦として f₁ から逆算）
    pub tension: f32,
    /// 縦振動の剛性 EA [N]
    pub ea: f32,
    /// 縦振動の基本周波数 [Hz]
    pub longitudinal_f1: f32,
    /// ハンマー質量 [kg]（`hammer_mass` 倍率込み、全弦の合計）
    pub hammer_mass: f32,
    /// フェルトの剛性 K と指数 p（F = K·δ^p）
    pub felt_k: f32,
    pub felt_p: f32,
    /// フェルトのヒステリシスの時定数 α [s]
    pub felt_alpha: f32,
}

pub fn note_to_hz(note: u8) -> f32 {
    440.0 * 2f32.powf((note as f32 - 69.0) / 12.0)
}

/// 2 点を結ぶ折れ線（note 36 / 60 / 96 の 3 点を通す）
fn piecewise(note: f32, a36: f32, a60: f32, a96: f32) -> f32 {
    if note <= 60.0 {
        a60 + (note - 60.0) * (a60 - a36) / 24.0
    } else {
        a60 + (note - 60.0) * (a96 - a60) / 36.0
    }
}

impl StringProps {
    /// `hardness` 0…1（0.5 が標準）、`hammer_scale` はハンマー質量の倍率。
    pub fn new(note: u8, hardness: f32, hammer_scale: f32) -> Self {
        Self::at(note as f32, 440.0, hardness, hammer_scale)
    }

    /// 高さ `pitch`（MIDI ノート番号の単位、端数可）、A4 = `a4` Hz の弦
    pub fn at(pitch: f32, a4: f32, hardness: f32, hammer_scale: f32) -> Self {
        let f1 = crate::patch::pitch_to_hz(pitch, a4);
        let rel = 261.6 / f1;

        let length = (0.62 * rel.powf(0.85)).clamp(0.05, 2.0);
        // 線密度: 低音は巻線で急に重くなる
        let rho = if f1 < 261.6 {
            3.93e-3 * rel.powf(1.2)
        } else {
            3.93e-3 * rel.powf(0.1)
        };
        let mass = rho * length;
        let tension = rho * (2.0 * length * f1).powi(2);
        // 巻線でも芯線の断面積はそれほど増えない
        let core_area = (rho.min(6e-3)) / STEEL_DENSITY;
        let ea = STEEL_YOUNG * core_area;
        let longitudinal_f1 = (STEEL_YOUNG / STEEL_DENSITY).sqrt() / (2.0 * length);

        let n = pitch;
        let hammer_mass = 2.97e-3 * rel.powf(0.4) * hammer_scale;
        // 測定値（静的な押し込み試験）より指数 p を FELT_P_EXTRA だけ大きくし、
        // 典型的な圧縮量 FELT_REF_COMPRESSION での力が FELT_K_SCALE 倍になるよう K を合わせる。
        // 柔らかく当たり始め、強く押し込むほど急に硬くなる（実録音の強弱による明るさの変化に合わせた）
        //
        // Hardness はその基準の力を ±0.75 桁動かし、p も ±0.4 変える。p を変えた分は K で
        // 全部打ち消す（基準の圧縮量 < 1 なので、打ち消さないと p が増えた分だけ力が減り、
        // Hardness を上げるほど柔らかくなってしまう）
        let p0 = piecewise(n, 2.3, 2.5, 3.0);
        let felt_p = (p0 + FELT_P_EXTRA + (hardness - 0.5) * 0.8).clamp(1.8, 4.5);
        let log_k = piecewise(n, 9.0, 9.65, 11.0) + (hardness - 0.5) * 1.5 + FELT_K_SCALE.log10()
            - (felt_p - p0) * (FELT_REF_COMPRESSION * rel.powf(if rel > 1.0 { FELT_REF_SLOPE_BASS } else { FELT_REF_SLOPE })).log10();

        Self {
            f1,
            length,
            mass,
            tension,
            ea,
            longitudinal_f1,
            hammer_mass,
            felt_k: 10f32.powf(log_k),
            felt_p,
            felt_alpha: FELT_ALPHA,
        }
    }

    /// 張力方向の波数 π/L
    pub fn wavenumber(&self) -> f32 {
        PI / self.length
    }

    /// 1 モードあたりのモード質量（両端ピン支持の弦は M/2）
    pub fn modal_mass(&self) -> f32 {
        0.5 * self.mass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn middle_c_is_reasonable() {
        let p = StringProps::new(60, 0.5, 1.0);
        assert!((p.f1 - 261.6).abs() < 0.5);
        assert!(p.tension > 300.0 && p.tension < 1200.0, "T = {}", p.tension);
        assert!(p.longitudinal_f1 / p.f1 > 10.0);
    }

    #[test]
    fn harder_felt_pushes_harder() {
        // Hardness を上げると、実際に押し込まれる範囲（0.1〜1 mm）のどこでも力が増える
        for note in [36u8, 60, 84, 96] {
            let soft = StringProps::new(note, 0.0, 1.0);
            let mid = StringProps::new(note, 0.5, 1.0);
            let hard = StringProps::new(note, 1.0, 1.0);
            let f = |p: &StringProps, d: f32| p.felt_k * d.powf(p.felt_p);
            for d in [1e-4f32, 3e-4, 1e-3] {
                assert!(f(&soft, d) < f(&mid, d) && f(&mid, d) < f(&hard, d), "note {note} at {d} m");
            }
        }
    }

    #[test]
    fn whole_keyboard_is_finite() {
        for note in 21..=108 {
            let p = StringProps::new(note, 0.5, 1.0);
            assert!(p.tension.is_finite() && p.tension > 0.0);
            assert!(p.felt_k.is_finite());
        }
    }
}
