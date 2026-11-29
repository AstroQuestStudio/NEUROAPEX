"""Dessine le gain de débit à 5000 voitures, avant/après (docs/media/pro/throughput.png).

    python tools/draw_throughput.py

Chiffres : benchmarks/throughput_compare.md (médiane de trois essais par version, 5000 voitures, 8 threads, pilote de référence, circuit du jeu 1) ;
« réseau AVX2 environ 2,5 à 3 fois plus rapide » : CHANGELOG.md (réseau 24-20-12-3, mesure isolée de `profile_tick`) ; empreinte d'état :
benchmarks/throughput_compare.md et tests/.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import GREEN, INK, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
GREY = (90, 94, 112)
BEFORE_COL = (176, 180, 194)
DATA = [  # (étiquette, avant, après, gain affiché)
    ("60 decisions per second", 1.61, 2.34, "+46 %"),
    ("30 decisions per second", 2.83, 4.18, "+48 %"),
]

W, H = 1600, 960
sh = Sheet(W, H, scale=2, seed=63)
TITLE = "Faster, bit for bit"
sh.highlight(52, 58, sh.text_width(TITLE, 64, True) + 24, 54)
sh.text(60, 32, TITLE, 64, INK, bold=True)
sh.text(64, 122, "Cars simulated per second, 5,000 cars racing at once. Before and after vectorising the ray caster (AVX2) and interleaving the network.", 25, (70, 74, 92))
sh.line((60, 166), (520, 164), RED, 4.5)

# --- graphique
sh.rect(60, 200, 960, 680, INK, 3.0, fill=(255, 255, 255), wob=2.4)
x0, y0, y1 = 150, 250, 790  # y0 = 5 M, y1 = 0
top = 5.0


def Y(v):
    return y1 - (y1 - y0) * v / top


for v in range(0, 6):
    sh.line((x0 - 8, Y(v)), (990, Y(v)), (226, 228, 236), 1.8, 0.4, 1)
    sh.text(x0 - 16, Y(v), f"{v}", 22, GREY, anchor="rm")
sh.text(84, 212, "million car-ticks per second", 20, (110, 114, 130))

group_x = [250, 640]
bw = 130
for gx, (label, before, after, gain) in zip(group_x, DATA):
    # avant
    sh.rect(gx, Y(before), bw, y1 - Y(before), INK, 2.8, fill=BEFORE_COL, wob=1.2)
    sh.text(gx + bw / 2, Y(before) - 34, f"{before:.2f}", 30, GREY, bold=True, anchor="ma")
    sh.text(gx + bw / 2, y1 + 8, "before", 22, GREY, anchor="ma")
    # après
    ax = gx + bw + 34
    sh.rect(ax, Y(after), bw, y1 - Y(after), INK, 2.8, fill=RED, wob=1.2)
    sh.text(ax + bw / 2, Y(after) - 34, f"{after:.2f}", 30, RED, bold=True, anchor="ma")
    sh.text(ax + bw / 2, y1 + 8, "after", 22, INK, anchor="ma")
    # flèche et gain
    sh.arrow((gx + bw / 2 + 10, Y(before) - 46), (ax + bw / 2 - 20, Y(after) - 52), GREEN, 3.4)
    sh.highlight(gx + 40, Y(after) - 118, 190, 44, (200, 240, 214))
    sh.text(gx + 135, Y(after) - 114, gain, 38, GREEN, bold=True, anchor="ma")
    sh.text(gx + bw + 17, y1 + 44, label, 24, INK, anchor="ma")

# --- colonne de droite
sh.highlight(1050, 214, 490, 270, (255, 244, 190))
sh.text(1066, 224, "Identical to the bit", 32, INK, bold=True)
sh.wrap(1066, 270, "Same number of car-ticks, same state fingerprint, on 1 thread and on 6 threads:", 450, 23, (50, 54, 70))
sh.text(1066, 366, "1 thread", 20, GREY)
sh.text(1170, 358, "024cf669be4d37bf", 30, INK, bold=True)
sh.text(1066, 406, "6 threads", 20, GREY)
sh.text(1170, 398, "024cf669be4d37bf", 30, INK, bold=True)
sh.text(1066, 446, "Faster code, not different code.", 22, GREEN, bold=True)

sh.highlight(1050, 512, 490, 140, (226, 238, 255))
sh.text(1066, 522, "Network, on its own", 28, INK, bold=True)
sh.wrap(1066, 562, "Newer, not in the bars: AVX2 with eight neurons per register is 2.1x to 3.3x faster than scalar in isolation (7 runs, busy machine).", 450, 23, (50, 54, 70))

sh.wrap(1050, 684, "How: nine rays, eight at a time with AVX2 (gathers), four neurons interleaved. "
        "Same operations, same order, so the same bits.", 490, 22, GREY, leading=1.2)

sh.text(60, 898, "One laptop (8 threads), 3 runs of each version, median shown. 60 or 30 decisions per second; physics always at 60 Hz.", 21, (110, 114, 130))
sh.text(60, 926, "Reproduce: apex_lab throughput --population 5000 --ticks 600 --hz 60  (details: benchmarks/throughput_compare.md)", 21, (110, 114, 130))
os.makedirs(os.path.join(ROOT, "docs", "media", "pro"), exist_ok=True)
sh.save(os.path.join(ROOT, "docs", "media", "pro", "throughput.png"))
print("ok")
