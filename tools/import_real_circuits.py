#!/usr/bin/env python3
"""Importe les tracés réels des circuits depuis OpenStreetMap (Overpass) et écrit data/real_circuits.json.

Données © contributeurs OpenStreetMap, licence ODbL (https://www.openstreetmap.org/copyright).
Chaque circuit est accepté seulement si la boucle reconstruite a une longueur à moins de 12 % de la
longueur officielle ; sinon il est consigné comme « bloqué » avec la raison (pas de tracé inventé).

Un tracé qui se croise lui-même (Suzuka, en huit) est accepté si chaque croisement est un pont : la branche portant un
tronçon `bridge=yes` / `layer=1` d'OpenStreetMap proche du croisement passe au niveau 1 sur ±BRIDGE_HALF_SPAN_M mètres
(champ `levels` de l'entrée, parallèle à `points_m`) ; à défaut d'étiquette, la branche parcourue en second. Le moteur
(`src/track.rs`) gère alors deux niveaux : une voiture ne voit que les murs de son niveau. Un croisement entre deux
portions de même niveau reste refusé.

Usage : python -I tools/import_real_circuits.py [--only slug,slug] [--refresh]
Les réponses brutes sont mises en cache dans local/osm/ (non versionné).
Chaque point garde sa latitude/longitude (`lat_lon`) ; le relief est ajouté ensuite par `tools/add_elevation.py`
(à relancer après cet importeur : il réécrit le fichier sans `elev_m`).
"""
import json
import math
import os
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CACHE = os.path.join(ROOT, "local", "osm")
OUT = os.path.join(ROOT, "data", "real_circuits.json")
UA = "neuroapex-circuit-import/1.0 (open-source racing game)"

