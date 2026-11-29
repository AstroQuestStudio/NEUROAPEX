"""Dessine l'architecture de NEUROAPEX, à la main, sur fond blanc : un tick de simulation puis la boucle de génération
(docs/media/pro/architecture.png).

    python tools/draw_architecture.py

Aucun chiffre mesuré ici : tailles et fractions viennent du code (src/sim.rs, src/observe.rs, src/brain.rs).
"""
import math
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import BLUE, GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
PURPLE = (150, 88, 210)
SKY = (70, 130, 220)
GOLD = (226, 176, 20)
OPCOL = [ORANGE, GOLD, GREEN, PURPLE, SKY]
GREY = (90, 94, 112)
BODY = (50, 54, 70)

W, H = 1600, 1230
sh = Sheet(W, H, scale=2, seed=21)

sh.highlight(52, 58, 640, 54)
sh.text(60, 32, "Inside NEUROAPEX", 66, INK, bold=True)
sh.text(64, 124, "One tick of the simulation, then one generation of evolution.", 28, (70, 74, 92))
sh.line((60, 170), (520, 168), RED, 4.5)


def card(x, y, w, h, num, title, col, body, body_size=21):
    sh.rect(x, y, w, h, INK, 3.2, fill=(255, 255, 255), wob=2.4)
    sh.ellipse(x + 34, y + 36, 21, 21, INK, 2.8, fill=col)
    sh.text(x + 34, y + 34, str(num), 27, (255, 255, 255), bold=True, anchor="mm")
    sh.highlight(x + 66, y + 20, sh.text_width(title, 27, True) + 12, 32, (255, 238, 150))
    sh.text(x + 72, y + 16, title, 27, INK, bold=True)
    sh.wrap(x + 20, y + 74, body, w - 40, body_size, BODY, leading=1.2)


# ======================================================================================================
# A. un tick
# ======================================================================================================
sh.text(60, 196, "ONE TICK", 30, INK, bold=True)
sh.text(210, 202, "for every car, 30 or 60 times per second", 22, GREY)

cw, gap, cy0, ch = 262, 42, 240, 400
cx = [60 + i * (cw + gap) for i in range(5)]
card(cx[0], cy0, cw, ch, 1, "TRACK", BLUE, "The road is a distance field: for any point, how far is the nearest wall?")
card(cx[1], cy0, cw, ch, 2, "SENSE", GREEN, "9 rays over 180 degrees, plus speed, slip, grip and the curve ahead: 24 numbers.")
card(cx[2], cy0, cw, ch, 3, "BRAIN", ORANGE, "A small network turns 24 numbers into 3: steer, throttle, boost.")
card(cx[3], cy0, cw, ch, 4, "PHYSICS", RED, "Braking and cornering share one grip budget. Six vehicle classes.")
card(cx[4], cy0, cw, ch, 5, "STATE", PURPLE, "New position, speed and heading. Laps are timed below the tick.")
for i in range(4):
    sh.arrow((cx[i] + cw + 6, cy0 + 200), (cx[i + 1] - 6, cy0 + 200), INK, 3.0)

# --- 1 : piste + distance
x0, y0 = cx[0], cy0
road = [(x0 + 30, y0 + 360), (x0 + 60, y0 + 270), (x0 + 130, y0 + 230), (x0 + 200, y0 + 260), (x0 + 235, y0 + 345)]
for off, col, w in ((-26, INK, 3.4), (26, INK, 3.4)):
    pts = []
    for (px, py) in road:
        pts.append((px + off * 0.5, py + off))
    sh.poly(pts, col, w, closed=False, wob=0.7)
sh.poly(road, (200, 204, 216), 2.0, closed=False, wob=0.5)
sh.ellipse(x0 + 131, y0 + 262, 40, 40, BLUE, 2.2)
sh.ellipse(x0 + 131, y0 + 262, 6, 6, INK, 2.0, fill=BLUE)
sh.arrow((x0 + 131, y0 + 262), (x0 + 108, y0 + 232), BLUE, 2.4)
sh.text(x0 + 152, y0 + 300, "d", 26, BLUE, bold=True)

