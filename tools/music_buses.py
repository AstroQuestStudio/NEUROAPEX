#!/usr/bin/env python3
"""Réglage du mélange : rend chaque bus d'un morceau seul (mode auto), mesure son niveau RMS sur les seules fenêtres
où il joue, et propose le facteur de gain qui l'amènerait au niveau cible. Sert à équilibrer `music_songs.rs` sans
écoute (voir aussi la répartition spectrale du mélange complet, dernière ligne).

    python tools/music_buses.py <indice_du_morceau|all> [secondes]

L'exécutable doit être compilé : cargo build --release --example render_music
"""
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from analyze_music import BANDS, band_energy, db, read_wav  # noqa: E402

NAMES = ["kick", "snare", "hat", "perc", "bass", "pad", "arp", "lead", "stab", "fx"]
# niveau RMS cible de chaque bus, mesuré quand il joue (dBFS, avant gain maître)
TARGET = {"kick": -17.0, "snare": -21.0, "hat": -30.0, "perc": -26.0, "bass": -18.5, "pad": -23.0, "arp": -26.0,
          "lead": -23.0, "stab": -26.0, "fx": -27.0}
EXE = Path("target/release/examples/render_music.exe")


def active_rms(mono, sr):
    w = sr // 10
    n = len(mono) // w
    p = np_mean_sq(mono[: n * w].reshape(n, w))
    if p.max() <= 0:
        return -120.0
    keep = p > p.max() * 10 ** (-25 / 10)
    return 10 * np_log10(p[keep].mean())


def np_mean_sq(a):
    import numpy as np
    return (a * a).mean(axis=1)


def np_log10(v):
    import numpy as np
    return float(np.log10(max(v, 1e-18)))


def run(song, secs, out):
    print(f"\n### morceau {song}")
    print(f"{'bus':<6} {'actif dBFS':>10} {'cible':>6} {'x gain':>7} | " + " ".join(f"{b[0].split()[0]:>7}" for b in BANDS))
    for b in list(range(10)) + [0x3FF]:
        mask = f"{1 << b:x}" if b < 10 else "3ff"
        subprocess.run([str(EXE), "--mode", "auto", "--secs", str(secs), "--song", str(song), "--mask", mask,
                        "--tag", f"_bus{mask}", "--out", str(out)], check=True, capture_output=True)
        wavs = sorted(out.glob(f"*_bus{mask}.wav"), key=lambda p: p.stat().st_mtime)
        x, sr = read_wav(wavs[-1])
        mono = x.mean(axis=1)
        name = NAMES[b] if b < 10 else "TOUT"
        bands, _ = band_energy(mono, sr)
        a = active_rms(mono, sr)
        if b < 10:
            tgt = TARGET[name]
            line = f"{name:<6} {a:>10.1f} {tgt:>6.1f} {10 ** ((tgt - a) / 20):>7.2f}"
        else:
            line = f"{name:<6} {db((mono ** 2).mean() ** 0.5):>10.1f} {'':>6} {'':>7}"
        print(line + " | " + " ".join(f"{100 * v:>6.1f}%" for v in bands.values()))


def main():
    which = sys.argv[1] if len(sys.argv) > 1 else "all"
    secs = sys.argv[2] if len(sys.argv) > 2 else "100"
    out = Path("local/music_render/buses")
    out.mkdir(parents=True, exist_ok=True)
    for s in (range(5) if which == "all" else [int(which)]):
        run(s, secs, out)


if __name__ == "__main__":
    main()
