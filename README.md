<p align="center">
  <img src="assets/icon.png" width="96" alt="NEUROAPEX" />
</p>

<h1 align="center">NEUROAPEX</h1>
<p align="center">
  <strong>A neuroevolution motorsport lab in Rust.</strong><br/>
  Hundreds of tiny neural-network drivers learn to race by evolution, on the real layouts of 36 circuits.<br/>
  No ML framework, no gradients, no cloud: everything runs on your machine.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2024-orange?logo=rust" />
  <img src="https://img.shields.io/badge/render-wgpu-38D2F5" />
  <img src="https://img.shields.io/badge/tests-106%20passing-3AE091" />
  <img src="https://img.shields.io/badge/license-MIT-lightgrey" />
</p>

<p align="center">
  <img src="docs/media/readme/sandbox.jpg" width="900" alt="150 neural drivers learning a circuit, live" />
</p>

## Try it (Windows)

Download `NEUROAPEX-windows-x64.zip` from the [latest release](../../releases/latest), unzip, run `neuroapex.exe`.
From the main menu, press **Sandbox** and watch a population learn a circuit in a couple of minutes; open any driver's
brain while it drives. Needs a GPU with Vulkan or DirectX 12 and a CPU with AVX2 (any x86-64 chip since 2013 or so; there is a scalar fallback).

To build from source: `cargo build --release` (Rust 2024 edition, stable).

## What it is

A population of cars, each driven by a small neural network (24 inputs, two hidden layers of 16 and 10 neurons, 3 outputs: 574 weights and 29 biases), learns a circuit by evolution. The
game is also a measuring instrument: lap times are interpolated below the tick, every method is compared at the same
*simulated work*, and results are checked against a deterministic analytical pilot and against circuits the drivers
never trained on.

<p align="center">
  <img src="docs/media/readme/menu.jpg" width="900" alt="Main menu with the live AI demo" />
</p>

## Architecture

```
            +-----------------------------------------------------------+
            |                  one simulation tick (60 Hz)              |
            |                                                           |
 track ---> |  observe  ---->  network  ---->  dynamics  ---->  state   |
 (SDF,      |  9 rays +        24-16-10-3      friction-       position |
  centre    |  speed, slip,    AVX2, 8         ellipse tyres,  progress |
  line,     |  curvature       neurons per     downforce,      lap time |
  levels)   |  ahead           register        6 vehicle       crashes  |
            |                                  classes                  |
            +----------------------------+------------------------------+
                                         |  every generation
                              +----------v-----------+
                              |    Apex Evolution    |   5 operators, shares
                              | rank, elites, cull   |   adapted online
                              +----------------------+
```

