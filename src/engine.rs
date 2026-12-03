//! 音源全体: ボイス群・共鳴弦・響板をまとめ、MIDI を受けてステレオを出す。

pub mod allocator;

use crate::body::{
    frame::{FrameBody, N_DRIVES},
    soundboard::Soundboard,
    sympathetic::Sympathetic,
};
use crate::patch::Patch;
use crate::physics::stretch::StretchTable;
use crate::space::Reverb;
use allocator::VoicePool;

/// 係数を再計算する間隔（docs/DESIGN.md §2）
pub const BLOCK: usize = 32;
pub const MAX_VOICES: usize = 32;

pub struct Engine {
    fs: f32,
    patch: Patch,
    pool: VoicePool,
    sympathetic: Sympathetic,
    soundboard: Soundboard,
    frame_body: FrameBody,
    reverb: Reverb,
    /// ストレッチの表（Stiffness・Stretch が変わったときだけ作り直す）
    stretch: StretchTable,
    sustain: bool,
    keys_down: [bool; 128],
    bridge: [f32; BLOCK],
    body: [f32; BLOCK],
    /// 打鍵音など、アクションと枠を伝わって筐体に入る音（響板には駒とは別の場所から入る）
    frame: [f32; BLOCK],
    /// 枠・アクションの共振の入力点ごとの衝撃
    impact: [[f32; BLOCK]; N_DRIVES],
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            fs: sample_rate,
            patch: Patch::default(),
            pool: VoicePool::new(MAX_VOICES),
            sympathetic: Sympathetic::new(),
            soundboard: Soundboard::new(sample_rate),
            frame_body: FrameBody::new(sample_rate),
            reverb: Reverb::new(sample_rate),
            stretch: StretchTable::default(),
            sustain: false,
            keys_down: [false; 128],
            bridge: [0.0; BLOCK],
            body: [0.0; BLOCK],
            frame: [0.0; BLOCK],
            impact: [[0.0; BLOCK]; N_DRIVES],
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.fs
    }

    pub fn reset(&mut self) {
        self.pool.kill_all();
        self.sympathetic.reset();
        self.soundboard.reset();
        self.frame_body.reset();
        self.reverb.reset();
        self.sustain = false;
        self.keys_down = [false; 128];
    }

    /// 発音中のボイス数
    pub fn active_voices(&self) -> usize {
        self.pool.active_count()
    }

    /// 発音中の鍵（ボイスが鳴っている鍵）
    pub fn sounding_notes(&self) -> [bool; 128] {
        let mut notes = [false; 128];
        for v in self.pool.iter().filter(|v| v.is_active()) {
            notes[v.note as usize & 127] = true;
        }
        notes
    }

    /// `velocity` は 0 … 1。同じ鍵の再打鍵は同じボイス（同じ弦）を叩き直す。
    pub fn note_on(&mut self, note: u8, velocity: f32) {
        let note = note.min(127);
        self.keys_down[note as usize] = true;
        let (voice, age) = self.pool.allocate(note);
        voice.strike(note, velocity, age, &self.patch, self.fs, self.sustain);
    }

    pub fn note_off(&mut self, note: u8) {
        let note = note.min(127);
        self.keys_down[note as usize] = false;
        if let Some(v) = self.pool.find_key_down(note) {
            v.release(&self.patch, self.fs);
        }
    }

    /// サステインペダル（CC64）
    pub fn set_sustain(&mut self, down: bool) {
        self.sustain = down;
    }

    pub fn all_notes_off(&mut self) {
        for note in 0..128u8 {
            self.note_off(note);
        }
        self.sustain = false;
    }

    /// 任意の長さのステレオ出力を書く（内部では BLOCK ごとに区切る）
    pub fn render(&mut self, patch: &Patch, left: &mut [f32], right: &mut [f32]) {
        self.patch = *patch;
        self.stretch.refresh(patch.log_b, patch.stiffness_tracking, patch.stretch);
        self.patch.stretch_table = self.stretch;
        let len = left.len().min(right.len());
        let mut start = 0;
        while start < len {
            let end = (start + BLOCK).min(len);
            self.render_block(&mut left[start..end], &mut right[start..end]);
            start = end;
        }
    }

    fn render_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len();
        let patch = self.patch;
        let bridge = &mut self.bridge[..n];
        let body = &mut self.body[..n];
        let frame = &mut self.frame[..n];
        bridge.fill(0.0);
        body.fill(0.0);
        frame.fill(0.0);
        for x in self.impact.iter_mut() {
            x.fill(0.0);
        }

        let mut sounding = [false; 128];
        for v in self.pool.active_mut() {
            v.update_coeffs(&patch, self.fs, self.sustain);
            v.render(bridge, frame, &mut self.impact);
            if v.is_active() {
                sounding[v.note as usize] = true;
            }
        }

        // ダンパーが上がっている弦: ペダル中は全部、そうでなければ押さえている鍵
        // （最高音域にはダンパーがないので、いつも上がっている）
        let mut undamped = if self.sustain { [true; 128] } else { self.keys_down };
        for (note, u) in undamped.iter_mut().enumerate() {
            *u |= !patch.has_damper(note as u8);
        }
        self.sympathetic.update(&patch, self.fs, &undamped, &sounding);
        self.sympathetic.render(&self.bridge[..n], &mut self.body[..n]);
        // 共鳴弦の音も駒の力の一部（響板を通さない成分にも入れる）
        // body には現時点で共鳴弦が入っているので、弦の音を足して駒からの響板入力にする
        let bridge = &self.bridge[..n];
        let body = &mut self.body[..n];
        for (b, d) in body.iter_mut().zip(bridge) {
            *b += d;
        }

        // 枠・アクションの共振（打鍵音の「コッ」）は、響板の枠からの入力点に入る
        self.frame_body.render(&self.impact, &mut self.frame[..n]);

        self.soundboard.configure(patch.body_size);
        self.soundboard
            .render(&self.bridge[..n], &self.body[..n], &self.frame[..n], patch.body_mix, patch.gain, left, right);

        self.reverb.configure(patch.space, patch.space_size);
        self.reverb.process(left, right, patch.space_mix);
    }
}
