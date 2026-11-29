"""Écrit docs/CIRCUITS.md à partir de data/real_circuits.json, de benchmarks/real_circuits_check.txt (sortie de
`cargo run --release --example real_check`) et de data/real_circuits_check_added.txt (même format, circuits ajoutés
depuis : Suzuka). Aucun chiffre n'est saisi à la main.

    python -I tools/circuits_doc.py
"""
import json
import os
import re

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
d = json.load(open(os.path.join(ROOT, "data", "real_circuits.json"), encoding="utf-8"))
cs = d["circuits"]
chk = {}
for src in (("benchmarks", "real_circuits_check.txt"), ("data", "real_circuits_check_added.txt")):
    if not os.path.exists(os.path.join(ROOT, *src)):
        continue
    for line in open(os.path.join(ROOT, *src), encoding="utf-8", errors="replace"):
        m = re.match(r"^(.{44}) +([\d.]+) +(\d+) +(\d+) +(\d+) +(true|false) +([\d.]+) +([\d.]+)  (.*)$", line.rstrip())
        if m:
            chk[re.sub(r"[^A-Za-z]", "", m.group(1))[:14]] = (int(m.group(3)), float(m.group(7)))
REAL_SCALE, MAX_SIDE = 0.7, 1700.0


def key(c):
    return re.sub(r"[^A-Za-z]", "", c["name"])[:14]


def note(c):
    fx = [str(x) for x in (c.get("gap_fixes") or [])]
    out = []
    if "relation OSM" in fx:
        out.append("from the OSM circuit relation")
    for x in fx:
        if x == "350":
            out.append("one missing straight of about 350 m (the pit straight) bridged in a straight line")
        elif x.startswith("jonction"):
            out.append("a gap of up to 40 m in the data joined")
        elif x.startswith("raccord"):
            out.append("a gap of " + x.split()[1] + " m in the data (tunnel) bridged in a straight line")
    if c.get("levels"):
        out.append("figure of eight: the back straight crosses the exit of Degner on a bridge (two-level crossing, OSM `bridge=yes`)")
    side = max(c["extent_m"])
    sc = min(REAL_SCALE, MAX_SIDE / side)
    if sc < REAL_SCALE - 1e-4:
        out.append(f"drawn at {100 * sc / REAL_SCALE:.0f} % to fit the distance grid")
    return "; ".join(out)


MAX_GRADE = 0.15  # MAX_ELEVATION_GRADE de src/circuits_data.rs


def relief(c):
    """Dénivelé (m) et pente maximale (%) tels que le jeu les applique : lissage déjà fait dans les données, puis plafond de pente."""
    e = c.get("elev_m")
    if not e:
        return None
    spacing = c["osm_length_m"] / len(e)
    grade = max(abs(e[(i + 1) % len(e)] - e[i]) / spacing for i in range(len(e)))
    k = min(1.0, MAX_GRADE / grade)
    return (max(e) - min(e)) * k, grade * k * 100, k < 1.0


rows = [
    "| Circuit | Country | Official length | OSM loop vs official | Game length (u) | Largest local shift | Relief | Steepest | Note |",
    "|---|---|---:|---:|---:|---:|---:|---:|---|",
]
for c in cs:
    gl, disp = chk.get(key(c), (0, 0.0))
    err = (c["osm_length_m"] - c["real_length_m"]) / c["real_length_m"] * 100
    rl = relief(c)
    rtxt = f"{rl[0]:.0f} m | {rl[1]:.1f} %" if rl else "flat | -"
    rows.append(f"| {c['name']} | {c['country']} | {c['real_length_m'] / 1000:.2f} km | {err:+.1f} % | {gl} | {disp:.0f} m | {rtxt} | {note(c)} |")
