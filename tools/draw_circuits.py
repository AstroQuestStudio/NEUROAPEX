"""Dessine la planche des circuits réels (docs/media/real_circuits.png) à partir de data/real_circuits.json.
Aucune forme n'est saisie à la main : ce sont les lignes centrales OpenStreetMap, chacune ajustée à sa case (la longueur officielle
est écrite sous le nom). Écrit docs/media/real_circuits.png (README) et docs/media/pro/real_circuits.png (pack LinkedIn).

    python tools/draw_circuits.py
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from handdraw import GREEN, INK, RED, Sheet  # noqa: E402

ROOT = os.path.join(os.path.dirname(__file__), "..")
data = json.load(open(os.path.join(ROOT, "data", "real_circuits.json"), encoding="utf-8"))
cs = data["circuits"]

SHORT = {
    "monza": "Monza", "redbullring": "Red Bull Ring", "spa": "Spa-Francorchamps", "silverstone": "Silverstone",
    "bahrain": "Bahrain", "jeddah": "Jeddah", "shanghai": "Shanghai", "miami": "Miami", "imola": "Imola",
    "montreal": "Montreal", "barcelona": "Barcelona", "hungaroring": "Hungaroring", "zandvoort": "Zandvoort",
    "cota": "Austin (COTA)", "mexico": "Mexico City", "interlagos": "Interlagos", "lusail": "Lusail",
    "yasmarina": "Yas Marina", "mugello": "Mugello", "portimao": "Portimao", "hockenheim": "Hockenheim",
    "nurburgring": "Nurburgring GP", "sepang": "Sepang", "istanbul": "Istanbul Park", "kyalami": "Kyalami",
    "fuji": "Fuji", "lagunaseca": "Laguna Seca", "watkinsglen": "Watkins Glen", "monaco": "Monaco", "albertpark": "Melbourne",
    "baku": "Baku", "suzuka": "Suzuka", "marinabay": "Singapore", "lasvegas": "Las Vegas", "lemans": "Le Mans", "paulricard": "Paul Ricard",
}

COLS = 6
CELL = 253
rows = (len(cs) + COLS - 1) // COLS
W = COLS * CELL + 82
H = 230 + rows * (CELL + 12) + 70
sh = Sheet(W, H, scale=2, seed=47)
TITLE = f"{len(cs)} real circuits, traced from real data"
sh.highlight(52, 58, sh.text_width(TITLE, 62, True) + 24, 54)
sh.text(60, 30, TITLE, 62, INK, bold=True)
sh.text(64, 122, "Centre lines from OpenStreetMap, each drawn to fit its box (not to a common scale). The length under each name is the official one.", 24, (70, 74, 92))
sh.line((60, 164), (640, 162), RED, 4.5)

for k, c in enumerate(cs):
    col, row = k % COLS, k // COLS
    ox = 41 + col * CELL + CELL / 2
    oy = 200 + row * (CELL + 12) + CELL / 2 - 6
    pts = c["points_m"]
    scale = (CELL - 104) / max(c["extent_m"])  # chaque circuit remplit sa case : la longueur est dans l'étiquette
    P = [(ox + x * scale, oy + y * scale) for x, y in pts]
    sh.poly(P, INK, 3.0, closed=True, wob=0.35)
    sh.ellipse(P[0][0], P[0][1], 4.2, 4.2, INK, 1.8, fill=RED)
    lv = c.get("levels")
    if lv:  # le tablier du pont (niveau 1) est repassé en rouge
        br = [P[i] for i in range(len(P)) if lv[i] == 1]
        if len(br) > 1:
            sh.poly(br, RED, 5.0, closed=False, wob=0.2)
    label = SHORT.get(c["slug"], c["name"])
    sh.text(ox, oy + CELL / 2 - 44, label, 23, INK, bold=True, anchor="ma")
    sh.text(ox, oy + CELL / 2 - 16, f"{c['real_length_m'] / 1000:.2f} km", 21, (90, 94, 112), anchor="ma")
    if lv and any(v == 1 for v in lv):
        bi = [i for i in range(len(P)) if lv[i] == 1]
        bx, by = P[bi[len(bi) // 2]]
        sh.ellipse(bx, by, 17, 17, RED, 2.4)
        sh.arrow((bx - 60, by - 62), (bx - 14, by - 14), RED, 2.6)
        sh.text(bx - 62, by - 88, "bridge", 22, RED, bold=True, anchor="ra")
sh.text(60, H - 44, "Red dot = start of the traced loop. Suzuka's red stretch is the bridge (two-level crossing). Data: OpenStreetMap contributors (ODbL), see docs/CIRCUITS.md.", 19, (110, 114, 130))
img = sh.save(os.path.join(ROOT, "docs", "media", "real_circuits.png"))
os.makedirs(os.path.join(ROOT, "docs", "media", "pro"), exist_ok=True)
img.save(os.path.join(ROOT, "docs", "media", "pro", "real_circuits.png"), optimize=True)
print("ok", len(cs))
