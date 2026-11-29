"""Ajoute à data/real_circuits.json le temps au tour du pilote de référence (oracle analytique, classe F1), lu dans
benchmarks/real_circuits_check.txt (sortie de `cargo run --release --example real_check`) et, pour les circuits ajoutés
depuis (Suzuka), data/real_circuits_check_added.txt (même format). Le jeu s'en sert pour étalonner les médailles des circuits
réels : un temps platine doit être atteignable, pas une formule de longueur.

    python -I tools/add_oracle_times.py [sortie_real_check.txt]

Sans argument, lit benchmarks/real_circuits_check.txt. Avec un chemin, lit ce fichier à la place (utile pour remesurer
sans toucher aux archives de benchmarks/).
"""
import json
import os
import re
import sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
path = os.path.join(ROOT, "data", "real_circuits.json")
d = json.load(open(path, encoding="utf-8"))
times = {}
sources = [sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "benchmarks", "real_circuits_check.txt")]
sources.append(os.path.join(ROOT, "data", "real_circuits_check_added.txt"))  # circuits ajoutés depuis (Suzuka), même format
for src in sources:
    if not os.path.exists(src):
        continue
    for line in open(src, encoding="utf-8", errors="replace"):
        m = re.match(r"^(.{44}) .*tour lanc\S+ ([\d.]+) s\s*$", line.rstrip())
        if m:
            times[re.sub(r"[^A-Za-z]", "", m.group(1))[:14]] = float(m.group(2))
n = 0
for c in d["circuits"]:
    t = times.get(re.sub(r"[^A-Za-z]", "", c["name"])[:14])
    if t:
        c["oracle_s"] = t
        n += 1
json.dump(d, open(path, "w", encoding="utf-8"), ensure_ascii=False, separators=(",", ":"))
print(n, "temps de référence ajoutés sur", len(d["circuits"]))
