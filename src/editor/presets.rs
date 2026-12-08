//! プリセットの選択・保存の行（タブの右側）と、プリセットのブラウザ。
//!
//! `[<] [名前 ▼] [>] [Save] [Save As…] [Delete]  [ ] Keep tuning`
//! 今の値がプリセットと違えば、名前の後ろに * を付ける。
//!
//! 名前を押すと、ノブの場所（鍵盤の上まで）にブラウザを出す。上に Category / Character / Space の絞り込みの欄（項目の横の数は、
//! ほかの欄の絞り込みでの件数）、その下に検索とお気に入りの切り替え、下にプリセットの一覧。
//! 一覧の行を押すと読み込む（窓は開いたまま。続けて聞き比べられる）。< > は絞り込んだ一覧の中を順に移る。

use std::collections::BTreeSet;
use std::ops::Range;

use nih_plug::prelude::ParamSetter;
use nih_plug_egui::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

use super::microtone::MicrotoneState;
use crate::params::VariablePianoParams;
use crate::preset::{self, Category, Entry, PresetRef};

const COMBO_WIDTH: f32 = 190.0;
const NAME_WIDTH: f32 = 180.0;
const ERROR: Color32 = Color32::from_rgb(240, 110, 100);
const NOTICE: Color32 = Color32::from_rgb(230, 200, 120);

/// ブラウザの色
const ACCENT: Color32 = Color32::from_rgb(214, 150, 40);
const ON_ACCENT: Color32 = Color32::from_rgb(24, 22, 18);
const WINDOW_FILL: Color32 = Color32::from_rgb(22, 23, 27);
const HEADER_FILL: Color32 = Color32::from_rgb(58, 62, 72);
const ROW_ALT: Color32 = Color32::from_rgb(29, 31, 37);
const ROW_HOVER: Color32 = Color32::from_rgb(48, 52, 62);
const TEXT: Color32 = Color32::from_rgb(222, 224, 230);
const WEAK: Color32 = Color32::from_rgb(130, 134, 145);
const FAVORITE: Color32 = Color32::from_rgb(240, 200, 70);

const PANEL_MARGIN: f32 = 8.0;
const FACET_HEIGHT: f32 = 150.0;
const ROW_HEIGHT: f32 = 20.0;
const HEADER_HEIGHT: f32 = 20.0;
const FOOTER_HEIGHT: f32 = 26.0;
const STAR_WIDTH: f32 = 24.0;
/// ユーザーのプリセットの Category 欄の名前
const USER: &str = "User";

/// 絞り込みの欄（並び順）
const FACETS: [&str; 3] = ["Category", "Character", "Space"];

#[derive(Default)]
pub struct PresetState {
    /// 組み込みとユーザーのプリセット（画面を開いたとき・保存や削除の後に読み直す）
    list: Vec<Entry>,
    /// お気に入り（ブラウザの ★）
    favorites: Vec<PresetRef>,
    browser: Browser,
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
        self.favorites = preset::load_favorites();
    }

    fn is_favorite(&self, e: &Entry) -> bool {
        self.favorites.contains(&e.reference())
    }

    fn toggle_favorite(&mut self, r: PresetRef) {
        if let Some(i) = self.favorites.iter().position(|f| *f == r) {
            self.favorites.remove(i);
        } else {
            self.favorites.push(r);
        }
        if let Err(e) = preset::save_favorites(&self.favorites) {
            self.error = Some(format!("Could not save favorites: {e}"));
        }
    }

    /// ブラウザの絞り込みに合うプリセット（`list` の位置）
    fn filtered(&self) -> Vec<usize> {
        (0..self.list.len()).filter(|&i| self.browser.passes(&self.list[i], self.is_favorite(&self.list[i]), None)).collect()
    }
}