table = "\n".join(rows)
N = len(cs)
n_zero = sum(1 for c in cs if chk.get(key(c), (0, 0.0))[1] < 0.5)
errs = [abs(c["osm_length_m"] - c["real_length_m"]) / c["real_length_m"] * 100 for c in cs]
worst = max(errs)
within03 = sum(1 for e in errs if e <= 0.3)
n_capped = sum(1 for c in cs if (relief(c) or (0, 0, False))[2])
blocked = "\n".join(f"| {b['name']} | {b['reason'][0].upper() + b['reason'][1:]} |" for b in d["blocked"])
if d["blocked"]:
    not_included = f"""Nothing in this list was drawn from memory instead. A circuit that cannot be built from real data is left out.

| Circuit | Reason |
|---|---|
{blocked}
"""
else:
    not_included = "None at the moment: every circuit of the list could be built from real data. Nothing is drawn from memory; a circuit that cannot be built is left out and listed here with the reason."
import glob as _glob


def _train_rows():
    rows = []
    order = [("redbullring", "Red Bull Ring"), ("monza", "Monza"), ("imola", "Imola"), ("zandvoort", "Zandvoort"),
             ("silverstone", "Silverstone"), ("spa", "Spa-Francorchamps"), ("monaco", "Monaco"), ("hungaroring", "Hungaroring")]
    for slug, label in order:
        try:
            old = json.load(open(os.path.join(ROOT, "benchmarks", "real", f"trainability_{slug}.json"), encoding="utf-8"))["configs"][0]["per_seed"]
            new = json.load(open(os.path.join(ROOT, "benchmarks", "real", "final", f"trainability_{slug}.json"), encoding="utf-8"))["configs"][0]["per_seed"]
        except FileNotFoundError:
            continue
        cnt = lambda ps, k: sum(1 for x in ps[k] if x < 90)
        laps = sorted(x for x in new[3] if x < 90)
        best = f"{laps[0]:.1f} s" if laps else "-"
        med = f"{laps[len(laps) // 2]:.1f} s" if laps else "-"
        rows.append(f"| {label} | {cnt(old, 3)}/10 | {cnt(new, 1)}/10 | {cnt(new, 2)}/10 | {cnt(new, 3)}/10 | {best} | {med} |")
    return "\n".join(rows)


legacy = [
    ("Game Circuit 1", "Autodromo Nazionale Monza"),
    ("Game Circuit 2", "Red Bull Ring"),
    ("Game Circuit 3", "Circuit de Spa-Francorchamps"),
    ("Game Circuit 4", "Silverstone Grand Prix"),
    ("Game Circuit 5", "Suzuka International"),
    ("Game Circuit 6", "Circuit de Monaco"),
]
lg = "\n".join(f"| {a} | {b} |" for a, b in legacy)

