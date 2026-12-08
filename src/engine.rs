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
use crate::voice::Pedals;
use allocator::VoicePool;

/// 係数を再計算する間隔（docs/DESIGN.md §2）
pub const BLOCK: usize = 32;
pub const MAX_VOICES: usize = 32;
/// サステインペダル（CC64）の位置 0…1 のうち、ダンパーが弦から離れ始める位置と離れきる位置。
/// その間がハーフペダル（フェルトが弦に軽く触れたまま）
const HALF_PEDAL_START: f32 = 0.25;
const HALF_PEDAL_END: f32 = 0.75;

/// サステインペダルの位置 0…1 → ダンパーが上がっている度合い 0…1
fn sustain_lift(position: f32) -> f32 {
    let x = ((position - HALF_PEDAL_START) / (HALF_PEDAL_END - HALF_PEDAL_START)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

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
    /// サステインペダル（CC64）の位置 0…1
    sustain: f32,
    /// ソステヌートペダル（CC66）
    sostenuto: bool,
    /// ソステヌートを踏んだときに押さえていた鍵（離すまでダンパーが上がったまま）
    sostenuto_held: [bool; 128],
    /// ソフトペダル（CC67）0…1
    soft: f32,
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
            sustain: 0.0,
            sostenuto: false,
            sostenuto_held: [false; 128],
            soft: 0.0,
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
        self.release_pedals();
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
        let pedals = Pedals { lift: self.pedal_lift(note), soft: self.soft };
        let (voice, age) = self.pool.allocate(note);
        voice.strike(note, velocity, age, &self.patch, self.fs, pedals);
    }

    pub fn note_off(&mut self, note: u8) {
        let note = note.min(127);
        self.keys_down[note as usize] = false;
        if let Some(v) = self.pool.find_key_down(note) {
            v.release(&self.patch, self.fs);
        }
    }

    /// サステインペダル（CC64）。`position` は 0（離す）… 1（踏みきる）。途中はハーフペダル
    pub fn set_sustain(&mut self, position: f32) {
        self.sustain = position.clamp(0.0, 1.0);
    }

    /// ソステヌートペダル（CC66）。踏んだときに押さえている鍵だけ、離すまでダンパーを上げておく
    pub fn set_sostenuto(&mut self, down: bool) {
        if down && !self.sostenuto {
            self.sostenuto_held = self.keys_down;
        } else if !down {
            self.sostenuto_held = [false; 128];
        }
        self.sostenuto = down;
    }

    /// ソフトペダル（CC67、ウナ・コルダ）0…1。踏んだ後の打鍵にだけ効く
    pub fn set_soft(&mut self, amount: f32) {
        self.soft = amount.clamp(0.0, 1.0);
    }

    pub fn all_notes_off(&mut self) {
        for note in 0..128u8 {
            self.note_off(note);
        }
        self.release_pedals();
    }

    fn release_pedals(&mut self) {
        self.sustain = 0.0;
        self.set_sostenuto(false);
        self.soft = 0.0;
    }

    /// ペダル（サステイン・ソステヌート）が鍵 `note` のダンパーを上げている度合い 0…1
    fn pedal_lift(&self, note: u8) -> f32 {
        if self.sostenuto_held[note as usize & 127] {
            1.0
        } else {
            sustain_lift(self.sustain)
        }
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
        let mut pedal_lift = [0.0f32; 128];
        for (note, l) in pedal_lift.iter_mut().enumerate() {
            *l = self.pedal_lift(note as u8);
        }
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
            v.update_coeffs(&patch, self.fs, pedal_lift[v.note as usize & 127]);
            v.render(bridge, frame, &mut self.impact);
            if v.is_active() {
                sounding[v.note as usize] = true;
            }
        }

        // ダンパーが上がっている度合い: 押さえている鍵は上がりきり、それ以外はペダルしだい
        // （最高音域にはダンパーがないので、いつも上がっている）
        let mut lift = pedal_lift;
        for (note, l) in lift.iter_mut().enumerate() {
            if self.keys_down[note] || !patch.has_damper(note as u8) {
                *l = 1.0;
            }
        }
        self.sympathetic.update(&patch, self.fs, &lift, &sounding);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustain_curve_has_a_half_pedal_range() {
        assert_eq!(sustain_lift(0.0), 0.0);
        assert_eq!(sustain_lift(HALF_PEDAL_START), 0.0);
        assert_eq!(sustain_lift(HALF_PEDAL_END), 1.0);
        assert_eq!(sustain_lift(1.0), 1.0);
        let mid = sustain_lift(0.5 * (HALF_PEDAL_START + HALF_PEDAL_END));
        assert!((mid - 0.5).abs() < 1e-6);
    }

    fn run(e: &mut Engine, seconds: f32) {
        let patch = Patch::default();
        let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        for _ in 0..(seconds * e.fs) as usize / 512 {
            e.render(&patch, &mut l, &mut r);
        }
    }

    /// ソステヌートは踏んだときに押さえていた鍵だけを残す（後から弾いた鍵は止まる）
    #[test]
    fn sostenuto_holds_only_keys_down_when_pressed() {
        let mut e = Engine::new(48_000.0);
        e.note_on(48, 0.7);
        run(&mut e, 0.05);
        e.set_sostenuto(true);
        e.note_off(48);
        e.note_on(72, 0.7);
        run(&mut e, 0.05);
        e.note_off(72);
        assert_eq!(e.pedal_lift(48), 1.0);
        assert_eq!(e.pedal_lift(72), 0.0);
        run(&mut e, 1.5);
        let sounding = e.sounding_notes();
        assert!(sounding[48], "held note stopped");
        assert!(!sounding[72], "note played after the pedal still sounds");
        e.set_sostenuto(false);
        assert_eq!(e.pedal_lift(48), 0.0);
    }

    /// All Notes Off（CC123）・リセットではペダルも全部離した状態に戻す
    #[test]
    fn pedals_reset_with_all_notes_off() {
        let mut e = Engine::new(48_000.0);
        e.note_on(60, 0.5);
        e.set_sostenuto(true);
        e.set_sustain(1.0);
        e.set_soft(1.0);
        e.all_notes_off();
        assert_eq!(e.pedal_lift(60), 0.0);
        assert_eq!(e.soft, 0.0);
    }
}
