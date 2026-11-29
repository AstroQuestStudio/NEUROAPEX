"""GIF dessiné à la main : la répartition des cinq opérateurs d'Apex Evolution se rééquilibre au fil des générations
(docs/media/pro/apex_shares.gif). Données réelles : benchmarks/apex_shares_jeu1.json, produit par l'exemple Rust `apex_shares`
(parts `Simulation::apex_p` de la simulation du jeu, 150 voitures, Circuit du jeu 1, moyenne de 6 graines, 40 générations).

    cargo run --release --example apex_shares -- "Circuit du jeu 1" 40 6 150 > benchmarks/apex_shares_jeu1.json
    python tools/draw_apex_shares_gif.py

Les traits « bouillonnent » d'une image à l'autre (graine du tremblement différente), comme dans draw_traces_gif.py.
"""
import json
import os
import sys

from PIL import Image

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
data = json.load(open(os.path.join(ROOT, "benchmarks", "apex_shares_jeu1.json"), encoding="utf-8"))
rows = data["rows"]
N = len(rows)
SEEDS = data["seeds"]
PURPLE, SKY, GOLD = (150, 88, 210), (70, 130, 220), (226, 176, 20)
COLS = [ORANGE, GOLD, GREEN, PURPLE, SKY]
NAMES = data["operators"]
GREY = (90, 94, 112)
W, H = 800, 600
SUB = 3  # images intermédiaires par génération (les parts glissent d'une génération à l'autre)


def shares_at(t):
    """Parts interpolées entre la génération floor(t) et la suivante (t de 1 à N)."""
    i = min(int(t), N - 1)
    f = t - i
    a, b = rows[i - 1]["shares"], rows[min(i, N - 1)]["shares"]
    return [x + (y - x) * f for x, y in zip(a, b)]


def frame(t, boil):
    sh = Sheet(W, H, scale=2, seed=300 + boil)
    g = int(round(t))
    sh.highlight(30, 26, sh.text_width("Five operators, one budget", 46, True) + 20, 44)
    sh.text(36, 8, "Five operators, one budget", 46, INK, bold=True)
    sh.text(38, 76, f"Share of the children made by each operator, mean of {SEEDS} runs on Game Circuit 1 (150 cars).", 17, GREY)

    sh_now = shares_at(t)
    # barre empilée courante
    x, y, w, hb = 40, 118, 720, 62
    cur = x
    for i, v in enumerate(sh_now):
        ww = w * v
        sh.rect(cur, y, ww, hb, INK, 2.6, fill=COLS[i], wob=1.0)
        if ww > 44:
            sh.text(cur + ww / 2, y + hb / 2 - 2, f"{v * 100:.0f} %", 24, (255, 255, 255) if i != 1 else INK, bold=True, anchor="mm")
        cur += ww
    # légende
    for i in range(5):
        lx = 40 + i * 146
        sh.ellipse(lx + 10, y + hb + 26, 8, 8, INK, 2.0, fill=COLS[i])
        sh.text(lx + 26, y + hb + 12, f"{NAMES[i]} {sh_now[i] * 100:.0f} %", 16, INK, bold=True)

    # aire empilée : l'historique jusqu'à la génération courante
    ax0, ay0, aw, ah = 90, 310, 670, 170
    sh.rect(ax0 - 52, ay0 - 50, aw + 72, ah + 98, INK, 2.4, fill=(255, 255, 255), wob=1.6)
    for frac in (0, 0.5, 1.0):
        yy = ay0 + ah * (1 - frac)
        sh.line((ax0, yy), (ax0 + aw, yy), (226, 228, 236), 1.6, 0.3, 1)
        sh.text(ax0 - 8, yy, f"{frac * 100:.0f}", 15, GREY, anchor="rm")
    sh.text(ax0 - 44, ay0 - 44, "share of children (%)", 15, GREY)
    X = lambda gen: ax0 + aw * (gen - 1) / (N - 1)  # noqa: E731
    steps = [1 + k * 0.25 for k in range(int((t - 1) / 0.25) + 1)]
    if steps[-1] < t:
        steps.append(t)
    cum_prev = [0.0] * len(steps)
    series = [shares_at(s) for s in steps]
    for op in range(5):
        cum = [cp + sr[op] for cp, sr in zip(cum_prev, series)]
        top = [(X(s), ay0 + ah * (1 - c)) for s, c in zip(steps, cum)]
        bot = [(X(s), ay0 + ah * (1 - cp)) for s, cp in zip(steps, cum_prev)]
        if len(steps) > 1:
            sh.d.polygon([(px * 2, py * 2) for px, py in top + bot[::-1]], fill=COLS[op])
            sh.line(top[0], top[-1], INK, 1.2, 0.3, 1) if len(top) == 2 else sh.poly(top, INK, 1.4, closed=False, wob=0.2)
        cum_prev = cum
    # axe des générations + curseur
    for gen in (1, 10, 20, 30, 40):
        sh.text(X(gen), ay0 + ah + 8, f"{gen}", 16, GREY, anchor="ma")
    sh.text(ax0 + aw / 2, ay0 + ah + 30, "generation", 16, GREY, anchor="ma")
    sh.line((X(t), ay0 - 6), (X(t), ay0 + ah + 4), INK, 2.4, 0.4, 1)

    # bandeau du bas
    row = rows[g - 1]
    sh.text(40, 546, f"generation {g}", 30, INK, bold=True)
    if row["seeds_with_lap"] >= SEEDS:
        sh.text(W - 40, 552, f"best lap  {row['mean_best_lap']:.2f} s", 24, GREEN, bold=True, anchor="ra")
    else:
        sh.text(W - 40, 552, f"{row['seeds_with_lap']} of {SEEDS} runs have a lap", 20, GREY, anchor="ra")
    return sh.img.resize((W, H), Image.LANCZOS)


imgs = []
boil = 0
for gi in range(1, N + 1):
    for k in range(SUB if gi < N else 1):
        imgs.append(frame(gi + k / SUB, boil % 4))
        boil += 1
imgs.extend([frame(float(N), (boil + j) % 4) for j in range(10)])  # petite pause sur la dernière
pal_src = Image.new("RGB", (W, H * 3))
for i, k in enumerate((0, len(imgs) // 2, len(imgs) - 1)):
    pal_src.paste(imgs[k], (0, i * H))
pal = pal_src.quantize(colors=48, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
q = [im.quantize(palette=pal, dither=Image.Dither.NONE) for im in imgs]
out = os.path.join(ROOT, "docs", "media", "pro", "apex_shares.gif")
os.makedirs(os.path.dirname(out), exist_ok=True)
durs = [80] * len(q)
durs[-1] = 2200
q[0].save(out, save_all=True, append_images=q[1:], duration=durs, loop=0, optimize=True)
print("ok", os.path.getsize(out) // 1024, "Ko", len(q), "images")
