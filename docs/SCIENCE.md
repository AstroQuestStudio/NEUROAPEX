# The science behind NEUROAPEX

This page says what the project measures, how, what it found, and what is and is not new. Every number here comes
from a command in this repository, with raw outputs in [`benchmarks/`](../benchmarks/).

![The Apex Protocol](media/protocol.png)

## 1. The question

*Which way of evolving a small neural driver reaches a fast lap soonest, and is the difference real?*

The driver is a small feed-forward network (a few hundred weights) that reads 9 distance rays plus 15 derived signals
(speed, slip, heading error, upcoming curvature, braking urgency...) and outputs steering and throttle. It is trained
**only** by evolution: no gradients, no ML framework, no pretraining. Ranking is lexicographic: a car that finishes a
lap beats every car that does not, then the fastest lap wins.

## 2. The protocol

| Rule | Why |
|---|---|
| Frozen split of the 39 circuits by a hash of the name: 25 train, 7 validation, 7 test | nobody can tune on the test tracks by accident |
| Tuning seeds (2000+) are never the judging seeds (1000+) | otherwise you measure how well you fitted the seeds |
| 10 independent seeds per method | one run says nothing |
| Median, bootstrap 95 % interval, Mann-Whitney test | no normality assumption; "can't tell" is an allowed answer |
| A car that never finishes counts as the worst result | a method that fails often cannot look good |
| An analytical reference pilot per track | a yardstick that does not depend on any trained driver |
| A state hash, identical on 1 or 6 threads | anyone can reproduce a run bit for bit |

```powershell
cargo run --release --example strategy_protocol -- 400 60 10 "Circuit du jeu 1"
cargo run --release --example strategy_protocol -- 200 60 10 "Circuit du jeu 6"
```

## 3. What it found

Game Circuit 1, 400 cars, 60 generations, 10 judging seeds:

![Results](media/results.png)

| Method | Final median | 95 % interval | Generations to 23.5 s / 23.0 s / 22.6 s |
|---|---|---|---|
| Apex Evolution | 22.26 s | 21.96 - 22.63 | 14 / 19 / 39 |
| mu+lambda ES | **22.13 s** | 21.97 - 22.24 | 15 / 26 / 34 |
| Mirrored ES | 22.30 s | 22.13 - 22.45 | 18 / 32 / 44 |
| Darwin (genetic) | 22.74 s | 22.46 - 23.06 | **9 / 15** / never |

Mann-Whitney p at the finish: Apex vs mu+lambda **0.47**, Apex vs Mirrored 1.00, Apex vs Darwin 0.014,
mu+lambda vs Darwin 0.001, mu+lambda vs Mirrored 0.054, Mirrored vs Darwin 0.009.

What this means, in plain words:

- **Apex Evolution does not beat mu+lambda at the finish.** p = 0.47: we cannot tell them apart.
- **Darwin starts fastest and finishes worst.** Genetic crossover gets to a decent lap quickly and then stalls; local
  mutation takes longer and goes further. No single strategy wins at every stage.
- **Apex reaches 23.0 s in 19 generations instead of 26** (mu+lambda), but needs 39 instead of 34 for 22.6 s.
- **On the harder circuit (Game Circuit 6) the speed gap is larger**, and Apex is the only method that gets to 23.0 s in half the seeds. The final lap time is still not significantly different from mu+lambda.
- An earlier version of this README claimed bigger gaps from 3 seeds. With 10 seeds the gaps shrank. It was corrected.

A second, harder circuit (Game Circuit 6, 200 cars, 10 judging seeds):

![Results on Game Circuit 6](media/results_jeu6.png)

| Method | Finished all 10 seeds | Final median | Generations to 23.5 s / 23.0 s |
|---|---|---|---|
| Apex Evolution | 10 / 10 | **22.55 s** | **34 / 54** |
| mu+lambda ES | 10 / 10 | 23.02 s | 55 / not reached |
| Mirrored ES | 8 / 10 | 23.25 s | 60 / not reached |
| Darwin (genetic) | 10 / 10 | 24.81 s | not reached |

