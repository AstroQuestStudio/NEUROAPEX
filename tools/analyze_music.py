#!/usr/bin/env python3
"""Analyse objective des rendus de `examples/render_music.rs` (numpy + matplotlib, rien d'autre).

    python tools/analyze_music.py [dossier]        # défaut : local/music_render

Pour chaque `*.wav` : crête, écrêtage, RMS, continu, loudness court terme, silence, équilibre spectral par bandes,
centroïde, tempo par autocorrélation de l'enveloppe d'attaques, régularité, stéréo, détection de clics (second
différence), discontinuités aux frontières de mesure et de section (d'après le `.sections.csv` voisin), et une image
`<nom>_analysis.png` (enveloppe d'énergie + spectrogramme + sections). Écrit aussi `analysis.json`.
"""
import json
import sys
import wave
from pathlib import Path

import numpy as np

NOMINAL_BPM = {
    "neon_apex": 118.0,
    "redline_protocol": 172.0,
    "rubber_and_fire": 138.0,
    "night_shift": 130.0,
    "paddock_dawn": 84.0,
}

# tonique (classe de hauteur) et gamme de chaque morceau ; les notes de passage hors gamme (accord de dominante,
# note bleue du rock) sont comptées comme valides.
KEYS = {
    "neon_apex": (9, {0, 2, 3, 5, 7, 8, 10}),
    "redline_protocol": (4, {0, 2, 3, 5, 7, 8, 10, 1}),
    "rubber_and_fire": (2, {0, 2, 3, 5, 6, 7, 8, 10}),
    "night_shift": (0, {0, 1, 3, 5, 7, 8, 10}),
    "paddock_dawn": (11, {0, 2, 3, 5, 6, 7, 8, 10}),
}

BANDS = [("sub 20-60", 20, 60), ("bass 60-250", 60, 250), ("low-mid 250-500", 250, 500),
         ("mid 0.5-2k", 500, 2000), ("high-mid 2-6k", 2000, 6000), ("air 6-20k", 6000, 20000)]


def read_wav(path):
    with wave.open(str(path), "rb") as w:
        n, ch, sr, sw = w.getnframes(), w.getnchannels(), w.getframerate(), w.getsampwidth()
        raw = w.readframes(n)
    assert sw == 2, "WAV 16 bits attendu"
    x = np.frombuffer(raw, dtype="<i2").astype(np.float64) / 32768.0
    return x.reshape(-1, ch), sr


def db(v):
    return 20.0 * np.log10(max(float(v), 1e-12))


def stft_mag(x, n_fft, hop):
    win = np.hanning(n_fft)
    n = 1 + (len(x) - n_fft) // hop
    idx = np.arange(n_fft)[None, :] + hop * np.arange(n)[:, None]
    return np.abs(np.fft.rfft(x[idx] * win, axis=1))