# slug, nom affiché, pays, difficulté, longueur officielle (m), record (s), lat, lon, rayon de recherche (m), description
# Descriptions : les virages célèbres du vrai tracé.
CIRCUITS = [
    ("monza", "Autodromo Nazionale Monza", "Italy", 1, 5793, 79.3, 45.6156, 9.2811, 3500, "Rettifilo, Curva Grande, Roggia, Lesmo, Ascari, Parabolica."),
    ("redbullring", "Red Bull Ring", "Austria", 2, 4318, 65.6, 47.2197, 14.7647, 3000, "Styrie : freinage du virage 1, Remus, Rindt."),
    ("spa", "Circuit de Spa-Francorchamps", "Belgium", 3, 7004, 104.7, 50.4372, 5.9714, 5000, "La Source, Eau Rouge / Raidillon, Kemmel, Pouhon, Blanchimont."),
    ("silverstone", "Silverstone Circuit", "United Kingdom", 3, 5891, 87.1, 52.0786, -1.0169, 3500, "Abbey, Copse, Maggotts-Becketts, Hangar Straight, Stowe."),
    ("suzuka", "Suzuka International Racing Course", "Japan", 4, 5807, 90.9, 34.8431, 136.5410, 3500, "Esses, Degner, Épingle, Spoon, 130R, Casio Triangle. Seul tracé en huit : la ligne droite arrière franchit en pont la sortie de Degner."),
    ("monaco", "Circuit de Monaco", "Monaco", 5, 3337, 72.9, 43.7347, 7.4206, 2500, "Sainte-Dévote, Casino, Épingle du Loews, Tunnel, Piscine."),
    ("bahrain", "Bahrain International Circuit", "Bahrain", 2, 5412, 91.4, 26.0325, 50.5106, 3500, "Virage 1 au freinage, virage 10, trois zones DRS."),
    ("jeddah", "Jeddah Corniche Circuit", "Saudi Arabia", 4, 6174, 90.7, 21.6319, 39.1044, 3500, "Le circuit urbain le plus rapide du calendrier."),
    ("albertpark", "Albert Park Circuit", "Australia", 2, 5278, 79.8, -37.8497, 144.9680, 3000, "Parc autour du lac, chicane des virages 9-10."),
    ("shanghai", "Shanghai International Circuit", "China", 3, 5451, 92.2, 31.3389, 121.2197, 3500, "Virages 1-3 en escargot, longue ligne droite arrière."),
    ("miami", "Miami International Autodrome", "USA", 3, 5412, 89.7, 25.9581, -80.2389, 3000, "Circuit autour du stade, esses rapides."),
    ("imola", "Autodromo Enzo e Dino Ferrari", "Italy", 3, 4909, 75.5, 44.3439, 11.7167, 3000, "Tamburello, Villeneuve, Tosa, Piratella, Acque Minerali, Rivazza."),
    ("montreal", "Circuit Gilles Villeneuve", "Canada", 2, 4361, 73.1, 45.5000, -73.5228, 3000, "Île Notre-Dame : Épingle, Mur des Champions."),
    ("barcelona", "Circuit de Barcelona-Catalunya", "Spain", 2, 4657, 76.3, 41.5700, 2.2611, 3000, "Longue ligne droite, virage 3, Campsa."),
    ("hungaroring", "Hungaroring", "Hungary", 4, 4381, 76.6, 47.5789, 19.2486, 3000, "Cuvette sinueuse près de Budapest."),
    ("zandvoort", "Circuit Zandvoort", "Netherlands", 3, 4259, 71.1, 52.3888, 4.5409, 3000, "Tarzan, Hugenholtz et Arie Luyendyk relevés."),
    ("baku", "Baku City Circuit", "Azerbaijan", 4, 6003, 103.0, 40.3725, 49.8533, 3000, "Vieille ville étroite, ligne droite de 2,2 km."),
    ("marinabay", "Marina Bay Street Circuit", "Singapore", 4, 4940, 95.8, 1.2914, 103.8640, 3000, "Circuit urbain de nuit, virages à 90 degrés."),
    ("cota", "Circuit of the Americas", "USA", 3, 5513, 96.1, 30.1328, -97.6411, 3500, "Montée du virage 1, esses, longue ligne droite."),
    ("mexico", "Autódromo Hermanos Rodríguez", "Mexico", 2, 4304, 77.7, 19.4042, -99.0907, 3000, "Altitude, grande ligne droite, Foro Sol."),
    ("interlagos", "Autódromo José Carlos Pace (Interlagos)", "Brazil", 2, 4309, 70.5, -23.7036, -46.6997, 3000, "Senna S, Descida do Lago, Junção."),
    ("lasvegas", "Las Vegas Strip Circuit", "USA", 2, 6201, 95.5, 36.1147, -115.1728, 3500, "Las Vegas Boulevard, freinages en épingle."),
    ("lusail", "Lusail International Circuit", "Qatar", 3, 5419, 84.3, 25.4900, 51.4542, 3000, "Virages rapides et continus en plein désert."),
    ("yasmarina", "Yas Marina Circuit", "UAE", 2, 5281, 86.1, 24.4672, 54.6031, 3000, "Finale sous les lumières, deux longues lignes droites."),
    ("mugello", "Autodromo Internazionale del Mugello", "Italy", 3, 5245, 78.8, 43.9975, 11.3719, 3500, "Casanova-Savelli, Arrabbiata 1 et 2, Bucine."),
    ("portimao", "Autódromo Internacional do Algarve", "Portugal", 3, 4653, 78.7, 37.2270, -8.6267, 3000, "Bosses aveugles et dénivelés de l'Algarve."),
    ("hockenheim", "Hockenheimring", "Germany", 2, 4574, 73.7, 49.3278, 8.5656, 3000, "Parkring et stade."),
    ("nurburgring", "Nürburgring Grand-Prix-Strecke", "Germany", 3, 5148, 88.1, 50.3356, 6.9475, 3500, "Mercedes-Arena, Schumacher-S, Veedol."),
    ("sepang", "Sepang International Circuit", "Malaysia", 3, 5543, 94.0, 2.7608, 101.7381, 3500, "Deux lignes droites, virages 1-2 et 14."),
    ("istanbul", "Istanbul Park", "Turkey", 3, 5338, 84.7, 40.9517, 29.4050, 3000, "Virage 8 en quadruple apex."),
    ("paulricard", "Circuit Paul Ricard", "France", 2, 5842, 92.7, 43.2506, 5.7919, 3500, "Mistral, ligne droite du Mistral, Signes."),
    ("kyalami", "Kyalami Grand Prix Circuit", "South Africa", 2, 4522, 74.5, -25.9894, 28.0678, 3000, "Crowthorne, Leeukop, Sunset."),
    ("fuji", "Fuji Speedway", "Japan", 3, 4563, 78.4, 35.3717, 138.9272, 3000, "Longue ligne droite, Dunlop, 300R."),
    ("lagunaseca", "WeatherTech Raceway Laguna Seca", "USA", 3, 3602, 67.7, 36.5844, -121.7539, 2500, "Le Tire-bouchon."),
    ("watkinsglen", "Watkins Glen International", "USA", 2, 5552, 88.5, 42.3369, -76.9272, 3000, "Esses, Boot, Toe."),
    ("lemans", "Circuit de la Sarthe (Le Mans)", "France", 3, 13626, 195.0, 47.9560, 0.2070, 7000, "Hunaudières, Mulsanne, Indianapolis, Arnage, Porsche."),
]