At the finish Apex vs mu+lambda is p = 0.24 (not significant), Apex vs Darwin p = 0.007, mu+lambda vs Darwin p = 0.026.
The visible difference is **speed**: Apex is the only method that reaches 23.0 s in at least half the seeds inside 60
generations, and it reaches 23.5 s in 34 generations against 55. Two Mirrored runs never completed a lap.
Raw data: [`benchmarks/protocol_jeu6.json`](../benchmarks/protocol_jeu6.json).

## 3b. The cost, in simulation work

Machine time follows **car-ticks**: the sum, over every simulation tick, of the cars still racing. Everything is also
compared at equal car-ticks (`examples/budget_protocol.rs`, 30 judging seeds 1000 to 1029, never used for tuning, Mann-Whitney
two-sided, `tools/budget_stats.py`).

![Best lap against work](media/budget.png)

Median best lap on Game Circuit 1 after at most 2 / 4 / 8 / 12 million car-ticks:

| Setup | 2 M | 4 M | 8 M | 12 M |
|---|---|---|---|---|
| Apex Evolution, 100 cars, racing elimination | 22.98 | 22.70 | 22.46 | 22.34 |
| **Apex Evolution, 150 cars, racing elimination** | **22.81** | **22.45** | **22.26** | **22.16** |
| mu+lambda, 100 cars, same elimination | 23.57 | 22.89 | 22.54 | 22.44 |
| mu+lambda, 150 cars, same elimination | 23.64 | 23.21 | 22.72 | 22.57 |
| mu+lambda, 400 cars, old setup | 24.17 | 23.49 | 23.11 | 22.75 |
| Darwin, 400 cars, old setup | 23.50 | 23.11 | 22.90 | 22.90 |
| Apex Evolution, 400 cars, old setup *(measured before the exploration phase)* | 23.85 | 23.20 | 22.73 | 22.45 |

- **Apex at 4 M car-ticks reaches 22.45 s; the old reference setups need 12 M for 22.75 s (mu+lambda, 400 cars) and
  22.90 s (Darwin, 400 cars).** A third of the work for an equal or better lap. Against both old setups Apex is
  better at every budget (p < 0.001 everywhere).
- Against a mu+lambda given the **same elimination and population**, Apex (150 cars) is better at every budget against the 150-car
  one (p <= 0.0000). Against the **best mu+lambda, the 100-car one**, it is better with p < 0.001 at 2 and 4 M,
  **p = 0.0001 at 8 M and p = 0.0023 at 12 M**: the 12 M figure is a hair above the 0.05 threshold (median
  22.16 s against 22.44 s), and it is reported as measured, not rounded.
- **What changed since the first 30-seed measurement.** Before the *exploration phase* (below), Apex tied this mu+lambda from
  8 M on (p = 0.41 at 8 M, 0.47 at 12 M; medians 22.58 s and 22.46 s). The phase was designed on tuning seeds 2000+ and 3000+
  (it was aimed at the Game Circuit 5 failures described below, not at this circuit), then Apex was re-judged on seeds 1000+.
- **Where the saving comes from**, by decomposition. The *racing elimination* (every second, keep only the best 3/8
  of the cars still racing, carried elites excepted, since only the best eighth become parents) and *fewer cars* cut
  most of the work, and they help mu+lambda as well. The algorithm adds an early lead on top (about 0.2 to 0.6 s at 2 to 4 M).
- The default population of the game is 150 (was 800): 100 is enough on Game Circuit 1, not on Game Circuit 6.

**Elite share (last change of the night).** The tables above hold the **final** Apex 150 (elites = population / 16, at least 8, with the exploration phase), measured on the 30 judging seeds; the rows for Apex 100 and Apex 400 were measured with the earlier setting (elites = population / 8) and are not comparable one-to-one. Before the change, Apex 150 against the best mu+lambda on Game Circuit 1 was p = 0.0099 at 8 M and p = 0.0501 at 12 M. The change was tuned on seeds 2000+ and 3000+ only, then judged once. The equal-work protocol over the six vehicle classes and the `apex_lab` certification (own elite share) were **not** replayed with it.