struct Browser {
    open: bool,
    /// 欄ごとに選んだ項目（欄の中はどれか、欄どうしはどれも）
    selected: [BTreeSet<String>; 3],
    favorites_only: bool,
    search: String,
    /// 一覧の行を押して読み込んでも窓を閉じない
    keep_open: bool,
    /// 次のフレームで一覧をこの行（絞り込んだ一覧での位置）まで送る
    scroll_to: Option<usize>,
    /// 前のフレームで見えていた一覧の行
    visible: Range<usize>,
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            open: false,
            selected: Default::default(),
            favorites_only: false,
            search: String::new(),
            keep_open: true,
            scroll_to: None,
            visible: 0..0,
        }
    }
}

impl Browser {
    fn any_filter(&self) -> bool {
        self.favorites_only || !self.search.trim().is_empty() || self.selected.iter().any(|s| !s.is_empty())
    }

    fn clear(&mut self) {
        self.selected = Default::default();
        self.favorites_only = false;
        self.search.clear();
    }

    /// 絞り込みに合うか。`skip` の欄の選択は見ない（その欄の項目の数を数えるため）
    fn passes(&self, e: &Entry, favorite: bool, skip: Option<usize>) -> bool {
        if self.favorites_only && !favorite {
            return false;
        }
        let search = self.search.trim().to_lowercase();
        if !search.is_empty()
            && !e.preset.name.to_lowercase().contains(&search)
            && !e.preset.tags.iter().any(|t| t.to_lowercase().contains(&search))
        {
            return false;
        }
        self.selected.iter().enumerate().all(|(f, chosen)| {
            Some(f) == skip || chosen.is_empty() || facet_values(e, f).iter().any(|v| chosen.contains(*v))
        })
    }

    /// 欄の項目を押した: 普通はそれだけを選ぶ（もう一度押すと外す）。Ctrl・Shift では足し引きする
    fn click(&mut self, facet: usize, item: &str, add: bool) {
        let chosen = &mut self.selected[facet];
        if add {
            if !chosen.remove(item) {
                chosen.insert(item.to_owned());
            }
        } else if chosen.len() == 1 && chosen.contains(item) {
            chosen.clear();
        } else {
            chosen.clear();
            chosen.insert(item.to_owned());
        }
    }
}

fn category_label(e: &Entry) -> &str {
    if e.is_user() {
        USER
    } else {
        e.category.map_or("", |c| c.name())
    }
}

/// プリセットの、欄 `facet` での値（Character は印の数だけ）
fn facet_values(e: &Entry, facet: usize) -> Vec<&str> {
    match facet {
        0 => vec![category_label(e)],
        1 => e.preset.tags.iter().map(String::as_str).collect(),
        _ => vec![preset::space_name(&e.preset)],
    }
}

