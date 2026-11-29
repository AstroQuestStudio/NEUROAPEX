"""Dessine les résultats du protocole (docs/media/results.png) à partir de benchmarks/protocol_jeu1.json :
à gauche le temps final (médiane + intervalle bootstrap 95 %), à droite le nombre de générations pour atteindre
un temps donné. Aucune valeur n'est saisie à la main.

    python tools/draw_results.py [jeu1|jeu6]
"""
import json
import math
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import BLUE, GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
SLUG = sys.argv[1] if len(sys.argv) > 1 else "jeu1"
data = json.load(open(os.path.join(ROOT, "benchmarks", f"protocol_{SLUG}.json"), encoding="utf-8"))
strats = data["strategies"]
gens = {g["name"]: g for g in data["generations_to_reach"]}
pairs = {(p["a"], p["b"]): p["p"] for p in data["pairs"]}
names = [s["name"] for s in strats]


def label(n):
    """La police manuscrite n'a pas μ ni λ : on écrit leur nom."""
    return n.replace("μ+λ", "mu+lambda")


colors = {"Apex Evolution": RED, "μ+λ ES": BLUE, "Mirrored ES": GREEN, "Darwin": ORANGE}

W, H = 1600, 900
sh = Sheet(W, H, scale=2, seed=33)
TITLE = "What 10 seeds really say"
sh.highlight(52, 58, sh.text_width(TITLE, 64, True) + 24, 54)
sh.text(60, 32, TITLE, 64, INK, bold=True)
sh.text(64, 122, f"{data['track']}, {data['pop']} cars, {data['generations']} generations, seeds never used for tuning.", 26, (70, 74, 92))
sh.line((60, 166), (520, 164), RED, 4.5)

# ---- panneau gauche : temps final -------------------------------------------------------------------
lx, ly, lw, lh = 60, 210, 740, 560
sh.rect(lx, ly, lw, lh, INK, 3.0, fill=(255, 255, 255), wob=2.4)
sh.text(lx + 22, ly + 16, "Final best lap (lower is faster)", 30, INK, bold=True)
cis = [(s["ci95"][0], min(s["ci95"][1], s["median"] + 3.0)) for s in strats]
lo = min(c[0] for c in cis) - 0.15
hi = max(c[1] for c in cis) + 0.15
ax0, ax1 = lx + 200, lx + lw - 40


def xmap(v):
    return ax0 + (v - lo) / (hi - lo) * (ax1 - ax0)


for i, st in enumerate(strats):
    y = ly + 120 + i * 100
    col = colors.get(st["name"], INK)
    sh.text(lx + 22, y - 14, label(st["name"]), 26, INK, bold=True)
    c0, c1 = cis[i]
    sh.line((xmap(c0), y), (xmap(c1), y), col, 5.0, 0.6, 2)
    sh.line((xmap(c0), y - 12), (xmap(c0), y + 12), col, 4.0, 0.4, 1)
    sh.line((xmap(c1), y - 12), (xmap(c1), y + 12), col, 4.0, 0.4, 1)
    if st["ci95"][1] > c1 + 0.01:
        sh.text(xmap(c1), y - 30, "includes failed runs", 19, RED, anchor="ra")
    sh.ellipse(xmap(st["median"]), y, 9, 9, INK, 2.6, fill=col)
    sh.text(xmap(st["median"]), y + 18, f"{st['median']:.2f} s", 22, INK, anchor="ma")
# axe
ay = ly + lh - 70
sh.line((ax0 - 10, ay), (ax1 + 10, ay), INK, 2.6)
span = hi - lo
step = 0.2 if span <= 2.2 else (0.5 if span <= 5 else 1.0)
v = math.ceil(lo / step) * step
while v <= hi:
    sh.line((xmap(v), ay - 6), (xmap(v), ay + 6), INK, 2.2, 0.3, 1)
    sh.text(xmap(v), ay + 10, f"{v:.1f}", 20, (90, 94, 112), anchor="ma")
    v += step
sh.text(lx + 22, ly + lh - 36, "dot = median, bar = 95 % interval", 21, (110, 114, 130))

# ---- panneau droit : générations pour atteindre un temps ---------------------------------------------
rx, ry, rw, rh = 840, 210, 700, 560
sh.rect(rx, ry, rw, rh, INK, 3.0, fill=(255, 255, 255), wob=2.4)
sh.text(rx + 22, ry + 16, "Generations needed to reach 23.0 s", 30, INK, bold=True)
vals = []
for n in names:
    g = gens[n]["median_generation"][1]
    vals.append(g)
mx = max([v for v in vals if v is not None] + [10]) * 1.25
for i, n in enumerate(names):
    y = ry + 100 + i * 100
    g = vals[i]
    col = colors.get(n, INK)
    sh.text(rx + 22, y - 14, label(n), 26, INK, bold=True)
    full = rw - 280
    if g is None:
        sh.rect(rx + 230, y - 6, full, 36, INK, 2.4, fill=(246, 246, 248), wob=1.2)
        sh.text(rx + 240, y + 12, "not reached by half of the seeds", 20, (110, 114, 130), anchor="lm")
    else:
        w = full * g / mx
        sh.rect(rx + 230, y - 6, w, 36, INK, 2.6, fill=col, wob=1.2)
        sh.text(rx + 230 + w + 12, y + 12, f"{g}", 28, INK, bold=True, anchor="lm")

# ---- pied : lecture honnête --------------------------------------------------------------------------
pa = pairs.get(("Apex Evolution", "μ+λ ES"))
sh.highlight(60, 800, 1480, 62, (255, 244, 190))
msg = ("Apex vs mu+lambda at the finish: p = %.2f, so we cannot tell them apart." % pa) if (pa is not None and pa >= 0.05) else ("Apex vs mu+lambda at the finish: p = %.3f." % pa)
sh.text(76, 806, msg, 28, INK, bold=True)
reached = [label(n) for n, v in zip(names, vals) if v is not None]
note = ("Only %s reaches 23.0 s in half the seeds within %d generations." % (reached[0], data["generations"])) if len(reached) == 1 else "A difference only counts when p < 0.05. Darwin starts fastest on Game Circuit 1 and finishes worst."
sh.text(76, 840, note, 22, (70, 74, 92))
sh.save(os.path.join(ROOT, "docs", "media", "results.png" if SLUG == "jeu1" else f"results_{SLUG}.png"))
print("ok")
