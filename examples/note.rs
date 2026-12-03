//! 単音を WAV に書き出す（実録音との比較用）。
//!
//! ```text
//! cargo run --release --example note -- <出力.wav> <MIDI ノート> <ベロシティ 0…1> [秒数] [離鍵までの秒数] [名前=値 ...]
//! ```
//! 44.1 kHz・16 bit・ステレオ。パラメータは既定値（Patch::default）で、
//! `body_mix=0` のように末尾で上書きできる（名前は Patch のフィールド名。
//! `space` は 0 = Off, 1 = Room, 2 = Chamber, 3 = Hall, 4 = Plate, 5 = Church）。

use std::io::Write;

use variable_piano::engine::Engine;
use variable_piano::patch::Patch;
use variable_piano::space::SpaceKind;

const FS: f32 = 44_100.0;

fn main() {
    #[cfg(target_arch = "x86_64")]
    #[allow(deprecated)]
    unsafe {
        use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
        _mm_setcsr(_mm_getcsr() | 0x8040);
    }

    let a: Vec<String> = std::env::args().collect();
    if a.len() < 4 {
        eprintln!("usage: note <out.wav> <note> <velocity> [seconds] [hold seconds]");
        std::process::exit(1);
    }
    let note: u8 = a[2].parse().expect("note");
    let vel: f32 = a[3].parse().expect("velocity");
    let secs: f32 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let hold: f32 = a.get(5).and_then(|s| s.parse().ok()).unwrap_or(secs);

    let mut patch = Patch::default();
    for kv in a.iter().skip(6) {
        let (k, v) = kv.split_once('=').expect("name=value");
        let v: f32 = v.parse().expect("value");
        let p = &mut patch;
        match k {
            "log_b" => p.log_b = v,
            "stiffness_tracking" => p.stiffness_tracking = v,
            "clamp" => p.clamp = v,
            "strike_pos" => p.strike_pos = v,
            "hardness" => p.hardness = v,
            "hammer_mass" => p.hammer_mass = v,
            "decay" => p.decay = v,
            "hf_damp" => p.hf_damp = v,
            "release" => p.release = v,
            "unison" => p.unison = v as usize,
            "bichord_from" => p.bichord_from = v as u8,
            "trichord_from" => p.trichord_from = v as u8,
            "undamped_from" => p.undamped_from = v as u8,
            "stretch" => p.stretch = v,
            "detune_cents" => p.detune_cents = v,
            "bridge_coupling" => p.bridge_coupling = v,
            "polarization" => p.polarization = v,
            "tension_mod" => p.tension_mod = v,
            "body_size" => p.body_size = v,
            "body_mix" => p.body_mix = v,
            "resonance" => p.resonance = v,
            "noise" => p.noise = v,
            "knock_level" => p.knock_level = v,
            "keybed_level" => p.keybed_level = v,
            "key_return_level" => p.key_return_level = v,
            "damper_level" => p.damper_level = v,
            "a4" => p.a4 = v,
            "micro_anchor" => p.micro.anchor = v,
            "micro_step" => p.micro.step = v,
            // この鍵から上だけに割り当てる（ほかの鍵は 12 平均律）
            "micro_map_key" => p.micro.keys = Some((v as u8, 128 - v as u8)),
            "space" => p.space = SpaceKind::ALL[v as usize],
            "space_mix" => p.space_mix = v,
            "space_size" => p.space_size = v,
            "gain" => p.gain = v,
            _ => panic!("unknown parameter {k}"),
        }
    }
    let mut e = Engine::new(FS);
    let n = (secs * FS) as usize;
    let off = (hold * FS) as usize;
    let mut left = vec![0.0f32; n];
    let mut right = vec![0.0f32; n];
    // 打鍵時のパラメータ（ハンマーなど）は Engine が直前の render で受け取ったものを使うので、
    // 先に 1 ブロック無音で回して、上書きしたパラメータを渡しておく
    {
        let (mut l, mut r) = ([0.0f32; 32], [0.0f32; 32]);
        e.render(&patch, &mut l, &mut r);
    }
    e.note_on(note, vel);
    let mut i = 0;
    while i < n {
        let end = if i < off { (i + 512).min(off).min(n) } else { (i + 512).min(n) };
        if i == off {
            e.note_off(note);
        }
        let (l, r) = (&mut left[i..end], &mut right[i..end]);
        e.render(&patch, l, r);
        i = end;
    }

    let mut f = std::io::BufWriter::new(std::fs::File::create(&a[1]).expect("create"));
    let data_len = (n * 4) as u32;
    let mut w = |b: &[u8]| f.write_all(b).unwrap();
    w(b"RIFF");
    w(&(36 + data_len).to_le_bytes());
    w(b"WAVEfmt ");
    w(&16u32.to_le_bytes());
    w(&1u16.to_le_bytes());
    w(&2u16.to_le_bytes());
    w(&(FS as u32).to_le_bytes());
    w(&(FS as u32 * 4).to_le_bytes());
    w(&4u16.to_le_bytes());
    w(&16u16.to_le_bytes());
    w(b"data");
    w(&data_len.to_le_bytes());
    for (l, r) in left.iter().zip(&right) {
        for x in [l, r] {
            w(&((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
    }
}
