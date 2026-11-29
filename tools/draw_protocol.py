"""Dessine l'image du protocole d'évaluation (docs/media/protocol.png), à la main, sur fond blanc.

    python tools/draw_protocol.py
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import BLUE, GREEN, HIGHLIGHT, INK, ORANGE, RED, Sheet  # noqa: E402

W, H = 1600, 1060
sh = Sheet(W, H, scale=2, seed=11)

# --- titre -----------------------------------------------------------------------------------------
sh.highlight(52, 60, 640, 54)
sh.text(60, 36, "The Apex Protocol", 74, INK, bold=True)
sh.text(64, 132, "How to prove an AI driver is better, and not just lucky.", 30, (70, 74, 92))
sh.line((60, 178), (520, 176), RED, 4.5)

steps = [
    ("1", "FREEZE THE EXAM", BLUE,
     "39 circuits split by a hash of their name: 25 train, 7 validation, 7 test. Test tracks are never touched while tuning."),
    ("2", "EQUAL BUDGET", GREEN,
     "Methods are compared at the same simulated work (car-ticks), not wall-clock. A car that never finishes counts as the worst result."),
    ("3", "TEN SEEDS", ORANGE,
     "Every method runs 10 independent seeds, with tuning seeds kept apart from judging seeds. One lucky run proves nothing."),
    ("4", "HONEST STATS", RED,
     "Median, bootstrap 95 % interval, Mann-Whitney test. If p is above 0.05 we write \"can't tell\" instead of picking a winner."),
    ("5", "A REFEREE", BLUE,
     "An analytical pilot (minimum-curvature line, grip-limit speed profile) gives every track a reference lap. Score: gap to it."),
    ("6", "UNSEEN TRACKS", GREEN,
     "A driver must finish laps on circuits it never trained on. Generalisation, or it doesn't count."),
    ("7", "REPLAYABLE", ORANGE,
     "A state hash is identical on 1 or 6 threads: same seed, same race, bit for bit. Anyone can re-run it."),
]

cw, ch, gx = 340, 320, 50
xs = [60 + i * (cw + gx) for i in range(4)]
rows = [210, 600]
pos = []
for i, (num, title, col, body) in enumerate(steps):
    x = xs[i % 4]
    y = rows[i // 4]
    pos.append((x, y))
    sh.rect(x, y, cw, ch, INK, 3.2, fill=(255, 255, 255), wob=2.6)
    # pastille numérotée
    sh.ellipse(x + 38, y + 40, 24, 24, INK, 3.0, fill=col)
    sh.text(x + 38, y + 38, num, 32, (255, 255, 255), bold=True, anchor="mm")
    sh.highlight(x + 74, y + 22, sh.text_width(title, 31, True) + 12, 36, (255, 238, 150))
    sh.text(x + 80, y + 18, title, 31, INK, bold=True)
    sh.wrap(x + 22, y + 82, body, cw - 44, 23, (50, 54, 70), leading=1.22)

# doodles dans les cartes
# 1 : la banque gelée 25 / 7 / 7, test verrouillé
x1, y1 = pos[0]
bx, by_, bw = x1 + 28, y1 + 226, 284
tot = 39.0
cur = bx
for n, label, col in [(25, "train 25", (200, 224, 255)), (7, "val 7", (255, 236, 170)), (7, "test 7", (255, 200, 190))]:
    w = bw * n / tot
    sh.rect(cur, by_, w, 38, INK, 2.4, fill=col, wob=1.0)
    sh.text(cur + w / 2, by_ + 19, label, 17 if n > 10 else 13, INK, anchor="mm")
    cur += w
sh.text(bx + bw - 24, by_ + 48, "locked", 18, RED, bold=True, anchor="ma")
# 2 : deux piles égales
x2, y2 = pos[1]
for k, (px, col, lab) in enumerate([(x2 + 70, BLUE, "A"), (x2 + 190, ORANGE, "B")]):
    for j in range(3):
        sh.rect(px, y2 + 272 - j * 22, 60, 18, INK, 2.2, fill=col, wob=0.8)
    sh.text(px + 30, y2 + 294, lab, 22, INK, bold=True, anchor="ma")
sh.text(x2 + 160, y2 + 256, "=", 44, GREEN, bold=True, anchor="mm")
# 3 : dés
x3, y3 = pos[2]
sh.die(x3 + 248, y3 + 232, 5, 36)
sh.die(x3 + 196, y3 + 246, 3, 30)
sh.die(x3 + 144, y3 + 236, 6, 32)
# 4 : deux intervalles de confiance qui se chevauchent -> « can't tell »
x4, y4 = pos[3]
for k, (lo, hi, md, col) in enumerate([(70, 190, 130, BLUE), (150, 270, 210, ORANGE)]):
    yy = y4 + 230 + k * 36
    sh.line((x4 + lo, yy), (x4 + hi, yy), col, 4.0, 0.6, 1)
    sh.line((x4 + lo, yy - 9), (x4 + lo, yy + 9), col, 4.0, 0.4, 1)
    sh.line((x4 + hi, yy - 9), (x4 + hi, yy + 9), col, 4.0, 0.4, 1)
    sh.ellipse(x4 + md, yy, 6, 6, INK, 2.0, fill=col)
sh.line((x4 + 150, y4 + 214), (x4 + 150, y4 + 300), (190, 194, 206), 2.0, 0.5, 1)
sh.line((x4 + 190, y4 + 214), (x4 + 190, y4 + 300), (190, 194, 206), 2.0, 0.5, 1)
sh.text(x4 + 292, y4 + 256, "?", 46, RED, bold=True, anchor="mm")
# 5 : référence
x5, y5 = pos[4]
sh.star(x5 + 296, y5 + 270, 18, ORANGE)
sh.car(x5 + 200, y5 + 266, -0.15, 1.2, BLUE)
# 6 : voiture + inconnue
x6, y6 = pos[5]
sh.car(x6 + 150, y6 + 262, 0.1, 1.2, GREEN)
sh.text(x6 + 276, y6 + 244, "?", 54, RED, bold=True, anchor="mm")
# 7 : empreintes réelles (1 thread / 6 threads), mesurées par examples/hash_demo
x7, y7 = pos[6]
sh.text(x7 + 22, y7 + 200, "1 thread", 19, (90, 94, 112))
sh.text(x7 + 22, y7 + 220, "024cf669be4d37bf", 24, INK, bold=True)
sh.text(x7 + 22, y7 + 254, "6 threads", 19, (90, 94, 112))
sh.text(x7 + 22, y7 + 274, "024cf669be4d37bf", 24, INK, bold=True)
sh.text(x7 + 306, y7 + 240, "=", 44, GREEN, bold=True, anchor="mm")

# flèches
for i in range(3):
    (xa, ya), (xb, yb) = pos[i], pos[i + 1]
    sh.arrow((xa + cw + 4, ya + ch // 2), (xb - 6, yb + ch // 2), INK, 3.2)
xa, ya = pos[3]
xb, yb = pos[4]
sh.arrow((xa + cw // 2, ya + ch + 6), (xa + cw // 2 - 20, yb - 8), INK, 3.2)
for i in (4, 5):
    (xa, ya), (xb, yb) = pos[i], pos[i + 1]
    sh.arrow((xa + cw + 4, ya + ch // 2), (xb - 6, yb + ch // 2), INK, 3.2)

# carte finale : tout tient en une commande
fx, fy = xs[3], rows[1]
sh.car(fx + 170, fy + 60, 0.0, 1.5, RED)
sh.wrap(fx + 10, fy + 120, "Everything above is one command. Nothing is done by hand.", cw - 20, 25, INK, bold=False)
sh.highlight(fx - 2, fy + 214, cw + 4, 76, (232, 240, 255))
sh.text(fx + 8, fy + 222, "cargo run --release", 23, BLUE)
sh.text(fx + 8, fy + 250, "--example strategy_protocol", 23, BLUE)

sh.text(60, 972, "Built into NEUROAPEX, a Rust + wgpu neuroevolution racing game. MIT licence, one repository.", 25, (90, 94, 112))
sh.line((60, 1012), (1540, 1008), (210, 214, 224), 2.5, 1.0, 1)
sh.save(os.path.join(os.path.dirname(__file__), "..", "docs", "media", "protocol.png"))
print("ok")
