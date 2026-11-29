"""Pack LinkedIn : quatre carrousels de PNG 1080x1350 (portrait), une couverture 1200x627 par post et un PDF multi-pages par carrousel.

    python tools/capture_game.py && python tools/draw_architecture.py && python tools/draw_budget_100.py && python tools/draw_throughput.py \\
        && python tools/draw_limits.py && python tools/draw_circuits.py && python tools/make_evolution_gif.py   # produit les sources
    python tools/make_linkedin_pack.py [dossier_de_sortie]

Sortie par défaut : docs/media/pro/linkedin/post{1..4}/slide_{1..n}.png, cover.png, carousel.pdf. Toutes les diapositives sont dessinées avec
tools/handdraw.py (même palette et mêmes polices que les figures du dépôt) ; les captures du jeu et les figures viennent de docs/media/pro/
(les images « génération 1 » et « génération 32 » de la diapositive 2 du post 1 viennent de target/shots/evo, produit par make_evolution_gif.py).
Chaque chiffre affiché vient d'un fichier du dépôt (voir les en-têtes de draw_*.py) :
  débit : benchmarks/throughput_compare.md (dont les temps par décision : 3 547 ns avant, 1 863 à 1 902 ns après) ;
  budget : benchmarks/fresh5000/jeu1_100seeds.json (valeurs p recalculées ici) ; limites : docs/SCIENCE.md et docs/NIGHT_REPORT.md.
"""
import json
import os
import sys

from PIL import Image

sys.path.insert(0, os.path.dirname(__file__))
from budget_stats import mannwhitney  # noqa: E402
from handdraw import BLUE, GREEN, INK, ORANGE, RED, Sheet  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
PRO = os.path.join(ROOT, "docs", "media", "pro")
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(PRO, "linkedin")
REPO = "github.com/AstroQuestStudio/NEUROAPEX"
GREY = (90, 94, 112)
BODY = (50, 54, 70)
PURPLE, SKY, GOLD = (150, 88, 210), (70, 130, 220), (226, 176, 20)
W, H = 1080, 1350
MX = 56  # marge
CW = W - 2 * MX  # largeur utile
BOTTOM = 1262  # le pied de page commence à 1284
YELLOW, MINT, ROSE, CREAM, SKYBG = (255, 226, 92), (200, 240, 214), (255, 206, 196), (255, 244, 190), (226, 238, 255)


def img(path, crop=None, width=None, height=None):
    im = Image.open(path).convert("RGB")
    if crop:
        im = im.crop(crop)
    if width and not height:
        height = round(im.height * width / im.width)
    if height and not width:
        width = round(im.width * height / im.height)
    return im.resize((width, height), Image.LANCZOS)


def paste(sh, im, x, y, border=3.4):
    sh.img.paste(im.resize((im.width * sh.s, im.height * sh.s), Image.LANCZOS), (int(x * sh.s), int(y * sh.s)))
    sh.rect(x, y, im.width, im.height, INK, border, wob=1.4)


def centered(sh, im, y_from, y_to=BOTTOM):
    """Colle `im` centrée horizontalement et verticalement entre y_from et y_to ; renvoie son y."""
    y = y_from + max((y_to - y_from - im.height) / 2, 8)
    paste(sh, im, (W - im.width) / 2, y)
    return y


def frame_slide(idx, total, seed):
    sh = Sheet(W, H, scale=2, seed=seed)
    sh.text(MX, 38, "NEUROAPEX", 38, INK, bold=True)
    sh.line((MX, 88), (MX + 214, 87), RED, 4.0)
    sh.text(W - MX, 44, f"{idx} / {total}", 30, GREY, anchor="ra")
    sh.line((MX, 1284), (W - MX, 1283), (210, 214, 224), 2.5, 1.0, 1)
    sh.text(W / 2, 1296, REPO, 32, GREY, anchor="ma")
    return sh


def title(sh, lines, y, size=104, hl=YELLOW, x=MX):
    for k, ln in enumerate(lines):
        w = sh.text_width(ln, size, True)
        sh.highlight(x - 8, y + k * size * 1.08 + size * 0.14, w + 20, size * 0.82, hl)
        sh.text(x, y + k * size * 1.08, ln, size, INK, bold=True)
    return y + len(lines) * size * 1.08 + 18


