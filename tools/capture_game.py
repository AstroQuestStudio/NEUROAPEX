"""Captures d'écran 1920x1080 du jeu (vraies captures, aucune retouche) pour le README et le pack LinkedIn.

Prérequis : `cargo build --release --bin neuroapex`. Le jeu lit des variables d'environnement documentées dans src/app.rs
(NEUROAPEX_START_SCREEN, _TRACK, _PRESIM, _CAM, _SHOT, ...) et src/main.rs (NEUROAPEX_WINDOW=1536x864 donne 1920x1080 pixels à
l'échelle d'affichage 125 % de la machine de capture ; adapter sinon).

    python tools/capture_game.py            # toutes les captures
    python tools/capture_game.py menu sandbox suzuka   # certaines seulement

Sorties : docs/media/readme/{menu,sandbox,drawer_lab,drawer_brain,campaign}.jpg (JPEG qualité 90, noms attendus par le README)
et docs/media/pro/game_<nom>.jpg (mêmes images, plus suzuka_bridge). Les valeurs PRESIM viennent de
`cargo run --release --example shot_plan -- spa 36 150 1,2,4,8` : tick de départ de la génération 34 de Spa (83558), plus 480 ticks (8 s
de course) ; Suzuka : `... suzuka 45 150 4 -131.3,-23.6,70 8` (génération 14, tick 20375 : 14 voitures sous le tablier).
"""
import os
import subprocess
import sys

from PIL import Image

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
EXE = os.path.join(ROOT, "target", "release", "neuroapex.exe")
RAW = os.environ.get("NEUROAPEX_RAW", os.path.join(ROOT, "target", "shots"))
README = os.path.join(ROOT, "docs", "media", "readme")
PRO = os.path.join(ROOT, "docs", "media", "pro")

SPA = {"NEUROAPEX_TRACK": "spa", "NEUROAPEX_PRESIM": "84038", "NEUROAPEX_CAM": "415,533,2.6", "NEUROAPEX_SHOT_FRAMES": "6"}

# nom -> (variables d'environnement, fichier du README ou None)
SHOTS = {
    "menu": ({"NEUROAPEX_START_SCREEN": "menu", "NEUROAPEX_PRESIM": "18000", "NEUROAPEX_SHOT_FRAMES": "240"}, "menu"),
    "sandbox": ({**SPA, "NEUROAPEX_START_SCREEN": "sandbox"}, "sandbox"),
    "drawer_lab": ({**SPA, "NEUROAPEX_START_SCREEN": "drawer_lab"}, "drawer_lab"),
    "drawer_brain": ({**SPA, "NEUROAPEX_START_SCREEN": "drawer_brain"}, "drawer_brain"),
    "campaign": ({"NEUROAPEX_START_SCREEN": "campaign", "NEUROAPEX_TAB": "real", "NEUROAPEX_SHOT_FRAMES": "30"}, "campaign"),
    "suzuka_bridge": (
        {
            "NEUROAPEX_START_SCREEN": "sandbox", "NEUROAPEX_TRACK": "suzuka", "NEUROAPEX_PRESIM": "20375", "NEUROAPEX_CLEAN": "1",
            "NEUROAPEX_CAM": "-131.3,-23.6,4.5", "NEUROAPEX_PLAYER": "1", "NEUROAPEX_PLAYER_BOT": "1",
            "NEUROAPEX_PLAYER_AT": "-131.3,-23.6,1,2", "NEUROAPEX_SHOT_FRAMES": "20",
        },
        None,
    ),
}


def run_game(env_extra: dict, out_png: str):
    env = dict(os.environ)
    env.update({"NEUROAPEX_WINDOW": "1536x864", "NEUROAPEX_SHOT": out_png})
    env.update(env_extra)
    os.makedirs(os.path.dirname(out_png), exist_ok=True)
    subprocess.run([EXE], env=env, check=True, cwd=ROOT)


def main(names):
    os.makedirs(PRO, exist_ok=True)
    for name in names or SHOTS:
        env, readme = SHOTS[name]
        raw = os.path.join(RAW, f"{name}.png")
        run_game(env, raw)
        im = Image.open(raw).convert("RGB")
        assert im.size == (1920, 1080), im.size
        if readme:
            im.save(os.path.join(README, f"{readme}.jpg"), quality=90, optimize=True)
        im.save(os.path.join(PRO, f"game_{name}.jpg"), quality=90, optimize=True)
        print("ok", name, im.size)


if __name__ == "__main__":
    main(sys.argv[1:])
