//! 倍音系列の表示（docs/DESIGN.md §4）。
//!
//! 最後に弾いた鍵について、今のパラメータでの部分音の周波数を縦線で描く。
//! 灰色の目盛りは整数倍音の位置。Stiffness を回すと、整数倍 → 伸張 → n² 系列へ
//! 並びが変わっていくのがそのまま見える。線の高さは打点による強さ |sin(nπx₀)|、
//! 色は張力（弦らしさ）と曲げ（棒らしさ）のどちらが支配的か。

use nih_plug_egui::egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::params::VariablePianoParams;
use crate::physics::dispersion;
use crate::microtone::pitch_name;
use crate::patch::{pitch_to_hz, MicroMap};
use crate::voice::modes::MAX_MODES;

const F_LO: f32 = 20.0;
const F_HI: f32 = 20_000.0;
/// これより上の部分音は合成でもミュートされる
const F_MUTE: f32 = 18_000.0;

pub const STRING_COLOR: Color32 = Color32::from_rgb(110, 190, 255);
pub const BAR_COLOR: Color32 = Color32::from_rgb(255, 170, 80);

pub fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[note as usize % 12], note as i32 / 12 - 1)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub fn partial_view(ui: &mut Ui, size: Vec2, params: &VariablePianoParams, note: u8) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, Color32::from_rgb(20, 22, 27));

    let plot = Rect::from_min_max(rect.min + Vec2::new(10.0, 26.0), rect.max - Vec2::new(10.0, 18.0));
    let x_of = |f: f32| plot.left() + plot.width() * (f / F_LO).ln() / (F_HI / F_LO).ln();

    // 周波数の目盛り
    for &(f, label) in &[(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"),
        (2000.0, "2k"), (5000.0, "5k"), (10_000.0, "10k")]
    {
        let x = x_of(f);
        painter.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.0_f32, Color32::from_gray(38)));
        painter.text(Pos2::new(x, plot.bottom() + 9.0), Align2::CENTER_CENTER, label, FontId::proportional(9.5), Color32::from_gray(110));
    }
    // ミュートされる帯域
    let mute = Rect::from_min_max(Pos2::new(x_of(F_MUTE), plot.top()), plot.max);
    painter.rect_filled(mute, 0.0, Color32::from_rgba_unmultiplied(120, 40, 40, 40));

    // 微分音・A4 の設定込みの高さ
    let map = params.microtuning.read().map(|m| m.map()).unwrap_or(MicroMap::EQUAL);
    let pitch = map.pitch(note);
    let f1 = pitch_to_hz(pitch, params.tuning.value());
    let log_b = params.stiffness.value()
        + params.stiffness_tracking.value() * dispersion::key_log_b_offset(pitch.round() as u8);
    let b = 10f32.powf(log_b);
    let clamp = params.clamp.value();
    let x0 = params.strike_pos.value();

    // 整数倍音の位置（基準）
    let mut n = 1;
    while (n as f32) * f1 < F_HI {
        let x = x_of(n as f32 * f1);
        painter.line_segment([Pos2::new(x, plot.bottom() - 6.0), Pos2::new(x, plot.bottom())], Stroke::new(1.0_f32, Color32::from_gray(90)));
        n += 1;
    }

    // 部分音
    let mut cents10 = None;
    for n in 1..=MAX_MODES {
        let (t, e) = dispersion::ratio_sq_terms(n, b, clamp);
        let f = f1 * (t + e).sqrt();
        if f >= F_HI {
            break;
        }
        if n == 10 {
            cents10 = Some(1200.0 * ((t + e).sqrt() / 10.0).log2());
        }
        let weight = dispersion::mode_shape(n, x0).abs();
        let x = x_of(f);
        let top = plot.bottom() - plot.height() * (0.04 + 0.96 * weight);
        let color = mix(STRING_COLOR, BAR_COLOR, e / (t + e));
        let color = if f >= F_MUTE { color.gamma_multiply(0.3) } else { color };
        painter.line_segment([Pos2::new(x, plot.bottom()), Pos2::new(x, top)], Stroke::new(2.0_f32, color));
        painter.circle_filled(Pos2::new(x, top), 2.5, color);
    }

    let name = if pitch == note as f32 { note_name(note) } else { format!("key {} = {}", note_name(note), pitch_name(pitch)) };
    let mut info = format!("{}   f1 = {:.1} Hz   B = {:.1e}", name, f1, b);
    if let Some(c) = cents10 {
        info += &format!("   partial 10: {:+.0} cent from harmonic", c);
    }
    painter.text(rect.min + Vec2::new(10.0, 13.0), Align2::LEFT_CENTER, info, FontId::proportional(12.5), Color32::from_gray(220));
    painter.text(
        Pos2::new(rect.right() - 10.0, rect.top() + 13.0),
        Align2::RIGHT_CENTER,
        "height: excitation at strike point   colour: string / bar   grey ticks: harmonics",
        FontId::proportional(10.5),
        Color32::from_gray(120),
    );
}