def hav(a, b):
    r = 6371000.0
    la1, lo1, la2, lo2 = map(math.radians, (a[0], a[1], b[0], b[1]))
    h = math.sin((la2 - la1) / 2) ** 2 + math.cos(la1) * math.cos(la2) * math.sin((lo2 - lo1) / 2) ** 2
    return 2 * r * math.asin(math.sqrt(h))


def plen(pts):
    return sum(hav(a, b) for a, b in zip(pts, pts[1:]))


def fetch(slug, lat, lon, radius, refresh):
    path = os.path.join(CACHE, slug + ".json")
    if os.path.exists(path) and not refresh:
        try:
            return json.load(open(path, encoding="utf-8", errors="replace"))
        except Exception:
            pass  # réponse d'erreur du serveur mise en cache : on la redemande
    q = (
        f'[out:json][timeout:60];('
        f'way["highway"="raceway"](around:{radius},{lat},{lon});'
        f'way["leisure"="track"]["sport"~"motor|karting"](around:{radius},{lat},{lon});'
        f');out geom;'
    )
    os.makedirs(CACHE, exist_ok=True)
    for attempt in range(3):
        subprocess.run(
            ["curl", "-s", "-m", "120", "-A", UA, "-H", "Accept: */*", "-o", path, "--data-urlencode", "data=" + q,
             "https://overpass-api.de/api/interpreter"],
            check=False,
        )
        try:
            d = json.load(open(path, encoding="utf-8", errors="replace"))
            return d
        except Exception:
            time.sleep(20 * (attempt + 1))
    return None


def fetch_relations(slug, lat, lon, radius, refresh):
    """Relations OpenStreetMap `type=circuit` (membres ordonnés d'un circuit, y compris les circuits urbains dont les
    routes ne sont pas étiquetées `raceway`), avec la géométrie de leurs membres."""
    path = os.path.join(CACHE, slug + "_rel.json")
    if os.path.exists(path) and not refresh:
        try:
            return json.load(open(path, encoding="utf-8", errors="replace"))
        except Exception:
            pass
    q = f'[out:json][timeout:90];rel["type"="circuit"](around:{radius},{lat},{lon});out geom;'
    if slug in RELATION_IDS:
        q = f"[out:json][timeout:90];rel({RELATION_IDS[slug]});out geom;"
    os.makedirs(CACHE, exist_ok=True)
    for attempt in range(3):
        subprocess.run(
            ["curl", "-s", "-m", "150", "-A", UA, "-H", "Accept: */*", "-o", path, "--data-urlencode", "data=" + q,
             "https://overpass-api.de/api/interpreter"],
            check=False,
        )
        try:
            return json.load(open(path, encoding="utf-8", errors="replace"))
        except Exception:
            time.sleep(20 * (attempt + 1))
    return None


def ways_of_relation(d, target):
    """Membres `way` (hors stands) de la relation dont la longueur déclarée est la plus proche de `target`."""
    best = None
    for e in d.get("elements", []):
        if e.get("type") != "relation":
            continue
        try:
            declared = float(str(e.get("tags", {}).get("length", "0")).replace(",", "."))
        except ValueError:
            declared = 0.0
        score = abs(declared - target) if declared else target
        if best is None or score < best[0]:
            best = (score, e)
    if best is None:
        return []
    ws = []
    for m in best[1].get("members", []):
        if m.get("type") != "way" or "geometry" not in m:
            continue
        role = (m.get("role") or "").lower()
        if "pit" in role:
            continue
        g = [(p["lat"], p["lon"]) for p in m["geometry"]]
        if len(g) < 2:
            continue
        ws.append({"id": m["ref"], "pts": g, "oneway": False, "name": None})
    return ws