**The exploration phase.** While no lap has been completed yet, the elite are unrelated networks and their weighted mean (the
"centre" that the mirror, crossover and drift operators rely on) has no meaning. In that phase half of the children come
from local mutation, the rest mostly from sparse gene mutation, and the centre-based operators only get their 4 % floor
(`EXPLORE_LOCAL_SHARE` in `sim.rs`). From the first completed lap, the adaptive shares take over as before.

**Game Circuit 6 (harder, 30 judging seeds)** shows the algorithm itself, not only the cheaper evaluation:

![Best lap against work, Game Circuit 6](media/budget_jeu6.png)

| Setup | 2 M | 4 M | 8 M | 12 M |
|---|---|---|---|---|
| Apex Evolution, 100 cars, racing elimination | 24.48 | 23.74 | 23.47 | 23.26 |
| **Apex Evolution, 150 cars, racing elimination** | **23.72** | **22.59** | **22.15** | **21.98** |
| mu+lambda, 100 cars, same elimination | 26.86 | 24.41 | 23.40 | 22.93 |
| mu+lambda, 150 cars, same elimination | 28.43 | 26.25 | 24.27 | 23.54 |
| mu+lambda, 400 cars, old setup | 29.13 | 27.09 | 25.45 | 24.24 |
| Darwin, 400 cars, old setup | 26.61 | 24.49 | 23.78 | 23.58 |
| Apex Evolution, 400 cars, old setup *(measured before the exploration phase)* | 27.37 | 24.55 | 22.96 | 22.55 |

Apex (150 cars) beats every mu+lambda and Darwin variant at every budget (p <= 0.000 against the best mu+lambda variant, which
is the 100-car one; p < 0.001 against the 150-car one). It needs 4 M for 22.59 s where the old mu+lambda is at
24.24 s after 12 M. Apex with 100 cars is clearly weaker on this track (23.26 s at 12 M; Apex 150
against Apex 100: p = 0.000), which is why the default population is 150, not 100.

**Game Circuit 5 (30 judging seeds)**, a third circuit, less clear-cut:

| Setup | 2 M | 4 M | 8 M | 12 M |
|---|---|---|---|---|
| Apex Evolution, 100 cars, racing elimination | 27.50 | 26.66 | 26.40 | 26.34 |
| **Apex Evolution, 150 cars, racing elimination** | **27.30** | **26.27** | **25.99** | **25.80** |
| mu+lambda, 100 cars, same elimination | 28.90 | 27.45 | 26.76 | 26.44 |
| mu+lambda, 150 cars, same elimination | 29.79 | 27.96 | 27.04 | 26.49 |
| mu+lambda, 400 cars, old setup | 30.68 | 28.76 | 27.25 | 26.88 |
| Darwin, 400 cars, old setup | 28.72 | 27.64 | 27.16 | 27.10 |
| Apex Evolution, 400 cars, old setup *(measured before the exploration phase)* | 29.49 | 27.43 | 26.43 | 26.09 |

Apex (150 cars) has the best median at every budget. Against the old mu+lambda and Darwin it is significant at every budget
(p <= 0.000). Against a mu+lambda given the same elimination it is significant early (p <= 0.001 at 2 and 4 M) and then
ties with the 100-car one (p = 0.00 at 8 M, 0.00 at 12 M) and the 150-car one (p = 0.000 at 8 M, 0.00 at 12 M).
So on three circuits the direction is the same and the size of the effect varies.

**Seeds that never complete a lap.** Seeds with no lap by 12 M are counted as the worst lap in every test above, so the
p-values include them, but they deserve a line of their own. Before the exploration phase, Apex (150 cars) completed no lap
at all in 3 of 30 judging seeds of Game Circuit 5 at 12 M (2 of 30 at 100 cars), where every mu+lambda seed did. With it:
Apex 150 / Apex 100 fail in 0 / 2 of 30 seeds on Game Circuit 5, 0 / 0 on Game Circuit 6 and 0 / 0 on Game Circuit 1 (12 M).
It is still not zero, and the equal-work protocol over the six vehicle classes
([`benchmarks/classes/SUMMARY.md`](../benchmarks/classes/SUMMARY.md)) shows the same weakness in places.

