//! 88 鍵の鍵盤。発音中の鍵が光り、クリックで鳴らせる（鍵の手前ほど強く鳴る）。

use nih_plug_egui::egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::patch::MicroMap;
use crate::shared::SharedState;

const LOWEST: u8 = 21;
const HIGHEST: u8 = 108;
const SOUNDING: Color32 = Color32::from_rgb(110, 190, 255);
const PRESSED: Color32 = Color32::from_rgb(255, 170, 80);
/// 微分音を割り当てた鍵
const MICRO_WHITE: Color32 = Color32::from_rgb(170, 230, 215);
const MICRO_BLACK: Color32 = Color32::from_rgb(40, 110, 95);
/// PC のキーボードで鳴らせる範囲の印
const PC_RANGE: Color32 = Color32::from_rgb(255, 170, 80);

#[derive(Default)]
pub struct KeyboardState {
    pressed: Option<u8>,
}

fn is_black(note: u8) -> bool {
    matches!(note % 12, 1 | 3 | 6 | 8 | 10)
}

struct Layout {
    rect: Rect,
    white_w: f32,
}

impl Layout {
    /// 鍵の左端から数えた白鍵の番号
    fn white_index(note: u8) -> usize {
        (LOWEST..note).filter(|&n| !is_black(n)).count()
    }

    fn key_rect(&self, note: u8) -> Rect {
        let x = self.rect.left() + Self::white_index(note) as f32 * self.white_w;
        if is_black(note) {
            let w = self.white_w * 0.62;
            Rect::from_min_size(Pos2::new(x - w / 2.0, self.rect.top()), Vec2::new(w, self.rect.height() * 0.62))
        } else {
            Rect::from_min_size(Pos2::new(x, self.rect.top()), Vec2::new(self.white_w, self.rect.height()))
        }
    }

    fn hit(&self, pos: Pos2) -> Option<u8> {
        let blacks = (LOWEST..=HIGHEST).filter(|&n| is_black(n));
        let whites = (LOWEST..=HIGHEST).filter(|&n| !is_black(n));
        blacks.chain(whites).find(|&n| self.key_rect(n).contains(pos))
    }
}

/// `pc_range`: PC のキーボードで鳴らせる鍵の範囲（鍵盤の下に印を付ける）
pub fn keyboard(
    ui: &mut Ui,
    size: Vec2,
    shared: &SharedState,
    state: &mut KeyboardState,
    micro: &MicroMap,
    pc_range: Option<(u8, u8)>,
) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let n_white = (LOWEST..=HIGHEST).filter(|&n| !is_black(n)).count();
    let layout = Layout { rect, white_w: rect.width() / n_white as f32 };

    // マウスで弾く（押したまま横に動かすとグリッサンド）
    let target = if response.is_pointer_button_down_on() {
        response.interact_pointer_pos().and_then(|p| layout.hit(p).map(|n| (n, p)))
    } else {
        None
    };
    match (state.pressed, target) {
        (Some(old), Some((new, _))) if old == new => {}
        (old, new) => {
            if let Some(old) = old {
                shared.request_note_off(old);
            }
            state.pressed = None;
            if let Some((note, pos)) = new {
                let key = layout.key_rect(note);
                let velocity = 0.2 + 0.8 * ((pos.y - key.top()) / key.height()).clamp(0.0, 1.0);
                shared.request_note_on(note, velocity);
                state.pressed = Some(note);
            }
        }
    }

    let painter = ui.painter_at(rect);
    let fill = |note: u8, base: Color32| {
        if state.pressed == Some(note) {
            PRESSED
        } else if shared.is_sounding(note) {
            SOUNDING
        } else {
            base
        }
    };
    for note in (LOWEST..=HIGHEST).filter(|&n| !is_black(n)) {
        let r = layout.key_rect(note);
        let base = if micro.is_mapped(note) { MICRO_WHITE } else { Color32::from_gray(232) };
        painter.rect_filled(r.shrink(0.5), 2.0, fill(note, base));
        painter.rect_stroke(r, 2.0, Stroke::new(1.0_f32, Color32::from_gray(40)), StrokeKind::Inside);
        if note % 12 == 0 {
            painter.text(
                Pos2::new(r.center().x, r.bottom() - 8.0),
                Align2::CENTER_CENTER,
                format!("C{}", note / 12 - 1),
                FontId::proportional(9.0),
                Color32::from_gray(90),
            );
        }
    }
    for note in (LOWEST..=HIGHEST).filter(|&n| is_black(n)) {
        let r = layout.key_rect(note);
        let base = if micro.is_mapped(note) { MICRO_BLACK } else { Color32::from_gray(28) };
        painter.rect_filled(r, 2.0, fill(note, base));
    }
    if let Some((low, high)) = pc_range {
        let (low, high) = (low.max(LOWEST), high.min(HIGHEST));
        if low <= high {
            let left = layout.key_rect(low).left();
            let right = (low..=high).map(|n| layout.key_rect(n).right()).fold(left, f32::max);
            let bar = Rect::from_min_max(Pos2::new(left, rect.bottom() - 3.0), Pos2::new(right, rect.bottom()));
            painter.rect_filled(bar, 1.0, PC_RANGE);
        }
    }
}