# --- 2 : voiture et rayons
x0 = cx[1]
carx, cary = x0 + 84, y0 + 340
for k in range(9):
    a = -math.pi / 2 + (k - 4) / 4 * (math.pi / 2)
    ln = 62 + 22 * math.cos((k - 4) / 4 * 1.4)
    sh.line((carx, cary), (carx + math.cos(a) * ln, cary + math.sin(a) * ln), GREEN, 2.2, 0.5, 1)
    sh.ellipse(carx + math.cos(a) * ln, cary + math.sin(a) * ln, 3.2, 3.2, INK, 1.6, fill=GREEN)
sh.car(carx, cary, -math.pi / 2, 0.8, RED)
for i, t in enumerate(["speed", "slip", "grip", "curve"]):
    sh.text(x0 + 190, y0 + 262 + i * 28, t, 21, GREY)
sh.line((x0 + 182, y0 + 266), (x0 + 182, y0 + 366), (200, 204, 216), 2.0, 0.4, 1)

# --- 3 : réseau 24-20-12-3
x0 = cx[2]
layers = [(24, 9, "24"), (16, 8, "16"), (10, 6, "10"), (3, 3, "3")]
lx = [x0 + 38, x0 + 98, x0 + 158, x0 + 218]
ys_all = []
for (n, shown, lab), x in zip(layers, lx):
    top = y0 + 214
    span = 106
    ys = [top + span * (j + 0.5) / shown for j in range(shown)]
    ys_all.append(ys)
for li in range(3):
    for a in ys_all[li][::2]:
        for b in ys_all[li + 1][::2]:
            sh.line((lx[li], a), (lx[li + 1], b), (214, 216, 226), 1.4, 0.2, 1)
for li, (n, shown, lab) in enumerate(layers):
    col = ORANGE if li in (1, 2) else (BLUE if li == 0 else GREEN)
    for y in ys_all[li]:
        sh.ellipse(lx[li], y, 5.5, 5.5, INK, 1.8, fill=col)
    sh.text(lx[li], y0 + 366, lab, 22, INK, bold=True, anchor="ma")  # game default 24-16-10-3
sh.text(x0 + 130, y0 + 342, "inputs         hidden         out", 15, GREY, anchor="ma") if False else None
sh.highlight(x0 + 14, y0 + 334, cw - 28, 26, (255, 238, 150))
sh.text(x0 + cw / 2, y0 + 333, "AVX2: 8 neurons per register", 20, INK, bold=True, anchor="ma")

# --- 4 : ellipse de friction
x0 = cx[3]
ecx, ecy = x0 + 124, y0 + 280
sh.line((ecx - 100, ecy), (ecx + 100, ecy), (200, 204, 216), 1.8, 0.3, 1)
sh.line((ecx, ecy - 78), (ecx, ecy + 78), (200, 204, 216), 1.8, 0.3, 1)
sh.ellipse(ecx, ecy, 86, 62, RED, 3.0, fill=(255, 238, 234))
sh.arrow((ecx, ecy), (ecx + 52, ecy - 40), INK, 3.0)
sh.text(ecx + 92, ecy - 12, "cornering", 17, GREY, anchor="la") if False else None
sh.text(ecx + 4, ecy - 100, "braking", 18, GREY, anchor="ma")
sh.text(ecx + 100, ecy + 6, "cornering", 18, GREY, anchor="ra") if False else None
sh.text(ecx + 94, ecy - 10, "turn", 18, GREY, anchor="la")
sh.text(ecx - 98, ecy - 94, "", 16, GREY)
sh.text(ecx, ecy + 74, "inside the ellipse = grip", 19, RED, anchor="ma")

# --- 5 : état (voiture sur la piste, flèche de retour)
x0 = cx[4]
arc = [(x0 + 36, y0 + 350), (x0 + 70, y0 + 292), (x0 + 130, y0 + 268), (x0 + 196, y0 + 276), (x0 + 232, y0 + 312)]
sh.poly(arc, (200, 204, 216), 16.0, closed=False, wob=0.3)
sh.poly(arc, INK, 2.0, closed=False, wob=0.4)
sh.car(x0 + 160, y0 + 270, 0.18, 0.78, RED)
sh.arrow((x0 + 190, y0 + 262), (x0 + 236, y0 + 270), RED, 2.6)
sh.text(x0 + cw / 2, y0 + 366, "x, y, speed, heading, lap", 19, GREY, anchor="ma")

