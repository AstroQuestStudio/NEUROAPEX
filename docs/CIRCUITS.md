# Circuits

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
| Game Circuit 1 | Autodromo Nazionale Monza |
| Game Circuit 2 | Red Bull Ring |
| Game Circuit 3 | Circuit de Spa-Francorchamps |
| Game Circuit 4 | Silverstone Grand Prix |
| Game Circuit 5 | Suzuka International |
| Game Circuit 6 | Circuit de Monaco |

The other thirty keep their number in the same order. The bank split is computed from the *old* names so that the
train / validation / test partition is exactly the same as in every earlier result (`circuits_data::bank_key`, tested
in `tests/real_circuits.rs`).

## Real circuits (traced from OpenStreetMap)

The 36 real circuits take their **centre line from OpenStreetMap**, not from anyone's memory of the shape. Data (c)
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

The check is the length: every imported loop is within 1.4 % of the official length (29 of 36 within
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
  (19 of the 36 need none).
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
  (`MAX_ELEVATION_GRADE`; 0 of 36 circuits needed it). The engine turns the slope into an acceleration along the track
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

| Circuit | Country | Official length | OSM loop vs official | Game length (u) | Largest local shift | Relief | Steepest | Note |
|---|---|---:|---:|---:|---:|---:|---:|---|
| Autodromo Nazionale Monza | Italy | 5.79 km | -0.3 % | 4030 | 0 m | 20 m | 4.0 % |  |
| Red Bull Ring | Austria | 4.32 km | -0.0 % | 3006 | 0 m | 64 m | 10.3 % |  |
| Circuit de Spa-Francorchamps | Belgium | 7.00 km | -0.1 % | 4859 | 7 m | 95 m | 9.9 % |  |
| Silverstone Circuit | United Kingdom | 5.89 km | +0.0 % | 4096 | 6 m | 11 m | 2.0 % | one missing straight of about 350 m (the pit straight) bridged in a straight line |
| Suzuka International Racing Course | Japan | 5.81 km | +0.0 % | 4045 | 5 m | 46 m | 7.0 % | figure of eight: the back straight crosses the exit of Degner on a bridge (two-level crossing, OSM `bridge=yes`) |
| Circuit de Monaco | Monaco | 3.34 km | -1.0 % | 2275 | 19 m | 50 m | 13.0 % | from the OSM circuit relation; a gap of 18 m in the data (tunnel) bridged in a straight line |
| Bahrain International Circuit | Bahrain | 5.41 km | +0.1 % | 3768 | 0 m | 17 m | 3.3 % |  |
| Jeddah Corniche Circuit | Saudi Arabia | 6.17 km | -0.1 % | 3798 | 10 m | 3 m | 1.0 % | drawn at 89 % to fit the distance grid |
| Albert Park Circuit | Australia | 5.28 km | +0.6 % | 3679 | 0 m | 6 m | 1.7 % | from the OSM circuit relation |
| Shanghai International Circuit | China | 5.45 km | -0.1 % | 3763 | 13 m | 7 m | 2.3 % |  |
| Miami International Autodrome | USA | 5.41 km | -0.0 % | 3766 | 11 m | 8 m | 3.7 % |  |
| Autodromo Enzo e Dino Ferrari | Italy | 4.91 km | -0.1 % | 3418 | 0 m | 34 m | 8.6 % |  |
| Circuit Gilles Villeneuve | Canada | 4.36 km | +0.0 % | 3028 | 8 m | 9 m | 3.7 % |  |
| Circuit de Barcelona-Catalunya | Spain | 4.66 km | -0.0 % | 3240 | 0 m | 32 m | 6.3 % |  |
| Hungaroring | Hungary | 4.38 km | -0.3 % | 3042 | 0 m | 35 m | 6.3 % |  |
| Circuit Zandvoort | Netherlands | 4.26 km | -0.1 % | 2962 | 4 m | 5 m | 2.3 % |  |
| Baku City Circuit | Azerbaijan | 6.00 km | -1.3 % | 4124 | 18 m | 33 m | 8.4 % | from the OSM circuit relation |
| Marina Bay Street Circuit | Singapore | 4.94 km | -0.1 % | 3398 | 17 m | 13 m | 5.0 % | from the OSM circuit relation |
| Circuit of the Americas | USA | 5.51 km | +0.1 % | 3834 | 0 m | 19 m | 6.3 % |  |
| Autódromo Hermanos Rodríguez | Mexico | 4.30 km | -0.0 % | 2947 | 14 m | 5 m | 2.0 % |  |
| Autódromo José Carlos Pace (Interlagos) | Brazil | 4.31 km | -0.1 % | 2997 | 2 m | 44 m | 8.6 % |  |
| Las Vegas Strip Circuit | USA | 6.20 km | +0.1 % | 4297 | 0 m | 22 m | 4.6 % | from the OSM circuit relation |
| Lusail International Circuit | Qatar | 5.42 km | +0.1 % | 3782 | 0 m | 4 m | 1.3 % |  |
| Yas Marina Circuit | UAE | 5.28 km | +0.3 % | 3681 | 0 m | 10 m | 2.3 % |  |
| Autodromo Internazionale del Mugello | Italy | 5.25 km | +0.0 % | 3655 | 0 m | 35 m | 8.0 % |  |
| Autódromo Internacional do Algarve | Portugal | 4.65 km | -0.1 % | 3226 | 1 m | 23 m | 7.0 % |  |
| Hockenheimring | Germany | 4.57 km | +0.0 % | 3198 | 17 m | 7 m | 2.4 % | a gap of up to 40 m in the data joined |
| Nürburgring Grand-Prix-Strecke | Germany | 5.15 km | -0.3 % | 3567 | 1 m | 51 m | 8.0 % |  |
| Sepang International Circuit | Malaysia | 5.54 km | +0.1 % | 3856 | 0 m | 20 m | 5.0 % |  |
| Istanbul Park | Turkey | 5.34 km | +0.1 % | 3724 | 0 m | 32 m | 8.0 % |  |
| Circuit Paul Ricard | France | 5.84 km | -1.3 % | 4020 | 0 m | 28 m | 3.3 % | from the OSM circuit relation |
| Kyalami Grand Prix Circuit | South Africa | 4.52 km | +0.1 % | 3144 | 0 m | 46 m | 9.6 % |  |
| Fuji Speedway | Japan | 4.56 km | -0.2 % | 3167 | 0 m | 42 m | 8.0 % |  |
| WeatherTech Raceway Laguna Seca | USA | 3.60 km | -0.0 % | 2501 | 0 m | 47 m | 10.6 % |  |
| Watkins Glen International | USA | 5.55 km | -1.4 % | 3799 | 0 m | 37 m | 7.3 % |  |
| Circuit de la Sarthe (Le Mans) | France | 13.63 km | -0.1 % | 4292 | 10 m | 36 m | 5.6 % | from the OSM circuit relation; drawn at 45 % to fit the distance grid |

### Not included, and why

None at the moment: every circuit of the list could be built from real data. Nothing is drawn from memory; a circuit that cannot be built is left out and listed here with the reason.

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
| Red Bull Ring | 9/10 | 9/10 | 9/10 | 9/10 | 34.0 s | 35.2 s |
| Monza | 10/10 | 10/10 | 10/10 | 10/10 | 35.2 s | 37.1 s |
| Imola | 8/10 | 7/10 | 7/10 | 8/10 | 36.0 s | 37.5 s |
| Zandvoort | 6/10 | 9/10 | 9/10 | 9/10 | 37.5 s | 39.0 s |
| Silverstone | 5/10 | 7/10 | 8/10 | 8/10 | 45.4 s | 47.0 s |
| Spa-Francorchamps | 4/10 | 4/10 | 6/10 | 6/10 | 52.6 s | 59.8 s |
| Monaco | 4/10 | 6/10 | 8/10 | 8/10 | 31.6 s | 34.4 s |
| Hungaroring | 3/10 | 9/10 | 9/10 | 9/10 | 38.4 s | 42.2 s |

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
