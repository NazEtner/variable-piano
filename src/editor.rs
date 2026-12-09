//! プラグインの画面（egui）。
//!
//! 上から: 見出しとメーター、タブとプリセット、倍音系列の表示 / 微分音の入力（タブで切り替え）、
//! パラメータのノブ、鍵盤。

pub mod keyboard;
pub mod knob;
pub mod microtone;
pub mod partials;
pub mod pc_keys;
pub mod presets;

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
use microtone::MicrotoneState;
use pc_keys::PcKeysState;
use presets::PresetState;

pub const WIDTH: u32 = 980;
pub const HEIGHT: u32 = 720;
const TOP_VIEW_HEIGHT: f32 = 150.0;
/// ブラウザを出すとき、下に残す高さ（PC キーの行と鍵盤）
const KEYBOARD_AREA: f32 = 140.0;

const BACKGROUND: Color32 = Color32::from_rgb(28, 30, 36);
const PANEL: Color32 = Color32::from_rgb(38, 41, 49);
const STRING: Color32 = Color32::from_rgb(110, 190, 255);
const HAMMER: Color32 = Color32::from_rgb(255, 170, 80);
const UNISON: Color32 = Color32::from_rgb(150, 220, 140);
const BODY: Color32 = Color32::from_rgb(220, 140, 230);
const OUTPUT: Color32 = Color32::from_rgb(230, 230, 230);
const NOISE: Color32 = Color32::from_rgb(230, 200, 120);
const SPACE: Color32 = Color32::from_rgb(140, 160, 255);
const TUNING: Color32 = Color32::from_rgb(120, 220, 200);
const VELOCITY: Color32 = Color32::from_rgb(255, 120, 140);

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Tab {
    #[default]
    Partials,
    Microtone,
}

#[derive(Default)]
pub struct EditorState {
    keys: KeyboardState,
    tab: Tab,
    micro: MicrotoneState,
    presets: PresetState,
    pc_keys: PcKeysState,
}

pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(WIDTH, HEIGHT)
}

pub fn create(params: Arc<VariablePianoParams>, shared: Arc<SharedState>) -> Option<Box<dyn Editor>> {
    let build_params = params.clone();
    create_egui_editor(
        params.editor_state.clone(),
        EditorState::default(),
        move |ctx, state| {
            ctx.set_visuals(egui::Visuals::dark());
            install_cjk_font(ctx);
            state.micro.load(&build_params);
            state.presets.refresh();
        },
        move |ctx, setter, state| {
            state.pc_keys.handle(ctx, &shared);
            egui::CentralPanel::default()
                .frame(egui::Frame::default().fill(BACKGROUND).inner_margin(12.0))
                .show(ctx, |ui| {
                    header(ui, &shared);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        tabs(ui, &mut state.tab);
                        presets::preset_bar(ui, &params, setter, &mut state.presets, &mut state.micro);
                    });
                    if presets::browser_open(&state.presets) {
                        // ブラウザはノブの場所に、鍵盤の上まで出す
                        let size = Vec2::new(ui.available_width(), (ui.available_height() - KEYBOARD_AREA).max(240.0));
                        presets::browser_panel(ui, size, &params, setter, &mut state.presets, &mut state.micro);
                    } else {
                        let size = Vec2::new(ui.available_width(), TOP_VIEW_HEIGHT);
                        match state.tab {
                            Tab::Partials => {
                                let note = shared.last_note.load(Ordering::Relaxed);
                                partials::partial_view(ui, size, &params, note);
                            }
                            Tab::Microtone => microtone::microtone_view(ui, size, &params, &shared, &mut state.micro),
                        }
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
                                knob(ui, "No Damper", &p.undamped_from, setter, STRING)
                                    .on_hover_text("Keys from here up have no dampers and ring on after release");
                            });
                            group(ui, "HAMMER", HAMMER, |ui| {
                                knob(ui, "Strike Pos", &p.strike_pos, setter, HAMMER);
                                knob(ui, "Hardness", &p.hardness, setter, HAMMER);
                                knob(ui, "Mass", &p.hammer_mass, setter, HAMMER);
                                knob(ui, "Impact", &p.impact, setter, HAMMER)
                                    .on_hover_text("Level of the hammer hitting the string: the bright part of the first few tens of ms (100 % = as modelled)");
                            });
                            // 下の段は TUNING の Stretch で幅いっぱいなので、出力はここに置く
                            group(ui, "OUTPUT", OUTPUT, |ui| {
                                knob(ui, "Gain", &p.gain, setter, OUTPUT);
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            group(ui, "UNISON & BRIDGE", UNISON, |ui| {
                                knob(ui, "Unison", &p.unison, setter, UNISON)
                                    .on_hover_text("Maximum number of strings per key");
                                knob(ui, "2 Str From", &p.bichord_from, setter, UNISON)
                                    .on_hover_text("Lowest key with two strings (keys below have one)");
                                knob(ui, "3 Str From", &p.trichord_from, setter, UNISON)
                                    .on_hover_text("Lowest key with three strings");
                                knob(ui, "Detune", &p.detune, setter, UNISON);
                                knob(ui, "Bridge", &p.bridge_coupling, setter, UNISON);
                                knob(ui, "Polariz.", &p.polarization, setter, UNISON);
                                knob(ui, "Tension", &p.tension_mod, setter, UNISON);
                            });
                            group(ui, "BODY", BODY, |ui| {
                                knob(ui, "Body", &p.body_size, setter, BODY);
                                knob(ui, "Body Mix", &p.body_mix, setter, BODY);
                                knob(ui, "Resonance", &p.resonance, setter, BODY);
                            });
                            group(ui, "VELOCITY", VELOCITY, |ui| {
                                knob(ui, "Timbre Vel", &p.timbre_velocity, setter, VELOCITY)
                                    .on_hover_text("Velocity whose timbre is used when Timbre Follow is below 100 %");
                                knob(ui, "Follow", &p.timbre_follow, setter, VELOCITY).on_hover_text(
                                    "How far the timbre follows the played velocity (0 % = always the Timbre Vel timbre, only the volume changes)",
                                );
                                knob(ui, "Range", &p.velocity_range, setter, VELOCITY)
                                    .on_hover_text("Volume difference between the softest and the hardest velocity (26 dB = natural, 0 dB = constant volume)");
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            group(ui, "SPACE", SPACE, |ui| {
                                knob(ui, "Type", &p.space, setter, SPACE);
                                knob(ui, "Mix", &p.space_mix, setter, SPACE);
                                knob(ui, "Tail", &p.space_tail, setter, SPACE);
                            });
                            group(ui, "NOISE", NOISE, |ui| {
                                knob(ui, "Noise", &p.noise, setter, NOISE).on_hover_text("Overall level of all noises");
                                knob(ui, "Knock", &p.knock_level, setter, NOISE)
                                    .on_hover_text("Hammer blow heard through the case");
                                knob(ui, "Keybed", &p.keybed_level, setter, NOISE)
                                    .on_hover_text("Key hitting the keybed when struck");
                                knob(ui, "Key Return", &p.key_return_level, setter, NOISE)
                                    .on_hover_text("Key returning when released");
                                knob(ui, "Damper", &p.damper_level, setter, NOISE)
                                    .on_hover_text("Damper felt rubbing the string when it lands");
                            });
                            group(ui, "TUNING", TUNING, |ui| {
                                knob(ui, "A4 [Hz]", &p.tuning, setter, TUNING);
                                knob(ui, "Stretch", &p.stretch, setter, TUNING)
                                    .on_hover_text("Stretched octaves that follow the string inharmonicity (0 % = equal temperament)");
                                fine_tuning(ui, &p.tuning, setter);
                            });
                        });
                    }
                    ui.add_space(4.0);
                    state.pc_keys.status(ui, &shared);
                    let height = ui.available_height().clamp(60.0, 110.0);
                    let micro = params.microtuning.read().map(|m| m.map()).unwrap_or(crate::patch::MicroMap::EQUAL);
                    let pc_range = state.pc_keys.range();
                    keyboard::keyboard(ui, Vec2::new(ui.available_width(), height), &shared, &mut state.keys, &micro, pc_range);
                });
            // メーターと鍵盤の表示を動かし続ける
            ctx.request_repaint();
        },
    )
}

