#!/usr/bin/env python3
"""Ajoute le relief réel aux circuits de data/real_circuits.json, sans refaire l'import OpenStreetMap.

Pour chaque circuit :
  1. `lat_lon` : latitude/longitude de chaque point rééchantillonné. L'importeur ne gardait que des mètres locaux ;
     on retrouve le repère d'origine en recalant `points_m` sur la géométrie brute des voies OpenStreetMap listées
     dans `osm_ways` (cache local/osm/, même projection que `tools/import_real_circuits.py`, recalage par translation
     seule, résidu typique < 1 m). Les circuits importés avec une version récente de l'importeur ont déjà `lat_lon`.
  2. `dem_m` : altitude brute (m) au-dessus du niveau de la mer, interrogée à l'API publique Open-Meteo
     (https://open-meteo.com/en/docs/elevation-api, modèle numérique de terrain Copernicus GLO-90, maille de 90 m),
     100 points par requête, une requête par seconde, sans donnée personnelle.
  3. `elev_m` : altitude lissée le long de la boucle (filtre gaussien circulaire, sigma = 90 m : la maille du modèle
     est de 90 m, rien de plus fin n'est fiable) ; la boucle se referme sans saut par construction. C'est cette
     valeur que le jeu lit (`real_circuits_with_report`, échelle et plafond de pente documentés dans `src/circuits_data.rs`).

Limites : le modèle donne le sol, pas la chaussée (ponts, tunnels, remblais, trémies sont lissés ou absents ; Monaco,
Bakou, Le Mans, Yas Marina) et sa précision verticale est de quelques mètres.

Usage : python -I tools/add_elevation.py [--only=slug,slug] [--osm-cache=chemin] [--refetch]
Les réponses brutes de l'API sont mises en cache dans local/elevation/ (non versionné) ; `--refetch` les ignore.
Idempotent : relancé, il ne réinterroge rien et ne fait que recalculer le lissage.
"""
import json
import math
import os
import subprocess
import sys
import time
import urllib.parse

import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DATA = os.path.join(ROOT, "data", "real_circuits.json")
CACHE_ELEV = os.path.join(ROOT, "local", "elevation")
UA = "neuroapex-circuit-import/1.0"
API = "https://api.open-meteo.com/v1/elevation"
BATCH = 100
SIGMA_M = 90.0  # lissage le long de la boucle : la maille du modèle de terrain est de 90 m
STEP_M = 30.0  # pas de rééchantillonnage de l'importeur
SOURCE = (
    "Altitudes : Copernicus DEM GLO-90 (maille de 90 m) via l'API Open-Meteo (https://open-meteo.com/en/docs/elevation-api), "
    "CC BY 4.0 ; lissées le long de la boucle (sigma 90 m)"
)


def projection(lat0, lon0):
    """Même projection locale que `local_xy` de l'importeur : x vers l'est, y vers le sud, en mètres."""
    kx = 111320.0 * math.cos(math.radians(lat0))
    ky = 110540.0
    return kx, ky


def way_geometries(osm_dir, slug, ids):
    """Polylignes (liste de (lat, lon)) des voies `ids`, lues dans les caches Overpass du circuit."""
    found = {}
    for suffix in ("", "_rel", "_bbox", "_names"):
        path = os.path.join(osm_dir, f"{slug}{suffix}.json")
        if not os.path.exists(path):
            continue
        try:
            d = json.load(open(path, encoding="utf-8", errors="replace"))
        except Exception:
            continue
        for e in d.get("elements", []):
            if e.get("type") == "way" and e.get("id") in ids and e.get("geometry"):
                found[e["id"]] = [(p["lat"], p["lon"]) for p in e["geometry"]]
            elif e.get("type") == "relation":
                for m in e.get("members", []):
                    if m.get("type") == "way" and m.get("ref") in ids and m.get("geometry") and m["ref"] not in found:
                        found[m["ref"]] = [(p["lat"], p["lon"]) for p in m["geometry"]]
    return list(found.values())


def densify(xy_polylines, step=4.0):
    out = []
    for pl in xy_polylines:
        for a, b in zip(pl, pl[1:]):
            n = max(1, int(math.hypot(b[0] - a[0], b[1] - a[1]) / step))
            for k in range(n):
                out.append((a[0] + (b[0] - a[0]) * k / n, a[1] + (b[1] - a[1]) * k / n))
        out.append(pl[-1])
    return np.array(out)


def register(points_m, polylines):
    """Translation (tx, ty) et origine (lat0, lon0) tels que points_m + t = projection des voies OSM. Renvoie aussi le résidu."""
    allp = [p for pl in polylines for p in pl]
    lat0 = sum(p[0] for p in allp) / len(allp)
    lon0 = sum(p[1] for p in allp) / len(allp)
    kx, ky = projection(lat0, lon0)
    proj = [[((lon - lon0) * kx, -(lat - lat0) * ky) for lat, lon in pl] for pl in polylines]
    ref = densify(proj)
    pts = np.array(points_m, dtype=float)
    # Départ : centre de la boîte englobante des voies (l'importeur retire celui de la boucle).
    t = np.array([(ref[:, 0].min() + ref[:, 0].max()) / 2, (ref[:, 1].min() + ref[:, 1].max()) / 2])

    def nearest(t):
        q = pts + t
        d2 = ((q[:, None, :] - ref[None, :, :]) ** 2).sum(-1)
        j = d2.argmin(1)
        return ref[j] - q, np.sqrt(d2[np.arange(len(q)), j])

    for _ in range(60):
        diff, dist = nearest(t)
        keep = dist <= np.quantile(dist, 0.8)  # moyenne tronquée : quelques points d'un raccord ne comptent pas
        step = diff[keep].mean(0)
        t = t + step
        if np.hypot(*step) < 0.02:
            break
    _, dist = nearest(t)
    return t, (lat0, lon0, kx, ky), float(np.median(dist)), float(np.quantile(dist, 0.95))


