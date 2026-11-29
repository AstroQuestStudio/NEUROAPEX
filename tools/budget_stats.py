#!/usr/bin/env python3
"""Tests de Mann-Whitney (bilatéral, approximation normale avec correction des ex æquo) sur un fichier
benchmarks/budget_*.json : Apex Evolution contre chaque variante, à chaque budget.
Usage : python -I tools/budget_stats.py benchmarks/budget_jeu1.json [population_apex=150]
Sans dépendance (pas de scipy)."""
import json
import math
import sys


def mannwhitney(x, y):
    n1, n2 = len(x), len(y)
    allv = sorted([(v, 0) for v in x] + [(v, 1) for v in y])
    ranks = [0.0] * len(allv)
    i = 0
    tie_term = 0.0
    while i < len(allv):
        j = i
        while j + 1 < len(allv) and allv[j + 1][0] == allv[i][0]:
            j += 1
        r = (i + j) / 2 + 1
        for k in range(i, j + 1):
            ranks[k] = r
        t = j - i + 1
        tie_term += t ** 3 - t
        i = j + 1
    r1 = sum(r for r, (_, g) in zip(ranks, allv) if g == 0)
    u1 = r1 - n1 * (n1 + 1) / 2
    mu = n1 * n2 / 2
    n = n1 + n2
    sd = math.sqrt(n1 * n2 / 12 * ((n + 1) - tie_term / (n * (n - 1)))) if n > 1 else 0
    if sd == 0:
        return 1.0, u1
    z = (abs(u1 - mu) - 0.5) / sd
    p = math.erfc(max(z, 0) / math.sqrt(2))
    return min(1.0, p), u1


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    d = json.load(open(sys.argv[1], encoding="utf-8"))
    pop_a = int(sys.argv[2]) if len(sys.argv) > 2 else 150
    cfgs = d["configs"]
    apex = next(c for c in cfgs if c["name"].startswith("Apex") and c["population"] == pop_a and c["racing_cull"])
    print(f"{d['track']} — {d['seeds']} graines — Apex pop {pop_a} contre :")
    budgets = [b // 1_000_000 for b in d["budgets"]]
    print(f"{'adversaire':<30}" + "".join(f"{str(b) + ' M':>16}" for b in budgets))
    for c in cfgs:
        if c is apex:
            continue
        label = f"{c['name']} pop {c['population']}" + ("" if c["racing_cull"] else " (ancien)")
        cells = []
        for k in range(len(budgets)):
            x = apex["per_seed"][k]  # per_seed[k] = meilleur tour de chaque graine au budget k
            y = c["per_seed"][k]
            p, _ = mannwhitney(x, y)
            ma, mb = sorted(x)[len(x) // 2], sorted(y)[len(y) // 2]
            cells.append(f"{ma:.2f}/{mb:.2f} p={p:.3f}")
        print(f"{label:<30}" + "".join(f"{c_:>16}" for c_ in cells))


if __name__ == "__main__":
    main()