**What this does not show.** The aim "Apex beats mu+lambda at equal work with p < 0.05 at both 8 M and 12 M on Game
Circuit 1" is reached against the 150-car mu+lambda (p = 0.0000 and 0.0000) and, against the 100-car one, at 8 M only
(p = 0.0001); at 12 M it is p = 0.0023, so **not met by 0.0001**. Late in the run both land in the same kind of basin
of lap times (the best lap of a single seed varies by about 1.7 s between seeds at 12 M), and thirty seeds are a short
sample for a 0.2 s effect.

Two mistakes caught on the way, both by the protocol:

1. A first version of the elimination could kill a carried elite early, losing its genome: the invariant test
   (best fitness never drops) failed, and carried elites are now protected. This lowered the early gains a little
   (Apex 100 cars at 4 M: 22.54 s before, 22.69 s after), and the numbers above are the corrected ones.
2. A 10-seed run suggested a 150-car mu+lambda was as good as Apex at 12 M; the 30-seed run shows the gap is small
   and not significant, but ten seeds were not enough to see it either way.

## 4. Unseen circuits

Training rotates over the 25 **train** circuits (population kept, circuit changed every 3 generations, 60 generations,
400 cars). The best parent is then judged on the 7 frozen **test** circuits, which the training and the tuning never
touched. Ten seeds per method (`examples/generalize.rs`, raw data in [`benchmarks/generalization.json`](../benchmarks/generalization.json)).
Re-run on the final code of version 0.6:

| Method | Test circuits completed (of 7), per-seed mean | Median | Worst seed | Seeds that completed 0 or 1 circuit | Lap vs analytic pilot (finished circuits, median) |
|---|---|---|---|---|---|
| Apex Evolution | 3.9 | 5 | 0 | 2 / 10 | 0.983 |
| mu+lambda ES | 3.9 | 5 | 0 | 2 / 10 | 1.001 |
| Darwin (genetic) | 3.7 | 4 | 0 | 3 / 10 | 0.988 |

**This is lower than what an earlier version of this document reported** (Apex mean 5.0, median 6, no seed below 3). The
protocol and the seeds are the same; the code changed in between (racing elimination, default population, then the
exploration phase), and the earlier table was measured before those changes. The same protocol run on the code just before
the exploration phase gave Apex a mean of 4.5; with it, 3.9. With ten seeds all of these differences are within the noise,
and the three methods are not distinguishable (Mann-Whitney on the completion counts: Apex against mu+lambda p = 0.97,
against Darwin p = 0.76). A lap ratio below 1.0 means faster than the analytic pilot's executed lap,
which is not a speed limit (see section 6).

**Real circuits (34, traced from OpenStreetMap, never seen in training): 0 of 34 for every seed of every method**, with real
tracks drawn 32 game units across (an earlier run with 22 units gave the same 0 of 34). A driver trained on the made-up
circuits (38 to 68 units across, gentler corners) does not complete a single real circuit. The analytic pilot completes all 34,
so they are drivable. Training Apex directly on a real circuit works (seeds that complete a lap by 12 M car-ticks out of 10:
Monza 10, Red Bull Ring 9, Hungaroring 9, Zandvoort 9, Monaco 8, Silverstone 8, Imola 8, Spa 6), once the rank-based
elimination is paced by the circuit's lap time on real circuits (it was calibrated on 22 to 30 s laps and killed cars that were
learning to brake: Hungaroring completed a lap in 3 seeds of 10 before): [`docs/CIRCUITS.md`](CIRCUITS.md). This is a limit of
the generalisation, not a defect of the circuits.

**Multi-circuit training in the lab (`apex_lab`).** Apex Evolution is also available as `apex_lab train --strategy apex`
(same five operators, ported to the parameter vectors of the lab trainer). Protocol: 64 candidates, a panel of 4 of the
25 train circuits per generation, 100 M car-ticks, then `apex_lab certify` on the 7 test circuits; 10 seeds per
strategy (`benchmarks/certify_protocol/protocol.log`):