def lat_lon_of(points_m, t, origin):
    lat0, lon0, kx, ky = origin
    return [[round(lat0 - (p[1] + t[1]) / ky, 5), round(lon0 + (p[0] + t[0]) / kx, 5)] for p in points_m]


def fetch_dem(slug, lat_lon, refetch):
    os.makedirs(CACHE_ELEV, exist_ok=True)
    cache = os.path.join(CACHE_ELEV, slug + ".json")
    if os.path.exists(cache) and not refetch:
        cached = json.load(open(cache, encoding="utf-8"))
        if cached.get("lat_lon") == lat_lon:
            return cached["dem"]
    dem = []
    for i in range(0, len(lat_lon), BATCH):
        chunk = lat_lon[i:i + BATCH]
        q = urllib.parse.urlencode({"latitude": ",".join(f"{p[0]:.5f}" for p in chunk), "longitude": ",".join(f"{p[1]:.5f}" for p in chunk)})
        got = None
        for attempt in range(12):
            r = subprocess.run(["curl", "-s", "-m", "60", "-A", UA, f"{API}?{q}"], capture_output=True, text=True, check=False)
            try:
                got = json.loads(r.stdout)["elevation"]
                if len(got) == len(chunk):
                    break
                got = None
            except Exception:
                got = None
            if "limit exceeded" in r.stdout:
                # Quota horaire de l'API gratuite : on attend la fenêtre suivante plutôt que d'échouer (le cache garde le reste).
                print(f"{slug} : quota horaire atteint, nouvelle tentative dans 10 min", flush=True)
                time.sleep(600)
                continue
            time.sleep(5 * (attempt + 1))
        if got is None:
            sys.exit(f"{slug} : l'API d'altitude ne répond pas ({r.stdout[:200]!r})")
        dem += [float(v) for v in got]
        time.sleep(1.0)
    json.dump({"lat_lon": lat_lon, "dem": dem}, open(cache, "w", encoding="utf-8"))
    return dem


def smooth_loop(values, spacing_m, sigma_m=SIGMA_M):
    """Filtre gaussien circulaire : la boucle se referme sans saut (la fin rejoint le début)."""
    v = np.array(values, dtype=float)
    n = len(v)
    sigma = sigma_m / spacing_m
    half = min(int(math.ceil(3.5 * sigma)), n // 2)
    k = np.exp(-0.5 * (np.arange(-half, half + 1) / sigma) ** 2)
    k /= k.sum()
    ext = np.concatenate([v[-half:], v, v[:half]])
    return np.convolve(ext, k, mode="valid")


def main():
    only = None
    refetch = "--refetch" in sys.argv
    osm_dir = None
    for a in sys.argv[1:]:
        if a.startswith("--only="):
            only = set(a.split("=")[1].split(","))
        elif a.startswith("--osm-cache="):
            osm_dir = a.split("=", 1)[1]
    candidates = [osm_dir] if osm_dir else [os.path.join(ROOT, "local", "osm")]
    # Dépôt principal quand on travaille dans un worktree git (le cache brut n'est pas versionné).
    probe = ROOT
    for _ in range(4):
        probe = os.path.dirname(probe)
        candidates.append(os.path.join(probe, "local", "osm"))
    osm_dir = next((c for c in candidates if c and os.path.isdir(c)), candidates[0])

    data = json.load(open(DATA, encoding="utf-8"))
    rows = []
    for c in data["circuits"]:
        if only and c["slug"] not in only:
            continue
        slug = c["slug"]
        if "lat_lon" not in c:
            polylines = way_geometries(osm_dir, slug, set(c["osm_ways"]))
            if not polylines:
                sys.exit(f"{slug} : aucune géométrie OSM dans {osm_dir} (il faut le cache de tools/import_real_circuits.py)")
            t, origin, med, p95 = register(c["points_m"], polylines)
            if med > 3.0 or p95 > 40.0:  # les raccords posés par l'importeur (trous de la cartographie) expliquent un 95e centile élevé
                sys.exit(f"{slug} : recalage douteux (résidu médian {med:.1f} m, 95e centile {p95:.1f} m)")
            c["lat_lon"] = lat_lon_of(c["points_m"], t, origin)
            print(f"{slug:13s} recalé : résidu médian {med:.2f} m, 95e centile {p95:.2f} m, décalage ({t[0]:.1f}, {t[1]:.1f}) m")
        c["dem_m"] = fetch_dem(slug, c["lat_lon"], refetch) if "dem_m" not in c or refetch else c["dem_m"]
        spacing = c["osm_length_m"] / len(c["points_m"])
        c["elev_m"] = [round(float(v), 1) for v in smooth_loop(c["dem_m"], spacing)]
        e = c["elev_m"]
        rows.append((slug, min(e), max(e), max(abs(e[(i + 1) % len(e)] - e[i]) / spacing for i in range(len(e)))))
    data["elevation_source"] = SOURCE
    json.dump(data, open(DATA, "w", encoding="utf-8"), ensure_ascii=False, separators=(",", ":"))
    print(f"{'circuit':14s} {'min m':>7s} {'max m':>7s} {'dénivelé':>9s} {'pente max':>9s}")
    for slug, lo, hi, g in rows:
        print(f"{slug:14s} {lo:7.1f} {hi:7.1f} {hi - lo:9.1f} {g * 100:8.1f} %")


if __name__ == "__main__":
    main()