def sub(sh, s, y, size=44, col=BODY, width=CW, x=MX):
    return sh.wrap(x, y, s, width, size, col, leading=1.22) + 10


def url_box(sh, y, size=46, hl=(255, 238, 150)):
    w = sh.text_width(REPO, size, True)
    sh.highlight(W / 2 - w / 2 - 18, y + size * 0.1, w + 36, size * 1.05, hl)
    sh.text(W / 2, y, REPO, size, INK, bold=True, anchor="ma")


def big_die(sh, x, y, n, size):
    sh.rect(x, y, size, size, INK, 4.0, fill=(255, 255, 255), wob=2.0)
    pips = {2: [(.27, .27), (.73, .73)], 5: [(.27, .27), (.73, .27), (.5, .5), (.27, .73), (.73, .73)],
            6: [(.27, .2), (.73, .2), (.27, .5), (.73, .5), (.27, .8), (.73, .8)], 1: [(.5, .5)]}[n]
    for px, py in pips:
        sh.ellipse(x + px * size, y + py * size, size * 0.075, size * 0.075, INK, 2.0, fill=INK)


def draw_circuit(sh, c, ox, oy, box, label_size=34):
    pts = c["points_m"]
    scale = box / max(c["extent_m"])
    P = [(ox + x * scale, oy + y * scale) for x, y in pts]
    sh.poly(P, INK, 5.0, closed=True, wob=0.45)
    sh.ellipse(P[0][0], P[0][1], 7, 7, INK, 2.2, fill=RED)
    lv = c.get("levels")
    if lv:
        br = [P[i] for i in range(len(P)) if lv[i] == 1]
        if len(br) > 1:
            sh.poly(br, RED, 9.0, closed=False, wob=0.2)


