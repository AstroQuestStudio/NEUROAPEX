"""Dessine « la même piste, quatre âges de l'évolution » à partir des trajectoires réelles exportées par
`cargo run --release --example export_traces` (benchmarks/traces_jeu1.json).

    python tools/draw_traces.py
"""
import json
import math
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import BLUE, GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
data = json.load(open(os.path.join(ROOT, "benchmarks", "traces_jeu1.json"), encoding="utf-8"))
center = data["center"]  # [x, y, demi-largeur]
gens = data["generations"]

xs = [c[0] for c in center]
ys = [c[1] for c in center]
minx, maxx, miny, maxy = min(xs), max(xs), min(ys), max(ys)

W, H = 1600, 1230
sh = Sheet(W, H, scale=2, seed=21)
TITLE = "Same track, four ages of evolution"
sh.highlight(52, 58, sh.text_width(TITLE, 62, True) + 24, 54)
sh.text(60, 30, TITLE, 62, INK, bold=True)
sh.text(64, 120, "Best 14 drivers of generation 1, 4, 12 and 40. Real trajectories from one run (Game Circuit 1, 400 cars).", 26, (70, 74, 92))
sh.line((60, 164), (560, 162), RED, 4.5)

pw, ph = 740, 480
slots = [(60, 200), (800, 200), (60, 700), (800, 700)]
palette = [RED, ORANGE, (226, 176, 20), GREEN, BLUE, (150, 88, 210)]


def to_panel(px, py, ox, oy):
    s = min((pw - 70) / (maxx - minx), (ph - 110) / (maxy - miny))
    cx = ox + pw / 2 + (px - (minx + maxx) / 2) * s
    cy = oy + ph / 2 + 18 + ((miny + maxy) / 2 - py) * s
    return cx, cy


def polyline_hand(pts, color, width, seed=0, amp=1.6):
    jitter = []
    for i, (x, y) in enumerate(pts):
        jitter.append((x + math.sin(i * 0.31 + seed) * amp, y + math.cos(i * 0.27 + seed * 1.7) * amp))
    sh.d.line([(x * sh.s, y * sh.s) for x, y in jitter], fill=color, width=max(int(width * sh.s), 1), joint="curve")


def track_edges(ox, oy):
    left, right = [], []
    n = len(center)
    for i in range(n):
        x, y, hw = center[i]
        nx, ny = center[(i + 1) % n][0] - center[(i - 1) % n][0], center[(i + 1) % n][1] - center[(i - 1) % n][1]
        ln = math.hypot(nx, ny) or 1.0
        tx, ty = -ny / ln, nx / ln
        left.append(to_panel(x + tx * hw, y + ty * hw, ox, oy))
        right.append(to_panel(x - tx * hw, y - ty * hw, ox, oy))
    return left, right


for (ox, oy), g in zip(slots, gens):
    sh.rect(ox, oy, pw, ph, INK, 3.0, fill=(255, 255, 255), wob=2.4)
    left, right = track_edges(ox, oy)
    # lavis gris de la chaussée (par morceaux pour éviter un polygone auto-intersecté)
    for i in range(len(left) - 1):
        sh.d.polygon([(p[0] * sh.s, p[1] * sh.s) for p in (left[i], left[i + 1], right[i + 1], right[i])], fill=(236, 237, 242))
    polyline_hand(left + [left[0]], INK, 2.4, seed=1)
    polyline_hand(right + [right[0]], INK, 2.4, seed=2)
    # départ
    sx, sy = to_panel(center[0][0], center[0][1], ox, oy)
    sh.text(sx + 6, sy + 26, "start", 20, (90, 94, 112), anchor="mm")
    # trajectoires
    for k, path in enumerate(g["paths"]):
        pts = [to_panel(p[0], p[1], ox, oy) for p in path]
        if len(pts) > 1:
            polyline_hand(pts, palette[k % len(palette)], 2.2 if k else 3.4, seed=k * 3.1, amp=1.2)
    sh.text(ox + 20, oy + 14, f"generation {g['generation']}", 34, INK, bold=True)
    lap = g.get("best_lap")
    sh.text(ox + pw - 20, oy + 18, f"best lap  {lap:.2f} s" if lap else "no lap finished yet", 28, GREEN if lap else RED, bold=True, anchor="ra")

# ligne de l'oracle sur le dernier panneau
if data.get("oracle_path"):
    ox, oy = slots[3]
    pts = [to_panel(p[0], p[1], ox, oy) for p in data["oracle_path"]]
    for i in range(0, len(pts) - 6, 12):
        sh.line(pts[i], pts[i + 5], INK, 2.2, 0.4, 1)
    sh.text(ox + 24, oy + ph - 44, "- - -  analytic reference pilot", 22, INK)

sh.text(60, 1190, "Colours = the 14 fittest drivers of that generation. Data: benchmarks/traces_jeu1.json", 22, (110, 114, 130))
sh.save(os.path.join(ROOT, "docs", "media", "evolution_traces.png"))
print("ok")