| Module | Role |
|---|---|
| `track.rs` | Centre line, arc-length sampling, signed-distance field, wall ray casting (AVX2, 8 rays at once, **bit-identical** to the scalar version), two-level crossings (Suzuka's bridge) |
| `observe.rs` | The single observation function: feeds the game, the lab, imitation learning and the brain inspector |
| `brain.rs` | The network: transposed-weight AVX2 forward pass, 8 neurons per register, same operations in the same order as the scalar one |
| `dynamics.rs` | Friction-ellipse vehicle model, six classes (F1, F2, GT3, LMP1, rally, superkart) |
| `sim.rs` | The game simulation, Apex Evolution, cup, deterministic online start, state hash |
| `lab.rs`, `bin/apex_lab.rs` | Headless episodes, optimisers, lexicographic fitness, certification on frozen circuits |
| `oracle.rs` | Analytical reference pilot (curvature-minimising line, forward/backward speed profile, pure pursuit) |
| `circuits_data.rs` | The 36 made-up "Game Circuits" (benchmark bank) and the 36 real ones built from `data/real_circuits.json` |
| `audio.rs`, `audio_dsp.rs` | Procedural engine voice and music, synthesised in real time (no audio files) |
| `renderer.rs`, `ui.rs`, `app.rs` | wgpu pipelines + WGSL shaders, egui interface |

### Apex Evolution

One optimiser instead of a menu of strategies. Five operators generate the children of each generation: local
self-adaptive Gaussian mutation, mirrored (antithetic) search around the weighted-recombination centre, neuron-row
crossover, sparse strong mutation of a few genes, and drift along the elite's last move. Each operator's share of the
population is re-tuned every generation from what actually reaches the elite. The best 1/16 are protected from a
racing cull that stops cars unable to reach them; while no car has completed a lap yet, half the children come from local
mutation. The older strategies (mu+lambda, mirrored, Darwin) stay in the code as benchmark baselines.

<p align="center">
  <img src="docs/media/apex_evolution.png" width="900" alt="Apex Evolution: population, rank, elite, five operators and their adaptive shares" />
</p>

## Real circuits

36 real circuits are traced from OpenStreetMap (ODbL): real shape, real length (every loop within 1.4 % of the
official figure), street circuits and Le Mans included, with real elevation from the Copernicus DEM. Suzuka's figure of
eight runs on a two-level bridge handled by the engine. How they are built and what the game changes:
[docs/CIRCUITS.md](docs/CIRCUITS.md).

<p align="center">
  <img src="docs/media/real_circuits.png" width="900" alt="Real circuits traced from OpenStreetMap" />
</p>
<p align="center">
  <img src="docs/media/suzuka_bridge.jpg" width="640" alt="Suzuka: a car passes under the bridge while another crosses over it" />
</p>

Tight hairpins are hard for an evolving population. A **progressive warm-up** (gentler layout, then the real one as soon
as a lap is completed, brains kept) raised the number of seeds that complete a lap from 123 to 136 out of 140 over
seven real circuits.

## How it is measured

A benchmark is only worth what its protocol is worth. This one is built so that a result can be wrong in public: a
frozen train / validation / test split of the circuits, tuning seeds kept apart from judging seeds, equal simulated
work (car-ticks) between methods, a Mann-Whitney test, an analytical referee pilot, and a state hash that is identical
on one thread or six (`024cf669be4d37bf`: same seed, same race, bit for bit).

<p align="center">
  <img src="docs/media/protocol.png" width="900" alt="The Apex Protocol, hand-drawn" />
</p>

### Results (Game Circuit 1, median best lap, 100 fresh judging seeds)

| Setup | 2 M | 4 M | 8 M | 12 M car-ticks |
|---|---|---|---|---|
| **Apex Evolution, 150 cars** | 22.95 s | 22.65 s | 22.39 s | 22.28 s |
| mu+lambda, 100 cars (best baseline) | 23.46 s | 22.88 s | 22.52 s | 22.38 s |
| mu+lambda, 150 cars | 23.84 s | 23.17 s | 22.63 s | 22.48 s |

Apex 150 against the best baseline (Mann-Whitney, two-sided): p < 0.0005 at 2 M and 4 M, **p = 0.041 at 8 M, p = 0.246
at 12 M**. In plain words: Apex at 8 M matches the best baseline at 12 M (22.39 s vs 22.38 s, 1.5x less work) and Apex at 4 M
matches mu+lambda 150 at 8 M (half the work); it is still significantly ahead of the best baseline at 8 M, and **at 12 M the
two converge to the same ceiling** (p = 0.246: no difference can be claimed). Raw data: [`benchmarks/fresh5000/`](benchmarks/fresh5000/jeu1_100seeds.json). On two harder circuits
(Game Circuit 5 and 6) the advantage holds at every budget; over 6 vehicle classes x 3 circuits (54 comparisons) Apex is
better in 38 and never worse.

<p align="center">
  <img src="docs/media/budget.png" width="900" alt="Best lap against simulation work, four setups" />
</p>

### Throughput

| 5,000 cars, headless | Before | Now |
|---|---|---|
| 60 Hz decisions | 1.61 M car-ticks/s | **2.34 M car-ticks/s** (+46 %) |
| 30 Hz decisions | 2.83 M car-ticks/s | **4.18 M car-ticks/s** (+48 %) |

Results are identical to the bit: the AVX2 ray caster (8 rays per register, gathers on the distance field) and the
8-neuron AVX2 network (measured 2.1x to 3.3x faster than the scalar one in isolation, on a busy machine) are tested against their scalar twins on
thousands of inputs (`tests/raycast_batch.rs`, `tests/brain_simd.rs`), and the state hash does not move.

### Honest limits

- A driver trained on the made-up Game Circuits completes **none** of the real circuits (0 of 34 measured): generalisation
  from those circuits to real, tighter layouts is an open problem here.
- Apex still fails to complete a first lap in about 1 seed in 30 on some circuits.
- The advantage over mu+lambda on Game Circuit 1 disappears at 12 M car-ticks (see above); five tuning sets were tried
  and abandoned before the final one, and that setting was tuned on three circuits only.
- The numbers describe this game's own physics, not real Formula 1. The online mode is tested in one process and over
  local sockets, not on two real machines. The relief of real circuits is physical (slope) but not drawn on screen.

## Getting started

```bash
cargo build --release
./target/release/neuroapex                       # the game

cargo run --release --bin apex_tracks            # audit every circuit
cargo run --release --bin apex_lab -- oracle     # reference lap on every track
cargo run --release --bin apex_lab -- bank       # frozen train / validation / test split
cargo run --release --example budget_protocol -- 30 "Circuit du jeu 1"   # equal-work protocol, 30 seeds
cargo run --release --example hash_demo          # state hash, 1 thread vs 6 threads
cargo run --release --bin apex_lab -- train --strategy apex --bank --batch 4 --budget 100000000 --seed 7 --save my_driver
cargo run --release --bin apex_lab -- certify --brain my_driver --set test
cargo test --release
```

Trained drivers are written to `saves/garage/` and appear in the game's Garage. Drop your own `.wav` files in
`music/` to replace the built-in music.

| Key | Action |
|---|---|
| `Space` | Play / pause |
| `N` | Force next generation |
| `F` | Follow camera / overview |
| `H` | TV broadcast HUD |
| `W A S D` | Drive your own car in *Drive vs AI* (`R` to respawn) |
| `C` | Chase camera / fixed north-up view |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo in Track Studio |

## Data credits

Real circuit layouts: © OpenStreetMap contributors, [ODbL](https://www.openstreetmap.org/copyright). Elevation:
Copernicus DEM GLO-90 via the Open-Meteo Elevation API (CC BY 4.0). See [`data/README.md`](data/README.md).
[docs/SCIENCE.md](docs/SCIENCE.md) (in French) lists what is and is not new, with references.

## License

MIT for the code, see [LICENSE](LICENSE); `data/real_circuits.json` is under the ODbL.