# ======================================================================================================
# POST 1 : 150 tiny brains learn to drive on real circuits
# ======================================================================================================
def post1():
    total = 6
    out = []
    # 1
    sh = frame_slide(1, total, 101)
    yy = title(sh, ["150 tiny brains", "learn to drive", "on real circuits"], 120, 98)
    yy = sub(sh, "Neuroevolution, in Rust. No ML framework.", yy, 44)
    centered(sh, img(os.path.join(PRO, "game_sandbox.jpg"), (240, 0, 1680, 1080), width=900), yy + 10)
    out.append(sh)
    # 2
    sh = frame_slide(2, total, 102)
    yy = title(sh, ["They start clueless.", "They end fast."], 120, 84)
    f1 = os.path.join(ROOT, "target", "shots", "evo", "zandvoort_g01_3.png")
    f2 = os.path.join(ROOT, "target", "shots", "evo", "zandvoort_g32_3.png")
    box = (0, 110, 1920, 110 + 760)
    ih = round(912 * 760 / 1920)
    paste(sh, img(f1, box, width=912), MX + 24, 356)
    paste(sh, img(f2, box, width=912), MX + 24, 356 + ih + 92)
    sh.highlight(MX + 24, 316, 470, 40, YELLOW)
    sh.text(MX + 34, 310, "Generation 1: no lap yet", 34, INK, bold=True)
    sh.highlight(MX + 24, 316 + ih + 92, 560, 40, MINT)
    sh.text(MX + 34, 310 + ih + 92, "Generation 32: lap in 43.78 s", 34, INK, bold=True)
    sh.text(MX + 24, 356 + ih * 2 + 92 + 14, "Zandvoort, a real circuit. 150 cars, real captures of the game.", 28, GREY)
    out.append(sh)
    # 3
    sh = frame_slide(3, total, 103)
    yy = title(sh, ["A brain is tiny:", "24 numbers in,", "3 out."], 120, 88)
    yy = sub(sh, "It sees 9 rays, its speed and the curve ahead. It chooses steering, throttle and boost.", yy, 40)
    centered(sh, img(os.path.join(PRO, "architecture.png"), (352, 232, 942, 648), width=CW - 12), yy + 10)
    out.append(sh)
    # 4 : six circuits dessinés en grand, depuis les données
    sh = frame_slide(4, total, 104)
    yy = title(sh, ["36 real circuits."], 120, 104)
    yy = sub(sh, "Traced from real data (OpenStreetMap), with their official lengths.", yy, 40)
    data = json.load(open(os.path.join(ROOT, "data", "real_circuits.json"), encoding="utf-8"))
    by = {c["slug"]: c for c in data["circuits"]}
    names = {"monza": "Monza", "spa": "Spa-Francorchamps", "suzuka": "Suzuka", "monaco": "Monaco", "silverstone": "Silverstone", "baku": "Baku"}
    top = yy + 20
    ch = (BOTTOM - 70 - top) / 2
    for k, slug in enumerate(("monza", "spa", "suzuka", "monaco", "silverstone", "baku")):
        c = by[slug]
        cx = MX + 160 + (k % 3) * 320
        cy = top + (k // 3) * ch
        draw_circuit(sh, c, cx, cy + ch * 0.38, 200)
        sh.text(cx, cy + ch - 78, names[slug], 34, INK, bold=True, anchor="ma")
        sh.text(cx, cy + ch - 40, f"{c['real_length_m'] / 1000:.2f} km", 30, GREY, anchor="ma")
    sh.text(W / 2, BOTTOM - 24, "...and 30 more. Suzuka's red stretch is a bridge.", 32, GREY, anchor="ma")
    out.append(sh)
    # 5
    sh = frame_slide(5, total, 105)
    yy = title(sh, ["Suzuka crosses", "itself on a bridge."], 120, 90)
    yy = sub(sh, "The engine handles two levels: cars pass under and over.", yy, 42)
    y = centered(sh, img(os.path.join(PRO, "game_suzuka_bridge.jpg"), (240, 0, 1680, 1080), width=900), yy + 6, BOTTOM - 50)
    sh.text(MX + 6, y + 675 + 18, "A real capture. The red car is on the deck, the others drive below.", 28, GREY)
    out.append(sh)
    # 6
    sh = frame_slide(6, total, 106)
    yy = title(sh, ["Open source."], 170, 112, hl=MINT)
    yy = sub(sh, "Rust, wgpu, no ML framework. Everything runs on your PC.", yy + 10, 52)
    sh.car(W / 2, 790, 0.0, 5.2, RED)
    url_box(sh, 1010, 46)
    sh.text(W / 2, 1110, "Code, benchmarks and every raw result.", 38, GREY, anchor="ma")
    out.append(sh)
    return out


# ======================================================================================================
# POST 2 : How to prove an AI driver is better, not just lucky
# ======================================================================================================
def post2():
    total = 7
    out = []
    data = json.load(open(os.path.join(ROOT, "benchmarks", "fresh5000", "jeu1_100seeds.json"), encoding="utf-8"))

    def cfg(apex, pop):
        return next(c for c in data["configs"] if (c["name"] == "Apex Evolution") == apex and c["population"] == pop and c["racing_cull"])

    ap, mu = cfg(True, 150), cfg(False, 100)
    pv = [mannwhitney(ap["per_seed"][k], mu["per_seed"][k])[0] for k in range(4)]
    proto = os.path.join(ROOT, "docs", "media", "protocol.png")
    # 1
    sh = frame_slide(1, total, 201)
    yy = title(sh, ["Better,", "or just lucky?"], 150, 124)
    yy = sub(sh, "How to prove an AI driver is better.", yy + 10, 56)
    for k, n in enumerate((5, 2, 6)):
        big_die(sh, 70 + k * 330, 790 + (k % 2) * 70 - 20, n, 270 if k != 1 else 250)
    sh.text(W / 2, 1160, "One lucky run proves nothing.", 54, RED, bold=True, anchor="ma")
    out.append(sh)
    # 2
    sh = frame_slide(2, total, 202)
    yy = title(sh, ["Freeze the exam", "before you start."], 120, 90)
    yy = sub(sh, "Split the circuits once. Never tune on the test.", yy, 44)
    im = img(proto, (52, 200, 798, 540), width=CW)
    y = centered(sh, im, yy + 6, BOTTOM - 190)
    sh.text(MX, y + im.height + 28, "39 circuits: 25 train, 7 validation, 7 test.", 38, INK, bold=True)
    sh.text(MX, y + im.height + 82, "Every method gets the same simulated work.", 38, BODY)
    out.append(sh)
    # 3
    sh = frame_slide(3, total, 203)
    yy = title(sh, ["Ten seeds.", "Honest statistics."], 120, 90)
    yy = sub(sh, "One lucky run proves nothing.", yy, 44)
    im = img(proto, (838, 200, 1580, 540), width=CW)
    y = centered(sh, im, yy + 6, BOTTOM - 190)
    sh.text(MX, y + im.height + 28, "Median and a 95 % interval.", 38, INK, bold=True)
    sh.text(MX, y + im.height + 82, "Above p = 0.05 we write \"cannot tell\".", 38, BODY)
    out.append(sh)
    # 4
    sh = frame_slide(4, total, 204)
    yy = title(sh, ["100 fresh seeds.", "Equal work."], 120, 98)
    yy = sub(sh, "Median best lap, same circuit, same simulation budget.", yy, 40)
    centered(sh, img(os.path.join(PRO, "budget_100seeds.png"), (50, 190, 1075, 910), width=CW), yy + 6)
    out.append(sh)
    # 5
    sh = frame_slide(5, total, 205)
    yy = title(sh, ["Clearly better early.", "Tied at the end."], 120, 86)
    yy = sub(sh, "Apex 150 against mu+lambda 100: p-value at each budget.", yy, 40)
    y0 = yy + 30
    for k, (m, p_) in enumerate(zip((2, 4, 8, 12), pv)):
        x = MX + 10 + k * 245
        col = GREEN if p_ < 0.05 else ORANGE
        sh.rect(x, y0, 215, 400, INK, 3.4, fill=(255, 255, 255), wob=2.2)
        sh.text(x + 107, y0 + 30, f"{m} M", 56, INK, bold=True, anchor="ma")
        sh.text(x + 107, y0 + 120, "< 0.0005" if p_ < 0.0005 else f"{p_:.3f}", 40 if p_ < 0.0005 else 52, col, bold=True, anchor="ma")
        if p_ < 0.05:
            sh.check(x + 72, y0 + 240, 72, GREEN)
        else:
            sh.text(x + 107, y0 + 220, "?", 130, ORANGE, bold=True, anchor="ma")
    y1 = y0 + 440
    sh.highlight(MX, y1, CW, 200, CREAM)
    sh.text(MX + 20, y1 + 14, "Below 0.05: a real difference.", 42, GREEN, bold=True)
    sh.text(MX + 20, y1 + 70, "At 12 M, p = 0.246: same ceiling.", 42, ORANGE, bold=True)
    sh.text(MX + 20, y1 + 126, "Apex just gets there sooner.", 42, INK, bold=True)
    out.append(sh)
    # 6 : ce qui n'a pas marché, en quatre gros chiffres
    sh = frame_slide(6, total, 206)
    yy = title(sh, ["What did", "NOT work."], 120, 98, hl=ROSE)
    yy = sub(sh, "We published the failures too.", yy, 46)
    stats = [("0 / 34", RED, "real circuits finished by a driver trained on the game's tracks"),
             ("p = 0.246", ORANGE, "the edge over mu+lambda at 12 M is not significant"),
             ("6 of 7", ORANGE, "tuning ideas from one night were dropped"),
             ("1 in 30", RED, "runs never finish a first lap, on some circuits")]
    bh = (BOTTOM - (yy + 14) - 30) / 2
    for k, (big, col, txt) in enumerate(stats):
        x = MX + (k % 2) * (CW / 2 + 8)
        y = yy + 14 + (k // 2) * (bh + 30)
        w = CW / 2 - 8
        sh.rect(x, y, w, bh, INK, 3.4, fill=(255, 255, 255), wob=2.2)
        sh.text(x + 20, y + 16, big, 92 if len(big) < 8 else 80, col, bold=True)
        sh.wrap(x + 22, y + 140, txt, w - 44, 34, BODY, leading=1.18)
    out.append(sh)
    # 7
    sh = frame_slide(7, total, 207)
    yy = title(sh, ["A result you", "cannot break", "is not a result."], 150, 100)
    yy = sub(sh, "Protocol, raw data and negative results are all in the repository.", yy + 20, 46)
    url_box(sh, 960, 46)
    out.append(sh)
    return out


# ======================================================================================================
# POST 3 : Rust, +46 to +48 % throughput without changing one bit
# ======================================================================================================
def post3():
    total = 6
    out = []
    # 1
    sh = frame_slide(1, total, 301)
    sh.text(MX, 130, "Rust:", 70, GREY, bold=True)
    yy = title(sh, ["+46 % to", "+48 %"], 210, 150, hl=MINT)
    yy = sub(sh, "More cars simulated per second. Without changing one bit of the result.", yy + 36, 50)
    base = 1190
    for k, (hh, col) in enumerate(((230, (176, 180, 194)), (336, RED))):
        x = 190 + k * 360
        sh.rect(x, base - hh, 260, hh, INK, 3.4, fill=col, wob=1.8)
    sh.text(320, base + 10, "before", 34, GREY, anchor="ma")
    sh.text(680, base + 10, "after", 34, INK, anchor="ma")
    out.append(sh)
    # 2
    sh = frame_slide(2, total, 302)
    yy = title(sh, ["5,000 cars,", "before and after."], 120, 92)
    yy = sub(sh, "Million car-ticks per second. One laptop, median of 3 runs.", yy, 38)
    centered(sh, img(os.path.join(PRO, "throughput.png"), (50, 190, 1030, 895), width=CW), yy + 6)
    out.append(sh)
    # 3
    sh = frame_slide(3, total, 303)
    yy = title(sh, ["Same bits."], 120, 120)
    yy = sub(sh, "Same seed, same race, same state fingerprint. On 1 thread and on 6.", yy, 46)
    for k, lab in enumerate(("1 thread", "6 threads")):
        y = yy + 40 + k * 300
        sh.rect(MX, y, CW, 220, INK, 3.4, fill=(255, 255, 255), wob=2.2)
        sh.text(MX + 30, y + 24, lab, 40, GREY)
        sh.text(W / 2, y + 86, "024cf669be4d37bf", 92, INK, bold=True, anchor="ma")
    ym = yy + 40 + 220 + 40
    sh.line((W / 2 - 40, ym), (W / 2 + 40, ym - 2), GREEN, 11.0, 0.6, 1)
    sh.line((W / 2 - 40, ym + 26), (W / 2 + 40, ym + 24), GREEN, 11.0, 0.6, 1)
    sh.highlight(MX, 1130, CW, 96, MINT)
    sh.text(W / 2, 1146, "Faster code, not different code.", 54, INK, bold=True, anchor="ma")
    out.append(sh)
    # 4
    sh = frame_slide(4, total, 304)
    yy = title(sh, ["Rays were 79 %", "of every decision."], 120, 92)
    yy = sub(sh, "One decision, in nanoseconds. Before and after vectorising.", yy, 42)
    parts = [(2817, RED), (384, ORANGE), (134, GOLD), (3547 - 2817 - 384 - 134, GREY)]
    bw = CW
    y = yy + 50
    sh.text(MX, y, "before: 3,547 ns", 42, INK, bold=True)
    cur = MX
    for v, col in parts:
        w_ = bw * v / 3547
        sh.rect(cur, y + 64, w_, 130, INK, 3.0, fill=col, wob=1.2)
        cur += w_
    sh.text(MX + bw * 2817 / 3547 / 2, y + 108, "rays 2,817 ns", 40, (255, 255, 255), bold=True, anchor="ma")
    y2 = y + 290
    sh.text(MX, y2, "after: 1,863 to 1,902 ns", 42, INK, bold=True)
    cur = MX
    for v, col in [(1400, RED), (1883 - 1400, GREY)]:
        w_ = bw * v / 3547
        sh.rect(cur, y2 + 64, w_, 130, INK, 3.0, fill=col, wob=1.2)
        cur += w_
    sh.text(MX + bw * 1400 / 3547 / 2, y2 + 108, "rays 1,357-1,445", 34, (255, 255, 255), bold=True, anchor="ma")
    sh.text(MX + bw * 0.58, y2 + 108, "about half the time", 40, GREEN, bold=True)
    sh.text(MX, y2 + 250, "Network, curve and physics are the other 21 %.", 34, GREY)
    out.append(sh)
    # 5
    sh = frame_slide(5, total, 305)
    yy = title(sh, ["Eight at a time."], 120, 112)
    yy = sub(sh, "AVX2 vector registers hold eight numbers: eight rays, or eight neurons.", yy, 44)
    y = yy + 36
    for row, (lab, col) in enumerate((("8 rays", RED), ("8 neurons", ORANGE))):
        yr = y + row * 260
        sh.text(MX, yr, lab, 44, INK, bold=True)
        for k in range(8):
            x = MX + 6 + k * 120
            sh.rect(x, yr + 66, 98, 124, INK, 3.2, fill=col, wob=1.4)
            sh.text(x + 49, yr + 128, str(k + 1), 54, (255, 255, 255), bold=True, anchor="mm")
    yb = y + 540
    sh.highlight(MX, yb, CW, 200, SKYBG)
    sh.text(MX + 24, yb + 14, "The network alone: 2.1x to 3.3x faster.", 44, INK, bold=True)
    sh.text(MX + 24, yb + 80, "Same operations, same order,", 40, BODY)
    sh.text(MX + 24, yb + 128, "so exactly the same result.", 40, BODY)
    out.append(sh)
    # 6
    sh = frame_slide(6, total, 306)
    yy = title(sh, ["Measured on", "one laptop."], 130, 100)
    yy = sub(sh, "Reproduce it yourself:", yy + 10, 50)
    sh.rect(MX, yy + 30, CW, 270, (30, 32, 44), 3.0, fill=(30, 32, 44), wob=1.4)
    for k, ln in enumerate(("apex_lab throughput", "  --population 5000", "  --ticks 600 --hz 60")):
        sh.text(MX + 28, yy + 56 + k * 72, ln, 52, (255, 226, 92), anchor="la")
    sh.text(MX, yy + 336, "Details: benchmarks/throughput_compare.md", 36, GREY)
    url_box(sh, yy + 450, 44)
    out.append(sh)
    return out


# ======================================================================================================
# POST 4 : Try it, the Windows release
# ======================================================================================================
def post4():
    total = 6
    out = []
    # 1
    sh = frame_slide(1, total, 401)
    yy = title(sh, ["Try it.", "On Windows."], 120, 130)
    yy = sub(sh, "Download, unzip, press Play.", yy + 6, 54)
    centered(sh, img(os.path.join(PRO, "game_menu.jpg"), (0, 0, 1440, 1080), width=900), yy + 6)
    out.append(sh)
    # 2
    sh = frame_slide(2, total, 402)
    yy = title(sh, ["Watch 150", "drivers learn."], 120, 98)
    yy = sub(sh, "Pick a real circuit and press Train.", yy, 44)
    y = centered(sh, img(os.path.join(PRO, "game_sandbox.jpg"), (240, 0, 1680, 1080), width=860), yy + 6, BOTTOM - 44)
    sh.text(MX + 20, y + 645 + 14, "Spa-Francorchamps, generation 34. A real capture.", 28, GREY)
    out.append(sh)
    # 3
    sh = frame_slide(3, total, 403)
    yy = title(sh, ["Open any", "driver's brain."], 120, 98)
    yy = sub(sh, "Live network, speed trace and the learning curve.", yy, 44)
    centered(sh, img(os.path.join(PRO, "game_drawer_brain.jpg"), (100, 90, 1500, 1060), width=CW), yy + 6)
    out.append(sh)
    # 4
    sh = frame_slide(4, total, 404)
    yy = title(sh, ["36 real circuits,", "one click."], 120, 98)
    yy = sub(sh, "Monza, Spa, Suzuka, Monaco and 32 more.", yy, 44)
    centered(sh, img(os.path.join(PRO, "game_campaign.jpg"), (0, 170, 1440, 1070), width=CW), yy + 6)
    out.append(sh)
    # 5
    sh = frame_slide(5, total, 405)
    yy = title(sh, ["Download in", "three steps."], 120, 100)
    steps = [
        (BLUE, "Open the Releases page of", "github.com/AstroQuestStudio/NEUROAPEX"),
        (GREEN, "Download the Windows zip.", ""),
        (ORANGE, "Unzip it and run", "neuroapex.exe"),
    ]
    y0 = yy + 40
    for k, (col, l1, l2) in enumerate(steps):
        y = y0 + k * 225
        sh.rect(MX, y, CW, 185, INK, 3.4, fill=(255, 255, 255), wob=2.2)
        sh.ellipse(MX + 70, y + 92, 44, 44, INK, 3.2, fill=col)
        sh.text(MX + 70, y + 88, str(k + 1), 58, (255, 255, 255), bold=True, anchor="mm")
        sh.text(MX + 146, y + 30 if l2 else y + 62, l1, 42, INK)
        if l2:
            sh.text(MX + 146, y + 92, l2, 40 if k == 0 else 56, INK, bold=True)
    sh.text(W / 2, y0 + 3 * 225 + 24, "Or build it: cargo build --release", 40, GREY, anchor="ma")
    out.append(sh)
    # 6
    sh = frame_slide(6, total, 406)
    yy = title(sh, ["Press Play."], 170, 140, hl=MINT)
    yy = sub(sh, "Bugs, ideas, circuits to add: open an issue.", yy + 20, 52)
    sh.car(W / 2, 790, 0.0, 5.2, RED)
    url_box(sh, 1010, 46)
    sh.text(W / 2, 1110, "Rust, wgpu, MIT licence.", 40, GREY, anchor="ma")
    out.append(sh)
    return out


# ======================================================================================================
# couvertures 1200x627
# ======================================================================================================
def cover(lines, subtitle, image, seed, hl=YELLOW, size=72, crop=None):
    sh = Sheet(1200, 627, scale=2, seed=seed)
    sh.text(48, 30, "NEUROAPEX", 34, INK, bold=True)
    sh.line((48, 74), (240, 73), RED, 4.0)
    y = 120
    for k, ln in enumerate(lines):
        w = sh.text_width(ln, size, True)
        sh.highlight(40, y + k * size * 1.06 + size * 0.14, w + 20, size * 0.82, hl)
        sh.text(48, y + k * size * 1.06, ln, size, INK, bold=True)
    y += len(lines) * size * 1.06 + 16
    sh.wrap(48, y, subtitle, 520, 34, BODY, leading=1.2)
    im = img(image, crop, width=560)
    paste(sh, im, 608, (627 - im.height) / 2)
    sh.text(48, 574, REPO, 28, GREY)
    return sh


def covers():
    return {
        1: cover(["150 tiny brains", "learn to drive", "on real circuits"], "Neuroevolution in Rust, on 36 real circuits.",
                 os.path.join(PRO, "game_sandbox.jpg"), 111, size=64, crop=(500, 60, 1440, 880)),
        2: cover(["Better,", "or just lucky?"], "How to prove an AI driver is better.", os.path.join(PRO, "budget_100seeds.png"), 112,
                 size=80, crop=(50, 190, 1075, 910)),
        3: cover(["+46 % to +48 %", "throughput"], "Rust, vectorised, and still identical to the bit.", os.path.join(PRO, "throughput.png"), 113,
                 hl=MINT, size=70, crop=(50, 190, 1030, 895)),
        4: cover(["Try it.", "On Windows."], "Download the release, pick a circuit, press Play.", os.path.join(PRO, "game_menu.jpg"), 114,
                 size=80, hl=MINT, crop=(0, 0, 1440, 1080)),
    }


def save_post(n, slides, cover_sheet):
    d = os.path.join(OUT, f"post{n}")
    os.makedirs(d, exist_ok=True)
    pages = []
    for k, sh in enumerate(slides, start=1):
        im = sh.save(os.path.join(d, f"slide_{k}.png"))
        pages.append(im.convert("RGB"))
    cover_sheet.save(os.path.join(d, "cover.png"))
    pages[0].save(os.path.join(d, "carousel.pdf"), save_all=True, append_images=pages[1:], resolution=150.0, quality=92)
    print("post", n, len(pages), "slides")


if __name__ == "__main__":
    cv = covers()
    for n, fn in enumerate((post1, post2, post3, post4), start=1):
        save_post(n, fn(), cv[n])
    print("ok ->", OUT)
