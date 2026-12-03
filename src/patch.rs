//! DSP が読むパラメータのスナップショット（プラグインの枠組みから切り離した素の値）。

use crate::physics::stretch::StretchTable;
use crate::space::SpaceKind;

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    /// C4 での log₁₀ B（−6 … +3）
    pub log_b: f32,
    /// 鍵盤位置による B の変化を、実際のピアノに対してどれだけ付けるか（0 = 全鍵同じ B）
    pub stiffness_tracking: f32,
    /// 端条件 0（ピン）… 1（固定）
    pub clamp: f32,
    /// 打点 x₀/L（0.02 … 0.5）
    pub strike_pos: f32,
    /// フェルトの硬さ 0 … 1
    pub hardness: f32,
    /// ハンマーが弦を叩く音（打鍵直後の明るい成分）の大きさ 0 … 3（1 = 物理モデルのまま）
    pub impact: f32,
    /// ハンマー質量の倍率
    pub hammer_mass: f32,
    /// C4 での基音の T60 [s]
    pub decay: f32,
    /// 周波数依存損失の係数
    pub hf_damp: f32,
    /// ダンパーの T60 [s]
    pub release: f32,
    /// 1 鍵あたりの弦の本数の上限（1 … 3）。実際の本数は音域で決まる（`strings_for`）
    pub unison: usize,
    /// この鍵から上は弦 2 本、`trichord_from` から上は 3 本（それより下は 1 本）
    pub bichord_from: u8,
    pub trichord_from: u8,
    /// この鍵から上にはダンパーがない（離鍵しても止まらない）。128 以上で全部の鍵にダンパーがある
    pub undamped_from: u8,
    /// 弦どうしのずれ [cent]
    pub detune_cents: f32,
    /// 駒の結合 0 … 1
    pub bridge_coupling: f32,
    /// 水平偏波の量 0 … 1
    pub polarization: f32,
    /// 張力変調 0 … 1（0.25 で実際の弦程度）
    pub tension_mod: f32,
    /// 響板サイズ 0 … 1
    pub body_size: f32,
    /// 響板を通した音の割合 0 … 1
    pub body_mix: f32,
    /// 共鳴弦 0 … 1
    pub resonance: f32,
    /// 打鍵音・ダンパー音の全体の量 0 … 1
    pub noise: f32,
    /// 雑音の種類ごとの音量（0 … 2、1 が標準。どれも `noise` に掛ける）:
    /// ハンマーの力が筐体を叩く音、鍵が棚板に当たる音、離した鍵が戻る音、ダンパーが弦を擦る音
    pub knock_level: f32,
    pub keybed_level: f32,
    pub key_return_level: f32,
    pub damper_level: f32,
    /// A4 の周波数 [Hz]
    pub a4: f32,
    /// ストレッチチューニングの量 0（平均律）… 1（弦の非調和性どおり）… 2
    pub stretch: f32,
    /// 鍵ごとのストレッチ（`stretch`・Stiffness から作る。`refresh_stretch` で更新）
    pub stretch_table: StretchTable,
    /// 微分音: 鍵 → 高さの割り当て
    pub micro: MicroMap,
    /// 空間系の種類・混ぜる量 0 … 1・大きさ（残響時間の倍率）
    pub space: SpaceKind,
    pub space_mix: f32,
    pub space_size: f32,
    /// 出力ゲイン（線形）
    pub gain: f32,
    /// 音色を固定するベロシティ 0 … 1（`timbre_follow` が 1 未満のときに効く）
    pub timbre_velocity: f32,
    /// 音色がベロシティにどれだけついていくか 0（いつも `timbre_velocity` の音色）… 1（弾いたとおり）
    pub timbre_follow: f32,
    /// ベロシティ 0 と 1 の音量差 [dB]（`NATURAL_VELOCITY_RANGE_DB` で、ハンマーの速さに比例する音量）
    pub velocity_range_db: f32,
}

impl Patch {
    /// 鍵 `note` の log₁₀ B（微分音のときは、実際に鳴る高さに近い鍵の値）
    pub fn log_b_for(&self, note: u8) -> f32 {
        self.log_b + self.stiffness_tracking * crate::physics::dispersion::key_log_b_offset(self.register(note))
    }

    /// 鍵 `note` が鳴らす高さ（MIDI ノート番号の単位。微分音・ストレッチで端数になる）
    pub fn pitch(&self, note: u8) -> f32 {
        let p = self.micro.pitch(note);
        p + self.stretch_table.cents(p) / 100.0
    }

    /// `stretch_table` を今の Stiffness・Stretch に合わせる（変わっていなければ何もしない）
    pub fn refresh_stretch(&mut self) {
        self.stretch_table.refresh(self.log_b, self.stiffness_tracking, self.stretch);
    }

    /// 鍵 `note` の弦の本数（音域で 1〜3 本、`unison` が上限）
    pub fn strings_for(&self, note: u8) -> usize {
        let r = self.register(note);
        let n = if r >= self.trichord_from {
            3
        } else if r >= self.bichord_from {
            2
        } else {
            1
        };
        n.min(self.unison).max(1)
    }

    /// 鍵 `note` にダンパーがあるか
    pub fn has_damper(&self, note: u8) -> bool {
        self.register(note) < self.undamped_from
    }

