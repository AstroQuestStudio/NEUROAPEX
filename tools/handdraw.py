"""Petit moteur de dessin « à la main » (Pillow) : traits tremblés, rectangles irréguliers, flèches,
écriture manuscrite. Sert à produire les schémas du dépôt sans qu'ils aient l'air de graphiques générés.

Tout est dessiné en sur-échantillonnage puis réduit, pour un trait lisse mais jamais parfaitement droit.
"""
import math
import random

from PIL import Image, ImageDraw, ImageFont

FONT_HAND = "C:/Windows/Fonts/Inkfree.ttf"
FONT_BOLD = "C:/Windows/Fonts/BRADHITC.TTF"

INK = (34, 36, 48)
BLUE = (38, 84, 190)
RED = (214, 64, 52)
GREEN = (40, 150, 96)
ORANGE = (240, 140, 30)
HIGHLIGHT = (255, 226, 92)
PAPER = (255, 255, 255)


class Sheet:
    def __init__(self, w: int, h: int, scale: int = 2, seed: int = 7, bg=PAPER):
        self.w, self.h, self.s = w, h, scale
        self.img = Image.new("RGB", (w * scale, h * scale), bg)
        self.d = ImageDraw.Draw(self.img)
        self.rnd = random.Random(seed)

    # ---- primitives -------------------------------------------------------------------------------
    def _j(self, a: float = 1.6) -> float:
        return self.rnd.uniform(-a, a) * self.s

    def line(self, p0, p1, color=INK, width=3.0, wob=1.8, passes=2):
        """Trait de feutre : deux passages légèrement décalés, courbure aléatoire."""
        (x0, y0), (x1, y1) = p0, p1
        for _ in range(passes):
            n = max(int(math.hypot(x1 - x0, y1 - y0) / 18), 2)
            bend = self.rnd.uniform(-1, 1) * 3.0 * wob
            pts = []
            for i in range(n + 1):
                t = i / n
                bx = (x0 + (x1 - x0) * t) * self.s
                by = (y0 + (y1 - y0) * t) * self.s
                off = math.sin(t * math.pi) * bend * self.s
                nx, ny = -(y1 - y0), (x1 - x0)
                ln = math.hypot(nx, ny) or 1.0
                pts.append((bx + nx / ln * off + self._j(wob * 0.4), by + ny / ln * off + self._j(wob * 0.4)))
            self.d.line(pts, fill=color, width=max(int(width * self.s), 1), joint="curve")

    def poly(self, pts, color=INK, width=3.0, closed=True, wob=1.8):
        seq = list(pts) + ([pts[0]] if closed else [])
        for a, b in zip(seq, seq[1:]):
            self.line(a, b, color, width, wob)

    def rect(self, x, y, w, h, color=INK, width=3.0, fill=None, wob=2.0):
        if fill is not None:
            r = 3
            self.d.polygon(
                [((x + self._j(r) / self.s) * self.s, (y + self._j(r) / self.s) * self.s),
                 ((x + w) * self.s + self._j(r), y * self.s + self._j(r)),
                 ((x + w) * self.s + self._j(r), (y + h) * self.s + self._j(r)),
                 (x * self.s + self._j(r), (y + h) * self.s + self._j(r))],
                fill=fill,
            )
        self.poly([(x, y), (x + w, y), (x + w, y + h), (x, y + h)], color, width, True, wob)

    def ellipse(self, cx, cy, rx, ry, color=INK, width=3.0, fill=None):
        if fill is not None:
            self.d.ellipse([(cx - rx) * self.s, (cy - ry) * self.s, (cx + rx) * self.s, (cy + ry) * self.s], fill=fill)
        for _ in range(2):
            ph = self.rnd.uniform(0, math.tau)
            pts = []
            for i in range(0, 41):
                a = ph + i / 40 * (math.tau + 0.25)
                k = 1 + self.rnd.uniform(-0.02, 0.02)
                pts.append(((cx + math.cos(a) * rx * k) * self.s, (cy + math.sin(a) * ry * k) * self.s))
            self.d.line(pts, fill=color, width=max(int(width * self.s), 1), joint="curve")

    def arrow(self, p0, p1, color=INK, width=3.0):
        self.line(p0, p1, color, width)
        (x0, y0), (x1, y1) = p0, p1
        a = math.atan2(y1 - y0, x1 - x0)
        for da in (2.6, -2.6):
            self.line((x1, y1), (x1 + math.cos(a + da) * 16, y1 + math.sin(a + da) * 16), color, width, wob=0.6, passes=1)

    def highlight(self, x, y, w, h, color=HIGHLIGHT):
        """Surligneur : bande jaune légèrement penchée derrière le texte."""
        t = self.rnd.uniform(-2, 2)
        self.d.polygon(
            [(x * self.s, (y + t) * self.s), ((x + w) * self.s, (y - t) * self.s),
             ((x + w) * self.s, (y + h - t) * self.s), (x * self.s, (y + h + t) * self.s)],
            fill=color,
        )

    def text(self, x, y, s, size=28, color=INK, bold=False, anchor="la"):
        font = ImageFont.truetype(FONT_BOLD if bold else FONT_HAND, int(size * self.s))
        offs = [(0, 0), (0.9, 0), (0, 0.9), (0.9, 0.9)] if bold else [(0, 0)]
        for ox, oy in offs:
            self.d.text(((x + ox) * self.s, (y + oy) * self.s), s, font=font, fill=color, anchor=anchor)

    def text_width(self, s, size=28, bold=False) -> float:
        font = ImageFont.truetype(FONT_BOLD if bold else FONT_HAND, int(size * self.s))
        return font.getlength(s) / self.s

    def wrap(self, x, y, s, width, size=22, color=INK, leading=1.18, bold=False):
        words, line, yy = s.split(), "", y
        for wd in words:
            test = (line + " " + wd).strip()
            if self.text_width(test, size, bold) > width and line:
                self.text(x, yy, line, size, color, bold)
                yy += size * leading
                line = wd
            else:
                line = test
        if line:
            self.text(x, yy, line, size, color, bold)
            yy += size * leading
        return yy

    # ---- doodles ----------------------------------------------------------------------------------
    def car(self, cx, cy, ang=0.0, size=1.0, color=RED):
        """Voiture de course vue de dessus : nez fin, ailerons, quatre roues pleines, cockpit.
        Les traits suivent la taille (un trait trop épais à petite échelle donnait des taches)."""
        ow = max(1.5, 2.8 * size)  # épaisseur du contour

        def tr(p):
            x, y = p[0] * size, p[1] * size
            return (cx + x * math.cos(ang) - y * math.sin(ang), cy + x * math.sin(ang) + y * math.cos(ang))

        def fill_poly(pts, col):
            self.d.polygon([(tr(p)[0] * self.s, tr(p)[1] * self.s) for p in pts], fill=col)

        def outline(pts, col=INK, w=ow):
            q = [tr(p) for p in pts] + [tr(pts[0])]
            self.d.line([(x * self.s, y * self.s) for x, y in q], fill=col, width=max(int(w * self.s), 1), joint="curve")

        # roues (dessous du châssis) : pleines et nettement plus larges que le contour
        for wx, wy, ww, wh in [(-22, -17, 15, 8), (-22, 9, 15, 8), (18, -16, 12, 7), (18, 9, 12, 7)]:
            pts = [(wx, wy), (wx + ww, wy), (wx + ww, wy + wh), (wx, wy + wh)]
            fill_poly(pts, INK)
        # ailerons
        wing_f = [(33, -15), (39, -15), (39, 15), (33, 15)]
        wing_r = [(-42, -14), (-35, -14), (-35, 14), (-42, 14)]
        for pts in (wing_f, wing_r):
            fill_poly(pts, (70, 74, 92))
            outline(pts)
        # châssis
        body = [(-34, -7), (-10, -10), (14, -6), (34, -2.5), (34, 2.5), (14, 6), (-10, 10), (-34, 7)]
        fill_poly(body, color)
        outline(body)
        # cockpit + casque
        cock = [(-14, -4.5), (2, -4.5), (7, 0), (2, 4.5), (-14, 4.5)]
        fill_poly(cock, (255, 255, 255))
        outline(cock, INK, max(1.2, ow * 0.7))
        hx, hy = tr((-5, 0))
        r = max(2.0, 3.4 * size)
        self.d.ellipse([(hx - r) * self.s, (hy - r) * self.s, (hx + r) * self.s, (hy + r) * self.s], fill=INK)

    def die(self, x, y, n=5, size=34, color=INK):
        self.rect(x, y, size, size, color, 2.8, fill=(255, 255, 255), wob=1.0)
        pips = {1: [(.5, .5)], 2: [(.25, .25), (.75, .75)], 3: [(.25, .25), (.5, .5), (.75, .75)],
                4: [(.25, .25), (.75, .25), (.25, .75), (.75, .75)],
                5: [(.25, .25), (.75, .25), (.5, .5), (.25, .75), (.75, .75)],
                6: [(.25, .22), (.75, .22), (.25, .5), (.75, .5), (.25, .78), (.75, .78)]}[n]
        for px, py in pips:
            self.ellipse(x + px * size, y + py * size, 2.6, 2.6, color, 2.0, fill=color)

    def check(self, x, y, size=26, color=GREEN):
        self.line((x, y + size * 0.55), (x + size * 0.35, y + size), color, 4.4, wob=0.8, passes=1)
        self.line((x + size * 0.35, y + size), (x + size, y), color, 4.4, wob=0.8, passes=1)

    def star(self, cx, cy, r=14, color=ORANGE):
        pts = []
        for i in range(10):
            rr = r if i % 2 == 0 else r * 0.45
            a = -math.pi / 2 + i * math.pi / 5
            pts.append((cx + rr * math.cos(a), cy + rr * math.sin(a)))
        self.d.polygon([(x * self.s, y * self.s) for x, y in pts], fill=color)
        self.poly(pts, INK, 2.0, True, 0.8)

    def save(self, path: str, quality: int | None = None):
        out = self.img.resize((self.w, self.h), Image.LANCZOS)
        if path.lower().endswith((".jpg", ".jpeg")):
            out.save(path, quality=quality or 92)
        else:
            out.save(path, optimize=True)
        return out
