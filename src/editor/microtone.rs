//! 微分音の入力欄と、できた音を鳴らすパッド。
//!
//! 「ドとミの間の5段階」のように書いて Apply（か Enter）を押すと、鍵盤全体がその音程で
//! 並び直るか、指定した鍵から割り当てられる（`crate::microtone`）。パッドを押すと、その音の鍵を鳴らす。

use std::sync::Arc;

use nih_plug_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::microtone::{self, MicroTuning};
use crate::microtone::note_name;
use crate::params::VariablePianoParams;
use crate::patch::pitch_to_hz;
use crate::shared::SharedState;

const ACCENT: Color32 = Color32::from_rgb(120, 220, 200);
const PAD: Vec2 = Vec2::new(62.0, 40.0);
const PAD_ROWS: usize = 2;

#[derive(Default)]
pub struct MicrotoneState {
    pub text: String,
    /// 直前の Apply の結果（エラーなら赤で出す）
    error: Option<String>,
    /// 押しているパッドの鍵
    pressed: Option<u8>,
}

impl MicrotoneState {
    /// 保存されている文を入力欄に戻す（画面を開くたび）
    pub fn load(&mut self, params: &VariablePianoParams) {
        if let Ok(m) = params.microtuning.read() {
            self.text = m.text.clone();
        }
        self.error = None;
    }
}

fn store(params: &VariablePianoParams, tuning: MicroTuning) {
    if let Ok(mut m) = params.microtuning.write() {
        *m = tuning;
    }
}

pub fn microtone_view(ui: &mut Ui, size: Vec2, params: &Arc<VariablePianoParams>, shared: &SharedState, state: &mut MicrotoneState) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 6.0, Color32::from_rgb(20, 22, 27));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(10.0, 8.0))));
    let ui = &mut ui;

    let current = params.microtuning.read().map(|m| m.clone()).unwrap_or_default();

    ui.horizontal(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(&mut state.text)
                .desired_width(250.0)
                .hint_text("e.g. C4 to E4 in 5 steps"),
        );
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Apply").clicked() || enter {
            match microtone::parse(&state.text) {
                Ok(req) => {
                    store(params, req.tuning(&state.text, &current));
                    state.error = None;
                }
                Err(e) => state.error = Some(e),
            }
        }
        if ui.add_enabled(current.active, egui::Button::new("12-TET")).on_hover_text("Back to normal tuning").clicked() {
            store(params, MicroTuning { active: false, ..current.clone() });
            state.error = None;
        }

        // 並べ方: 鍵盤全体か、指定した鍵から
        ui.add_space(12.0);
        let mut mapped = current.mapped;
        let mut map_key = current.map_key as i32;
        ui.selectable_value(&mut mapped, false, "Whole keyboard")
            .on_hover_text("Retune every key to the new step");
        ui.selectable_value(&mut mapped, true, "Map to keys from")
            .on_hover_text("Put the notes on keys you don't use; other keys stay 12-TET");
        let key_edit = egui::DragValue::new(&mut map_key)
            .range(0..=127)
            .speed(0.1)
            .custom_formatter(|n, _| note_name(n as i32))
            .custom_parser(|s| microtone::parse_key(s).map(|k| k as f64));
        ui.add_enabled(mapped, key_edit).on_hover_text("First key (drag, or click and type e.g. C1)");
        if mapped != current.mapped || map_key as u8 != current.map_key {
            store(params, MicroTuning { mapped, map_key: map_key.clamp(0, 127) as u8, ..current.clone() });
        }
    });
    let current = params.microtuning.read().map(|m| m.clone()).unwrap_or_default();

    let request = current.active.then(|| microtone::parse(&current.text).ok()).flatten();
    let status = match (&state.error, &request) {
        (Some(e), _) => egui::RichText::new(e).color(Color32::from_rgb(240, 110, 100)),
        (None, Some(r)) => {
            let first = current.first_key();
            let last = (first + r.steps as i32).min(127);
            let keys = if current.mapped {
                format!("on keys {}..{} (other keys stay 12-TET)", note_name(first), note_name(last))
            } else {
                format!("from key {} (every key retuned)", note_name(first))
            };
            egui::RichText::new(format!("ON: {}, {}", r.describe(), keys)).color(ACCENT)
        }
        (None, None) => egui::RichText::new(
            "Off (12-TET). Write two notes and a number of steps, e.g. \"C4 to E4 in 5 steps\".",
        )
        .color(Color32::from_gray(140)),
    };
    ui.label(status.size(11.5));
    ui.add_space(2.0);

    let Some(req) = request else {
        release(shared, state, None);
        return;
    };
    // パッド: 初めの音から終わりの音まで
    let a4 = params.tuning.value();
    let first_key = current.first_key();
    let pitches: Vec<(u8, f32)> = req.pitches(first_key).collect();
    let per_row = ((ui.available_width() + 4.0) / (PAD.x + 4.0)).floor().max(1.0) as usize;
    let shown = pitches.len().min(per_row * PAD_ROWS);
    let mut held = None;
    for row in pitches[..shown].chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, &(key, pitch)) in row.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(PAD, Sense::click_and_drag());
                if resp.is_pointer_button_down_on() {
                    held = Some(key);
                }
                let down = state.pressed == Some(key);
                let fill = if down {
                    Color32::from_rgb(255, 170, 80)
                } else if shared.is_sounding(key) {
                    Color32::from_rgb(60, 110, 100)
                } else if resp.hovered() {
                    Color32::from_gray(62)
                } else {
                    Color32::from_gray(46)
                };
                pad(ui, r, fill, key, pitch, a4, i == 0);
            }
        });
    }
    if shown < pitches.len() {
        ui.label(
            egui::RichText::new(format!("+{} more (play them on the keyboard)", pitches.len() - shown))
                .size(10.5)
                .color(Color32::from_gray(130)),
        );
    }
    release(shared, state, held);
}

/// パッドを押した・離したときに鍵を鳴らす・止める
fn release(shared: &SharedState, state: &mut MicrotoneState, held: Option<u8>) {
    if state.pressed == held {
        return;
    }
    if let Some(old) = state.pressed {
        shared.request_note_off(old);
    }
    if let Some(new) = held {
        shared.request_note_on(new, 0.7);
    }
    state.pressed = held;
}

fn pad(ui: &Ui, r: Rect, fill: Color32, key: u8, pitch: f32, a4: f32, anchor: bool) {
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 4.0, fill);
    if anchor {
        painter.rect_stroke(r, 4.0, Stroke::new(1.0_f32, ACCENT), StrokeKind::Inside);
    }
    painter.text(
        Pos2::new(r.center().x, r.top() + 10.0),
        Align2::CENTER_CENTER,
        microtone::pitch_name(pitch),
        FontId::proportional(11.5),
        Color32::from_gray(240),
    );
    painter.text(
        Pos2::new(r.center().x, r.top() + 22.0),
        Align2::CENTER_CENTER,
        format!("{:.1} Hz", pitch_to_hz(pitch, a4)),
        FontId::proportional(9.5),
        Color32::from_gray(170),
    );
    painter.text(
        Pos2::new(r.center().x, r.top() + 33.0),
        Align2::CENTER_CENTER,
        format!("key {}", microtone::note_name(key as i32)),
        FontId::proportional(9.0),
        Color32::from_gray(120),
    );
}
