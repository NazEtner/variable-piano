//! プリセットの選択・保存の行（タブの右側）。
//!
//! `[<] [名前 ▼] [>] [Save] [Save As…] [Delete]  [ ] Keep tuning`
//! 今の値がプリセットと違えば、名前の後ろに * を付ける。

use nih_plug::prelude::ParamSetter;
use nih_plug_egui::egui::{self, Color32, RichText, Ui};

use super::microtone::MicrotoneState;
use crate::params::VariablePianoParams;
use crate::preset::{self, Entry, PresetRef};

const COMBO_WIDTH: f32 = 190.0;
const NAME_WIDTH: f32 = 180.0;
const ERROR: Color32 = Color32::from_rgb(240, 110, 100);
const NOTICE: Color32 = Color32::from_rgb(230, 200, 120);
/// プルダウンの高さ（長いときはスクロールする）
const LIST_HEIGHT: f32 = 520.0;

#[derive(Default)]
pub struct PresetState {
    /// 組み込みとユーザーのプリセット（画面を開いたとき・保存や削除の後に読み直す）
    list: Vec<Entry>,
    /// Save As の名前の入力中
    naming: Option<String>,
    /// 名前の入力欄を出した最初のフレーム（入力欄を選んでおく）
    focus_name: bool,
    /// 削除の確認中
    confirm_delete: bool,
    /// 読み込むとき A4 と微分音を変えない
    keep_tuning: bool,
    /// 直前の保存・削除の失敗
    error: Option<String>,
    /// 直前の読み込みで、Keep tuning のため調律を変えなかった
    tuning_kept: bool,
}

impl PresetState {
    pub fn refresh(&mut self) {
        self.list = preset::all();
    }
}

pub fn preset_bar(
    ui: &mut Ui,
    params: &VariablePianoParams,
    setter: &ParamSetter,
    state: &mut PresetState,
    micro: &mut MicrotoneState,
) {
    let current = params.preset.read().map(|p| p.clone()).unwrap_or_default();
    let index = state.list.iter().position(|e| e.reference() == current);
    let modified = index.is_some_and(|i| !preset::matches(&state.list[i].preset, params, state.keep_tuning));

    // 右から左へ並べる
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;

        if let Some(name) = &mut state.naming {
            let cancel = ui.button("Cancel").clicked();
            let ok = ui.button("OK").clicked();
            let edit = ui.add(egui::TextEdit::singleline(name).desired_width(NAME_WIDTH).hint_text("Preset name"));
            if std::mem::take(&mut state.focus_name) {
                edit.request_focus();
            }
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.label("Save as");
            if cancel {
                state.naming = None;
            } else if (ok || enter) && !name.trim().is_empty() {
                let name = name.trim().to_owned();
                state.naming = None;
                save(params, state, &name);
            }
            return;
        }

        if state.confirm_delete {
            let no = ui.button("No").clicked();
            let yes = ui.button("Delete").clicked();
            ui.label(RichText::new(format!("Delete \"{}\"?", current.name)).color(ERROR));
            if yes {
                if let Some(path) = index.and_then(|i| state.list[i].path.clone()) {
                    match std::fs::remove_file(&path) {
                        Ok(()) => state.error = None,
                        Err(e) => state.error = Some(format!("Could not delete: {e}")),
                    }
                }
                state.refresh();
            }
            if yes || no {
                state.confirm_delete = false;
            }
            return;
        }

        ui.checkbox(&mut state.keep_tuning, "Keep tuning")
            .on_hover_text("Loading a preset leaves Tuning A4 and the microtuning as they are");
        ui.add_space(6.0);

        let is_user = index.is_some_and(|i| state.list[i].is_user());
        if ui
            .add_enabled(is_user, egui::Button::new("Delete"))
            .on_hover_text("Delete this user preset")
            .on_disabled_hover_text("Factory presets cannot be deleted")
            .clicked()
        {
            state.confirm_delete = true;
        }
        if ui.button("Save As…").on_hover_text("Save the current sound as a new user preset").clicked() {
            state.naming = Some(current.name.clone());
            state.focus_name = true;
        }
        let save_hint = if is_user { "Overwrite this user preset" } else { "Save as a new user preset" };
        if ui.button("Save").on_hover_text(save_hint).clicked() {
            if is_user {
                save(params, state, &current.name);
            } else {
                state.naming = Some(current.name.clone());
                state.focus_name = true;
            }
        }

        let count = state.list.len();
        let step = |d: isize| -> Option<usize> {
            if count == 0 {
                return None;
            }
            let i = index.map_or(if d > 0 { -1 } else { 0 }, |i| i as isize);
            Some((i + d).rem_euclid(count as isize) as usize)
        };
        let mut load = None;
        if ui.button(">").on_hover_text("Next preset").clicked() {
            load = step(1);
        }

        let label = if modified { format!("{} *", current.name) } else { current.name.clone() };
        let combo = egui::ComboBox::from_id_salt("preset")
            .width(COMBO_WIDTH)
            .selected_text(label)
            .height(LIST_HEIGHT)
            .show_ui(ui, |ui| {
                let mut user_header = false;
                let mut category = None;
                for (i, e) in state.list.iter().enumerate() {
                    if e.is_user() && !user_header {
                        user_header = true;
                        ui.separator();
                        ui.label(RichText::new("User").small().weak());
                    }
                    if e.category.is_some() && e.category != category {
                        if category.is_some() {
                            ui.separator();
                        }
                        category = e.category;
                        ui.label(RichText::new(e.category.map_or("", |c| c.name())).small().weak());
                    }
                    if ui.selectable_label(Some(i) == index, &e.preset.name).clicked() {
                        load = Some(i);
                    }
                }
                if !user_header {
                    ui.separator();
                    ui.label(RichText::new("No user presets yet").small().weak());
                }
            });
        if combo.response.clicked() {
            // ほかの所で増えたファイルも出す
            state.refresh();
        }
        if modified {
            combo.response.on_hover_text("Changed since the preset was loaded");
        }

        if ui.button("<").on_hover_text("Previous preset").clicked() {
            load = step(-1);
        }

        if let Some(error) = &state.error {
            ui.label(RichText::new(error).color(ERROR).small());
        } else if state.tuning_kept && state.keep_tuning {
            ui.label(RichText::new("Tuning kept").color(NOTICE).small()).on_hover_text(
                "This preset has a different Tuning A4 or microtuning, which was not loaded because Keep tuning is on",
            );
        }

        if let Some(entry) = load.and_then(|i| state.list.get(i)) {
            state.tuning_kept = state.keep_tuning && preset::tuning_differs(&entry.preset, params);
            preset::apply(&entry.preset, params, setter, state.keep_tuning);
            set_current(params, entry.reference());
            if !state.keep_tuning {
                micro.load(params);
            }
            state.error = None;
        }
    });
}

fn save(params: &VariablePianoParams, state: &mut PresetState, name: &str) {
    match preset::save_user(&preset::capture(params, name)) {
        Ok(_) => {
            state.error = None;
            set_current(params, PresetRef { name: name.to_owned(), user: true });
        }
        Err(e) => state.error = Some(format!("Could not save: {e}")),
    }
    state.refresh();
}

fn set_current(params: &VariablePianoParams, r: PresetRef) {
    if let Ok(mut p) = params.preset.write() {
        *p = r;
    }
}
