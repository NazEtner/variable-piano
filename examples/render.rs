//! プラグインホストなしで音を WAV に書き出す確認用ツール。
//!
//! ```text
//! cargo run --release --example render -- [出力.wav] [log10 B] [サンプルレート]
//! ```
//! 低音から高音までの単音、和音（ペダルあり・ハーフペダル・ソステヌート）、ソフトペダル、強弱の比較を順に鳴らし、
//! 区間ごとのピーク・RMS とリアルタイム比を表示する。

use std::io::Write;
use std::time::Instant;

use variable_piano::engine::Engine;
use variable_piano::patch::Patch;

struct Renderer {
    fs: f32,
    engine: Engine,
    patch: Patch,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Renderer {
    fn run(&mut self, seconds: f32) -> (f32, f32) {
        let n = (seconds * self.fs) as usize;
        let start = self.left.len();
        let mut l = vec![0.0; 512];
        let mut r = vec![0.0; 512];
        let mut done = 0;
        while done < n {
            let m = (n - done).min(512);
            self.engine.render(&self.patch, &mut l[..m], &mut r[..m]);
            self.left.extend_from_slice(&l[..m]);
            self.right.extend_from_slice(&r[..m]);
            done += m;
        }
        let seg = &self.left[start..];
        let peak = seg.iter().fold(0.0f32, |a, x| a.max(x.abs()));
        let rms = (seg.iter().map(|x| x * x).sum::<f32>() / seg.len() as f32).sqrt();
        (peak, rms)
    }
}

fn write_wav(path: &str, fs: u32, left: &[f32], right: &[f32]) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let n = left.len() as u32;
    let data_len = n * 4;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + data_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&fs.to_le_bytes())?;
    f.write_all(&(fs * 4).to_le_bytes())?;
    f.write_all(&4u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&data_len.to_le_bytes())?;
    for (l, r) in left.iter().zip(right) {
        for x in [l, r] {
            let s = (x.clamp(-1.0, 1.0) * 32767.0) as i16;
            f.write_all(&s.to_le_bytes())?;
        }
    }
    Ok(())
}

/// プラグインとしてはホスト側（nih-plug）が FTZ/DAZ を立てるので、ここでも同じ条件にする
fn enable_flush_to_zero() {
    #[cfg(target_arch = "x86_64")]
    #[allow(deprecated)]
    unsafe {
        use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
        _mm_setcsr(_mm_getcsr() | 0x8040);
    }
}

fn main() {
    enable_flush_to_zero();
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).cloned().unwrap_or_else(|| "render.wav".into());
    let mut patch = Patch::default();
    if let Some(b) = args.get(2).and_then(|s| s.parse().ok()) {
        patch.log_b = b;
    }

    let fs: f32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(48_000.0);
    let mut r = Renderer { fs, engine: Engine::new(fs), patch, left: Vec::new(), right: Vec::new() };
    let t0 = Instant::now();
    let mut audio_secs = 0.0;
    let mut report = |name: &str, (peak, rms): (f32, f32), secs: f32| {
        audio_secs += secs;
        println!("{name:<28} peak {peak:6.3}  rms {rms:6.4}");
    };

    for &note in &[21u8, 36, 48, 60, 72, 84, 96, 108] {
        r.engine.note_on(note, 0.6);
        let a = r.run(1.2);
        r.engine.note_off(note);
        let b = r.run(0.5);
        report(&format!("note {note} mf"), (a.0.max(b.0), a.1), 1.7);
    }

    for &vel in &[0.15f32, 0.5, 1.0] {
        r.engine.note_on(48, vel);
        let a = r.run(1.5);
        r.engine.note_off(48);
        r.run(0.3);
        report(&format!("C3 velocity {vel}"), a, 1.8);
    }

    // ペダルを踏んで和音 → 離す
    r.engine.set_sustain(1.0);
    for &note in &[36u8, 48, 55, 60, 64, 67, 72, 76] {
        r.engine.note_on(note, 0.7);
        r.engine.note_off(note);
        r.run(0.08);
    }
    let a = r.run(3.0);
    r.engine.set_sustain(0.0);
    r.run(1.0);
    report("chord with pedal", a, 4.64);

    // 同じ和音をハーフペダルで（高い部分音から先に消え、低音が残る）
    r.engine.set_sustain(0.5);
    for &note in &[36u8, 48, 55, 60, 64, 67, 72, 76] {
        r.engine.note_on(note, 0.7);
        r.engine.note_off(note);
        r.run(0.08);
    }
    let a = r.run(3.0);
    r.engine.set_sustain(0.0);
    r.run(1.0);
    report("chord with half pedal", a, 4.64);

    // ソステヌート: 低音を押さえたまま踏み、上の和音はスタッカート
    r.engine.note_on(36, 0.7);
    r.run(0.1);
    r.engine.set_sostenuto(true);
    r.engine.note_off(36);
    for &note in &[60u8, 64, 67] {
        r.engine.note_on(note, 0.6);
    }
    r.run(0.2);
    for &note in &[60u8, 64, 67] {
        r.engine.note_off(note);
    }
    let a = r.run(2.0);
    r.engine.set_sostenuto(false);
    r.run(0.7);
    report("sostenuto bass", a, 3.0);

    // ソフトペダル（ウナ・コルダ）の有無で同じ音
    for soft in [0.0f32, 1.0] {
        r.engine.set_soft(soft);
        r.engine.note_on(60, 0.7);
        let a = r.run(1.5);
        r.engine.note_off(60);
        r.run(0.3);
        report(&format!("C4 soft pedal {soft}"), a, 1.8);
    }
    r.engine.set_soft(0.0);

    // 鳴らしながら Stiffness を弦 → 棒へ動かす（この音源の売り）
    r.engine.note_on(57, 0.8);
    let mut peak = 0.0f32;
    for i in 0..60 {
        r.patch.log_b = -6.0 + 9.0 * i as f32 / 59.0;
        peak = peak.max(r.run(0.05).0);
    }
    r.engine.note_off(57);
    r.run(0.5);
    report("stiffness sweep A3", (peak, 0.0), 3.5);

    let elapsed = t0.elapsed().as_secs_f32();
    println!("rendered {audio_secs:.1} s of audio in {elapsed:.2} s ({:.1}x realtime)", audio_secs / elapsed);
    let bad = r.left.iter().chain(&r.right).any(|x| !x.is_finite());
    println!("non-finite samples: {bad}");
    write_wav(&path, fs as u32, &r.left, &r.right).expect("write wav");
    println!("wrote {path}");
}
