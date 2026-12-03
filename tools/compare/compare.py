"""Variable Piano の単音を書き出し、実録音（アイオワ大学 MIS のピアノ）と主要な指標を並べて表示する。

使い方:
    cargo build --release --example note
    python tools/compare/compare.py <実録音 AIFF のフォルダ> <作業フォルダ>

実録音の解析結果は作業フォルダに保存し、2 回目からは使い回す。
"""
import json, os, subprocess, sys
import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
from analyze import NOTES, DYNS, analyze, read_aiff, read_wav  # noqa: E402

VEL = {"pp": 0.2, "mf": 0.6, "ff": 0.95}
EXE = os.path.join("target", "release", "examples", "note.exe" if os.name == "nt" else "note")


def main(real_dir, work):
    os.makedirs(work, exist_ok=True)
    cache = os.path.join(work, "real.json")
    if os.path.exists(cache):
        real = json.load(open(cache))
    else:
        real = {}
        for d in DYNS:
            for nn, midi in NOTES.items():
                x, fs = read_aiff(os.path.join(real_dir, f"Piano.{d}.{nn}.aiff"))
                real[f"{d}.{nn}"] = analyze(x, fs, f"real {d} {nn}", midi)
        json.dump(real, open(cache, "w"), default=lambda o: None)
        real = json.load(open(cache))
    syn = {}
    for d in DYNS:
        for nn, midi in NOTES.items():
            path = os.path.join(work, f"Synth.{d}.{nn}.wav")
            subprocess.run([EXE, path, str(midi), str(VEL[d]), "12"], check=True)
            x, fs = read_wav(path)
            syn[f"{d}.{nn}"] = analyze(x, fs, f"synth {d} {nn}", midi)
    syn = json.loads(json.dumps(syn, default=lambda o: None))
    json.dump(syn, open(os.path.join(work, "synth.json"), "w"))

    def row(label, f):
        try:
            a, b = f(real), f(syn)
        except Exception:
            return
        print(f"{label:<34} real {a:>34}   synth {b:>34}")

    fmt = lambda xs: " ".join("  -  " if v is None else f"{v:5.1f}" for v in xs)
    print("--- 非調和性 B（mf）")
    row("C2 / C4 / C6", lambda r: " ".join(f"{r[f'mf.{n}']['B']:.1e}" for n in NOTES))
    print("--- 音量の時間変化 [dB]（0.5 / 1 / 2 / 4 s）")
    for k in ["ff.C2", "ff.C4", "ff.C6", "mf.C4"]:
        row(k, lambda r: fmt([r[k]["level_at"][t] for t in ["0.5", "1", "2", "4"]]))
    print("--- 7 次以上の倍音のエネルギー比 [dB]（pp / mf / ff）")
    for n in ["C2", "C4"]:
        row(n, lambda r: fmt([r[f"{d}.{n}"]["hi_energy_db"] for d in DYNS]))
    print("--- 重心（倍音次数, pp / mf / ff）")
    for n in ["C2", "C4"]:
        row(n, lambda r: " ".join(f"{r[f'{d}.{n}']['centroid_n']:5.2f}" for d in DYNS))
    print("--- 部分音 1..10 [dB]")
    for k in ["mf.C2", "ff.C2", "mf.C4", "ff.C4"]:
        row(k, lambda r: " ".join(f"{r[k]['partial_db'].get(str(i), -99):4.0f}" for i in range(1, 11)))
    print("--- その他")
    row("phantom C2 mf / ff [dB]", lambda r: fmt([r[f"{d}.C2"]["phantom_rel_db"] for d in ["mf", "ff"]]))
    row("peak time C4 mf / ff [ms]", lambda r: fmt([r[f"{d}.C4"]["t_peak_ms"] for d in ["mf", "ff"]]))
    row("peak level pp / mf / ff C4 [dBFS]", lambda r: fmt([r[f"{d}.C4"]["peak_abs_db"] for d in DYNS]))

    def beat(r, k):
        v = [p["beat_db"] for p in r[k]["per_partial"].values() if p["beat_db"] is not None]
        return float(np.median(v)) if v else None

    row("beat C4 mf / ff, C6 ff [dB]", lambda r: fmt([beat(r, "mf.C4"), beat(r, "ff.C4"), beat(r, "ff.C6")]))
    row("C4 ff 基音 T60 前半 / 後半", lambda r: fmt([r["ff.C4"]["per_partial"]["1"][k] for k in ["t60_early", "t60_late"]]))


if __name__ == "__main__":
    main(*sys.argv[1:3])
