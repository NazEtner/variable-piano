//! ホストに見せるパラメータ（docs/DESIGN.md §1「パラメータ対応」, §3.3 のパラメータ案）。

use std::sync::{Arc, RwLock};

use nih_plug::prelude::*;

use crate::microtone::MicroTuning;
use crate::patch::Patch;
use crate::preset::PresetRef;
use crate::space::SpaceKind;

const SMOOTH_MS: f32 = 30.0;

#[derive(Params)]
pub struct VariablePianoParams {
    /// 画面の大きさ（プロジェクトに保存される）
    /// （画面が大きくなるたび、古い大きさを読まないようキーを変える）
    #[persist = "editor-state-v3"]
    pub editor_state: Arc<nih_plug_egui::EguiState>,
    /// 微分音の設定（GUI が書き、音声側は try_read で読む）
    #[persist = "microtuning"]
    pub microtuning: Arc<RwLock<MicroTuning>>,
    /// 今のプリセット（画面に名前と「変更あり」を出すのに使う）
    #[persist = "preset"]
    pub preset: Arc<RwLock<PresetRef>>,

    // --- 弦 ---
    #[id = "stiff"]
    pub stiffness: FloatParam,
    #[id = "stifftrk"]
    pub stiffness_tracking: FloatParam,
    #[id = "clamp"]
    pub clamp: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "hfdamp"]
    pub hf_damping: FloatParam,
    #[id = "release"]
    pub release: FloatParam,

    // --- ハンマー ---
    #[id = "strike"]
    pub strike_pos: FloatParam,
    #[id = "hard"]
    pub hardness: FloatParam,
    #[id = "hmass"]
    pub hammer_mass: FloatParam,
    /// ハンマーが弦を叩く音の大きさ
    #[id = "impact"]
    pub impact: FloatParam,

    // --- ベロシティ ---
    /// 音色を固定するベロシティ（1 … 127）
    #[id = "tvel"]
    pub timbre_velocity: IntParam,
    /// 音色がベロシティにどれだけついていくか（0 % で固定）
    #[id = "tfollow"]
    pub timbre_follow: FloatParam,
    /// ベロシティ 1 と 127 の音量差 [dB]
    #[id = "velrange"]
    pub velocity_range: FloatParam,

    // --- 複数弦・駒 ---
    #[id = "unison"]
    pub unison: IntParam,
    /// 弦が 2 本・3 本になる最初の鍵
    #[id = "bichord"]
    pub bichord_from: IntParam,
    #[id = "trichord"]
    pub trichord_from: IntParam,
    /// ダンパーがなくなる最初の鍵（NO_DAMPERS_OFF で全部の鍵にダンパー）
    #[id = "nodamper"]
    pub undamped_from: IntParam,
    #[id = "detune"]
    pub detune: FloatParam,
    #[id = "bridge"]
    pub bridge_coupling: FloatParam,
    #[id = "pol"]
    pub polarization: FloatParam,
    #[id = "tmod"]
    pub tension_mod: FloatParam,

    // --- 響板・共鳴 ---
    #[id = "body"]
    pub body_size: FloatParam,
    #[id = "bodymix"]
    pub body_mix: FloatParam,
    #[id = "reso"]
    pub resonance: FloatParam,
    #[id = "noise"]
    pub noise: FloatParam,
    // 雑音の種類ごとの音量（0 % で鳴らさない）
    #[id = "knock"]
    pub knock_level: FloatParam,
    #[id = "keybed"]
    pub keybed_level: FloatParam,
    #[id = "keyret"]
    pub key_return_level: FloatParam,
    #[id = "damprub"]
    pub damper_level: FloatParam,

    // --- 空間系 ---
    #[id = "space"]
    pub space: EnumParam<SpaceParam>,
    #[id = "spacemix"]
    pub space_mix: FloatParam,
    #[id = "spacetail"]
    pub space_tail: FloatParam,

    /// A4 の周波数 [Hz]（0.1 Hz 刻み）
    #[id = "a4"]
    pub tuning: FloatParam,
    /// ストレッチチューニングの量
    #[id = "stretch"]
    pub stretch: FloatParam,
    #[id = "gain"]
    pub gain: FloatParam,
}

/// 空間系の種類（ホストに見せる名前）
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceParam {
    Off,
    Room,
    Chamber,
    Hall,
    Plate,
    Church,
}

impl SpaceParam {
    pub fn kind(self) -> SpaceKind {
        match self {
            SpaceParam::Off => SpaceKind::Off,
            SpaceParam::Room => SpaceKind::Room,
            SpaceParam::Chamber => SpaceKind::Chamber,
            SpaceParam::Hall => SpaceKind::Hall,
            SpaceParam::Plate => SpaceKind::Plate,
            SpaceParam::Church => SpaceKind::Church,
        }
    }
}

