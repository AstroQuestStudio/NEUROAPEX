"""Tableau du protocole à travail égal sur les classes de voiture (benchmarks/classes/*.json, produit par
`cargo run --release --example class_protocol`) : Apex Evolution (150 voitures) contre mu+lambda (100 et 150), test de
Mann-Whitney bilatéral à chaque budget. Écrit benchmarks/classes/SUMMARY.md et l'affiche.

    python -I tools/class_stats.py
"""
import glob
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from budget_stats import mannwhitney  # noqa: E402

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
CLASSES = ["f1", "f2", "gt3", "lmp1", "rally", "kart"]


def med(v):
    v = sorted(v)
    return v[len(v) // 2]


rows = []
for path in sorted(glob.glob(os.path.join(ROOT, "benchmarks", "classes", "budget_*_jeu*.json"))):
    d = json.load(open(path, encoding="utf-8"))
    cfg = d["configs"]
    apex = next(c for c in cfg if c["name"].startswith("Apex"))
    mus = [c for c in cfg if c["name"].startswith("μ")]
    best = {}
    for k, b in enumerate(d["budgets"]):
        # meilleur mu+lambda = celui dont la médiane à ce budget est la plus basse (le plus favorable à l'adversaire)
        m = min(mus, key=lambda c: med(c["per_seed"][k]))
        p, _ = mannwhitney(apex["per_seed"][k], m["per_seed"][k])
        best[k] = (med(apex["per_seed"][k]), med(m["per_seed"][k]), m["population"], p)
    rows.append((d["class"], d["track"], d["seeds"], apex["finished_seeds"], max(c["finished_seeds"] for c in mus), best, d["budgets"]))

order = {c: i for i, c in enumerate(CLASSES)}
rows.sort(key=lambda r: (order.get(r[0], 99), r[1]))
lines = [
    "| Class | Circuit | Seeds | Apex finished | mu+lambda finished | 4 M: Apex / best mu+lambda (p) | 8 M | 12 M |",
    "|---|---|---:|---:|---:|---|---|---|",
]
better = tied = worse = 0
for cls, track, seeds, fa, fm, best, budgets in rows:
    cells = []
    for k in range(len(budgets)):
        a, m, pop, p = best[k]
        cells.append(f"{a:.2f} / {m:.2f} (p = {p:.3f})")
        if p < 0.05:
            if a < m:
                better += 1
            else:
                worse += 1
        else:
            tied += 1
    lines.append(f"| {cls} | {track} | {seeds} | {fa}/{seeds} | {fm}/{seeds} | " + " | ".join(cells) + " |")
lines.append("")
lines.append(
    f"Over {len(rows)} (class, circuit) pairs and 3 budgets = {better + tied + worse} comparisons against the best "
    f"mu+lambda variant: Apex significantly better in {better}, not distinguishable in {tied}, significantly worse in {worse} "
    "(two-sided Mann-Whitney, p < 0.05, no correction for multiple comparisons)."
)
out = "\n".join(lines)
open(os.path.join(ROOT, "benchmarks", "classes", "SUMMARY.md"), "w", encoding="utf-8").write(out + "\n")
print(out)