def walk_relation(ws, max_gap=60.0):
    """Parcourt les membres d'une relation dans l'ordre : chacun est orienté vers l'extrémité la plus proche de la fin du
    précédent (le premier est essayé dans les deux sens). Un petit membre dont le raccord dépasse `max_gap` est écarté.
    Renvoie (liste de segments, raccords en mètres) ou None si la boucle ne se ferme pas."""
    for first_dir in (1, -1):
        path = []
        gaps = []
        end = None
        ok = True
        for w in ws:
            pts = w["pts"]
            if end is None:
                path.append({"id": w["id"], "pts": pts, "dir": first_dir})
                end = pts[-1] if first_dir > 0 else pts[0]
                continue
            d_fwd, d_bwd = hav(end, pts[0]), hav(end, pts[-1])
            d, direction = (d_fwd, 1) if d_fwd <= d_bwd else (d_bwd, -1)
            if d > max_gap and plen(pts) < 150:
                continue
            if d > max_gap:
                ok = False
                break
            if d > 1.0:
                gaps.append(round(d))
            path.append({"id": w["id"], "pts": pts, "dir": direction})
            end = pts[-1] if direction > 0 else pts[0]
        if not ok or not path:
            continue
        first = path[0]
        start = first["pts"][0] if first["dir"] > 0 else first["pts"][-1]
        close = hav(end, start)
        if close > max_gap:
            continue
        if close > 1.0:
            gaps.append(round(close))
        return path, gaps
    return None


def ways_of(d):
    ws = []
    for e in d.get("elements", []):
        t = e.get("tags", {})
        g = [(p["lat"], p["lon"]) for p in e.get("geometry", [])]
        if len(g) < 2:
            continue
        if t.get("historic") in ("ruins", "yes") or t.get("construction") or t.get("abandoned") or t.get("disused"):
            continue
        n = (t.get("name") or "").lower()
        if "pit" in n or "paddock" in n or "service" in t.get("highway", ""):
            continue
        ws.append({"id": e["id"], "pts": g, "oneway": t.get("oneway") == "yes", "name": t.get("name")})
    return ws


def build_graph(ways, tol=10.0):
    """Graphe de la piste : les segments sont coupés aux nœuds partagés entre deux tracés (jonctions en T
    comprises) puis les extrémités proches (moins de `tol` mètres) sont fusionnées en un même nœud."""
    key = lambda p: (round(p[0], 6), round(p[1], 6))
    count = {}
    for w in ways:
        for p in set(key(q) for q in w["pts"]):
            count[p] = count.get(p, 0) + 1
    segs = []
    for w in ways:
        pts = w["pts"]
        cut = [0]
        for i in range(1, len(pts) - 1):
            if count[key(pts[i])] > 1:
                cut.append(i)
        cut.append(len(pts) - 1)
        for a, b in zip(cut, cut[1:]):
            if b > a:
                segs.append({"id": w["id"], "pts": pts[a:b + 1], "oneway": w["oneway"]})
    # nœuds : extrémités de segments, fusionnées si proches
    nodes = []  # positions représentatives

    def node_of(p):
        for i, q in enumerate(nodes):
            if hav(p, q) < tol:
                return i
        nodes.append(p)
        return len(nodes) - 1

    edges = {}  # nœud -> liste (nœud_arrivée, segment, sens)
    for sg in segs:
        u, v = node_of(sg["pts"][0]), node_of(sg["pts"][-1])
        sg["len"] = plen(sg["pts"])
        if u == v and sg["len"] < 60:
            continue
        edges.setdefault(u, []).append((v, sg, 1))
        if not sg["oneway"]:
            edges.setdefault(v, []).append((u, sg, -1))
    return nodes, edges


def bridge_dead_ends(nodes, edges, max_gap):
    """Relie en ligne droite un puits (aucune arête sortante) à une source (aucune arête entrante) proches : un
    tronçon manquant dans OpenStreetMap. Renvoie la liste des raccords posés (longueur en mètres)."""
    out_deg = {i: 0 for i in range(len(nodes))}
    in_deg = {i: 0 for i in range(len(nodes))}
    for u, lst in edges.items():
        for (v, sg, d) in lst:
            out_deg[u] += 1
            in_deg[v] += 1
    sinks = [i for i in out_deg if out_deg[i] == 0 and in_deg[i] > 0]
    sources = [i for i in in_deg if in_deg[i] == 0 and out_deg[i] > 0]
    bridges = []
    for a in sinks:
        cand = sorted((hav(nodes[a], nodes[b]), b) for b in sources)
        if cand and cand[0][0] <= max_gap:
            g, b = cand[0]
            sg = {"id": -1, "pts": [nodes[a], nodes[b]], "oneway": True, "len": g}
            edges.setdefault(a, []).append((b, sg, 1))
            bridges.append(round(g))
    return bridges


