"""compare.py の結果から比較の図を作る。

使い方:
    python tools/compare/plot.py <実録音 AIFF のフォルダ> <作業フォルダ> <図の出力先> [修正前の作業フォルダ]

修正前の作業フォルダ（Synth.*.wav と synth.json）を渡すと、それも並べて描く。
"""
import json, os, sys
import numpy as np
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt

sys.path.insert(0, os.path.dirname(__file__))
from analyze import read_aiff, read_wav, onset, db  # noqa: E402

REAL, NEW, OLD = "#2b6cb0", "#dd6b20", "#a0aec0"
plt.rcParams.update({"font.family": ["Yu Gothic", "Meiryo", "sans-serif"], "font.size": 9})


def env(x, fs):
    x = x[onset(x):][: int(10 * fs)]
    hop = int(0.02 * fs)
    rms = np.sqrt(np.convolve(x**2, np.ones(hop) / hop, mode="valid")[::hop])
    return np.arange(len(rms)) * 0.02, db(rms) - db(rms.max()), db(rms.max())


def main(real_dir, work, out, before=None):
    os.makedirs(out, exist_ok=True)
    real = json.load(open(os.path.join(work, "real.json")))
    new = json.load(open(os.path.join(work, "synth.json")))
    old = json.load(open(os.path.join(before, "synth.json"))) if before else None
    srcs = [("実録音 (Steinway B)", REAL, real, None), ("Variable Piano", NEW, new, work)]
    if old:
        srcs.insert(1, ("修正前", OLD, old, before))

    fig, ax = plt.subplots(2, 3, figsize=(12, 6), sharey=True)
    for i, d in enumerate(["mf", "ff"]):
        for j, nn in enumerate(["C2", "C4", "C6"]):
            a = ax[i, j]
            x, fs = read_aiff(os.path.join(real_dir, f"Piano.{d}.{nn}.aiff"))
            pre = x[: max(onset(x) - 2000, 1000)]
            t, e, pk = env(x, fs)
            a.axhspan(-120, db(np.sqrt(np.mean(pre**2))) - pk + 6, color=REAL, alpha=0.08, label="実録音の雑音域")
            a.plot(t, e, color=REAL, label=srcs[0][0])
            for label, c, _, w in srcs[1:]:
                x, fs = read_wav(os.path.join(w, f"Synth.{d}.{nn}.wav"))
                t, e, _ = env(x, fs)
                a.plot(t, e, color=c, label=label, lw=1.0 if c == OLD else 1.5)
            a.set_title(f"{nn} {d}"); a.set_ylim(-80, 3); a.set_xlim(0, 10); a.grid(alpha=0.3)
            if j == 0: a.set_ylabel("ピークからの音量 [dB]")
            if i == 1: a.set_xlabel("時間 [s]")
    ax[0, 0].legend(loc="upper right", fontsize=8)
    fig.suptitle("音量の時間変化（20 ms RMS、それぞれのピークを 0 dB）")
    fig.tight_layout(); fig.savefig(os.path.join(out, "envelope.png"), dpi=110); plt.close(fig)

    fig, ax = plt.subplots(2, 2, figsize=(12, 6), sharey=True)
    width = 0.8 / len(srcs)
    for i, d in enumerate(["mf", "ff"]):
        for j, nn in enumerate(["C2", "C4"]):
            a = ax[i, j]
            for k, (label, c, r, _) in enumerate(srcs):
                p = r[f"{d}.{nn}"]["partial_db"]
                ns = np.array([int(n) for n in p]); v = np.array(list(p.values()))
                a.bar(ns + (k - (len(srcs) - 1) / 2) * width, v + 70, width, bottom=-70, color=c, label=label)
            a.set_title(f"{nn} {d}: 打鍵直後 0.03–0.33 s の部分音"); a.set_xticks(range(1, 17)); a.set_ylim(-65, 3)
            a.grid(alpha=0.3, axis="y")
            if j == 0: a.set_ylabel("最大の部分音からの差 [dB]")
            if i == 1: a.set_xlabel("部分音の次数")
    ax[0, 0].legend(fontsize=8)
    fig.tight_layout(); fig.savefig(os.path.join(out, "partials.png"), dpi=110); plt.close(fig)

    fig, ax = plt.subplots(1, 2, figsize=(12, 4))
    keys = ["C2", "C4", "C6"]
    for label, c, r, _ in srcs:
        ax[0].semilogy(keys, [np.median([r[f"{d}.{nn}"]["B"] for d in ["mf", "ff"]]) for nn in keys], "o-", color=c, label=label)
        for nn, ls in zip(["C2", "C4"], ["-", "--"]):
            ax[1].plot(["pp", "mf", "ff"], [r[f"{d}.{nn}"]["hi_energy_db"] for d in ["pp", "mf", "ff"]], "o" + ls, color=c, label=f"{label} {nn}")
    ax[0].set_title("非調和性係数 B（mf と ff の中央値）"); ax[0].grid(alpha=0.3, which="both"); ax[0].legend()
    ax[1].set_title("7 次以上の部分音のエネルギー比 [dB]（実録音 pp は雑音の影響あり）"); ax[1].grid(alpha=0.3); ax[1].legend(fontsize=7)
    fig.tight_layout(); fig.savefig(os.path.join(out, "inharmonicity_brightness.png"), dpi=110); plt.close(fig)


if __name__ == "__main__":
    main(*sys.argv[1:5])