/// 鍵を選ぶパラメータの範囲（88 鍵）
const KEY_LOW: i32 = 21;
const KEY_HIGH: i32 = 108;
/// 「ダンパーのない鍵」をなくす値（鍵盤の上の端の一つ上）
const NO_DAMPERS_OFF: i32 = KEY_HIGH + 1;

/// Impact の上限（300 %）
const IMPACT_MAX: f32 = 3.0;
/// Velocity Range の上限 [dB]
const VELOCITY_RANGE_MAX_DB: f32 = 40.0;

pub const A4_MIN: f32 = 400.0;
pub const A4_MAX: f32 = 480.0;

fn unit(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(SMOOTH_MS))
        .with_unit(" %")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

/// 0 … 200 %（1 が標準）
fn level(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 2.0 })
        .with_smoother(SmoothingStyle::Linear(SMOOTH_MS))
        .with_unit(" %")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

/// 鍵（音名で表示・入力する）
fn key(name: &str, default: u8, min: i32, max: i32) -> IntParam {
    IntParam::new(name, default as i32, IntRange::Linear { min, max })
        .with_value_to_string(Arc::new(crate::microtone::note_name))
        .with_string_to_value(Arc::new(|s| crate::microtone::parse_key(s).map(|k| k as i32)))
}

fn seconds(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) },
    )
    .with_smoother(SmoothingStyle::Logarithmic(SMOOTH_MS))
    .with_unit(" s")
    .with_value_to_string(formatters::v2s_f32_rounded(2))
}

impl Default for VariablePianoParams {
    fn default() -> Self {
        let d = Patch::default();
        Self {
            editor_state: crate::editor::default_state(),
            microtuning: Arc::new(RwLock::new(MicroTuning::default())),
            preset: Arc::new(RwLock::new(PresetRef::default())),
            stiffness: FloatParam::new("Stiffness", d.log_b, FloatRange::Linear { min: -6.0, max: 3.0 })
                .with_smoother(SmoothingStyle::Linear(SMOOTH_MS))
                .with_value_to_string(Arc::new(|v| format!("B(C4) = {:.1e}", 10f32.powf(v))))
                .with_string_to_value(Arc::new(|s| {
                    let s = s.trim().trim_start_matches("B").trim_start_matches("(C4)").trim_start_matches([' ', '=']);
                    s.parse::<f32>().ok().filter(|b| *b > 0.0).map(|b| b.log10())
                })),
            stiffness_tracking: unit("Stiffness Tracking", d.stiffness_tracking),
            clamp: unit("Clamp", d.clamp),
            decay: seconds("Decay", d.decay, 0.5, 60.0),
            hf_damping: FloatParam::new("HF Damping", d.hf_damp, FloatRange::Linear { min: 0.0, max: 2.0 })
                .with_smoother(SmoothingStyle::Linear(SMOOTH_MS))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            release: seconds("Release", d.release, 0.02, 2.0),

            strike_pos: FloatParam::new("Strike Pos", d.strike_pos, FloatRange::Linear { min: 0.02, max: 0.5 })
                .with_smoother(SmoothingStyle::Linear(SMOOTH_MS))
                .with_value_to_string(formatters::v2s_f32_rounded(3)),
            hardness: unit("Hardness", d.hardness),
            hammer_mass: FloatParam::new(
                "Hammer Mass",
                d.hammer_mass,
                FloatRange::Skewed { min: 0.5, max: 2.0, factor: FloatRange::skew_factor(-1.0) },
            )
            .with_smoother(SmoothingStyle::Linear(SMOOTH_MS))
            .with_unit(" x")
            .with_value_to_string(formatters::v2s_f32_rounded(2)),

            // 打鍵のときにだけ読むので、スムーザーは要らない
            impact: FloatParam::new("Impact", d.impact, FloatRange::Linear { min: 0.0, max: IMPACT_MAX })
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),

            // どれも打鍵のときにだけ読むので、スムーザーは要らない
            timbre_velocity: IntParam::new(
                "Timbre Velocity",
                (d.timbre_velocity * 127.0).round() as i32,
                IntRange::Linear { min: 1, max: 127 },
            ),
            timbre_follow: FloatParam::new("Timbre Follow", d.timbre_follow, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            velocity_range: FloatParam::new(
                "Velocity Range",
                d.velocity_range_db,
                FloatRange::Linear { min: 0.0, max: VELOCITY_RANGE_MAX_DB },
            )
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),

            unison: IntParam::new("Unison", d.unison as i32, IntRange::Linear { min: 1, max: 3 }),
            bichord_from: key("2 Strings From", d.bichord_from, KEY_LOW, KEY_HIGH),
            trichord_from: key("3 Strings From", d.trichord_from, KEY_LOW, KEY_HIGH),
            undamped_from: IntParam::new(
                "No Dampers From",
                d.undamped_from as i32,
                IntRange::Linear { min: 60, max: NO_DAMPERS_OFF },
            )
            .with_value_to_string(Arc::new(|v| {
                if v >= NO_DAMPERS_OFF {
                    "None".to_owned()
                } else {
                    crate::microtone::note_name(v)
                }
            }))
            .with_string_to_value(Arc::new(|s| {
                if s.trim().eq_ignore_ascii_case("none") {
                    Some(NO_DAMPERS_OFF)
                } else {
                    crate::microtone::parse_key(s).map(|k| k as i32)
                }
            })),
            detune: FloatParam::new("Detune", d.detune_cents, FloatRange::Linear { min: 0.0, max: 10.0 })
                .with_smoother(SmoothingStyle::Linear(SMOOTH_MS))
                .with_unit(" ct")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            bridge_coupling: unit("Bridge Coupling", d.bridge_coupling),
            polarization: unit("Polarization", d.polarization),
            tension_mod: unit("Tension Mod", d.tension_mod),

            body_size: unit("Body", d.body_size),
            body_mix: unit("Body Mix", d.body_mix),
            resonance: unit("Resonance", d.resonance),
            noise: unit("Noise", d.noise),
            knock_level: level("Knock Noise", d.knock_level),
            keybed_level: level("Keybed Noise", d.keybed_level),
            key_return_level: level("Key Return Noise", d.key_return_level),
            damper_level: level("Damper Noise", d.damper_level),

            space: EnumParam::new("Space", SpaceParam::Off),
            space_mix: unit("Space Mix", d.space_mix),
            space_tail: FloatParam::new(
                "Space Tail",
                d.space_size,
                FloatRange::Skewed { min: 0.5, max: 2.0, factor: FloatRange::skew_factor(-1.0) },
            )
            .with_unit(" x")
            .with_value_to_string(formatters::v2s_f32_rounded(2)),

            // 打鍵のときの値で弦の高さが決まるので、スムーザーは要らない
            tuning: FloatParam::new("Tuning A4", d.a4, FloatRange::Linear { min: A4_MIN, max: A4_MAX })
                .with_step_size(0.1)
                .with_unit(" Hz")
                .with_value_to_string(Arc::new(|v| format!("{v:.1}")))
                .with_string_to_value(Arc::new(|s| {
                    s.trim().trim_end_matches("Hz").trim().parse::<f32>().ok()
                })),

            stretch: FloatParam::new("Stretch", d.stretch, FloatRange::Linear { min: 0.0, max: 2.0 })
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),