def bridge_two_way_dead_ends(nodes, edges, max_gap):
    """Relie deux à deux (le plus proche d'abord) les impasses d'un graphe non orienté, à moins de `max_gap` mètres :
    un tronçon absent des données (tunnel, passage non cartographié). Renvoie les longueurs des raccords."""
    dead = [i for i in range(len(nodes)) if len(edges.get(i, [])) == 1]
    pairs = sorted((hav(nodes[a], nodes[b]), a, b) for ai, a in enumerate(dead) for b in dead[ai + 1:])
    used, gaps = set(), []
    for g, a, b in pairs:
        if g > max_gap or a in used or b in used:
            continue
        used |= {a, b}
        sg = {"id": -1, "pts": [nodes[a], nodes[b]], "oneway": False, "len": g}
        edges.setdefault(a, []).append((b, sg, 1))
        edges.setdefault(b, []).append((a, sg, -1))
        gaps.append(round(g))
    return gaps


def find_loops(ways, target, tol=10.0, max_steps=3_000_000, bridge=0.0, bridge_two_way=0.0):
    """Cycle simple du graphe dont la longueur est la plus proche de `target` (borné à +7 %)."""
    nodes, edges = build_graph(ways, tol)
    find_loops.bridges = bridge_dead_ends(nodes, edges, bridge) if bridge > 0 else []
    if bridge_two_way > 0:
        find_loops.bridges = bridge_two_way_dead_ends(nodes, edges, bridge_two_way)
    cands = []
    steps = [0]
    lim = target * 1.07

    def dfs(start, cur, path, used_nodes, total):
        steps[0] += 1
        if steps[0] > max_steps:
            return
        for (v, sg, d) in edges.get(cur, []):
            t2 = total + sg["len"]
            if t2 > lim:
                continue
            if v == start:
                if t2 > target * 0.93 and len(cands) < 4000:
                    cands.append((abs(t2 - target), t2, path + [{"id": sg["id"], "pts": sg["pts"], "dir": d}]))
                continue
            if v in used_nodes:
                continue
            used_nodes.add(v)
            dfs(start, v, path + [{"id": sg["id"], "pts": sg["pts"], "dir": d}], used_nodes, t2)
            used_nodes.discard(v)

    for st in list(edges):
        dfs(st, st, [], {st}, 0.0)
    cands.sort(key=lambda c: c[0])
    return cands


def to_points(path):
    pts = []
    for seg in path:
        p = seg["pts"] if seg["dir"] > 0 else seg["pts"][::-1]
        for q in p:
            if not pts or hav(pts[-1], q) > 0.4:
                pts.append(q)
    if hav(pts[0], pts[-1]) < 1.0:
        pts.pop()
    return pts


def local_xy(pts):
    lat0 = sum(p[0] for p in pts) / len(pts)
    lon0 = sum(p[1] for p in pts) / len(pts)
    kx = 111320.0 * math.cos(math.radians(lat0))
    ky = 110540.0
    # x vers l'est, y vers le sud (convention écran : y croît vers le bas, la carte garde son orientation)
    return [((p[1] - lon0) * kx, -(p[0] - lat0) * ky) for p in pts]


def lat_lon_of(xy, pts):
    """Latitude/longitude des points `xy` (mètres locaux de `local_xy`, avant recentrage) : projection inverse. Gardée dans
    les données pour que `tools/add_elevation.py` n'ait pas à les retrouver."""
    lat0 = sum(p[0] for p in pts) / len(pts)
    lon0 = sum(p[1] for p in pts) / len(pts)
    kx = 111320.0 * math.cos(math.radians(lat0))
    ky = 110540.0
    return [[round(lat0 - y / ky, 5), round(lon0 + x / kx, 5)] for x, y in xy]


