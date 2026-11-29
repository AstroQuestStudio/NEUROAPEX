"""GIF « evolution_real.gif » : une population apprend un circuit réel, génération 1 à 32 (docs/media/pro/evolution_real.gif).

Chaque image est une vraie capture du jeu (1920x1080 réduite à 960 px de large). Pour chaque génération choisie, le jeu est lancé avec
NEUROAPEX_PRESIM (le tick exact où la course de cette génération est à 4,5 s) puis enregistre une courte rafale (NEUROAPEX_SEQ). Les ticks, la
position du peloton et le meilleur tour viennent de l'exemple Rust `shot_plan`, qui rejoue la même simulation (mêmes graines : la
simulation du jeu est déterministe). Le bandeau du bas est dessiné ici avec ces valeurs.

    cargo build --release --bin neuroapex --example shot_plan
    python tools/make_evolution_gif.py [circuit=zandvoort]

Les images brutes sont gardées dans target/shots/evo (relancer le script les réutilise).
"""
import os
import re
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
EXE = os.path.join(ROOT, "target", "release", "neuroapex.exe")
PLAN = os.path.join(ROOT, "target", "release", "examples", "shot_plan.exe")
TRACK = sys.argv[1] if len(sys.argv) > 1 else "zandvoort"
TITLE = {"zandvoort": "Zandvoort", "spa": "Spa-Francorchamps"}.get(TRACK, TRACK)
RAW = os.path.join(ROOT, "target", "shots", "evo")
OUT = os.path.join(ROOT, "docs", "media", "pro", "evolution_real.gif")
GENS = [1, 2, 3, 5, 7, 10, 13, 16, 19, 22, 24, 26, 28, 30, 32]
BURST, GAP = 6, 6  # images par génération, images de jeu entre deux captures
FONT = "C:/Windows/Fonts/bahnschrift.ttf"

MARKS = (2.0, 4.5)  # début de course (la plupart des voitures encore en piste) pour les premières générations, puis 4,5 s
os.makedirs(RAW, exist_ok=True)
plan_txt = subprocess.run([PLAN, TRACK, str(max(GENS)), "150", ",".join(str(m) for m in MARKS)], capture_output=True, text=True, check=True).stdout
rows = {}
for line in plan_txt.splitlines():
    if not line.startswith("gen="):
        continue
    g = int(re.match(r"gen=(\d+)", line).group(1))
    for m in re.finditer(r"alive@([\d.]+)=(\d+):(\d+)@\((-?\d+),(-?\d+)\)r80=(\d+)/best=(\S+)", line):
        mark, tick, alive, cx, cy, r80, best = m.groups()
        rows[(g, float(mark))] = dict(tick=int(tick), alive=int(alive), cx=int(cx), cy=int(cy), r80=int(r80), best=None if best == "-" else float(best))


def row(g):
    return rows[(g, MARKS[0] if g <= 5 else MARKS[1])]


frames = []  # (image, gen, best)
for g in GENS:
    r = row(g)
    files = [os.path.join(RAW, f"{TRACK}_g{g:02d}_{n}.png") for n in range(BURST)]
    if not all(os.path.exists(f) for f in files):
        zoom = max(1.8, min(3.4, 900 / (2 * r["r80"] + 120)))
        env = dict(os.environ)
        env.update({
            "NEUROAPEX_WINDOW": "1536x864", "NEUROAPEX_START_SCREEN": "sandbox", "NEUROAPEX_TRACK": TRACK,
            "NEUROAPEX_PRESIM": str(r["tick"] - 20), "NEUROAPEX_CAM": f"{r['cx']},{r['cy']},{zoom:.2f}",
            "NEUROAPEX_CLEAN": "1", "NEUROAPEX_SHOT_FRAMES": "3", "NEUROAPEX_SEQ": f"{BURST},{GAP}",
            "NEUROAPEX_SHOT": os.path.join(RAW, f"{TRACK}_g{g:02d}_{{n}}.png").replace("{n}", "{n}"),
        })
        # le jeu remplace {n} par un numéro à trois chiffres : on renomme ensuite (3 essais : une capture peut se perdre)
        for attempt in range(3):
            for n in range(BURST):
                p = os.path.join(RAW, f"{TRACK}_g{g:02d}_{n:03d}.png")
                if os.path.exists(p):
                    os.remove(p)
            subprocess.run([EXE], env=env, check=True, cwd=ROOT)
            if all(os.path.exists(os.path.join(RAW, f"{TRACK}_g{g:02d}_{n:03d}.png")) for n in range(BURST)):
                break
        for n in range(BURST):
            os.replace(os.path.join(RAW, f"{TRACK}_g{g:02d}_{n:03d}.png"), files[n])
    for f in files:
        frames.append((Image.open(f).convert("RGB"), g, r["best"]))
    print("gen", g, "ok", r["best"])

W = 960
H = 540
BAR = 64
font_big = ImageFont.truetype(FONT, 32)
font_small = ImageFont.truetype(FONT, 22)
imgs = []
for im, g, best in frames:
    canvas = Image.new("RGB", (W, H + BAR), (16, 15, 11))
    canvas.paste(im.resize((W, H), Image.LANCZOS), (0, 0))
    d = ImageDraw.Draw(canvas)
    d.text((24, H + 14), f"GENERATION {g}", font=font_big, fill=(245, 190, 48))
    lap = f"{best:.2f} s" if best else "no lap yet"
    d.text((W - 24, H + 14), f"BEST LAP  {lap}", font=font_big, fill=(58, 224, 145) if best else (160, 160, 160), anchor="ra")
    d.text((W // 2 + 10, H + 22), f"{TITLE}  ·  150 cars", font=font_small, fill=(170, 172, 176), anchor="ma")
    imgs.append(canvas)

# palette commune (pas de scintillement d'une image à l'autre)
sample = Image.new("RGB", (W, (H + BAR) * 4))
for i, k in enumerate(range(0, len(imgs), max(1, len(imgs) // 4))):
    if i < 4:
        sample.paste(imgs[k], (0, i * (H + BAR)))
pal = sample.quantize(colors=128, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
q = [im.quantize(palette=pal, dither=Image.Dither.NONE) for im in imgs]
durations = [90] * len(q)
for k in range(1, len(q)):  # petite pause quand la génération change
    if frames[k][1] != frames[k - 1][1]:
        durations[k - 1] = 260
durations[-1] = 1800
q[0].save(OUT, save_all=True, append_images=q[1:], duration=durations, loop=0, optimize=True)
print("ok", os.path.getsize(OUT) // 1024, "Ko", len(q), "images")
