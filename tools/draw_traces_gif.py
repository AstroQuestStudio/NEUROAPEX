"""GIF dessiné à la main : une voiture parcourt la meilleure trajectoire de la génération 1, 4, 12 puis 40.
Les traits « bouillonnent » d'une image à l'autre (graine du tremblement différente), comme un dessin animé.
Données réelles : benchmarks/traces_jeu1.json.

    python tools/draw_traces_gif.py
"""
import json
import math
import os
import sys

from PIL import Image

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import BLUE, GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
data = json.load(open(os.path.join(ROOT, "benchmarks", "traces_jeu1.json"), encoding="utf-8"))
center, gens = data["center"], data["generations"]
xs, ys = [c[0] for c in center], [c[1] for c in center]
minx, maxx, miny, maxy = min(xs), max(xs), min(ys), max(ys)
W, H = 800, 580
palette = [RED, ORANGE, (226, 176, 20), GREEN, BLUE, (150, 88, 210)]


def to_xy(px, py):
    s = min((W - 90) / (maxx - minx), (H - 190) / (maxy - miny))
    return W / 2 + (px - (minx + maxx) / 2) * s, H / 2 + 36 + ((miny + maxy) / 2 - py) * s


def frame(g, progress, boil):
    sh = Sheet(W, H, scale=2, seed=100 + boil)
    n = len(center)
    left, right = [], []
    for i in range(n):
        x, y, hw = center[i]
        nx, ny = center[(i + 1) % n][0] - center[(i - 1) % n][0], center[(i + 1) % n][1] - center[(i - 1) % n][1]
        ln = math.hypot(nx, ny) or 1.0
        tx, ty = -ny / ln, nx / ln
        left.append(to_xy(x + tx * hw, y + ty * hw))
        right.append(to_xy(x - tx * hw, y - ty * hw))
    for i in range(n - 1):
        sh.d.polygon([(p[0] * 2, p[1] * 2) for p in (left[i], left[i + 1], right[i + 1], right[i])], fill=(236, 237, 242))
    for edge, sd in ((left, 0.4), (right, 1.3)):
        pts = [(x + math.sin(i * 0.31 + boil * 1.3 + sd) * 1.5, y + math.cos(i * 0.27 + boil * 0.9 + sd) * 1.5) for i, (x, y) in enumerate(edge + [edge[0]])]
        sh.d.line([(x * 2, y * 2) for x, y in pts], fill=INK, width=5, joint="curve")
    # trajectoires faibles + la meilleure en gras jusqu'à la voiture
    for k, path in enumerate(g["paths"][1:7], start=1):
        pts = [to_xy(p[0], p[1]) for p in path]
        pts = [(x + math.sin(i * 0.4 + boil + k) * 1.0, y + math.cos(i * 0.35 + boil + k) * 1.0) for i, (x, y) in enumerate(pts)]
        if len(pts) > 1:
            sh.d.line([(x * 2, y * 2) for x, y in pts], fill=(*palette[k % 6], ), width=3, joint="curve")
    best = [to_xy(p[0], p[1]) for p in g["paths"][0]]
    upto = max(2, int(len(best) * progress))
    pts = [(x + math.sin(i * 0.4 + boil) * 1.0, y + math.cos(i * 0.35 + boil) * 1.0) for i, (x, y) in enumerate(best[:upto])]
    sh.d.line([(x * 2, y * 2) for x, y in pts], fill=RED, width=7, joint="curve")
    (x1, y1), (x0, y0) = best[upto - 1], best[max(upto - 4, 0)]
    sh.car(x1, y1, math.atan2(y1 - y0, x1 - x0), 1.05, RED)
    sh.text(24, 14, f"generation {g['generation']}", 40, INK, bold=True)
    lap = g.get("best_lap")
    sh.text(W - 24, 20, f"best lap  {lap:.2f} s" if lap else "", 30, GREEN, bold=True, anchor="ra")
    sh.text(24, H - 44, "NEUROAPEX  ·  400 cars  ·  Apex Evolution", 22, (110, 114, 130))
    return sh.save("local/_f.png") if False else sh.img.resize((W, H), Image.LANCZOS)


frames = []
boil = 0
for g in gens:
    for t in range(14):
        frames.append(frame(g, (t + 1) / 14, boil % 3))
        boil += 1
    for _ in range(3):  # petite pause sur la voiture arrivée
        frames.append(frame(g, 1.0, boil % 3))
        boil += 1
frames = [f.quantize(colors=32, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE) for f in frames]
out = os.path.join(ROOT, "docs", "media", "linkedin", "evolution.gif")
frames[0].save(out, save_all=True, append_images=frames[1:], duration=85, loop=0, optimize=True)
print("ok", os.path.getsize(out) // 1024, "Ko", len(frames), "images")
