//! 標準 MIDI ファイル（SMF）を WAV に書き出す（曲で聴いて確かめる用）。
//!
//! ```text
//! cargo run --release --example midi -- <入力.mid> <出力.wav> [名前=値 ...]
//! ```
//! 44.1 kHz・16 bit・ステレオ。全トラック・全チャンネルのノートとペダル
//! （CC64 サステイン〈ハーフペダルを含む〉・CC66 ソステヌート・CC67 ソフト）を鳴らす。
//! パラメータは既定値で、`stretch=0`・`space=3`（0 = Off … 5 = Church）・`space_mix=0.3`・
//! `unison=3`・`bichord_from=30`・`trichord_from=48`・`undamped_from=90`・`resonance=0.3`・
//! `noise=0.3`・`log_b=-3.5`・`stiffness_tracking`・`decay`・`hf_damp`・`hardness`・`strike_pos`・`hammer_mass`・
//! `detune_cents`・`body_size`・`body_mix` を上書きできる。
//! `preset=名前` を最初に書くと、組み込みプリセットの音から始める（例: `"preset=Studio Grand"`）。
//! 書き出しは最大のピークが −1 dBFS になるよう音量をそろえる（元のピークを表示する）。

use std::io::Write;

use variable_piano::engine::Engine;
use variable_piano::patch::Patch;
use variable_piano::space::SpaceKind;

const FS: f32 = 44_100.0;
/// 最後の音のあとに残す時間 [s]
const TAIL: f64 = 5.0;

enum Ev {
    On(u8, f32),
    Off(u8),
    Sustain(f32),
    Sostenuto(bool),
    Soft(f32),
}