def band_energy(mono, sr):
    n_fft = 8192
    mag = stft_mag(mono, n_fft, n_fft // 2)
    p = (mag ** 2).mean(axis=0)
    f = np.fft.rfftfreq(n_fft, 1.0 / sr)
    tot = p[(f >= 20) & (f <= 20000)].sum()
    out = {}
    for name, lo, hi in BANDS:
        out[name] = float(p[(f >= lo) & (f < hi)].sum() / tot)
    cent = float((f * p).sum() / p.sum())
    return out, cent


def chroma_in_key(mono, sr, root_pc, scale):
    """Part de l'énergie tonale (100 Hz - 2 kHz) portée par des classes de hauteur de la gamme du morceau."""
    n_fft = 16384
    mag = stft_mag(mono, n_fft, n_fft // 2)
    p = (mag ** 2).mean(axis=0)
    f = np.fft.rfftfreq(n_fft, 1.0 / sr)
    sel = (f >= 100) & (f <= 2000)
    midi = 69 + 12 * np.log2(f[sel] / 440.0)
    pc = np.mod(np.round(midi), 12).astype(int)
    chroma = np.zeros(12)
    np.add.at(chroma, pc, p[sel])
    chroma /= chroma.sum()
    rel = {(k - root_pc) % 12 for k in range(12)}
    inside = sum(chroma[(root_pc + d) % 12] for d in scale)
    return float(inside), [float(v) for v in np.roll(chroma, -root_pc)]


def tempo(mono, sr, nominal):
    n_fft, hop = 1024, 256
    mag = np.log1p(40.0 * stft_mag(mono, n_fft, hop))
    flux = np.maximum(mag[1:] - mag[:-1], 0).sum(axis=1)
    flux = flux - np.convolve(flux, np.ones(32) / 32, mode="same")
    flux = np.maximum(flux, 0)
    ac = np.correlate(flux, flux, mode="full")[len(flux) - 1:]
    ac /= ac[0] + 1e-12
    fps = sr / hop
    lo, hi = int(fps * 60 / 240), int(fps * 60 / 55)
    seg = ac[lo:hi]
    k = int(np.argmax(seg)) + lo
    # interpolation parabolique
    if 1 <= k < len(ac) - 1:
        a, b, c = ac[k - 1], ac[k], ac[k + 1]
        den = a - 2 * b + c
        k_f = k + (0.5 * (a - c) / den if abs(den) > 1e-12 else 0.0)
    else:
        k_f = float(k)
    bpm = 60.0 * fps / k_f
    # repli d'octave vers le tempo nominal
    cand = [bpm * m for m in (0.5, 1.0, 2.0, 4.0, 1.0 / 3, 2.0 / 3, 1.5, 3.0)]
    best = min(cand, key=lambda v: abs(v - nominal))
    # régularité : hauteur de l'autocorrélation à la période d'un temps nominal
    lag = fps * 60.0 / nominal
    reg = float(np.max(ac[int(lag) - 2:int(lag) + 3]))
    bar = np.max(ac[int(lag * 4) - 3:int(lag * 4) + 4])
    return float(bpm), float(best), reg, float(bar)


def clicks(x, sr):
    """Discontinuités : second différence très supérieure à son niveau local. Renvoie les instants (s)."""
    ev = []
    for c in range(x.shape[1]):
        d2 = x[2:, c] - 2 * x[1:-1, c] + x[:-2, c]
        sq = np.concatenate([[0.0], np.cumsum(d2 * d2)])
        w = 2048
        loc = np.sqrt((sq[w:] - sq[:-w]) / w)
        loc = np.concatenate([np.full(w // 2, loc[0]), loc, np.full(len(d2) - len(loc) - w // 2, loc[-1])])
        hit = np.where((np.abs(d2) > 10 * loc + 0.02) & (np.abs(d2) > 0.1))[0]
        ev.extend(hit.tolist())
    ev = np.array(sorted(set(ev)))
    if len(ev) == 0:
        return np.array([])
    keep = [ev[0]]
    for e in ev[1:]:
        if e - keep[-1] > sr * 0.005:
            keep.append(e)
    return np.array(keep) / sr


def boundary_jump(x, sr, times, half_ms=2.0):
    """Plus grand saut d'échantillon à ±half_ms des instants donnés, comparé à celui de fenêtres témoins."""
    h = int(sr * half_ms / 1000)
    mono = x.mean(axis=1)
    dx = np.abs(np.diff(mono))
    vals = []
    for t in times:
        i = int(t * sr)
        if h < i < len(dx) - h:
            vals.append(dx[i - h:i + h].max())
    rng = np.random.default_rng(1)
    ctrl = []
    for _ in range(400):
        i = int(rng.integers(h + 1, len(dx) - h - 1))
        ctrl.append(dx[i - h:i + h].max())
    return (float(np.max(vals)) if vals else 0.0, float(np.percentile(ctrl, 99)), float(np.max(ctrl)))


def analyse(path, outdir):
    x, sr = read_wav(path)
    mono = x.mean(axis=1)
    name = path.stem
    slug = name.rsplit("_", 1)[0]
    r = {"file": path.name, "sr": sr, "seconds": len(x) / sr}
    peak = float(np.abs(x).max())
    r["peak"] = peak
    r["peak_dbfs"] = db(peak)
    r["clipped_samples"] = int((np.abs(x) >= 32767 / 32768).sum())
    r["rms_dbfs"] = db(np.sqrt((x ** 2).mean()))
    r["dc_offset"] = [float(v) for v in x.mean(axis=0)]
    r["crest_db"] = r["peak_dbfs"] - r["rms_dbfs"]
    win = sr
    nwin = len(mono) // win
    st = np.array([np.sqrt((mono[i * win:(i + 1) * win] ** 2).mean()) for i in range(nwin)])
    r["short_term_rms_dbfs"] = {"min": db(st.min()), "median": db(np.median(st)), "max": db(st.max())}
    r["silent_seconds_below_-50dBFS"] = int((st < 10 ** (-50 / 20)).sum())
    bands, cent = band_energy(mono, sr)
    r["band_energy_fraction"] = bands
    r["spectral_centroid_hz"] = cent
    nominal = NOMINAL_BPM.get(slug)
    if nominal:
        bpm, folded, reg, bar = tempo(mono, sr, nominal)
        r["tempo"] = {"nominal": nominal, "raw_estimate": bpm, "octave_folded": folded,
                      "error_pct": 100 * (folded - nominal) / nominal, "beat_autocorr": reg, "bar_autocorr": bar}
    if slug in KEYS:
        inside, chroma = chroma_in_key(mono, sr, *KEYS[slug])
        r["chroma_in_key"] = inside
        r["chroma_from_tonic"] = chroma
    if x.shape[1] == 2:
        l, rr = x[:, 0], x[:, 1]
        r["lr_correlation"] = float(np.corrcoef(l, rr)[0, 1])
        mid, side = (l + rr) / 2, (l - rr) / 2
        r["side_to_mid_db"] = db(np.sqrt((side ** 2).mean())) - db(np.sqrt((mid ** 2).mean()))
    ck = clicks(x, sr)
    r["click_events"] = int(len(ck))
    r["clicks_per_minute"] = float(len(ck) / (len(x) / sr / 60))
    # frontières
    csv = path.with_suffix("").with_suffix(".sections.csv")
    secs, bars = [], []
    if csv.exists():
        rows = [ln.strip().split(",") for ln in csv.read_text(encoding="utf-8").splitlines()[1:]]
        last = None
        for t, kind, sbar, abar, inten in rows:
            bars.append(float(t))
            if kind != last or sbar == "0":
                secs.append((float(t), kind))
            last = kind
        r["sections"] = [{"t": t, "kind": k} for t, k in secs]
        r["bars"] = len(bars)
        mj, c99, cmax = boundary_jump(x, sr, [t for t, _ in secs])
        mjb, _, _ = boundary_jump(x, sr, bars)
        r["boundary"] = {"max_jump_section": mj, "max_jump_bars": mjb, "control_p99_jump": c99, "control_max_jump": cmax}
    plot(path, x, sr, secs, outdir)
    return r


def plot(path, x, sr, secs, outdir):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    mono = x.mean(axis=1)
    fig, ax = plt.subplots(2, 1, figsize=(15, 7), sharex=True)
    hop = int(sr * 0.25)
    n = len(mono) // hop
    rms = np.array([np.sqrt((mono[i * hop:(i + 1) * hop] ** 2).mean()) for i in range(n)])
    t = (np.arange(n) + 0.5) * 0.25
    ax[0].plot(t, 20 * np.log10(np.maximum(rms, 1e-6)), lw=1)
    ax[0].set_ylabel("RMS 0,25 s (dBFS)")
    ax[0].set_ylim(-50, 0)
    ax[0].grid(alpha=0.3)
    n_fft, h2 = 2048, 1024
    mag = stft_mag(mono, n_fft, h2) * (4.0 / n_fft)
    f = np.fft.rfftfreq(n_fft, 1.0 / sr)
    sel = (f >= 30) & (f <= 16000)
    ax[1].imshow(20 * np.log10(mag[:, sel].T + 1e-6), origin="lower", aspect="auto", vmin=-110, vmax=-30,
                 extent=[0, len(mono) / sr, 0, sel.sum()], cmap="magma")
    ticks = [30, 100, 300, 1000, 3000, 10000]
    pos = [int(np.argmin(np.abs(f[sel] - v))) for v in ticks]
    ax[1].set_yticks(pos)
    ax[1].set_yticklabels([str(v) for v in ticks])
    ax[1].set_ylabel("Hz")
    ax[1].set_xlabel("s")
    for tt, kind in secs:
        for a in ax:
            a.axvline(tt, color="w" if a is ax[1] else "k", lw=0.6, alpha=0.6)
        ax[0].text(tt + 0.2, -3, kind, fontsize=7, rotation=90, va="top")
    fig.suptitle(path.name)
    fig.tight_layout()
    fig.savefig(outdir / f"{path.stem}_analysis.png", dpi=80)
    plt.close(fig)


def verdict(r):
    flags = []
    if r["clipped_samples"] > 0:
        flags.append("ECRETAGE")
    if r["peak"] >= 0.99:
        flags.append("crête >= 0,99")
    if not (-18 <= r["rms_dbfs"] <= -11):
        flags.append(f"RMS hors cible ({r['rms_dbfs']:.1f} dBFS)")
    if max(abs(v) for v in r["dc_offset"]) > 0.003:
        flags.append("DC")
    if r["silent_seconds_below_-50dBFS"] > 0:
        flags.append("silence")
    b = r["band_energy_fraction"]
    if b["bass 60-250"] + b["sub 20-60"] < 0.25:
        flags.append("graves faibles")
    if b["air 6-20k"] > 0.08:
        flags.append("aigus excessifs")
    if r.get("chroma_in_key", 1.0) < 0.85:
        flags.append(f"notes hors gamme ({100 * r['chroma_in_key']:.0f} % dans la gamme)")
    if "tempo" in r and abs(r["tempo"]["error_pct"]) > 1.5:
        flags.append("tempo irrégulier")
    if "boundary" in r:
        bd = r["boundary"]
        if bd["max_jump_section"] > max(1.5 * bd["control_max_jump"], 0.35):
            flags.append("saut aux frontières")
    return flags or ["OK"]


def main():
    d = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("local/music_render")
    files = sorted(p for p in d.glob("*.wav") if "sfx" not in p.name)
    res = []
    for p in files:
        r = analyse(p, d)
        r["verdict"] = verdict(r)
        res.append(r)
        b = r["band_energy_fraction"]
        print(f"\n== {p.name}  ({r['seconds']:.0f} s)")
        print(f"   crête {r['peak_dbfs']:.2f} dBFS ({r['peak']:.3f}) | écrêtés {r['clipped_samples']} | "
              f"RMS {r['rms_dbfs']:.1f} dBFS | crest {r['crest_db']:.1f} dB | DC {r['dc_offset'][0]:+.5f}/{r['dc_offset'][1]:+.5f}")
        s = r["short_term_rms_dbfs"]
        print(f"   RMS 1 s : min {s['min']:.1f} / médiane {s['median']:.1f} / max {s['max']:.1f} dBFS | secondes silencieuses {r['silent_seconds_below_-50dBFS']}")
        print("   spectre : " + "  ".join(f"{k.split()[0]} {100 * v:.1f}%" for k, v in b.items()) + f" | centroïde {r['spectral_centroid_hz']:.0f} Hz")
        if "tempo" in r:
            t = r["tempo"]
            print(f"   tempo   : nominal {t['nominal']:.1f} -> estimé {t['octave_folded']:.2f} BPM ({t['error_pct']:+.2f} %), "
                  f"autocorr temps {t['beat_autocorr']:.2f} / mesure {t['bar_autocorr']:.2f}")
        if "chroma_in_key" in r:
            print(f"   tonalité : {100 * r['chroma_in_key']:.1f} % de l'énergie tonale dans la gamme ; chroma depuis la tonique : "
                  + " ".join(f"{100 * v:.0f}" for v in r["chroma_from_tonic"]))
        if "lr_correlation" in r:
            print(f"   stéréo  : corrélation G/D {r['lr_correlation']:.2f}, côté/centre {r['side_to_mid_db']:.1f} dB")
        print(f"   clics   : {r['click_events']} événements ({r['clicks_per_minute']:.1f}/min)")
        if "boundary" in r:
            bd = r["boundary"]
            print(f"   frontières : saut max section {bd['max_jump_section']:.3f}, mesures {bd['max_jump_bars']:.3f} "
                  f"(témoins p99 {bd['control_p99_jump']:.3f}, max {bd['control_max_jump']:.3f}) | {r['bars']} mesures, "
                  f"{len(r['sections'])} sections : " + " > ".join(s["kind"] for s in r["sections"][:14]))
        print("   verdict :", ", ".join(r["verdict"]))
    (d / "analysis.json").write_text(json.dumps(res, indent=1, ensure_ascii=False), encoding="utf-8")


if __name__ == "__main__":
    main()