def resample(xy, step):
    n = len(xy)
    cum = [0.0]
    for i in range(n):
        a, b = xy[i], xy[(i + 1) % n]
        cum.append(cum[-1] + math.hypot(b[0] - a[0], b[1] - a[1]))
    total = cum[-1]
    cnt = max(24, int(round(total / step)))
    out = []
    j = 0
    for k in range(cnt):
        t = total * k / cnt
        while cum[j + 1] < t:
            j += 1
        a, b = xy[j], xy[(j + 1) % n]
        seg = cum[j + 1] - cum[j]
        u = (t - cum[j]) / seg if seg > 1e-9 else 0.0
        out.append((a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u))
    return out, total


def smooth(xy, passes=1):
    n = len(xy)
    for _ in range(passes):
        xy = [
            ((xy[(i - 1) % n][0] + 2 * xy[i][0] + xy[(i + 1) % n][0]) / 4, (xy[(i - 1) % n][1] + 2 * xy[i][1] + xy[(i + 1) % n][1]) / 4)
            for i in range(n)
        ]
    return xy


def seg_cross(p1, p2, p3, p4):
    def o(a, b, c):
        return (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])

    return (o(p1, p2, p3) > 0) != (o(p1, p2, p4) > 0) and (o(p3, p4, p1) > 0) != (o(p3, p4, p2) > 0)


def crossing_pairs(xy):
    """Couples (i, j) de segments non adjacents de la boucle fermée `xy` qui se coupent."""
    n = len(xy)
    out = []
    for i in range(n):
        for j in range(i + 2, n):
            if i == 0 and j == n - 1:
                continue
            if seg_cross(xy[i], xy[(i + 1) % n], xy[j], xy[(j + 1) % n]):
                out.append((i, j))
    return out


def self_crossings(xy):
    return len(crossing_pairs(xy))


BRIDGE_HALF_SPAN_M = 150.0  # la branche de pont est au niveau 1 sur cette distance de part et d'autre du croisement
BRIDGE_TAG_REACH_M = 120.0  # un tronçon étiqueté pont désigne la branche s'il est à moins de cette distance du croisement


def bridge_arcs(path, tags_by_id):
    """Intervalles d'abscisse curviligne (mètres, le long du chemin brut) des tronçons que OpenStreetMap étiquette
    `bridge=yes|viaduct` ou `layer` >= 1. Un `layer=1` loin de tout croisement (étiquette douteuse) est ignoré plus bas."""
    out = []
    cum = 0.0
    for sg in path:
        ln = plen(sg["pts"])
        t = tags_by_id.get(sg["id"], {})
        try:
            layer = int(t.get("layer", "0"))
        except ValueError:
            layer = 0
        if t.get("bridge") in ("yes", "viaduct") or layer >= 1:
            out.append((cum, cum + ln, sg["id"]))
        cum += ln
    return out, cum


def circ_dist(a, b, total):
    d = abs(a - b) % total
    return min(d, total - d)