    /// 鍵 `note` の基音 [Hz]
    pub fn hz(&self, note: u8) -> f32 {
        pitch_to_hz(self.pitch(note), self.a4)
    }

    /// 鍵 `note` が鳴らす高さにいちばん近い鍵（音域で変わる物理量を選ぶのに使う）
    pub fn register(&self, note: u8) -> u8 {
        self.micro.pitch(note).round() as u8
    }
}

/// ハンマーの速さの範囲（`voice::hammer_velocity` の 0.3 … 6 m/s = 20 倍）を dB にしたもの。
/// Velocity Range をこの値にすると、ベロシティと音量の関係が音色を固定しないときと同じになる
pub const NATURAL_VELOCITY_RANGE_DB: f32 = 26.020_6;

impl Patch {
    /// 弾いたベロシティ `velocity`（0 … 1）から、ハンマーを動かすベロシティ（音色を決める）と、
    /// 出力に掛ける倍率（音量の残りの分）を返す。
    ///
    /// 弦の音の大きさはおおよそハンマーの速さに比例するので、倍率は
    /// 「出したい音量 / ハンマーのベロシティで出る音量」とする。Timbre Follow = 100 %、
    /// Velocity Range = `NATURAL_VELOCITY_RANGE_DB` なら倍率はちょうど 1（今までどおり）
    pub fn velocity_response(&self, velocity: f32) -> (f32, f32) {
        let v = velocity.clamp(0.0, 1.0);
        let follow = self.timbre_follow.clamp(0.0, 1.0);
        let timbre = self.timbre_velocity.clamp(0.0, 1.0);
        let hammer = timbre + follow * (v - timbre);
        // ハンマーの速さは 20^v に比例する（`hammer_velocity`）。その音量を dB で
        let natural_db = NATURAL_VELOCITY_RANGE_DB * (hammer - 1.0);
        let target_db = self.velocity_range_db * (v - 1.0);
        (hammer, 10f32.powf((target_db - natural_db) / 20.0))
    }
}

/// 微分音の鍵の割り当て。高さ `anchor` から 1 鍵ごとに `step` 半音ずつ並べる
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MicroMap {
    /// 初めの音の高さ（MIDI ノート番号の単位）
    pub anchor: f32,
    /// 1 鍵あたりの音程 [半音]（1 = 普通の 12 平均律）
    pub step: f32,
    /// `None`: 鍵盤全体を並べ直す（鍵 `anchor` が高さ `anchor`）。
    /// `Some((first, count))`: 鍵 `first` から `count` 個にだけ並べ、ほかの鍵は 12 平均律のまま
    pub keys: Option<(u8, u8)>,
}

impl MicroMap {
    /// 普通の 12 平均律
    pub const EQUAL: Self = Self { anchor: 60.0, step: 1.0, keys: None };

    /// 鍵 `note` の高さ（MIDI ノート番号の単位）
    pub fn pitch(&self, note: u8) -> f32 {
        let n = note as f32;
        let p = match self.keys {
            None => self.anchor + (n - self.anchor) * self.step,
            Some((first, _)) if self.is_mapped(note) => self.anchor + (note - first) as f32 * self.step,
            Some(_) => n,
        };
        p.clamp(0.0, 127.0)
    }

    /// 微分音を割り当てた鍵か（鍵盤全体を並べ直すときは、どの鍵も違う）
    pub fn is_mapped(&self, note: u8) -> bool {
        self.keys.is_some_and(|(first, count)| note >= first && (note as u16) < first as u16 + count as u16)
    }
}

/// MIDI ノート番号の単位の高さ → 周波数 [Hz]
pub fn pitch_to_hz(pitch: f32, a4: f32) -> f32 {
    a4 * 2f32.powf((pitch - 69.0) / 12.0)
}

impl Default for Patch {
    fn default() -> Self {
        let mut p = Self {
            log_b: -3.5,
            stiffness_tracking: 1.0,
            clamp: 0.0,
            strike_pos: 0.125,
            hardness: 0.5,
            impact: 1.0,
            hammer_mass: 1.0,
            decay: 20.0,
            hf_damp: 0.1,
            release: 0.15,
            unison: 3,
            // A0〜F1 の 9 鍵が 1 本、F#1〜B2 の 18 鍵が 2 本（グランドピアノの典型的な張り方）
            bichord_from: 30,
            trichord_from: 48,
            // F#6 から上にはダンパーがない
            undamped_from: 90,
            detune_cents: 0.2,
            bridge_coupling: 0.25,
            polarization: 0.3,
            tension_mod: 0.25,
            body_size: 0.5,
            body_mix: 0.7,
            resonance: 0.3,
            noise: 0.3,
            knock_level: 1.0,
            keybed_level: 1.0,
            key_return_level: 1.0,
            damper_level: 1.0,
            a4: 440.0,
            stretch: 1.0,
            stretch_table: StretchTable::default(),
            micro: MicroMap::EQUAL,
            space: SpaceKind::Off,
            space_mix: 0.25,
            space_size: 1.0,
            gain: 1.0,
            timbre_velocity: 80.0 / 127.0,
            timbre_follow: 1.0,
            velocity_range_db: NATURAL_VELOCITY_RANGE_DB,
        };
        p.refresh_stretch();
        p
    }
}
