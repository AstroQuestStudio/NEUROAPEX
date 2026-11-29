"""Dessine « le même calcul, un meilleur tour » (docs/media/budget.png) à partir de benchmarks/budget_jeu1*.json.

    python tools/draw_budget.py
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from budget_stats import mannwhitney  # noqa: E402
from handdraw import BLUE, GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
SLUG = sys.argv[1] if len(sys.argv) > 1 else "jeu1"
TRACK = {"jeu1": "Game Circuit 1", "jeu6": "Game Circuit 6"}[SLUG]
POP = 150  # population par défaut d'Apex
MU_POP = 100  # le meilleur mu+lambda à même élimination sur ces circuits
data = json.load(open(os.path.join(ROOT, "benchmarks", f"budget_{SLUG}.json"), encoding="utf-8"))
budgets = [v / 1e6 for v in data["budgets"]]


def series(name, pop, racing):
    for c in data["configs"]:
        if c["name"] == name and c["population"] == pop and c["racing_cull"] == racing:
            return c["median_best_lap"]


lines = [
    (f"Apex Evolution, {POP} cars, racing elimination", series("Apex Evolution", POP, True), RED, 5.0),
    (f"mu+lambda, {MU_POP} cars, same elimination", series("μ+λ ES", MU_POP, True), BLUE, 3.4),
    ("mu+lambda, 400 cars, old setup", series("μ+λ ES", 400, False), (130, 134, 150), 3.0),
    ("Darwin, 400 cars, old setup", series("Darwin", 400, False), ORANGE, 3.0),
]

W, H = 1600, 960
sh = Sheet(W, H, scale=2, seed=44)
TITLE = "Same compute, faster lap"
sh.highlight(52, 58, sh.text_width(TITLE, 64, True) + 24, 54)
sh.text(60, 32, TITLE, 64, INK, bold=True)
sh.text(64, 122, f"Best lap on {TRACK} after a given amount of simulation work. Higher on the chart = faster lap.", 26, (70, 74, 92))
sh.line((60, 166), (520, 164), RED, 4.5)

px0, py0, px1, py1 = 160, 240, 1040, 800
sh.rect(60, 200, 1000, 660, INK, 3.0, fill=(255, 255, 255), wob=2.4)
allv = [v for _, ys, _, _ in lines for v in ys]
lo, hi = int(min(allv) * 2) / 2 - 0.0, int(max(allv) * 2) / 2 + 0.5
STEP = 0.5 if hi - lo <= 4 else 1.0


def X(m):
    return px0 + (m - 2.0) / 10.0 * (px1 - px0 - 60)


def Y(v):
    return py0 + (v - lo) / (hi - lo) * (py1 - py0 - 70)


for v in [lo + i * STEP for i in range(int((hi - lo) / STEP) + 1)]:
    sh.line((px0 - 6, Y(v)), (px1 - 30, Y(v)), (226, 228, 236), 1.8, 0.4, 1)
    sh.text(px0 - 14, Y(v), f"{v:.1f}", 22, (90, 94, 112), anchor="rm")
for m in budgets:
    sh.line((X(m), py1 - 60), (X(m), py1 - 50), INK, 2.4, 0.3, 1)
    sh.text(X(m), py1 - 44, f"{m:.0f} M", 22, (90, 94, 112), anchor="ma")
sh.text((px0 + px1) / 2 - 30, py1 + 2, "car-ticks of simulation (work)", 22, (110, 114, 130), anchor="ma")
for name, ys, col, w in lines:
    pts = [(X(m), Y(v)) for m, v in zip(budgets, ys)]
    for a, c in zip(pts, pts[1:]):
        sh.line(a, c, col, w, 1.0, 2)
    for x, y in pts:
        sh.ellipse(x, y, 7, 7, INK, 2.4, fill=col)

# légende
ly = 240
for name, ys, col, w in lines:
    sh.line((1100, ly + 14), (1150, ly + 14), col, w, 0.6, 1)
    sh.ellipse(1125, ly + 14, 6, 6, INK, 2.0, fill=col)
    sh.wrap(1166, ly, name, 400, 22, INK, leading=1.12)
    ly += 70

# annotation
apex, old = lines[0][1], lines[2][1]
sh.highlight(1090, 560, 450, 190, (255, 244, 190))
if SLUG == "jeu1":
    sh.text(1104, 566, "Apex at 4 M equals", 26, INK, bold=True)
    sh.text(1104, 598, "the old setup at 12 M:", 26, INK, bold=True)
    sh.text(1104, 632, f"{apex[1]:.2f} s vs {old[3]:.2f} s: a third of the work.", 23, (50, 54, 70))
    ap = next(c for c in data["configs"] if c["name"] == "Apex Evolution" and c["population"] == 150 and c["racing_cull"])
    mu = next(c for c in data["configs"] if c["name"].startswith("μ") and c["population"] == MU_POP and c["racing_cull"])
    p8, p12 = (mannwhitney(ap["per_seed"][k], mu["per_seed"][k])[0] for k in (2, 3))
    sh.wrap(1104, 666, f"Against mu+lambda with the same elimination and population: p = {p8:.4f} at 8 M and {p12:.4f} at 12 M.", 420, 20, (90, 94, 112))
else:
    sh.text(1104, 566, "Harder track: Apex", 26, INK, bold=True)
    sh.text(1104, 598, "wins at every budget", 26, INK, bold=True)
    sh.text(1104, 632, f"{apex[3]:.2f} s vs {old[3]:.2f} s at 12 M.", 23, (50, 54, 70))
    ap = next(c for c in data["configs"] if c["name"] == "Apex Evolution" and c["population"] == 150 and c["racing_cull"])
    mu = next(c for c in data["configs"] if c["name"].startswith("μ") and c["population"] == MU_POP and c["racing_cull"])
    p12 = mannwhitney(ap["per_seed"][3], mu["per_seed"][3])[0]
    sh.wrap(1104, 666, f"Also against mu+lambda given the same elimination (100 cars): p = {p12:.3f} at 12 M.", 420, 20, (90, 94, 112))
sh.text(px0 + 40, 206, "faster", 20, GREEN, bold=True)
sh.text(60, 880, f"Work = sum over ticks of cars still racing. {data['seeds']} judging seeds (1000+), never used for tuning.", 22, (110, 114, 130))
sh.save(os.path.join(ROOT, "docs", "media", "budget.png" if SLUG == "jeu1" else f"budget_{SLUG}.png"))
print("ok")