/// 欄に並べる項目: 決まった語のあとに、ユーザーのプリセットにだけある語
fn facet_items(list: &[Entry], facet: usize) -> Vec<String> {
    let mut items: Vec<String> = match facet {
        0 => Category::ALL.iter().map(|c| c.name()).chain([USER]).map(str::to_owned).collect(),
        1 => preset::TAGS.iter().map(|t| (*t).to_owned()).collect(),
        _ => preset::SPACE_NAMES.iter().map(|s| (*s).to_owned()).collect(),
    };
    let extra: BTreeSet<&str> =
        list.iter().flat_map(|e| facet_values(e, facet)).filter(|v| !v.is_empty() && !items.iter().any(|i| i == v)).collect();
    items.extend(extra.into_iter().map(str::to_owned));
    items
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
    let mut load = None;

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
                // 元のプリセットの印を引き継ぐ
                let tags = index.map(|i| state.list[i].preset.tags.clone()).unwrap_or_default();
                save(params, state, &name, tags);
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
                        Ok(()) => {
                            state.error = None;
                            if state.favorites.contains(&current) {
                                state.toggle_favorite(current.clone());
                            }
                        }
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
                let tags = index.map(|i| state.list[i].preset.tags.clone()).unwrap_or_default();
                save(params, state, &current.name, tags);
            } else {
                state.naming = Some(current.name.clone());
                state.focus_name = true;
            }
        }

        // < > は絞り込んだ一覧の中を移る
        let filtered = state.filtered();
        let position = index.and_then(|i| filtered.iter().position(|&j| j == i));
        let step = |d: isize| -> Option<usize> {
            if filtered.is_empty() {
                return None;
            }
            let p = position.map_or(if d > 0 { -1 } else { 0 }, |p| p as isize);
            Some(filtered[(p + d).rem_euclid(filtered.len() as isize) as usize])
        };
        let scope = if state.browser.any_filter() { " (within the browser's filter)" } else { "" };
        if ui.button(">").on_hover_text(format!("Next preset{scope}")).clicked() {
            load = step(1);
        }

        let label = if modified { format!("{} *", current.name) } else { current.name.clone() };
        let name = ui
            .add_sized(
                [COMBO_WIDTH, ui.spacing().interact_size.y],
                egui::Button::new(format!("{label}  ⏷")).selected(state.browser.open).truncate(),
            )
            .on_hover_text(if modified { "Changed since the preset was loaded. Click to browse presets" } else { "Browse presets" });
        if name.clicked() {
            state.browser.open = !state.browser.open;
            if state.browser.open {
                // ほかの所で増えたファイルも出す
                state.refresh();
                state.browser.scroll_to = state.filtered().iter().position(|&j| Some(j) == index);
            }
        }

        if ui.button("<").on_hover_text(format!("Previous preset{scope}")).clicked() {
            load = step(-1);
        }

        if let Some(error) = &state.error {
            ui.label(RichText::new(error).color(ERROR).small());
        } else if state.tuning_kept && state.keep_tuning {
            ui.label(RichText::new("Tuning kept").color(NOTICE).small()).on_hover_text(
                "This preset has a different Tuning A4 or microtuning, which was not loaded because Keep tuning is on",
            );
        }
    });

    if let Some(i) = load {
        load_entry(i, params, setter, state, micro);
    }
}

/// ブラウザを開いているか（開いているあいだ、画面はノブの代わりにブラウザを出す）
pub fn browser_open(state: &PresetState) -> bool {
    state.browser.open
}

/// ブラウザ: 大きさ `size` の場所いっぱいに描く（はみ出さない）
pub fn browser_panel(
    ui: &mut Ui,
    size: Vec2,
    params: &VariablePianoParams,
    setter: &ParamSetter,
    state: &mut PresetState,
    micro: &mut MicrotoneState,
) {
    let current = params.preset.read().map(|p| p.clone()).unwrap_or_default();
    let index = state.list.iter().position(|e| e.reference() == current);
    let modified = index.is_some_and(|i| !preset::matches(&state.list[i].preset, params, state.keep_tuning));
    if let Some(i) = browser(ui, size, state, index, modified) {
        load_entry(i, params, setter, state, micro);
    }
}

/// `list` の `i` 番目のプリセットを読み込む
fn load_entry(i: usize, params: &VariablePianoParams, setter: &ParamSetter, state: &mut PresetState, micro: &mut MicrotoneState) {
    let Some(entry) = state.list.get(i) else {
        return;
    };
    state.tuning_kept = state.keep_tuning && preset::tuning_differs(&entry.preset, params);
    preset::apply(&entry.preset, params, setter, state.keep_tuning);
    set_current(params, entry.reference());
    if !state.keep_tuning {
        micro.load(params);
    }
    state.error = None;
    // < > で移ったときも、開いている一覧をその行まで送る
    state.browser.scroll_to = state.filtered().iter().position(|&j| j == i);
}

