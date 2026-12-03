//! ボイスの割り当て。
//!
//! - 同じ鍵がまだ鳴っていればそのボイス（＝同じ弦）を叩き直す
//! - 空きがなければ、ダンパーが下りているものの中で一番小さい音、なければ一番古い音を奪う

use crate::voice::Voice;

pub struct VoicePool {
    voices: Vec<Voice>,
    counter: u64,
}

impl VoicePool {
    pub fn new(n: usize) -> Self {
        Self {
            voices: (0..n).map(|_| Voice::new()).collect(),
            counter: 0,
        }
    }

    pub fn kill_all(&mut self) {
        for v in &mut self.voices {
            v.kill();
        }
    }

    pub fn active_count(&self) -> usize {
        self.voices.iter().filter(|v| v.is_active()).count()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Voice> {
        self.voices.iter()
    }

    pub fn active_mut(&mut self) -> impl Iterator<Item = &mut Voice> {
        self.voices.iter_mut().filter(|v| v.is_active())
    }

    pub fn find_key_down(&mut self, note: u8) -> Option<&mut Voice> {
        self.voices
            .iter_mut()
            .find(|v| v.is_active() && v.note == note && v.is_key_down())
    }

    /// 鍵 `note` を鳴らすボイスと、その発音順の番号を返す
    pub fn allocate(&mut self, note: u8) -> (&mut Voice, u64) {
        self.counter += 1;
        let age = self.counter;
        let idx = self
            .voices
            .iter()
            .position(|v| v.is_active() && v.note == note)
            .or_else(|| self.voices.iter().position(|v| !v.is_active()))
            .or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.is_damped())
                    .min_by(|a, b| a.1.loudness().total_cmp(&b.1.loudness()))
                    .map(|(i, _)| i)
            })
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });
        let v = &mut self.voices[idx];
        if v.note != note {
            v.kill();
        }
        (v, age)
    }
}
