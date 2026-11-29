"""Dessine « What did NOT work » (docs/media/pro/honest_limits.png) : les résultats négatifs mesurés.

    python tools/draw_limits.py

Sources de chaque chiffre :
  0 / 34        docs/SCIENCE.md (« 0 of 34 for every seed of every method »), benchmarks/generalization.json ; 34 = circuits réels existant alors.
  p = 0.246     benchmarks/fresh5000/jeu1_100seeds.json (100 graines neuves, Apex 150 contre mu+lambda 100 à 12 M).
  6 of 7        docs/NIGHT_REPORT.md §1b : sept pistes de réglage essayées en une nuit, une seule adoptée (élites 1/16), six abandonnées.
  1 in 30       README.md et docs/NIGHT_REPORT.md §1c : circuit du jeu 5, 1 graine sur 30 sans tour au jugement (3 sur 30 avant la correction).
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import BLUE, GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
GREY = (90, 94, 112)
BODY = (50, 54, 70)
W, H = 1600, 1060
sh = Sheet(W, H, scale=2, seed=77)

TITLE = "What did NOT work"
sh.highlight(52, 58, sh.text_width(TITLE, 70, True) + 24, 58, (255, 206, 196))
sh.text(60, 30, TITLE, 70, INK, bold=True)
sh.text(64, 128, "Measured negative results. They are in the repository on purpose: a claim nobody can break is not a result.", 26, (70, 74, 92))
sh.line((60, 174), (520, 172), RED, 4.5)


def card(x, y, w, h, big, big_col, title, body):
    sh.rect(x, y, w, h, INK, 3.2, fill=(255, 255, 255), wob=2.6)
    sh.text(x + 28, y + 12, big, 82, big_col, bold=True)
    sh.highlight(x + 26, y + 118, sh.text_width(title, 28, True) + 14, 36, (255, 238, 150))
    sh.text(x + 32, y + 114, title, 28, INK, bold=True)
    sh.wrap(x + 28, y + 164, body, w - 56, 24, BODY, leading=1.22)


cw, chh = 720, 340
x1, x2, y1, y2 = 60, 820, 214, 592

# 1 : 0 / 34
card(x1, y1, cw, chh, "0 / 34", RED, "Real circuits finished, never seen in training",
     "A driver trained on the game's made-up circuits completed none of the 34 real circuits that existed then. Every seed, every method. Each real circuit has to be trained on.")
for i in range(34):
    cx = x1 + 40 + (i % 17) * 40
    cy = y1 + 280 + (i // 17) * 36
    sh.ellipse(cx, cy, 12, 12, INK, 2.2, fill=(255, 255, 255))
    sh.line((cx - 6, cy - 6), (cx + 6, cy + 6), RED, 2.4, 0.3, 1)
    sh.line((cx + 6, cy - 6), (cx - 6, cy + 6), RED, 2.4, 0.3, 1)

# 2 : p = 0.246
card(x2, y1, cw, chh, "p = 0.246", ORANGE, "The edge over mu+lambda at 12 M is not significant",
     "100 fresh seeds, same budget. Apex 150 reaches the same ceiling as mu+lambda 100; it just gets there sooner. Above 0.05 means: we cannot tell them apart.")
bx, by = x2 + 40, y1 + 296
sh.line((bx, by), (bx + 640, by), (220, 224, 234), 2.0, 0.3, 1)
for (a, b, col, dy) in [(150, 470, RED, -14), (190, 520, BLUE, 12)]:
    sh.line((bx + a, by + dy), (bx + b, by + dy), col, 4.0, 0.6, 1)
    sh.line((bx + a, by + dy - 8), (bx + a, by + dy + 8), col, 3.0, 0.3, 1)
    sh.line((bx + b, by + dy - 8), (bx + b, by + dy + 8), col, 3.0, 0.3, 1)
sh.ellipse(bx + 310, by - 14, 7, 7, INK, 2.2, fill=RED)
sh.ellipse(bx + 355, by + 12, 7, 7, INK, 2.2, fill=BLUE)
sh.text(bx + 560, by - 40, "?", 54, ORANGE, bold=True, anchor="ma")

# 3 : 6 of 7
card(x1, y2, cw, chh, "6 of 7", ORANGE, "Tuning ideas dropped after one night",
     "No gain, or a gain on one set of seeds that vanished on a second set. Only one idea (a smaller elite share) survived and was judged once on fresh seeds.")
for i in range(7):
    cx = x1 + 52 + i * 60
    cy = y2 + 292
    kept = i == 5
    sh.rect(cx - 20, cy - 20, 40, 40, INK, 2.4, fill=(255, 255, 255), wob=0.8)
    if kept:
        sh.check(cx - 13, cy - 14, 28, GREEN)
    else:
        sh.line((cx - 12, cy - 12), (cx + 12, cy + 12), RED, 3.2, 0.4, 1)
        sh.line((cx + 12, cy - 12), (cx - 12, cy + 12), RED, 3.2, 0.4, 1)
sh.text(x1 + 490, y2 + 262, "dropped", 22, RED, bold=True)
sh.text(x1 + 490, y2 + 298, "kept", 22, GREEN, bold=True)

# 4 : 1 in 30
card(x2, y2, cw, chh, "1 in 30", RED, "Seeds that never finish a first lap",
     "On some circuits one run in about thirty still fails to complete a lap (it was 3 in 30 before a fix). The medians hide it, so we count it.")
for i in range(30):
    cx = x2 + 60 + (i % 15) * 42
    cy = y2 + 282 + (i // 15) * 34
    col = RED if i == 22 else (176, 180, 194)
    sh.ellipse(cx, cy, 12, 12, INK, 2.2, fill=col)
sh.text(x2 + 60 + 7 * 42 + 62, y2 + 286, "no lap", 20, RED, bold=True, anchor="la") if False else None

# pied
sh.highlight(60, 962, 1480, 52, (226, 238, 255))
sh.text(76, 968, "Also: throughput measured on one laptop; the game's physics are simplified, so none of this is a claim about real Formula 1.", 24, INK)
sh.text(60, 1026, "Sources: docs/SCIENCE.md, docs/NIGHT_REPORT.md, benchmarks/fresh5000/jeu1_100seeds.json", 20, (110, 114, 130))
os.makedirs(os.path.join(ROOT, "docs", "media", "pro"), exist_ok=True)
sh.save(os.path.join(ROOT, "docs", "media", "pro", "honest_limits.png"))
print("ok")
