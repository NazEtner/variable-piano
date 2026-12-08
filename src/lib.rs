//! Variable Piano — 弦の硬さを理想弦から剛体の棒まで連続的に変えられるピアノ音源。
//! 設計は docs/DESIGN.md を参照。

// DSP のループは同じ添字で複数の配列（SoA）を読み書きするので、添字のループのほうが読みやすい
#![allow(clippy::needless_range_loop)]

pub mod body;
pub mod editor;
pub mod engine;
pub mod microtone;
pub mod params;
pub mod patch;
pub mod preset;
pub mod physics;
pub mod shared;
pub mod space;
pub mod util;
pub mod voice;

use std::num::NonZeroU32;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use nih_plug::prelude::*;

use engine::{Engine, BLOCK};
use params::VariablePianoParams;
use shared::SharedState;

/// GUI のピークメーターの減衰（1 回の process ごと）
const PEAK_DECAY: f32 = 0.9;

pub struct VariablePiano {
    params: Arc<VariablePianoParams>,
    engine: Engine,
    shared: Arc<SharedState>,
    /// 最後に読めた微分音の割り当て。GUI が書いている間は前の値を使う
    micro: patch::MicroMap,
}

impl Default for VariablePiano {
    fn default() -> Self {
        Self {
            params: Arc::new(VariablePianoParams::default()),
            engine: Engine::new(48_000.0),
            shared: Arc::new(SharedState::default()),
            micro: patch::MicroMap::EQUAL,
        }
    }
}

impl VariablePiano {
    fn handle_event(&mut self, event: NoteEvent<()>) {
        match event {
            NoteEvent::NoteOn { note, velocity, .. } => {
                if velocity > 0.0 {
                    self.engine.note_on(note, velocity);
                    self.shared.last_note.store(note, Ordering::Relaxed);
                } else {
                    self.engine.note_off(note);
                }
            }
            NoteEvent::NoteOff { note, .. } => self.engine.note_off(note),
            NoteEvent::MidiCC { cc, value, .. } => match cc {
                // サステインは連続値のまま渡す（途中の位置がハーフペダル）
                64 => self.engine.set_sustain(value),
                66 => self.engine.set_sostenuto(value >= 0.5),
                67 => self.engine.set_soft(value),
                120 => self.engine.reset(),
                123 => self.engine.all_notes_off(),
                _ => {}
            },
            _ => {}
        }
    }
}

impl Plugin for VariablePiano {
    const NAME: &'static str = "Variable Piano";
    const VENDOR: &'static str = "variable-piano";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.shared.clone())
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.engine = Engine::new(buffer_config.sample_rate);
        true
    }

    fn reset(&mut self) {
        self.engine.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let num_samples = buffer.samples();
        let output = buffer.as_slice();
        let (left, right) = output.split_at_mut(1);
        let (left, right) = (&mut *left[0], &mut *right[0]);

        // GUI の鍵盤で弾かれた音
        let engine = &mut self.engine;
        let shared = &*self.shared;
        shared.drain_requests(|note, velocity| match velocity {
            Some(v) => {
                engine.note_on(note, v);
                shared.last_note.store(note, Ordering::Relaxed);
            }
            None => engine.note_off(note),
        });

        // 微分音の設定（ロックは待たない）
        if let Ok(m) = self.params.microtuning.try_read() {
            self.micro = m.map();
        }

        let mut next_event = context.next_event();
        let mut start = 0;
        while start < num_samples {
            let mut end = (start + BLOCK).min(num_samples);
            // このブロックの頭までのイベントを処理し、途中にあるイベントでブロックを切る
            while let Some(event) = next_event {
                let t = event.timing() as usize;
                if t <= start {
                    self.handle_event(event);
                    next_event = context.next_event();
                } else {
                    if t < end {
                        end = t;
                    }
                    break;
                }
            }

            let mut patch = self.params.patch((end - start) as u32);
            patch.micro = self.micro;
            self.engine.render(&patch, &mut left[start..end], &mut right[start..end]);
            start = end;
        }

        // GUI への表示用
        let peak = left.iter().chain(right.iter()).fold(0f32, |m, x| m.max(x.abs()));
        let shown = self.shared.peak.load(Ordering::Relaxed) * PEAK_DECAY;
        self.shared.peak.store(peak.max(shown), Ordering::Relaxed);
        self.shared.voices.store(self.engine.active_voices() as u32, Ordering::Relaxed);
        self.shared.set_sounding(&self.engine.sounding_notes());

        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for VariablePiano {
    const CLAP_ID: &'static str = "com.variable-piano.variable-piano";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Modal piano whose string stiffness morphs from an ideal string to a rigid bar");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Stereo];
}

impl Vst3Plugin for VariablePiano {
    const VST3_CLASS_ID: [u8; 16] = *b"VariablePianoV01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

nih_export_clap!(VariablePiano);
nih_export_vst3!(VariablePiano);