/// ブラウザの中身。読み込むプリセット（`list` の位置）を返す
fn browser(ui: &mut Ui, size: Vec2, state: &mut PresetState, current: Option<usize>, modified: bool) -> Option<usize> {
    let mut load = None;
    let mut close = false;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(rect, 4.0, WINDOW_FILL, Stroke::new(1.0_f32, HEADER_FILL), egui::StrokeKind::Inside);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("preset browser")
            .max_rect(rect.shrink(PANEL_MARGIN))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    {
        let ui = &mut child;
        let favorites: Vec<bool> = state.list.iter().map(|e| state.is_favorite(e)).collect();

        // --- 絞り込みの欄 ---
        let columns: Vec<Vec<(String, usize)>> = (0..FACETS.len())
            .map(|f| {
                facet_items(&state.list, f)
                    .into_iter()
                    .map(|item| {
                        let n = state
                            .list
                            .iter()
                            .zip(&favorites)
                            .filter(|(e, &fav)| state.browser.passes(e, fav, Some(f)) && facet_values(e, f).contains(&item.as_str()))
                            .count();
                        (item, n)
                    })
                    .collect()
            })
            .collect();
        let mut clicked = None;
        ui.columns(FACETS.len(), |cols| {
            for (f, col) in cols.iter_mut().enumerate() {
                if let Some((item, add)) = facet_column(col, f, &columns[f], &state.browser.selected[f]) {
                    clicked = Some((f, item, add));
                }
            }
        });
        let mut filter_changed = false;
        if let Some((f, item, add)) = clicked {
            state.browser.click(f, &item, add);
            filter_changed = true;
        }
        ui.add_space(6.0);

        // --- 検索とお気に入り ---
        let mut step = 0isize;
        ui.horizontal(|ui| {
            let fav = RichText::new("★ Favorites").color(if state.browser.favorites_only { FAVORITE } else { TEXT });
            if ui.selectable_label(state.browser.favorites_only, fav).on_hover_text("Show only favorite presets").clicked() {
                state.browser.favorites_only = !state.browser.favorites_only;
                filter_changed = true;
            }
            let search = ui.add(
                egui::TextEdit::singleline(&mut state.browser.search)
                    .desired_width(220.0)
                    .hint_text("Search name or character"),
            );
            if search.changed() {
                filter_changed = true;
            }
            // 検索欄にいるあいだは ↑↓ で一覧を移り、Enter で閉じる（ほかでは ↑↓ は PC キーのベロシティ）
            if search.has_focus() {
                ui.input(|i| {
                    if i.key_pressed(egui::Key::ArrowDown) {
                        step = 1;
                    } else if i.key_pressed(egui::Key::ArrowUp) {
                        step = -1;
                    }
                });
            }
            if search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                close = true;
            }
            if ui.add_enabled(state.browser.any_filter(), egui::Button::new("Clear")).on_hover_text("Clear all filters").clicked() {
                state.browser.clear();
                filter_changed = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let n = (0..state.list.len()).filter(|&i| state.browser.passes(&state.list[i], favorites[i], None)).count();
                ui.label(RichText::new(format!("{n} / {}", state.list.len())).color(WEAK));
            });
        });
        let filtered: Vec<usize> = (0..state.list.len()).filter(|&i| state.browser.passes(&state.list[i], favorites[i], None)).collect();
        let position = current.and_then(|c| filtered.iter().position(|&j| j == c));
        if filter_changed {
            state.browser.scroll_to = position;
        }
        if step != 0 && !filtered.is_empty() {
            let p = position.map_or(if step > 0 { -1 } else { 0 }, |p| p as isize);
            let next = (p + step).rem_euclid(filtered.len() as isize) as usize;
            load = Some(filtered[next]);
        }
        ui.add_space(4.0);

        // --- 一覧 ---
        let list_height = ui.available_height() - FOOTER_HEIGHT - HEADER_HEIGHT;
        let width = ui.available_width();
        let cols = ListColumns::new(width);
        list_header(ui, width, &cols);
        let mut area = egui::ScrollArea::vertical()
            .id_salt("preset list")
            .auto_shrink([false, false])
            .max_height(list_height.max(ROW_HEIGHT * 3.0));
        if let Some(row) = state.browser.scroll_to.take() {
            let visible = state.browser.visible.clone();
            // 見えていれば動かさない。見えていなければ、その行が上から 2 行目に来るように
            if !(visible.start < row && row + 1 < visible.end) {
                area = area.vertical_scroll_offset((row as f32 - 1.0).max(0.0) * ROW_HEIGHT);
            }
        }
        let mut toggle = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            area.show_rows(ui, ROW_HEIGHT, filtered.len(), |ui, range| {
                state.browser.visible = range.clone();
                for row in range {
                    let i = filtered[row];
                    let e = &state.list[i];
                    let selected = Some(i) == current;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::click());
                    let star = Rect::from_min_size(rect.min, Vec2::new(STAR_WIDTH, ROW_HEIGHT));
                    let on_star = resp.hover_pos().is_some_and(|p| star.contains(p));
                    paint_row(ui, rect, &cols, e, row, selected, selected && modified, favorites[i], resp.hovered(), on_star);
                    if resp.clicked() {
                        if on_star {
                            toggle = Some(e.reference());
                        } else {
                            load = Some(i);
                            if !state.browser.keep_open {
                                close = true;
                            }
                        }
                    } else if resp.double_clicked() && !on_star {
                        close = true;
                    }
                    if on_star {
                        resp.on_hover_text(if favorites[i] { "Remove from favorites" } else { "Add to favorites" });
                    }
                }
                if filtered.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new("No presets match the filter").color(WEAK));
                }
            });
        });
        if let Some(r) = toggle {
            state.toggle_favorite(r);
        }

        // --- 下の行 ---
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut state.browser.keep_open, "Keep open")
                .on_hover_text("Keep the browser open after loading a preset, to compare presets one after another");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").on_hover_text("Back to the knobs (also Esc, or double-click a preset)").clicked() {
                    close = true;
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Click: load   Ctrl+click a filter: pick several").small().color(WEAK));
            });
        });
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if close {
        state.browser.open = false;
    }
    load
}

