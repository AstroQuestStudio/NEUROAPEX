"""GIF « suzuka_bridge.gif » : le croisement à deux niveaux de Suzuka (docs/media/pro/suzuka_bridge.gif).

Vraies captures du jeu : une série d'images (NEUROAPEX_SEQ) autour du pont de Suzuka, à la génération 14 d'un entraînement (tick 20375
d'après `shot_plan suzuka 45 150 4 -131.3,-23.6,70 8`) : le peloton roule au sol et passe sous le tablier pendant qu'une voiture du pont
(rouge) le franchit par-dessus. Le bandeau du bas est dessiné ici.

    cargo build --release --bin neuroapex
    python tools/make_bridge_gif.py
"""
import os
import subprocess

from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
EXE = os.path.join(ROOT, "target", "release", "neuroapex.exe")
RAW = os.path.join(ROOT, "target", "shots", "bridge")
OUT = os.path.join(ROOT, "docs", "media", "pro", "suzuka_bridge.gif")
FONT = "C:/Windows/Fonts/bahnschrift.ttf"
COUNT, EVERY, BACK = 40, 8, 5

os.makedirs(RAW, exist_ok=True)
files = [os.path.join(RAW, f"b_{n:03d}.png") for n in range(COUNT)]
if not all(os.path.exists(f) for f in files):
    env = dict(os.environ)
    env.update({
        "NEUROAPEX_WINDOW": "1536x864", "NEUROAPEX_START_SCREEN": "sandbox", "NEUROAPEX_TRACK": "suzuka", "NEUROAPEX_PRESIM": "20300",
        "NEUROAPEX_CLEAN": "1", "NEUROAPEX_CAM": "-131.3,-23.6,4.5", "NEUROAPEX_PLAYER": "1", "NEUROAPEX_PLAYER_BOT": "1",
        "NEUROAPEX_PLAYER_AT": f"-131.3,-23.6,1,{BACK}", "NEUROAPEX_SHOT_FRAMES": "2", "NEUROAPEX_SEQ": f"{COUNT},{EVERY}",
        "NEUROAPEX_SHOT": os.path.join(RAW, "b_{n}.png"),
    })
    subprocess.run([EXE], env=env, check=True, cwd=ROOT)

W, H, BAR = 960, 540, 64
big, small = ImageFont.truetype(FONT, 30), ImageFont.truetype(FONT, 21)
imgs = []
for f in files:
    im = Image.open(f).convert("RGB").resize((W, H), Image.LANCZOS)
    canvas = Image.new("RGB", (W, H + BAR), (16, 15, 11))
    canvas.paste(im, (0, 0))
    d = ImageDraw.Draw(canvas)
    d.text((24, H + 16), "SUZUKA", font=big, fill=(245, 190, 48))
    d.text((W - 24, H + 22), "one bridge, two levels: cars pass under and over", font=small, fill=(200, 202, 206), anchor="ra")
    imgs.append(canvas)

sample = Image.new("RGB", (W, (H + BAR) * 3))
for i, k in enumerate((0, len(imgs) // 2, len(imgs) - 1)):
    sample.paste(imgs[k], (0, i * (H + BAR)))
pal = sample.quantize(colors=128, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
q = [im.quantize(palette=pal, dither=Image.Dither.NONE) for im in imgs]
q[0].save(OUT, save_all=True, append_images=q[1:], duration=90, loop=0, optimize=True)
print("ok", os.path.getsize(OUT) // 1024, "Ko", len(q), "images")