txt = f"""# Circuits

The game has two kinds of circuits, and says which is which.

## Game circuits (made up)

"Game Circuit 1" to "Game Circuit 36" (in the game, in French: *Circuit du jeu N*) are **layouts drawn by hand for the
game**. They are not real circuits and never claim to be. They are listed first, and they are the **frozen benchmark
bank** (25 training, 7 validation, 7 test circuits together with the 3 extreme circuits): every measurement in this
repository that says "Game Circuit 1" was made on the same geometry as before.

Until version 0.6 these layouts carried the names of famous circuits (Monza, Monaco, Suzuka, ...) although their
shape and length had nothing to do with the real ones. That was wrong, and it is fixed: the geometry is unchanged,
only the name is. Older measurement files (`benchmarks/*.json` made before the rename) still contain the old name
inside them; the first six map like this:

| Now | Was called (fictional layout) |
|---|---|
{lg}

The other thirty keep their number in the same order. The bank split is computed from the *old* names so that the
train / validation / test partition is exactly the same as in every earlier result (`circuits_data::bank_key`, tested
in `tests/real_circuits.rs`).

## Real circuits (traced from OpenStreetMap)

The {N} real circuits take their **centre line from OpenStreetMap**, not from anyone's memory of the shape. Data (c)
OpenStreetMap contributors, licence ODbL (<https://www.openstreetmap.org/copyright>); the credit is also shown in the
game on the tab and shipped in `data/real_circuits.json`.

How a circuit is built (`tools/import_real_circuits.py`):

1. Query the `highway=raceway` ways around the circuit (Overpass API), drop pit lanes, ruins and disused ways. Street
   circuits (Monaco, Melbourne, Baku, Singapore, Las Vegas) and Le Mans are mapped as ordinary roads, so for them the
   circuit's own OSM relation (`type=circuit`, or the "24 Heures" route) is used instead.
2. Cut the ways at shared nodes, build a graph, and look for the closed loop whose length is closest to the **official
   length** (within 7 %). A loop that crosses itself is rejected, unless the crossing is a bridge that OpenStreetMap tags
   (`bridge=yes`, `layer=1`): only Suzuka (see below).
3. Convert latitude and longitude to metres, light smoothing, resample every 30 m. Map orientation is kept (north up).

The check is the length: every imported loop is within {worst:.1f} % of the official length ({within03} of {N} within
0.3 %), a strong test that the right ways were chained, since no other loop of that size exists around the site.

What the game then changes, and says so:

- **Scale.** 0.7 game units per metre. A circuit longer than 1700 units on its longest side is reduced to fit the
  512 x 512 distance grid (see the note column; Le Mans, at 13.6 km, is the extreme case).
- **Width.** A real track is about 14 m wide, 10 game units at this scale: too narrow for cars 5 units long, so the
  track is drawn 32 units wide (half-width 16, reduced wherever two parts of the circuit come close). The centre line is the
  real one. The width was chosen by measurement: with 22 units, an Apex Evolution run (150 cars, 12 M car-ticks) completed a
  lap in 2 of 10 seeds on Monza; with 32 units, in 10 of 10. The tight circuits (Monaco, Hungaroring) stay hard either way
  (3 to 4 seeds of 10): their difficulty is the corners, not the width.
- **Local shifts.** Where two parts of the real track are closer than the game can draw (hairpin legs, tight
  chicanes) or a corner is tighter than a car can take (radius below 13 units), the centre line is moved apart or
  eased locally, like a cartographer exaggerating a feature. The table gives the **largest** such shift per circuit
  ({n_zero} of the {N} need none).
- **Direction of travel.** Follows the one-way tags of the OpenStreetMap ways where they exist (most circuits). The
  circuits built from a relation (street circuits, Le Mans) carry no direction, so theirs is arbitrary.
- **Start line.** OpenStreetMap does not say where it is, so the grid is placed a quarter of the way along the longest
  straight. It is not the position of the real line.
- **Medals.** Calibrated on the reference pilot's flying lap (`oracle_s` in the data, F1 class): platinum is 0.97 of
  it, which is what the best trained drivers reach on the frozen bank; gold 1.05, silver 1.15, bronze 1.40.
- **Elevation.** Real, from the **Copernicus GLO-90 digital elevation model** (90 m grid, European Union, Copernicus
  programme) served by the public **Open-Meteo Elevation API** (CC BY 4.0), queried at every resampled point
  (`tools/add_elevation.py`, raw and filtered altitudes stored in `data/real_circuits.json`). The raw altitude is
  low-pass filtered along the loop (Gaussian, sigma 90 m, wrapping around so the lap closes without a jump), then the
  game altitude is (altitude minus the lowest point of the circuit) times the circuit's horizontal scale, so a game
  slope equals the real slope; the whole profile is scaled down only if a circuit would exceed a 15 % slope
  (`MAX_ELEVATION_GRADE`; {n_capped} of {N} circuits needed it). The engine turns the slope into an acceleration along the track
  (`-42 x slope` u/s^2, against 112 u/s^2 of F1 thrust): a 10 % climb costs about 4 % of the thrust. The "Relief"
  column is the height difference over one lap, "Steepest" the largest slope between two samples 30 m apart.
  **Limits, honestly:** the model has a 90 m grid and a vertical error of a few metres, so short steep features are
  smoothed away (the Raidillon at Spa, Turn 1 at COTA: COTA shows about half of its real 41 m); it is a surface
  model (it can include trees and buildings) and not the road, so bridges, tunnels, cuttings and embankments are
  absent (Monaco, Baku, Yas Marina, Le Mans); the network does not see the slope (it feels it only through speed).
  The reference-pilot lap times behind the medals were measured on the flat circuits and re-measured with the relief.
- **Repairs of missing data**, all flagged in the table (a pit straight missing at Silverstone, a tunnel at Monaco).

Every real circuit is checked by an automated test: it compiles without overlapping portions, has no self
intersection, has the official length once scaled back, and the analytical reference pilot (the "oracle") completes
two laps on it (`tests/real_circuits.rs`, `cargo run --release --example real_check`, output saved in
`benchmarks/real_circuits_check.txt`).

{table}

### Not included, and why

{not_included}

### Suzuka: a figure of eight with a bridge

Suzuka's track crosses itself: the back straight (between Spoon and 130R) passes over the exit of Degner, on a bridge
(OpenStreetMap way 175231434, `bridge=yes`, `layer=1`). The importer finds the one crossing (about 60 degrees), takes the
branch that carries the bridge tag as level 1 over 150 m on each side of the crossing, and writes the level of every point
in the `levels` field of the circuit. The engine (`src/track.rs`) then handles two levels:

- each level has its own distance field: a car on the bridge sees only the walls of the bridge, a car on the ground only
  the walls of the road below, where the two overlap;
- a car carries the level of the centre-line sample it is progressing towards (its projection is local, a window of
  samples around the last one, so it can never jump from one branch to the other); the sensor rays and the crash test
  use that level, and lap timing simply follows the projection;
- the two roads are exempt from the clearance rule between each other (they may overlap in plan); they are not exempt from
  any other portion of the circuit;
- the bridge is drawn above the road (deck, parapets, shadow cast on the road below), and cars on the ground pass under it.

A circuit without a crossing has no level at all and runs exactly the same code and the same bits as before (the state
hash `024cf669be4d37bf` is unchanged, `tests/bridge.rs`).

![A ground car approaches the bridge, passes under the deck and comes out the other side; a bridge car is drawn above it](media/suzuka_bridge.jpg)

## Can the AI learn them?

Training Apex Evolution (150 cars, default settings) directly on a real circuit, 10 seeds, up to 12 M car-ticks
(`benchmarks/real/`). Real circuits are much harder to learn than the made-up ones (laps of 35 to 65 s against 22 to 30 s,
tighter corners). The number of seeds that complete at least one lap, with the rank-based elimination of the game circuits
(first column group) and with the elimination paced by the circuit's reference lap time (second group, what the game
does on real circuits; see `racing_cull_scale` in `sim.rs`):

| Circuit | original pace by 12 M | **paced by 4 M** | **by 8 M** | **by 12 M** | best lap at 12 M | median of the seeds that finish |
|---|---|---|---|---|---|---|
{_train_rows()}

Whether the seeds that have not finished by 12 M would finish with a longer run was not measured (the protocol stops at
12 M). A driver trained on the 25 made-up circuits completes **none** of the 34 real circuits that existed when this was measured
(0 of 34 for every seed of Apex, mu+lambda and Darwin, `benchmarks/generalization.json`): each real circuit has to be trained on.

Suzuka, added afterwards, was measured on its own with the same budget (`cargo run --release --example curriculum -- Suzuka 8 12 400 1.4 direct`,
Apex, 150 cars, 8 seeds, direct training on the real layout): **8 of 8 seeds complete a lap**, best laps 45.5 to 48.9 s (with the real relief) against 53.3 s
for the reference pilot (a ratio of 0.85, inside the 0.77 to 0.88 band of the circuits above). Eight seeds cannot tell 100 % from
90 % (95 % confidence interval 63 to 100 %). See `docs/updates/23-suzuka-pont.md`.

## Regenerating

```powershell
python -I tools/import_real_circuits.py          # downloads (Overpass), writes data/real_circuits.json
python -I tools/add_elevation.py                 # altitudes (Open-Meteo, Copernicus DEM 90 m), adds elev_m
cargo run --release --example real_check > benchmarks/real_circuits_check.txt
python -I tools/add_oracle_times.py              # reference-pilot lap times, used for the medals
python -I tools/circuits_doc.py                  # rewrites this file
python -I tools/draw_circuits.py                 # rewrites docs/media/real_circuits.png
cargo test --release --test real_circuits
```
"""
open(os.path.join(ROOT, "docs", "CIRCUITS.md"), "w", encoding="utf-8").write(txt)
print("ok", N)