            gain: FloatParam::new(
                "Gain",
                util::db_to_gain(0.0),
                FloatRange::Skewed {
                    min: util::db_to_gain(-24.0),
                    max: util::db_to_gain(12.0),
                    factor: FloatRange::gain_skew_factor(-24.0, 12.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(SMOOTH_MS))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(1))
            .with_string_to_value(formatters::s2v_f32_gain_to_db()),
        }
    }
}

impl VariablePianoParams {
    /// スムーザーを `samples` ぶん進めて、今のブロックの値を取り出す
    pub fn patch(&self, samples: u32) -> Patch {
        let s = |p: &FloatParam| p.smoothed.next_step(samples);
        Patch {
            log_b: s(&self.stiffness),
            stiffness_tracking: s(&self.stiffness_tracking),
            clamp: s(&self.clamp),
            strike_pos: s(&self.strike_pos),
            hardness: s(&self.hardness),
            hammer_mass: s(&self.hammer_mass),
            impact: self.impact.value(),
            decay: s(&self.decay),
            hf_damp: s(&self.hf_damping),
            release: s(&self.release),
            unison: self.unison.value() as usize,
            bichord_from: self.bichord_from.value() as u8,
            trichord_from: self.trichord_from.value() as u8,
            undamped_from: if self.undamped_from.value() >= NO_DAMPERS_OFF {
                u8::MAX
            } else {
                self.undamped_from.value() as u8
            },
            detune_cents: s(&self.detune),
            bridge_coupling: s(&self.bridge_coupling),
            polarization: s(&self.polarization),
            tension_mod: s(&self.tension_mod),
            body_size: s(&self.body_size),
            body_mix: s(&self.body_mix),
            resonance: s(&self.resonance),
            noise: s(&self.noise),
            knock_level: s(&self.knock_level),
            keybed_level: s(&self.keybed_level),
            key_return_level: s(&self.key_return_level),
            damper_level: s(&self.damper_level),
            a4: self.tuning.value(),
            // 打鍵のときの値で弦の高さが決まるので、スムーザーは要らない
            stretch: self.stretch.value(),
            // 表はエンジンが作る
            stretch_table: Default::default(),
            // 微分音はプラグイン側で RwLock から読んで入れる
            micro: crate::patch::MicroMap::EQUAL,
            space: self.space.value().kind(),
            space_mix: s(&self.space_mix),
            space_size: self.space_tail.value(),
            gain: s(&self.gain),
            timbre_velocity: self.timbre_velocity.value() as f32 / 127.0,
            timbre_follow: self.timbre_follow.value(),
            velocity_range_db: self.velocity_range.value(),
        }
    }
}