| Strategy | Test circuits completed per seed (of 7) | Median | Mean |
|---|---|---|---|
| Apex Evolution (before the exploration phase) | 7, 6, 5, 5, 6, 6, 3, 7, 7, 6 | **6** | 5.8 |
| Apex Evolution (final, with the exploration phase) | 6, 7, 3, 7, 6, 7, 6, 7, 5, 6 | **6** | 6.0 |
| mu+lambda | 6, 6, 5, 5, 5, 5, 7, 6, 3, 6 | 5.5 | 5.4 |
| Mirrored ES + Adam | 7, 6, 7, 7, 6, 7, 7, 7, 7, 7 | **7** | 6.8 |

Both versions of Apex meet a "median of at least 6 of 7" criterion, but Apex is **not the best strategy for this task**: the
mirrored ES with Adam, which estimates a gradient across circuits, has a median of 7 and no bad seed. The gap is significant
against Apex without the exploration phase (p = 0.021) and **not** against the final Apex (p = 0.062); Apex and mu+lambda are not
distinguishable (p = 0.13 and 0.32). Where one population is evolved on one circuit at a time, Apex is faster; where one set of
weights has to work everywhere, a gradient estimate wins or ties.

## 5. Prior art, and what is new

| Idea | Where it comes from |
|---|---|
| Evolution strategies as a scalable alternative to RL | Salimans et al. 2017, [arXiv:1703.03864](https://arxiv.org/abs/1703.03864) |
| ES revived for billion-parameter fine-tuning, with claims of better stability than RL on some tasks | Qiu et al., [arXiv:2509.24372](https://arxiv.org/abs/2509.24372) (ICML 2026) |
| ES emitters inside quality-diversity archives | MAP-Elites with parallel ES, [arXiv:2303.06137](https://arxiv.org/abs/2303.06137); CMA-MAE scaling, [arXiv:2210.02622](https://arxiv.org/abs/2210.02622) |
| Adaptive choice among variation operators by their recent success | Thierens 2005, adaptive pursuit for operator probabilities (GECCO) |
| A deep-RL racing agent that beat top human drivers | Wurman et al., [GT Sophy, Nature 2022](https://www.cs.utexas.edu/~pstone/Papers/bib2html-links/nature22.pdf) |

**Not new:** evolution strategies, crossover, self-adaptive step sizes, adaptive operator selection. Apex Evolution is
a combination of known parts.

**What this repository contributes:**

1. A small, fully reproducible benchmark for evolved racing drivers, with a determinism check strong enough to
   compare methods bit for bit.
2. An honest comparison of four strategies under one protocol, including the negative result above.
3. One optimiser that uses five operators and re-weights them from what reaches the elite, so the player never has
   to choose a strategy. The weights it ends up with (Game Circuit 1, mean of 10 seeds: local 4 %, mirror 4 %, cross 40 %,
   genes 8 %, drift 43 %) are themselves a finding: late in training, crossover and drift carry most of the gains.
4. A bug found by that protocol: the first success measure ("child enters the elite") rewarded operators that copy the
   centre, and starved local mutation. Rank-weighted credit fixed part of it.

## 6. Limits

- Three circuits judged for speed and work (Game Circuit 1 30 seeds, Game Circuit 6 and Game Circuit 5 20 seeds) and 7 unseen circuits for generalisation, all with one vehicle class.
- The analytic pilot is a reference, not an optimum: the trained drivers are often faster than its executed lap. The unseen-circuit generalisation test uses a separate pipeline (`apex_lab`).
- A small network and a simplified physics model: no claim about real motorsport or real lap records.
- Final lap times are close together. Differences below about 0.3 s are inside the seed noise at this sample size.
- The credit scheme is simple. A better one might reverse the finish ranking; it was not found here.

## 7. Reproduce

```powershell
cargo test --release                                  # 33 tests: determinism, Apex invariants, hostile network peers
cargo run --release --example hash_demo               # same state hash on 1 and 6 threads
cargo run --release --example strategy_protocol       # the table above
cargo run --release --example budget_protocol -- 30 "Circuit du jeu 1"   # equal-work comparison
cargo run --release --example generalize -- 400 60 10 3   # unseen circuits
cargo run --release --example export_traces           # data for the trajectory drawing
python tools/draw_protocol.py                         # the figures are drawn from these results
```
