"""Dessine le schéma d'Apex Evolution (docs/media/apex_evolution.png), à la main, sur fond blanc.

    python tools/draw_apex.py [parts_finales_en_pourcent ...]

Sans argument, la barre du bas montre les parts initiales ; avec 5 nombres, elle montre aussi les parts
mesurées en fin d'évolution (voir `strategy_protocol`).
"""
import math
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import BLUE, GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

PURPLE = (150, 88, 210)
SKY = (70, 130, 220)
COLS = [ORANGE, (226, 176, 20), GREEN, PURPLE, SKY]
NAMES = ["LOCAL", "MIRROR", "CROSS", "GENES", "DRIFT"]
CAPS = [
    "Mutate an elite. Each driver carries its own step size.",
    "Pairs of opposite moves around the elite centre.",
    "Swap whole neurons between two elites.",
    "Rare, strong changes to 8 % of the weights.",
    "Keep going where the elite centre was heading.",
]
START = [34, 20, 20, 10, 16]
final = [float(v) for v in sys.argv[1:6]] if len(sys.argv) >= 6 else None

W, H = 1600, 1060
sh = Sheet(W, H, scale=2, seed=5)

sh.highlight(52, 58, 590, 54)
sh.text(60, 34, "Apex Evolution", 74, INK, bold=True)
sh.text(64, 130, "One optimiser, five operators. Their shares tune themselves.", 30, (70, 74, 92))
sh.line((60, 176), (520, 174), RED, 4.5)

# colonne de gauche : le cycle
def box(x, y, w, h, title, body, col):
    sh.rect(x, y, w, h, INK, 3.2, fill=(255, 255, 255), wob=2.4)
    sh.highlight(x + 14, y + 12, sh.text_width(title, 27, True) + 10, 32, (255, 238, 150))
    sh.text(x + 18, y + 10, title, 27, INK, bold=True)
    sh.wrap(x + 18, y + 52, body, w - 36, 22, (50, 54, 70), leading=1.2)

box(60, 215, 380, 175, "1  POPULATION", "150 cars race the same track from the same start, all at once.", BLUE)
# petites voitures
for i in range(8):
    cx = 96 + (i % 4) * 90
    cy = 328 + (i // 4) * 36
    sh.car(cx, cy, 0.0, 0.62, COLS[i % 5])
sh.arrow((250, 396), (250, 432), INK)
box(60, 436, 380, 150, "2  RANK", "A car that finishes a lap beats any car that does not. Then the fastest lap wins.", GREEN)
sh.arrow((250, 594), (250, 630), INK)
box(60, 634, 380, 150, "3  ELITE", "The best 1/16 are kept untouched, so a generation can never be worse than the last.", ORANGE)

# opérateurs
sh.text(520, 205, "4  FIVE WAYS TO MAKE THE NEXT GENERATION", 28, INK, bold=True)
ow, og = 190, 16
for i in range(5):
    x = 520 + i * (ow + og)
    y = 248
    sh.rect(x, y, ow, 300, INK, 3.0, fill=(255, 255, 255), wob=2.2)
    sh.ellipse(x + 26, y + 30, 14, 14, INK, 2.6, fill=COLS[i])
    sh.text(x + 48, y + 14, NAMES[i], 24, INK, bold=True)
    sh.wrap(x + 14, y + 54, CAPS[i], ow - 28, 20, (60, 64, 80), leading=1.18)
    cx, cy = x + ow / 2, y + 232
    if i == 0:
        sh.ellipse(cx, cy, 8, 8, INK, 2.4, fill=COLS[i])
        for a in range(7):
            ang = a * 0.9 + 0.3
            r = 26 + 10 * ((a * 7) % 3)
            sh.arrow((cx + math.cos(ang) * 12, cy + math.sin(ang) * 12), (cx + math.cos(ang) * r, cy + math.sin(ang) * r), COLS[i], 2.2)
    elif i == 1:
        sh.ellipse(cx, cy, 7, 7, INK, 2.4, fill=COLS[i])
        sh.line((cx - 52, cy - 26), (cx + 52, cy + 26), (190, 194, 206), 2.2, 0.6, 1)
        sh.ellipse(cx - 52, cy - 26, 8, 8, INK, 2.4, fill=COLS[i])
        sh.ellipse(cx + 52, cy + 26, 8, 8, INK, 2.4, fill=COLS[i])
    elif i == 2:
        for k, (sx, col) in enumerate([(cx - 52, ORANGE), (cx, BLUE), (cx + 52, None)]):
            for j in range(5):
                c = col if col else (ORANGE if j in (0, 3) else BLUE)
                sh.rect(sx - 9, cy - 48 + j * 20, 18, 16, INK, 2.0, fill=c, wob=0.8)
    elif i == 3:
        for j in range(12):
            sh.rect(cx - 66 + j * 11, cy - 8, 10, 18, INK, 1.8, fill=(RED if j in (3, 9) else (240, 240, 244)), wob=0.5)
        sh.text(cx, cy + 36, "8 %", 22, RED, bold=True, anchor="mm")
    else:
        sh.ellipse(cx - 40, cy + 18, 7, 7, INK, 2.2, fill=(220, 224, 236))
        sh.ellipse(cx, cy, 8, 8, INK, 2.4, fill=COLS[i])
        sh.arrow((cx + 12, cy - 4), (cx + 62, cy - 28), COLS[i], 2.6)
        sh.star(cx + 70, cy - 34, 10, COLS[i])
sh.arrow((250, 770), (250, 800), INK) if False else None
sh.arrow((446, 700), (512, 520), INK, 3.0)

# barre de parts
by = 620
sh.text(520, by - 6, "Share of each operator among the children", 24, (70, 74, 92))

def share_bar(y, vals, label):
    x, wtot = 520, 1000
    tot = sum(vals)
    cur = x
    for i, v in enumerate(vals):
        w = wtot * v / tot
        sh.rect(cur, y, w, 44, INK, 2.4, fill=COLS[i], wob=1.2)
        if w > 52:
            sh.text(cur + w / 2, y + 22, f"{v:.0f} %", 22, (255, 255, 255) if i != 1 else INK, bold=True, anchor="mm")
        cur += w
    sh.text(x, y + 52, label, 21, (90, 94, 112))

share_bar(by + 32, START, "at the start")
if final:
    share_bar(by + 120, final, "after 60 generations on Game Circuit 1 (measured, mean of 10 seeds)")
    sh.arrow((1560, by + 54), (1560, by + 130), INK, 2.6)

# crédit + boucle
sh.highlight(520, 880, 1000, 62, (232, 240, 255))
sh.text(534, 886, "Every generation, count whose children reached the elite.", 26, INK)
sh.text(534, 914, "Move shares toward the winners. Never below 4 %, so no operator is switched off.", 22, (70, 74, 92))
sh.arrow((520, 960), (250, 1010), INK, 3.0) if False else None
sh.line((60, 988), (1540, 986), (210, 214, 224), 2.5, 1.0, 1)
sh.text(60, 1000, "Then the new population races, and the loop starts again.  Same code runs the game and the benchmark.", 24, (90, 94, 112))
sh.save(os.path.join(os.path.dirname(__file__), "..", "docs", "media", "apex_evolution.png"))
print("ok")
