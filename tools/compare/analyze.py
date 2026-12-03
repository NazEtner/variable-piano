"""実録音ピアノと Variable Piano の単音を、同じ指標で比較する。"""
import json, struct, sys, os
import numpy as np

NOTES = {"C2": 36, "C4": 60, "C6": 84}
DYNS = ["pp", "mf", "ff"]

def read_aiff(path):
    d = open(path, "rb").read()
    assert d[:4] == b"FORM" and d[8:12] in (b"AIFF", b"AIFC")
    pos, ch, bits, fs, data = 12, None, None, None, None
    while pos < len(d) - 8:
        cid, size = d[pos:pos+4], struct.unpack(">I", d[pos+4:pos+8])[0]
        body = d[pos+8:pos+8+size]
        if cid == b"COMM":
            ch, _n, bits = struct.unpack(">hIh", body[:8])
            exp, mant = struct.unpack(">HQ", body[8:18])
            fs = mant * 2.0 ** (exp - 16383 - 63)
        elif cid == b"SSND":
            off = struct.unpack(">I", body[:4])[0]
            data = body[8+off:]
        pos += 8 + size + (size & 1)
    assert bits == 16
    x = np.frombuffer(data[: len(data)//(2*ch)*2*ch], dtype=">i2").astype(np.float64) / 32768
    return x.reshape(-1, ch).mean(axis=1), fs

def read_wav(path):
    from scipy.io import wavfile
    fs, x = wavfile.read(path)
    x = x.astype(np.float64) / 32768
    return (x.mean(axis=1) if x.ndim == 2 else x), float(fs)

def onset(x):
    a = np.abs(x)
    i = int(np.argmax(a > 0.05 * a.max()))
    return max(0, i - 20)

def peak_near(spec, freqs, f, tol):
    m = (freqs > f - tol) & (freqs < f + tol)
    if not m.any():
        return None, None
    idx = np.where(m)[0]
    k = idx[np.argmax(spec[idx])]
    # 放物線補間
    if 0 < k < len(spec) - 1:
        a, b, c = np.log(spec[k-1] + 1e-30), np.log(spec[k] + 1e-30), np.log(spec[k+1] + 1e-30)
        p = 0.5 * (a - c) / (a - 2*b + c) if (a - 2*b + c) != 0 else 0
        return freqs[k] + p * (freqs[1] - freqs[0]), np.exp(b - 0.25 * (a - c) * p)
    return freqs[k], spec[k]

def long_spectrum(x, fs, t0, dur, pad=8):
    seg = x[int(t0*fs): int((t0+dur)*fs)]
    w = np.hanning(len(seg))
    n = len(seg) * pad
    spec = np.abs(np.fft.rfft(seg * w, n)) / (w.sum() / 2)
    return spec, np.fft.rfftfreq(n, 1/fs)

def find_partials(x, fs, f_nom, nmax=40):
    """長い窓で部分音を探し、f_n = n f0 √(1+Bn²) を当てはめる"""
    dur = min(2.0, len(x)/fs - 0.2)
    spec, freqs = long_spectrum(x, fs, 0.05, dur)
    f1, _ = peak_near(spec, freqs, f_nom, f_nom * 0.03)
    floor = np.median(spec[(freqs > 50) & (freqs < 0.45*fs)])
    f0, B = f1, 0.0
    parts = {}
    for n in range(1, nmax+1):
        pred = n * f0 * np.sqrt(1 + B*n*n)
        if pred > min(0.45*fs, 18000):
            break
        f, a = peak_near(spec, freqs, pred, max(f0 * 0.12, 3.0))
        if f is None:
            continue
        if a > floor * 30:
            parts[n] = (f, a)
        # 3 本以上で B を更新: (f_n/n)² = f0² + f0² B n²
        ns = np.array([k for k in parts if k <= n])
        if len(ns) >= 3:
            fn = np.array([parts[k][0] for k in ns])
            A = np.vstack([np.ones_like(ns, dtype=float), ns.astype(float)**2]).T
            c, *_ = np.linalg.lstsq(A, (fn/ns)**2, rcond=None)
            if c[0] > 0:
                f0, B = np.sqrt(c[0]), max(c[1]/c[0], 0.0)
    return f0, B, parts, spec, freqs

def envelope(x, fs, f, f1):
    """f の部分音の振幅包絡（複素復調 + 整数周期の移動平均）。10 ms ごと"""
    t = np.arange(len(x)) / fs
    z = x * np.exp(-2j*np.pi*f*t)
    L = int(round(np.ceil(0.02 * f1) / f1 * fs))
    c = np.cumsum(np.concatenate([[0], z]))
    m = (c[L:] - c[:-L]) / L
    hop = int(0.01 * fs)
    env = np.abs(m[::hop]) * 2
    ph = np.unwrap(np.angle(m[::hop]))
    return env, ph, hop / fs

def db(v):
    return 20*np.log10(np.maximum(v, 1e-12))

def slope_t60(env_db, dt, t_a, t_b, floor_db):
    i, j = int(t_a/dt), int(t_b/dt)
    seg = env_db[i:j]
    if len(seg) < 10:
        return None
    ok = seg > floor_db + 10
    if ok.sum() < 10:
        return None
    tt = (np.arange(i, j) * dt)[ok]
    s = np.polyfit(tt, seg[ok], 1)[0]
    return -60.0 / s if s < 0 else float("inf")

def analyze(x, fs, name, note):
    x = x[onset(x):]
    x = x[: int(min(len(x)/fs, 12.0) * fs)]
    f_nom = 440 * 2 ** ((note - 69) / 12)
    f0, B, parts, spec, freqs = find_partials(x, fs, f_nom)
    noise = np.median(np.abs(x[-int(0.2*fs):])) + 1e-9 if len(x) > fs else 1e-6
    r = {"name": name, "f0": f0, "B": B, "n_partials": len(parts)}

    # 倍音の強さ（打鍵直後 0.05–0.35 s）
    sp, fr = long_spectrum(x, fs, 0.03, 0.3, pad=8)
    amps = {}
    for n, (f, _) in parts.items():
        _, a = peak_near(sp, fr, f, max(f0*0.05, 4.0))
        if a: amps[n] = a
    amax = max(amps.values())
    r["partial_db"] = {n: float(db(a/amax)) for n, a in sorted(amps.items()) if n <= 16}
    # スペクトル重心（倍音次数）と、ある次数より上の割合
    ns = np.array(sorted(amps)); av = np.array([amps[n] for n in ns])
    r["centroid_n"] = float((ns * av**2).sum() / (av**2).sum())
    r["hi_energy_db"] = float(10*np.log10((av[ns > 6]**2).sum() / (av**2).sum() + 1e-12))

    # 全体の音量の時間変化（50 ms RMS）
    hop = int(0.05*fs)
    rms = np.sqrt(np.convolve(x**2, np.ones(hop)/hop, mode="valid")[::hop])
    rdb = db(rms) - db(rms.max())
    r["peak_abs_db"] = float(db(np.abs(x).max()))
    r["level_at"] = {t: float(rdb[min(int(t/0.05), len(rdb)-1)]) for t in [0.5, 1, 2, 4, 8]}
    r["t_peak_ms"] = float(np.argmax(np.abs(x) > 0.9*np.abs(x).max()) / fs * 1000)

    # 立ち上がり 30 ms の雑音（部分音以外）の割合
    seg = x[: int(0.04*fs)] * np.hanning(int(0.04*fs))
    S = np.abs(np.fft.rfft(seg, 16 * len(seg)))**2
    F = np.fft.rfftfreq(16 * len(seg), 1/fs)
    mask = np.zeros_like(F, dtype=bool)
    for n in range(1, 200):
        fn = n * f0 * np.sqrt(1 + B*n*n)
        if fn > 0.45*fs: break
        mask |= np.abs(F - fn) < max(30.0, 1.5*fs/len(seg))
    band = F < 0.45*fs
    r["attack_noise_db"] = float(10*np.log10(S[band & ~mask].sum() / S[band].sum() + 1e-12))

    # 部分音ごとの包絡: 減衰（前半 / 後半）・うなり・ピッチ
    per = {}
    for n in sorted(parts)[:8]:
        f = parts[n][0]
        env, ph, dt = envelope(x, fs, f, f0)
        edb = db(env)
        floor = db(noise) - 6
        t_early = slope_t60(edb, dt, 0.1, 0.8, floor)
        t_late = slope_t60(edb, dt, 3.0, 9.0, floor)
        # うなり: 1 s の移動平均からのずれ（0.2–4 s）
        i, j = int(0.2/dt), int(min(4.0, len(edb)*dt)/dt)
        seg = edb[i:j]
        trend = np.convolve(seg, np.ones(100)/100, mode="same")
        good = seg > floor + 15
        beat = float(np.std((seg - trend)[50:-50][good[50:-50]])) if good[50:-50].sum() > 50 else None
        # 瞬時周波数（打鍵直後 vs 1–2 s）[cent]
        inst = np.diff(ph) / (2*np.pi*dt)
        drift = None
        if len(inst) > 200:
            a_ = np.median(inst[5:15]); b_ = np.median(inst[100:200])
            drift = float(1200*np.log2((f + a_) / (f + b_)))
        per[n] = {"t60_early": t_early, "t60_late": t_late, "beat_db": beat, "pitch_drift_cent": drift}
    r["per_partial"] = per

    # ファントム部分音: n の近くで、f_{n/2}·2（= n f0 √(1+Bn²/4)）にある山と、横振動の部分音の比
    if B > 0 and f0 < 200:
        ph_list = []
        for n in range(12, 31, 2):
            ft = n*f0*np.sqrt(1+B*n*n)
            fp = n*f0*np.sqrt(1+B*n*n/4)
            if ft > 0.45*fs or ft - fp < 4: continue
            _, at = peak_near(sp, fr, ft, (ft-fp)/3)
            _, ap = peak_near(sp, fr, fp, (ft-fp)/3)
            if at and ap: ph_list.append(float(db(ap/at)))
        r["phantom_rel_db"] = float(np.median(ph_list)) if ph_list else None
    return r

def main(real_dir, synth_dir, out):
    res = {}
    for d in DYNS:
        for nn, midi in NOTES.items():
            x, fs = read_aiff(os.path.join(real_dir, f"Piano.{d}.{nn}.aiff"))
            res[f"real.{d}.{nn}"] = analyze(x, fs, f"real {d} {nn}", midi)
            x, fs = read_wav(os.path.join(synth_dir, f"Synth.{d}.{nn}.wav"))
            res[f"synth.{d}.{nn}"] = analyze(x, fs, f"synth {d} {nn}", midi)
            print(d, nn, "done", file=sys.stderr)
    json.dump(res, open(out, "w"), indent=1, default=lambda o: None)

if __name__ == "__main__":
    main(*sys.argv[1:4])