/// 絞り込みの欄 1 つ。押した項目と、足し引きか（Ctrl・Shift）を返す
fn facet_column(ui: &mut Ui, facet: usize, items: &[(String, usize)], chosen: &BTreeSet<String>) -> Option<(String, bool)> {
    let width = ui.available_width();
    let (header, _) = ui.allocate_exact_size(Vec2::new(width, HEADER_HEIGHT), Sense::hover());
    ui.painter().rect_filled(header, 0.0, HEADER_FILL);
    ui.painter().text(
        header.left_center() + Vec2::new(6.0, 0.0),
        Align2::LEFT_CENTER,
        FACETS[facet],
        FontId::proportional(13.0),
        TEXT,
    );
    if !chosen.is_empty() {
        ui.painter().text(
            header.right_center() - Vec2::new(6.0, 0.0),
            Align2::RIGHT_CENTER,
            format!("{} selected", chosen.len()),
            FontId::proportional(11.0),
            ACCENT,
        );
    }
    let mut clicked = None;
    egui::ScrollArea::vertical()
        .id_salt(("facet", facet))
        .auto_shrink([false, false])
        .max_height(FACET_HEIGHT - HEADER_HEIGHT)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (item, n) in items {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, ROW_HEIGHT), Sense::click());
                let on = chosen.contains(item);
                let painter = ui.painter();
                if on {
                    painter.rect(rect.shrink(1.0), 2.0, ACCENT.gamma_multiply(0.18), Stroke::new(1.0_f32, ACCENT), egui::StrokeKind::Inside);
                } else if resp.hovered() {
                    painter.rect_filled(rect, 0.0, ROW_HOVER);
                }
                let color = if on {
                    ACCENT
                } else if *n == 0 {
                    WEAK.gamma_multiply(0.7)
                } else {
                    TEXT
                };
                painter.text(rect.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, item, FontId::proportional(13.0), color);
                painter.text(
                    rect.right_center() - Vec2::new(8.0, 0.0),
                    Align2::RIGHT_CENTER,
                    n.to_string(),
                    FontId::proportional(11.0),
                    if on { ACCENT } else { WEAK },
                );
                if resp.clicked() {
                    let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
                    clicked = Some((item.clone(), add));
                }
            }
        });
    clicked
}