# flèche de retour (tick suivant)
ry = cy0 + ch + 34
sh.line((cx[4] + cw / 2, cy0 + ch + 4), (cx[4] + cw / 2, ry), INK, 3.0, 0.8)
sh.line((cx[4] + cw / 2, ry), (cx[0] + cw / 2, ry), INK, 3.0, 1.0)
sh.arrow((cx[0] + cw / 2, ry), (cx[0] + cw / 2, cy0 + ch + 6), INK, 3.0)
sh.highlight(740, ry - 16, 150, 32, (255, 255, 255))
sh.text(815, ry - 14, "next tick", 24, INK, anchor="ma")

# ======================================================================================================
# B. une génération
# ======================================================================================================
gy = 800
sh.text(60, gy - 40, "ONE GENERATION", 30, INK, bold=True)
sh.text(350, gy - 34, "Apex Evolution, the optimiser inside the game", 22, GREY)
gw, ggap, gh = 262, 42, 270
gx = [60 + i * (gw + ggap) for i in range(5)]
card(gx[0], gy, gw, gh, 1, "RACE", BLUE, "150 cars run the same track from the same start, all at once.")
card(gx[1], gy, gw, gh, 2, "RANK", GREEN, "A finished lap beats any crash. Then the fastest lap wins.")
card(gx[2], gy, gw, gh, 3, "ELITES", ORANGE, "The best 1/16 are kept untouched: no generation is worse than the last.")
card(gx[3], gy, gw, gh, 4, "5 OPERATORS", PURPLE, "The other cars are children, made five ways. Shares re-tune themselves.")
card(gx[4], gy, gw, gh, 5, "RACING CUT", RED, "Cars that cannot reach the elite are stopped early. Less work wasted.")
for i in range(4):
    sh.arrow((gx[i] + gw + 6, gy + 150), (gx[i + 1] - 6, gy + 150), INK, 3.0)

# doodles de la boucle
for i in range(6):
    sh.car(gx[0] + 52 + (i % 3) * 78, gy + 190 + (i // 3) * 36, 0.0, 0.5, [RED, ORANGE, GREEN, PURPLE, SKY, GOLD][i])
# classement : trois barres
for k, (w_, col) in enumerate([(150, GREEN), (118, (150, 210, 180)), (84, (205, 232, 218))]):
    sh.rect(gx[1] + 28, gy + 186 + k * 26, w_, 18, INK, 1.8, fill=col, wob=0.7)
sh.text(gx[1] + 190, gy + 184, "1st", 19, GREY)
# élites : étoiles
for k in range(4):
    sh.star(gx[2] + 52 + k * 52, gy + 214, 15, ORANGE)
# opérateurs : barre de cinq couleurs
bx = gx[3] + 22
parts = [34, 20, 20, 10, 16]
cur = bx
for p, col in zip(parts, OPCOL):
    w_ = (gw - 44) * p / 100
    sh.rect(cur, gy + 192, w_, 34, INK, 2.0, fill=col, wob=0.7)
    cur += w_
sh.text(gx[3] + gw / 2, gy + 232, "shares at the start", 17, GREY, anchor="ma")
# coupe : voiture barrée
sh.car(gx[4] + 80, gy + 205, 0.0, 0.7, (150, 154, 168))
sh.line((gx[4] + 40, gy + 180), (gx[4] + 124, gy + 230), RED, 4.0, 0.8, 1)
sh.line((gx[4] + 124, gy + 180), (gx[4] + 40, gy + 230), RED, 4.0, 0.8, 1)
sh.car(gx[4] + 196, gy + 205, 0.0, 0.7, GREEN)

# retour de génération
ry2 = gy + gh + 34
sh.line((gx[4] + gw / 2, gy + gh + 4), (gx[4] + gw / 2, ry2), INK, 3.0, 0.8)
sh.line((gx[4] + gw / 2, ry2), (gx[0] + gw / 2, ry2), INK, 3.0, 1.0)
sh.arrow((gx[0] + gw / 2, ry2), (gx[0] + gw / 2, gy + gh + 6), INK, 3.0)
sh.highlight(715, ry2 - 16, 200, 32, (255, 255, 255))
sh.text(815, ry2 - 14, "next generation", 24, INK, anchor="ma")

sh.line((60, H - 60), (1540, H - 62), (210, 214, 224), 2.5, 1.0, 1)
sh.text(60, H - 48, "Same code runs the game and the benchmark. Same seed, same race, to the bit, on 1 or 6 threads.", 22, GREY)

out = os.path.join(ROOT, "docs", "media", "pro")
os.makedirs(out, exist_ok=True)
sh.save(os.path.join(out, "architecture.png"))
print("ok")