fn tabs(ui: &mut egui::Ui, tab: &mut Tab) {
    ui.horizontal(|ui| {
        for (t, name) in [(Tab::Partials, "Partials"), (Tab::Microtone, "Microtone")] {
            let text = egui::RichText::new(name).size(12.0);
            if ui.selectable_label(*tab == t, text).clicked() {
                *tab = t;
            }
        }
    });
}

/// A4 を 0.1 Hz 刻みで合わせる: 数値の欄（ドラッグか、クリックして打ち込む）と ± ボタン
fn fine_tuning(ui: &mut egui::Ui, param: &FloatParam, setter: &ParamSetter) {
    let set = |v: f32| {
        let v = ((v * 10.0).round() / 10.0).clamp(crate::params::A4_MIN, crate::params::A4_MAX);
        setter.begin_set_parameter(param);
        setter.set_parameter(param, v);
        setter.end_set_parameter(param);
    };
    ui.vertical(|ui| {
        ui.add_space(14.0);
        let mut v = param.value();
        let drag = egui::DragValue::new(&mut v)
            .speed(0.1)
            .range(crate::params::A4_MIN..=crate::params::A4_MAX)
            .fixed_decimals(1)
            .suffix(" Hz");
        if ui.add_sized(Vec2::new(78.0, 20.0), drag).changed() {
            set(v);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if ui.add_sized(Vec2::new(38.0, 20.0), egui::Button::new("-0.1")).clicked() {
                set(param.value() - 0.1);
            }
            if ui.add_sized(Vec2::new(38.0, 20.0), egui::Button::new("+0.1")).clicked() {
                set(param.value() + 0.1);
            }
        });
        if ui.add_sized(Vec2::new(78.0, 18.0), egui::Button::new("440.0").small()).clicked() {
            set(440.0);
        }
    });
}

/// 日本語（微分音の入力欄）を表示できるよう、OS の日本語フォントを予備に足す。
/// 見つからなければ何もしない（英数字だけで使える）
fn install_cjk_font(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_owned());
    let candidates = [
        format!("{windir}\\Fonts\\meiryo.ttc"),
        format!("{windir}\\Fonts\\YuGothM.ttc"),
        format!("{windir}\\Fonts\\msgothic.ttc"),
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc".to_owned(),
        "/System/Library/Fonts/Hiragino Sans GB.ttc".to_owned(),
        "/Library/Fonts/Arial Unicode.ttf".to_owned(),
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".to_owned(),
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc".to_owned(),
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc".to_owned(),
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf".to_owned(),
    ];
    let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("cjk".to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push("cjk".to_owned());
    }
    ctx.set_fonts(fonts);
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