/// 一覧の列の左端と幅
struct ListColumns {
    name: (f32, f32),
    category: (f32, f32),
    character: (f32, f32),
    space: (f32, f32),
}

impl ListColumns {
    fn new(width: f32) -> Self {
        let rest = width - STAR_WIDTH;
        let name = rest * 0.34;
        let category = rest * 0.17;
        let space = rest * 0.13;
        let character = rest - name - category - space;
        let x0 = STAR_WIDTH;
        Self {
            name: (x0, name),
            category: (x0 + name, category),
            character: (x0 + name + category, character),
            space: (x0 + name + category + character, space),
        }
    }
}

fn list_header(ui: &mut Ui, width: f32, cols: &ListColumns) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEADER_HEIGHT), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, HEADER_FILL);
    painter.text(
        rect.left_center() + Vec2::new(STAR_WIDTH / 2.0, 0.0),
        Align2::CENTER_CENTER,
        "★",
        FontId::proportional(12.0),
        WEAK,
    );
    for (title, (x, _)) in [("Name", cols.name), ("Category", cols.category), ("Character", cols.character), ("Space", cols.space)] {
        let at = Pos2::new(rect.left() + x, rect.center().y);
        painter.vline(at.x, rect.y_range(), Stroke::new(1.0_f32, WINDOW_FILL));
        painter.text(at + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(13.0), TEXT);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_row(
    ui: &Ui,
    rect: Rect,
    cols: &ListColumns,
    e: &Entry,
    row: usize,
    selected: bool,
    modified: bool,
    favorite: bool,
    hovered: bool,
    on_star: bool,
) {
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 0.0, ACCENT);
    } else if hovered {
        painter.rect_filled(rect, 0.0, ROW_HOVER);
    } else if row % 2 == 1 {
        painter.rect_filled(rect, 0.0, ROW_ALT);
    }
    let (text, weak) = if selected { (ON_ACCENT, ON_ACCENT.gamma_multiply(0.8)) } else { (TEXT, WEAK) };

    let star_color = if favorite {
        if selected {
            ON_ACCENT
        } else {
            FAVORITE
        }
    } else if on_star {
        TEXT
    } else {
        weak.gamma_multiply(0.6)
    };
    painter.text(
        rect.left_center() + Vec2::new(STAR_WIDTH / 2.0, 0.0),
        Align2::CENTER_CENTER,
        if favorite || on_star { "★" } else { "☆" },
        FontId::proportional(13.0),
        star_color,
    );

    let cell = |(x, w): (f32, f32), s: &str, color: Color32, font: FontId| {
        let r = Rect::from_min_size(Pos2::new(rect.left() + x, rect.top()), Vec2::new(w, rect.height()));
        painter.with_clip_rect(r.shrink2(Vec2::new(4.0, 0.0)).intersect(painter.clip_rect())).text(
            r.left_center() + Vec2::new(6.0, 0.0),
            Align2::LEFT_CENTER,
            s,
            font,
            color,
        );
    };
    let name = if modified { format!("{} *", e.preset.name) } else { e.preset.name.clone() };
    let name_font = if selected { FontId::proportional(13.5) } else { FontId::proportional(13.0) };
    cell(cols.name, &name, text, name_font);
    cell(cols.category, category_label(e), weak, FontId::proportional(12.0));
    cell(cols.character, &e.preset.tags.join(", "), weak, FontId::proportional(12.0));
    cell(cols.space, preset::space_name(&e.preset), weak, FontId::proportional(12.0));
}

fn save(params: &VariablePianoParams, state: &mut PresetState, name: &str, tags: Vec<String>) {
    let mut p = preset::capture(params, name);
    p.tags = tags;
    match preset::save_user(&p) {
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
