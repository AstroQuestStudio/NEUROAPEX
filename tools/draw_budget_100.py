"""Dessine « le même calcul, un meilleur tour » à partir du rejugement à 100 graines neuves du circuit 1
(benchmarks/fresh5000/jeu1_100seeds.json) : docs/media/budget.png et docs/media/pro/budget_100seeds.png.

    python tools/draw_budget_100.py

Les médianes sont celles du fichier ; les bandes sont les quartiles 25-75 % des 100 graines ; les valeurs p sont
recalculées ici (Mann-Whitney bilatéral, tools/budget_stats.py), Apex 150 contre mu+lambda 100.
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from budget_stats import mannwhitney  # noqa: E402
from handdraw import BLUE, GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
data = json.load(open(os.path.join(ROOT, "benchmarks", "fresh5000", "jeu1_100seeds.json"), encoding="utf-8"))
budgets = [v / 1e6 for v in data["budgets"]]
GREY = (130, 134, 150)


def cfg(apex, pop):
    for c in data["configs"]:
        if (c["name"] == "Apex Evolution") == apex and c["population"] == pop and c["racing_cull"]:
            return c


def quart(vals, q):
    s = sorted(vals)
    k = (len(s) - 1) * q
    lo = int(k)
    return s[lo] + (s[min(lo + 1, len(s) - 1)] - s[lo]) * (k - lo)


ap150, mu100, mu150 = cfg(True, 150), cfg(False, 100), cfg(False, 150)
lines = [
    ("Apex Evolution, 150 cars", ap150, RED, 5.0),
    ("mu+lambda, 100 cars", mu100, BLUE, 3.6),
    ("mu+lambda, 150 cars", mu150, GREY, 3.2),
]
pvals = [mannwhitney(ap150["per_seed"][k], mu100["per_seed"][k])[0] for k in range(4)]


def fmt_p(p):
    return "< 0.0005" if p < 0.0005 else f"{p:.3f}"


W, H = 1600, 1000
sh = Sheet(W, H, scale=2, seed=46)
TITLE = "Same compute, faster lap"
sh.highlight(52, 58, sh.text_width(TITLE, 64, True) + 24, 54)
sh.text(60, 32, TITLE, 64, INK, bold=True)
sh.text(64, 122, f"Median best lap on Game Circuit 1, {data['seeds']} fresh seeds, after a given amount of simulation work. Higher = faster.", 25, (70, 74, 92))
sh.line((60, 166), (520, 164), RED, 4.5)

px0, py0, px1, py1 = 160, 250, 1040, 800
sh.rect(60, 200, 1000, 700, INK, 3.0, fill=(255, 255, 255), wob=2.4)
LO, HI, STEP = 22.0, 24.0, 0.5


def X(m):
    return px0 + (m - 2.0) / 10.0 * (px1 - px0 - 60)


def Y(v):
    return py0 + (min(max(v, LO), HI) - LO) / (HI - LO) * (py1 - py0 - 70)


for i in range(int((HI - LO) / STEP) + 1):
    v = LO + i * STEP
    sh.line((px0 - 6, Y(v)), (px1 - 30, Y(v)), (226, 228, 236), 1.8, 0.4, 1)
    sh.text(px0 - 14, Y(v), f"{v:.1f}", 22, (90, 94, 112), anchor="rm")
sh.text(86, 214, "lap (s)", 20, (110, 114, 130))
for m in budgets:
    sh.line((X(m), py1 - 60), (X(m), py1 - 50), INK, 2.4, 0.3, 1)
    sh.text(X(m), py1 - 44, f"{m:.0f} M", 22, (90, 94, 112), anchor="ma")
sh.text((px0 + px1) / 2 - 30, py1 - 12, "car-ticks of simulation (work)", 22, (110, 114, 130), anchor="ma")

# bandes interquartiles (légères), puis courbes
off = {0: -9, 1: 0, 2: 9}
for k, (name, c, col, w) in enumerate(lines):
    for m, vals in zip(budgets, c["per_seed"]):
        x = X(m) + off[k]
        sh.line((x, Y(quart(vals, 0.25))), (x, Y(quart(vals, 0.75))), (*[min(255, int(ch * 0.45 + 140)) for ch in col],), 5.0, 0.3, 1)
for name, c, col, w in lines:
    pts = [(X(m), Y(v)) for m, v in zip(budgets, c["median_best_lap"])]
    for a, b in zip(pts, pts[1:]):
        sh.line(a, b, col, w, 1.0, 2)
    for x, y in pts:
        sh.ellipse(x, y, 7, 7, INK, 2.4, fill=col)

# rangée des valeurs p, sous le graphique
sh.text(70, 835, "p, Apex 150 vs mu+lambda 100:", 20, (90, 94, 112))
for m, p in zip(budgets, pvals):
    sh.text(X(m), 862, fmt_p(p), 24, GREEN if p < 0.05 else ORANGE, bold=True, anchor="ma")

# légende
ly = 240
for name, c, col, w in lines:
    sh.line((1100, ly + 14), (1150, ly + 14), col, w, 0.6, 1)
    sh.ellipse(1125, ly + 14, 6, 6, INK, 2.0, fill=col)
    sh.text(1166, ly, name, 23, INK)
    sh.text(1166, ly + 28, "median (dot), middle half of seeds (bar)" if name.startswith("Apex") else "", 17, (110, 114, 130))
    ly += 66

# annotations
ap = ap150["median_best_lap"]
m1, m2 = mu100["median_best_lap"], mu150["median_best_lap"]
sh.highlight(1090, 470, 460, 205, (255, 244, 190))
sh.text(1104, 478, "At 12 M the gap is not", 25, INK, bold=True)
sh.text(1104, 508, f"significant (p = {pvals[3]:.3f}):", 25, INK, bold=True)
sh.wrap(1104, 542, "same ceiling, Apex just gets there sooner.", 430, 23, (50, 54, 70))
sh.text(1104, 604, f"12 M: {ap[3]:.2f} s vs {m1[3]:.2f} s (mu+lambda 100)", 20, (90, 94, 112))
sh.text(1104, 632, f"Still ahead at 8 M: p = {pvals[2]:.3f}", 20, (90, 94, 112))
sh.highlight(1090, 700, 460, 150, (226, 238, 255))
sh.text(1104, 708, "Sooner, by the numbers", 24, INK, bold=True)
sh.wrap(1104, 740, f"Apex 150 at 8 M ({ap[2]:.2f} s) is within 0.01 s of mu+lambda 100 at 12 M ({m1[3]:.2f} s): 1.5x less work. "
        f"Apex at 4 M ({ap[1]:.2f} s) is within 0.02 s of mu+lambda 150 at 8 M ({m2[2]:.2f} s): half the work.", 430, 19, (50, 54, 70), leading=1.16)
sh.text(px0 + 40, 206, "faster", 20, GREEN, bold=True)
sh.text(60, 920, "Work = sum over ticks of cars still racing. 100 fresh seeds (never used for tuning), same racing elimination for every setup.", 21, (110, 114, 130))
sh.text(60, 950, "Test: Mann-Whitney, two-sided. Green = significant at 0.05, orange = cannot tell.", 21, (110, 114, 130))
img = sh.save(os.path.join(ROOT, "docs", "media", "budget.png"))
os.makedirs(os.path.join(ROOT, "docs", "media", "pro"), exist_ok=True)
img.save(os.path.join(ROOT, "docs", "media", "pro", "budget_100seeds.png"), optimize=True)
print("ok", [fmt_p(p) for p in pvals])
