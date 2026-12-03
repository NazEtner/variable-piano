//! 音声処理スレッドと GUI のあいだで受け渡す状態。
//!
//! どちらの側もロックや確保をしないよう、すべて原子変数で持つ。

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

use nih_plug::prelude::AtomicF32;

pub struct SharedState {
    /// 発音中の鍵（音声 → GUI）
    sounding: [AtomicBool; 128],
    /// 出力のピーク（線形、減衰付き。音声 → GUI）
    pub peak: AtomicF32,
    /// 発音中のボイス数（音声 → GUI）
    pub voices: AtomicU32,
    /// 最後に弾かれた鍵（音声 → GUI。倍音表示の基準）
    pub last_note: AtomicU8,
    /// GUI の鍵盤からの打鍵要求: 0 = なし、1…127 = ベロシティ（GUI → 音声）
    note_on: [AtomicU8; 128],
    /// GUI の鍵盤からの離鍵要求（GUI → 音声）
    note_off: [AtomicBool; 128],
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            sounding: std::array::from_fn(|_| AtomicBool::new(false)),
            peak: AtomicF32::new(0.0),
            voices: AtomicU32::new(0),
            last_note: AtomicU8::new(60),
            note_on: std::array::from_fn(|_| AtomicU8::new(0)),
            note_off: std::array::from_fn(|_| AtomicBool::new(false)),
        }
    }
}

impl SharedState {
    pub fn is_sounding(&self, note: u8) -> bool {
        self.sounding[note as usize & 127].load(Ordering::Relaxed)
    }

    pub fn set_sounding(&self, notes: &[bool; 128]) {
        for (a, &b) in self.sounding.iter().zip(notes) {
            a.store(b, Ordering::Relaxed);
        }
    }

    /// GUI から打鍵を要求する（`velocity` は 0…1）
    pub fn request_note_on(&self, note: u8, velocity: f32) {
        let v = (velocity.clamp(0.0, 1.0) * 127.0).round().max(1.0) as u8;
        self.note_on[note as usize & 127].store(v, Ordering::Release);
    }

    pub fn request_note_off(&self, note: u8) {
        self.note_off[note as usize & 127].store(true, Ordering::Release);
    }

    /// 溜まった要求を取り出す（音声側）。`Some(velocity)` が打鍵、`None` が離鍵。
    /// 同じ鍵の打鍵と離鍵が両方あれば、打鍵を先に渡す
    pub fn drain_requests(&self, mut request: impl FnMut(u8, Option<f32>)) {
        for note in 0..128u8 {
            let v = self.note_on[note as usize].swap(0, Ordering::Acquire);
            if v > 0 {
                request(note, Some(v as f32 / 127.0));
            }
            if self.note_off[note as usize].swap(false, Ordering::Acquire) {
                request(note, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_drained_once_in_order() {
        let s = SharedState::default();
        s.request_note_on(60, 1.0);
        s.request_note_off(60);
        s.request_note_on(72, 0.0);
        let mut got = Vec::new();
        s.drain_requests(|n, v| got.push((n, v)));
        assert_eq!(got, vec![(60, Some(1.0)), (60, None), (72, Some(1.0 / 127.0))]);
        s.drain_requests(|_, _| panic!("already drained"));
    }
}
