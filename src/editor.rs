//! プラグインの画面（egui）。
//!
//! 上から: 見出しとメーター、倍音系列の表示、パラメータのノブ、鍵盤。

pub mod keyboard;
pub mod knob;
pub mod partials;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use nih_plug::prelude::*;
use nih_plug_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, Vec2};
use nih_plug_egui::{create_egui_editor, EguiState};

use crate::engine::MAX_VOICES;
use crate::params::VariablePianoParams;
use crate::shared::SharedState;
use keyboard::KeyboardState;
use knob::knob;

pub const WIDTH: u32 = 900;
pub const HEIGHT: u32 = 600;

const BACKGROUND: Color32 = Color32::from_rgb(28, 30, 36);
const PANEL: Color32 = Color32::from_rgb(38, 41, 49);
const STRING: Color32 = Color32::from_rgb(110, 190, 255);
const HAMMER: Color32 = Color32::from_rgb(255, 170, 80);
const UNISON: Color32 = Color32::from_rgb(150, 220, 140);
const BODY: Color32 = Color32::from_rgb(220, 140, 230);
const OUTPUT: Color32 = Color32::from_rgb(230, 230, 230);

pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(WIDTH, HEIGHT)
}

pub fn create(params: Arc<VariablePianoParams>, shared: Arc<SharedState>) -> Option<Box<dyn Editor>> {
    create_egui_editor(
        params.editor_state.clone(),
        KeyboardState::default(),
        |ctx, _| ctx.set_visuals(egui::Visuals::dark()),
        move |ctx, setter, keys| {
            egui::CentralPanel::default()
                .frame(egui::Frame::default().fill(BACKGROUND).inner_margin(12.0))
                .show(ctx, |ui| {
                    header(ui, &shared);
                    ui.add_space(6.0);
                    let note = shared.last_note.load(Ordering::Relaxed);
                    partials::partial_view(ui, Vec2::new(ui.available_width(), 150.0), &params, note);
                    ui.add_space(8.0);

                    let p = &*params;
                    ui.horizontal(|ui| {
                        group(ui, "STRING", STRING, |ui| {
                            knob(ui, "Stiffness", &p.stiffness, setter, STRING);
                            knob(ui, "Tracking", &p.stiffness_tracking, setter, STRING);
                            knob(ui, "Clamp", &p.clamp, setter, STRING);
                            knob(ui, "Decay", &p.decay, setter, STRING);
                            knob(ui, "HF Damp", &p.hf_damping, setter, STRING);
                            knob(ui, "Release", &p.release, setter, STRING);
                        });
                        group(ui, "HAMMER", HAMMER, |ui| {
                            knob(ui, "Strike Pos", &p.strike_pos, setter, HAMMER);
                            knob(ui, "Hardness", &p.hardness, setter, HAMMER);
                            knob(ui, "Mass", &p.hammer_mass, setter, HAMMER);
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        group(ui, "UNISON & BRIDGE", UNISON, |ui| {
                            knob(ui, "Unison", &p.unison, setter, UNISON);
                            knob(ui, "Detune", &p.detune, setter, UNISON);
                            knob(ui, "Bridge", &p.bridge_coupling, setter, UNISON);
                            knob(ui, "Polariz.", &p.polarization, setter, UNISON);
                            knob(ui, "Tension", &p.tension_mod, setter, UNISON);
                        });
                        group(ui, "BODY", BODY, |ui| {
                            knob(ui, "Body", &p.body_size, setter, BODY);
                            knob(ui, "Body Mix", &p.body_mix, setter, BODY);
                            knob(ui, "Resonance", &p.resonance, setter, BODY);
                            knob(ui, "Noise", &p.noise, setter, BODY);
                        });
                        group(ui, "OUTPUT", OUTPUT, |ui| {
                            knob(ui, "Gain", &p.gain, setter, OUTPUT);
                        });
                    });
                    ui.add_space(10.0);
                    let height = ui.available_height().clamp(60.0, 110.0);
                    keyboard::keyboard(ui, Vec2::new(ui.available_width(), height), &shared, keys);
                });
            // メーターと鍵盤の表示を動かし続ける
            ctx.request_repaint();
        },
    )
}

fn group(ui: &mut egui::Ui, title: &str, color: Color32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::default()
        .fill(PANEL)
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(title).color(color).size(11.0).strong());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    add(ui);
                });
            });
        });
}

fn header(ui: &mut egui::Ui, shared: &SharedState) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        "VARIABLE PIANO",
        FontId::proportional(20.0),
        Color32::from_gray(240),
    );
    painter.text(
        rect.left_center() + Vec2::new(190.0, 1.0),
        Align2::LEFT_CENTER,
        "string <-> rigid bar",
        FontId::proportional(12.0),
        Color32::from_gray(130),
    );

    // ピークメーター
    let meter = Rect::from_min_size(Pos2::new(rect.right() - 180.0, rect.center().y - 6.0), Vec2::new(180.0, 12.0));
    painter.rect_filled(meter, 3.0, Color32::from_gray(18));
    let db = util::gain_to_db(shared.peak.load(Ordering::Relaxed)).max(-60.0);
    let fill = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    let color = if db > -0.5 {
        Color32::from_rgb(240, 80, 70)
    } else if db > -6.0 {
        Color32::from_rgb(240, 200, 80)
    } else {
        Color32::from_rgb(110, 200, 120)
    };
    painter.rect_filled(
        Rect::from_min_size(meter.min, Vec2::new(meter.width() * fill, meter.height())),
        3.0,
        color,
    );
    painter.text(
        meter.left_center() - Vec2::new(8.0, 0.0),
        Align2::RIGHT_CENTER,
        if db > -60.0 { format!("{db:5.1} dB") } else { "  -inf dB".to_owned() },
        FontId::monospace(11.0),
        Color32::from_gray(170),
    );
    painter.text(
        meter.left_center() - Vec2::new(80.0, 0.0),
        Align2::RIGHT_CENTER,
        format!("voices {}/{}", shared.voices.load(Ordering::Relaxed), MAX_VOICES),
        FontId::monospace(11.0),
        Color32::from_gray(170),
    );
}