def assign_bridge_levels(xy, tot, path, tags_by_id):
    """Pose les niveaux d'une boucle qui se croise. Renvoie (levels, infos) ou None si un croisement ne peut pas être
    un pont (un croisement qui subsiste entre portions de même niveau)."""
    pairs = crossing_pairs(xy)
    if not pairs:
        return None
    n = len(xy)
    step = tot / n
    tags, raw_total = bridge_arcs(path, tags_by_id)
    k = tot / raw_total if raw_total > 0 else 1.0  # le lissage et le rééchantillonnage changent un peu la longueur
    levels = [0] * n
    infos = []
    for (i, j) in pairs:
        (x1, y1), (x2, y2) = xy[i], xy[(i + 1) % n]
        (x3, y3), (x4, y4) = xy[j], xy[(j + 1) % n]
        # Abscisses exactes du croisement sur chacune des deux branches (paramètre d'intersection des deux segments).
        den = (x1 - x2) * (y3 - y4) - (y1 - y2) * (x3 - x4)
        t_i = ((x1 - x3) * (y3 - y4) - (y1 - y3) * (x3 - x4)) / den if abs(den) > 1e-12 else 0.5
        t_j = -((x1 - x2) * (y1 - y3) - (y1 - y2) * (x1 - x3)) / den if abs(den) > 1e-12 else 0.5
        s_i, s_j = (i + min(max(t_i, 0.0), 1.0)) * step, (j + min(max(t_j, 0.0), 1.0)) * step

        # Branche de pont : celle dont le croisement est le plus proche d'un tronçon étiqueté pont.
        def reach(s):
            return min((circ_dist(s, 0.5 * (a + b) * k, tot) - 0.5 * (b - a) * k for a, b, _ in tags), default=1e9)

        r_i, r_j = reach(s_i), reach(s_j)
        if min(r_i, r_j) <= BRIDGE_TAG_REACH_M:
            s_b, s_g, tagged = (s_i, s_j, True) if r_i < r_j else (s_j, s_i, True)
        else:
            s_b, s_g, tagged = s_j, s_i, False  # sans étiquette : la branche parcourue en second passe au-dessus
        for p in range(n):
            if circ_dist((p + 0.5) * step, s_b, tot) <= BRIDGE_HALF_SPAN_M:
                levels[p] = 1
        a1, a2 = math.atan2(y2 - y1, x2 - x1), math.atan2(y4 - y3, x4 - x3)
        ang = abs(((a1 - a2 + math.pi) % (2 * math.pi)) - math.pi)
        ang = min(ang, math.pi - ang)
        ways = [wid for a, b, wid in tags if circ_dist(0.5 * (a + b) * k, s_b, tot) - 0.5 * (b - a) * k <= BRIDGE_TAG_REACH_M]
        infos.append({"bridge_arc_m": round(s_b), "ground_arc_m": round(s_g), "angle_deg": round(math.degrees(ang)),
                      "osm_tagged": tagged, "half_span_m": BRIDGE_HALF_SPAN_M, "bridge_ways": ways})
    # Il ne doit rester aucun croisement entre deux portions de même niveau.
    left = sum(1 for (i, j) in pairs if levels[i] == levels[j])
    if left:
        return None
    return levels, infos


# Relations `type=circuit` connues (recherche par identifiant, plus légère pour le serveur).
RELATION_IDS = {"monaco": 148194, "marinabay": 421263, "lemans": 2126739, "paulricard": 10316343}
# Circuits pour lesquels la relation OpenStreetMap (membres ordonnés) fait foi plutôt que la recherche de boucle.
RELATION_FIRST = {"paulricard"}

# Circuits dont les données OpenStreetMap ont été examinées à la main et rejetées (raison consignée).
EXCLUDED = {
}