fn main() {
    #[cfg(target_arch = "x86_64")]
    #[allow(deprecated)]
    unsafe {
        use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
        _mm_setcsr(_mm_getcsr() | 0x8040);
    }

    let a: Vec<String> = std::env::args().collect();
    if a.len() < 3 {
        eprintln!("usage: midi <in.mid> <out.wav> [name=value ...]");
        std::process::exit(1);
    }
    let mut patch = Patch::default();
    for kv in a.iter().skip(3) {
        let (k, v) = kv.split_once('=').expect("name=value");
        if k == "preset" {
            let entry = variable_piano::preset::factory()
                .into_iter()
                .find(|e| e.preset.name == v)
                .unwrap_or_else(|| panic!("no factory preset named {v}"));
            patch = variable_piano::preset::patch_of(&entry.preset);
            continue;
        }
        let v: f32 = v.parse().expect("value");
        let p = &mut patch;
        match k {
            "stretch" => p.stretch = v,
            "space" => p.space = SpaceKind::ALL[v as usize],
            "space_mix" => p.space_mix = v,
            "unison" => p.unison = v as usize,
            "bichord_from" => p.bichord_from = v as u8,
            "trichord_from" => p.trichord_from = v as u8,
            "undamped_from" => p.undamped_from = v as u8,
            "resonance" => p.resonance = v,
            "noise" => p.noise = v,
            "log_b" => p.log_b = v,
            "stiffness_tracking" => p.stiffness_tracking = v,
            "decay" => p.decay = v,
            "hf_damp" => p.hf_damp = v,
            "hardness" => p.hardness = v,
            "strike_pos" => p.strike_pos = v,
            "hammer_mass" => p.hammer_mass = v,
            "detune_cents" => p.detune_cents = v,
            "body_size" => p.body_size = v,
            "body_mix" => p.body_mix = v,
            _ => panic!("unknown parameter {k}"),
        }
    }
    // Stiffness・Stretch を変えたら、伸びの表を作り直す
    patch.refresh_stretch();

    let bytes = std::fs::read(&a[1]).expect("read midi");
    let events = parse_smf(&bytes);
    let end = events.last().map(|e| e.0).unwrap_or(0.0) + TAIL;
    let n = (end * FS as f64) as usize;
    eprintln!("{} events, {:.1} s", events.len(), end);

    let mut e = Engine::new(FS);
    let mut left = vec![0.0f32; n];
    let mut right = vec![0.0f32; n];
    let start = std::time::Instant::now();
    {
        let (mut l, mut r) = ([0.0f32; 32], [0.0f32; 32]);
        e.render(&patch, &mut l, &mut r);
    }
    let mut i = 0;
    let mut next = 0;
    while i < n {
        while next < events.len() && (events[next].0 * FS as f64) as usize <= i {
            match events[next].1 {
                Ev::On(note, vel) => e.note_on(note, vel),
                Ev::Off(note) => e.note_off(note),
                Ev::Sustain(position) => e.set_sustain(position),
                Ev::Sostenuto(down) => e.set_sostenuto(down),
                Ev::Soft(amount) => e.set_soft(amount),
            }
            next += 1;
        }
        let until = events.get(next).map(|ev| (ev.0 * FS as f64) as usize).unwrap_or(n);
        let end = (i + 256).min(n).min(until.max(i + 1));
        e.render(&patch, &mut left[i..end], &mut right[i..end]);
        i = end;
    }
    let took = start.elapsed().as_secs_f64();
    let peak = left.iter().chain(&right).fold(0.0f32, |m, x| m.max(x.abs()));
    eprintln!(
        "rendered in {took:.1} s ({:.1}x realtime), peak {:.1} dBFS, non-finite: {}",
        end / took,
        20.0 * peak.log10(),
        left.iter().chain(&right).any(|x| !x.is_finite())
    );
    let norm = if peak > 0.0 { 0.891 / peak } else { 1.0 };

    let mut f = std::io::BufWriter::new(std::fs::File::create(&a[2]).expect("create"));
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
            w(&(((x * norm).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
    }
}

/// SMF を読み、(秒, イベント) を時刻順に返す。テンポ変更に従う（SMPTE の時間単位は扱わない）
fn parse_smf(b: &[u8]) -> Vec<(f64, Ev)> {
    let be32 = |p: usize| u32::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]);
    let be16 = |p: usize| u16::from_be_bytes([b[p], b[p + 1]]);
    assert_eq!(&b[0..4], b"MThd", "not a MIDI file");
    let n_tracks = be16(10) as usize;
    let division = be16(12);
    assert!(division & 0x8000 == 0, "SMPTE time division is not supported");
    let ppq = division as f64;

    // (tick, 並び順, イベント) と (tick, 1 拍の μs)
    let mut raw: Vec<(u64, usize, Ev)> = Vec::new();
    let mut tempos: Vec<(u64, f64)> = Vec::new();
    let mut p = 8 + be32(4) as usize;
    for _ in 0..n_tracks {
        if p + 8 > b.len() {
            break;
        }
        let len = be32(p + 4) as usize;
        let (mut q, end) = (p + 8, (p + 8 + len).min(b.len()));
        if &b[p..p + 4] != b"MTrk" {
            p = end;
            continue;
        }
        let mut tick = 0u64;
        let mut status = 0u8;
        let varlen = |q: &mut usize| {
            let mut v = 0u64;
            loop {
                let c = b[*q];
                *q += 1;
                v = (v << 7) | (c & 0x7f) as u64;
                if c & 0x80 == 0 {
                    return v;
                }
            }
        };
        while q < end {
            tick += varlen(&mut q);
            let mut s = b[q];
            if s & 0x80 != 0 {
                q += 1;
                if s < 0xf0 {
                    status = s;
                }
            } else {
                s = status; // ランニングステータス
            }
            match s {
                0xff => {
                    let kind = b[q];
                    q += 1;
                    let l = varlen(&mut q) as usize;
                    if kind == 0x51 && l == 3 {
                        let us = ((b[q] as u32) << 16 | (b[q + 1] as u32) << 8 | b[q + 2] as u32) as f64;
                        tempos.push((tick, us));
                    }
                    q += l;
                }
                0xf0 | 0xf7 => {
                    let l = varlen(&mut q) as usize;
                    q += l;
                }
                _ => {
                    let kind = s & 0xf0;
                    let d1 = b[q];
                    let two = !matches!(kind, 0xc0 | 0xd0);
                    let d2 = if two { b[q + 1] } else { 0 };
                    q += if two { 2 } else { 1 };
                    let order = raw.len();
                    match kind {
                        0x90 if d2 > 0 => raw.push((tick, order, Ev::On(d1, d2 as f32 / 127.0))),
                        0x80 | 0x90 => raw.push((tick, order, Ev::Off(d1))),
                        0xb0 if d1 == 64 => raw.push((tick, order, Ev::Sustain(d2 as f32 / 127.0))),
                        0xb0 if d1 == 66 => raw.push((tick, order, Ev::Sostenuto(d2 >= 64))),
                        0xb0 if d1 == 67 => raw.push((tick, order, Ev::Soft(d2 as f32 / 127.0))),
                        _ => {}
                    }
                }
            }
        }
        p = end;
    }
    // 同じ時刻では離鍵を先に（同じ鍵の離鍵と打鍵が重なったとき、打鍵が消されないように）
    raw.sort_by_key(|(t, order, ev)| (*t, !matches!(ev, Ev::Off(_)), *order));
    tempos.sort_by_key(|t| t.0);

    let mut out = Vec::with_capacity(raw.len());
    let (mut ti, mut t_tick, mut t_sec, mut us) = (0, 0u64, 0.0f64, 500_000.0f64);
    for (tick, _, ev) in raw {
        while ti < tempos.len() && tempos[ti].0 <= tick {
            t_sec += (tempos[ti].0 - t_tick) as f64 * us / 1e6 / ppq;
            t_tick = tempos[ti].0;
            us = tempos[ti].1;
            ti += 1;
        }
        out.push((t_sec + (tick - t_tick) as f64 * us / 1e6 / ppq, ev));
    }
    out
}
