"""Remplace les entrées Apex d'un fichier de résultats par celles d'un fichier `*_apex.json` (même format), pour rejouer
Apex seul après un changement d'Apex sans refaire les adversaires (déterministes : leurs résultats ne changent pas).

    python -I tools/merge_apex.py benchmarks/budget_jeu1.json benchmarks/budget_jeu1_apex.json
"""
import json
import sys

main_path, apex_path = sys.argv[1], sys.argv[2]
main = json.load(open(main_path, encoding="utf-8"))
new = json.load(open(apex_path, encoding="utf-8"))
assert main["budgets"] == new["budgets"] and main["seeds"] == new["seeds"], "budgets ou nombre de graines différents"
repl = {(c["population"], c["racing_cull"]): c for c in new["configs"] if c["name"].startswith("Apex")}
out, done = [], 0
for c in main["configs"]:
    key = (c["population"], c["racing_cull"])
    if c["name"].startswith("Apex") and key in repl:
        out.append(repl[key])
        done += 1
    else:
        out.append(c)
main["configs"] = out
json.dump(main, open(main_path, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
print(done, "entrée(s) Apex remplacée(s) dans", main_path)
