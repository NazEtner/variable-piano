//! ホストに見せるパラメータ（docs/DESIGN.md §1「パラメータ対応」, §3.3 のパラメータ案）。

use nih_plug::prelude::*;

use crate::patch::Patch;

const SMOOTH_MS: f32 = 30.0;

#[derive(Params)]
pub struct VariablePianoParams {
    /// 画面の大きさ（プロジェクトに保存される）
    #[persist = "editor-state"]
    pub editor_state: std::sync::Arc<nih_plug_egui::EguiState>,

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

    // --- 複数弦・駒 ---
    #[id = "unison"]
    pub unison: IntParam,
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

    #[id = "gain"]
    pub gain: FloatParam,
}

fn unit(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min: 0.0, max: 1.0 })
        .with_smoother(SmoothingStyle::Linear(SMOOTH_MS))
        .with_unit(" %")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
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
            stiffness: FloatParam::new("Stiffness", d.log_b, FloatRange::Linear { min: -6.0, max: 3.0 })
                .with_smoother(SmoothingStyle::Linear(SMOOTH_MS))
                .with_value_to_string(std::sync::Arc::new(|v| format!("B(C4) = {:.1e}", 10f32.powf(v))))
                .with_string_to_value(std::sync::Arc::new(|s| {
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

            unison: IntParam::new("Unison", d.unison as i32, IntRange::Linear { min: 1, max: 3 }),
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
            decay: s(&self.decay),
            hf_damp: s(&self.hf_damping),
            release: s(&self.release),
            unison: self.unison.value() as usize,
            detune_cents: s(&self.detune),
            bridge_coupling: s(&self.bridge_coupling),
            polarization: s(&self.polarization),
            tension_mod: s(&self.tension_mod),
            body_size: s(&self.body_size),
            body_mix: s(&self.body_mix),
            resonance: s(&self.resonance),
            noise: s(&self.noise),
            gain: s(&self.gain),
        }
    }
}
