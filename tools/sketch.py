"""Filtre « dessin au crayon » pour les captures du jeu, et assemblage de GIF animés.

Pourquoi : les visuels de présentation ne doivent pas ressembler à des graphiques générés. On transforme les
captures réelles du jeu en dessin (trait de crayon + lavis de couleur sur papier) ; en animation, le trait
« bout » légèrement d'une image à l'autre, comme un dessin animé fait main.

    python tools/sketch.py image  entrée.png sortie.png
    python tools/sketch.py gif    "dossier/f_*.png" sortie.gif [--fps 10] [--width 900] [--crop x0,y0,x1,y1] [--colors 40]

Dépendances : Pillow et NumPy.
"""
import glob
import sys

import numpy as np
from PIL import Image, ImageFilter, ImageOps

PAPER = np.array([246, 241, 229], dtype=np.float32)


def _wobble(arr: np.ndarray, rng: np.random.Generator, amp: float = 2.2) -> np.ndarray:
    """Déplacement lisse aléatoire : le trait ne suit jamais exactement la forme (effet main levée)."""
    h, w = arr.shape[:2]
    gh, gw = max(h // 90, 4), max(w // 90, 4)
    out = np.empty_like(arr)
    shifts = []
    for _ in range(2):
        g = rng.normal(0.0, amp, (gh, gw)).astype(np.float32)
        g = np.array(Image.fromarray(g).resize((w, h), Image.BICUBIC))
        shifts.append(g)
    yy, xx = np.mgrid[0:h, 0:w]
    sy = np.clip((yy + shifts[0]).round().astype(int), 0, h - 1)
    sx = np.clip((xx + shifts[1]).round().astype(int), 0, w - 1)
    out = arr[sy, sx]
    return out


def sketch(img: Image.Image, seed: int = 0, width: int | None = None, wash: float = 0.78) -> Image.Image:
    rng = np.random.default_rng(seed)
    img = img.convert("RGB")
    if width and img.width > width:
        img = img.resize((width, round(img.height * width / img.width)), Image.LANCZOS)
    rgb = np.asarray(img, dtype=np.float32)

    # 1. Trait de crayon : « color dodge » du gris contre son négatif flouté, puis contraste du trait.
    gray = np.asarray(ImageOps.grayscale(img), dtype=np.float32)
    inv_blur = np.asarray(ImageOps.invert(ImageOps.grayscale(img)).filter(ImageFilter.GaussianBlur(2.2)), dtype=np.float32)
    dodge = np.clip(gray * 255.0 / np.maximum(255.0 - inv_blur, 1.0), 0, 255) / 255.0
    line = np.clip((1.0 - dodge) * 2.6, 0.0, 1.0) ** 0.9  # 0 = papier, 1 = trait plein
    line = _wobble(line, rng, 1.5)

    # 2. Lavis : teintes du jeu éclaircies (le fond noir devient un lavis pastel), posterisées, décalées de
    #    quelques pixels comme une aquarelle mal calée sur le trait.
    hsv = np.asarray(img.convert("HSV"), dtype=np.float32) / 255.0
    v0 = hsv[..., 2].copy()
    hsv[..., 2] = 0.62 + 0.38 * v0 ** 0.55
    # Les fonds sombres du jeu sont très bleus : on ne garde presque pas de saturation là où il fait noir.
    hsv[..., 1] = np.clip(hsv[..., 1] * (0.12 + 1.15 * v0), 0.0, 1.0)
    hsv = np.round(hsv * 7.0) / 7.0
    tint = np.asarray(Image.fromarray((hsv * 255).astype(np.uint8), "HSV").convert("RGB").filter(ImageFilter.GaussianBlur(2.4)), dtype=np.float32)
    tint = _wobble(tint, rng, 3.0)

    # 3. Papier chaud avec grain ; le lavis le colore, le crayon (graphite) trace par-dessus.
    h, w = line.shape
    grain = rng.normal(0.0, 3.5, (h, w, 1)).astype(np.float32)
    paper = PAPER + grain
    washed = paper * (1.0 - wash) + (paper * tint / 255.0) * wash
    graphite = np.array([52.0, 48.0, 56.0], dtype=np.float32)
    out = washed * (1.0 - line[..., None]) + graphite * line[..., None]
    yy, xx = np.mgrid[0:h, 0:w]
    vig = 1.0 - 0.09 * (((xx / w - 0.5) ** 2 + (yy / h - 0.5) ** 2) * 2.0)
    out = np.clip(out * vig[..., None], 0, 255)
    return Image.fromarray(out.astype(np.uint8))


def main() -> None:
    if len(sys.argv) < 4:
        print(__doc__)
        sys.exit(1)
    mode = sys.argv[1]
    if mode == "image":
        sketch(Image.open(sys.argv[2])).save(sys.argv[3])
    elif mode == "gif":
        opts = {sys.argv[i]: sys.argv[i + 1] for i in range(4, len(sys.argv) - 1, 2)}
        fps = float(opts.get("--fps", 10))
        width = int(opts.get("--width", 900))
        crop = tuple(int(v) for v in opts["--crop"].split(",")) if "--crop" in opts else None
        files = sorted(glob.glob(sys.argv[2]))
        frames = [sketch(Image.open(f).crop(crop) if crop else Image.open(f), seed=i, width=width) for i, f in enumerate(files)]
        colors = int(opts.get("--colors", 40))
        frames = [f.quantize(colors=colors, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE) for f in frames]
        frames[0].save(
            sys.argv[3], save_all=True, append_images=frames[1:], duration=int(1000 / fps), loop=0, optimize=True
        )
    else:
        print(__doc__)


if __name__ == "__main__":
    main()