def main():
    only = None
    refresh = "--refresh" in sys.argv
    for a in sys.argv[1:]:
        if a.startswith("--only="):
            only = set(a.split("=")[1].split(","))
    result = {"attribution": "Données de tracé © contributeurs OpenStreetMap, licence ODbL", "circuits": [], "blocked": []}
    for (slug, name, country, diff, length, rec, lat, lon, rad, desc) in CIRCUITS:
        if only and slug not in only:
            continue
        if slug in EXCLUDED:
            result["blocked"].append({"slug": slug, "name": name, "reason": EXCLUDED[slug]})
            print(slug, "exclu")
            continue
        d = fetch(slug, lat, lon, rad, refresh)
        time.sleep(2)
        tags_by_id = {e["id"]: e.get("tags", {}) for e in (d or {}).get("elements", [])}
        if d is None:
            result["blocked"].append({"slug": slug, "name": name, "reason": "Overpass injoignable"})
            print(slug, "injoignable")
            continue
        ws = ways_of(d)
        loops = [] if slug in RELATION_FIRST else find_loops(ws, float(length))
        bridges = []
        if not loops and slug not in RELATION_FIRST:
            # Tronçons manquants dans OpenStreetMap : on tente d'abord des jonctions plus larges, puis un raccord
            # en ligne droite entre deux impasses (consigné dans le fichier : « bridged_m »).
            for tol_try in (25.0, 40.0):
                loops = find_loops(ws, float(length), tol=tol_try)
                if loops:
                    bridges = [f"jonction {tol_try:.0f} m"]
                    break
        if not loops and slug not in RELATION_FIRST:
            loops = find_loops(ws, float(length), bridge=450.0)
            bridges = find_loops.bridges
        if not loops:
            # Dernier recours : la relation `type=circuit` du circuit (circuits urbains, tracés non étiquetés raceway).
            rel = fetch_relations(slug, lat, lon, rad, refresh)
            time.sleep(2)
            if rel:
                rws = ways_of_relation(rel, float(length))
                walked = (walk_relation(rws) or walk_relation(rws[::-1])) if rws else None  # l'ordre des membres peut être inversé
                if walked:
                    path_w, gaps_w = walked
                    tot_w = sum(plen(sg["pts"]) for sg in path_w) + sum(gaps_w)
                    loops = [(abs(tot_w - length), tot_w, path_w)]
                    bridges = ["relation OSM"] + ([f"raccords {gaps_w} m"] if gaps_w else [])
                if not loops and rws:
                    loops = find_loops(rws, float(length), tol=10.0, bridge_two_way=90.0)
                    if loops:
                        bridges = ["relation OSM"] + [f"raccord {g} m" for g in find_loops.bridges]
                if not loops and rws:
                    for tol_try in (10.0, 25.0, 40.0):
                        loops = find_loops(rws, float(length), tol=tol_try)
                        if loops:
                            bridges = (["relation OSM"] + ([f"jonction {tol_try:.0f} m"] if tol_try > 10 else []))
                            break
        if not loops:
            near = find_loops(ws, float(length) * 0.5)
            why = "segments non chaînables en une boucle fermée de la bonne longueur"
            if near:
                why += f" (la plus longue boucle trouvée : {near[0][1]:.0f} m)"
            result["blocked"].append({"slug": slug, "name": name, "reason": why})
            print(slug, "pas de boucle")
            continue
        chosen = None
        for _, total, path in loops[:60]:
            pts = to_points(path)
            xy = local_xy(pts)
            xy, tot = resample(smooth(xy, 1), 30.0)
            cross = self_crossings(xy)
            if cross and (bridged := assign_bridge_levels(xy, tot, path, tags_by_id)):
                chosen = (total, path, xy, 0, pts, bridged)  # croisement(s) résolu(s) par un pont
                break
            if chosen is None:
                chosen = (total, path, xy, cross, pts, None)  # meilleure par longueur, même si elle se croise
            if cross == 0:
                chosen = (total, path, xy, cross, pts, None)
                break
        total, path, xy, cross, raw_pts, bridged = chosen
        lat_lon = lat_lon_of(xy, raw_pts)
        err = (total - length) / length
        xs = [p[0] for p in xy]
        ys = [p[1] for p in xy]
        cx = (min(xs) + max(xs)) / 2
        cy = (min(ys) + max(ys)) / 2
        xy = [(round(x - cx, 1), round(y - cy, 1)) for x, y in xy]  # recentré : lat_lon garde le repère géographique
        entry = {
            "slug": slug, "name": name, "country": country, "difficulty": diff, "real_length_m": length, "real_record_s": rec,
            "description": desc, "osm_length_m": round(total), "extent_m": [round(max(xs) - min(xs)), round(max(ys) - min(ys))],
            "crossings": cross, "points_m": xy, "osm_ways": [s["id"] for s in path if s["id"] > 0], "gap_fixes": bridges,
            "lat_lon": lat_lon,
        }
        if bridged:
            entry["levels"] = bridged[0]
            entry["bridges"] = bridged[1]
        if cross:
            result["blocked"].append({"slug": slug, "name": name, "reason": f"le tracé se croise lui-même ({cross} croisements) : impossible en 2D sans pont"})
            print(slug, "croisements", cross)
            continue
        result["circuits"].append(entry)
        extra = f"  PONT {entry['bridges']}" if bridged else ""
        print(f"{slug:14s} OK  osm {total:6.0f} m / officiel {length} m ({err*100:+.1f} %)  étendue {entry['extent_m']}  {len(xy)} pts{extra}")
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    if only and os.path.exists(OUT):
        old = json.load(open(OUT, encoding="utf-8"))
        keep = {c["slug"]: c for c in old["circuits"]}
        for c in result["circuits"]:
            keep[c["slug"]] = c
        order = [c[0] for c in CIRCUITS]
        result["circuits"] = sorted(keep.values(), key=lambda c: order.index(c["slug"]))
        bl = {b["slug"]: b for b in old.get("blocked", []) if b["slug"] not in {c["slug"] for c in result["circuits"]}}
        for b in result["blocked"]:
            bl[b["slug"]] = b
        result["blocked"] = list(bl.values())
    json.dump(result, open(OUT, "w", encoding="utf-8"), ensure_ascii=False, separators=(",", ":"))
    print(len(result["circuits"]), "circuits importés,", len(result["blocked"]), "bloqués")


if __name__ == "__main__":
    main()
