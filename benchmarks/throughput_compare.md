# Débit de simulation à 5000 voitures : avant et après (machine libre)

Commande : `apex_lab throughput --population 5000 --ticks 600 --hz <60|30>` (classe F1, circuit du jeu 1, 8 threads, GPU intégré
Intel Iris Xe, CPU portable). Trois répétitions de chaque version, exécutées en alternance sur une machine sans autre charge.
« Avant » = commit `9707107` (rayons un par un, réseau neurone par neurone) ; « après » = rayons vectoriels AVX2 (8 à la fois),
réseau quatre neurones à la fois. **Résultat identique au bit près** : même nombre de voiture-ticks (3 000 000 et 898 771),
même empreinte d'état (`024cf669be4d37bf` sur 1 et 6 threads), tests d'identité des rayons (`tests/raycast_batch.rs`).

| Mesure | Avant (3 essais, médiane) | Après (3 essais, médiane) | Gain |
|---|---|---|---|
| 60 Hz, pilote de référence | 1.56 à 1.67 M, **1.61 M** car-ticks/s | 2.33 à 2.38 M, **2.34 M** | **+46 %** |
| 60 Hz, réseaux aléatoires | 1.42 à 1.51 M, **1.45 M** car-ticks/s | 2.14 à 2.19 M, **2.14 M** | **+48 %** |
| 30 Hz, pilote de référence | 2.81 à 2.92 M, **2.83 M** car-ticks/s | 4.17 à 4.20 M, **4.18 M** | **+48 %** |
| 30 Hz, réseaux aléatoires | 2.62 à 2.65 M, **2.63 M** car-ticks/s | 3.78 à 3.85 M, **3.83 M** | **+46 %** |

Le critère était +30 % à 5000 voitures : atteint sur les quatre mesures (de +46 % à +48 %).

Limites : mesuré sur une seule machine ; la voie AVX2 est choisie à l'exécution (`is_x86_feature_detected`), sans AVX2 le code
retombe sur la voie scalaire entrelacée (même résultat, gain plus faible). Sur certains processeurs AMD anciens, les instructions
`gather` sont lentes : non mesuré ici.

## Profil d'un tick de décision, avant et après (un thread, machine libre)

`cargo run --release --example profile_tick` (voiture au milieu d'un tour, ns par appel) :

| Composant | Avant | Après |
|---|---|---|
| Rayons (9 par observation) | 2 817 | 1 357 à 1 445 |
| Réseau 24-20-12-3 | 384 | 232 à 274 |
| Courbure anticipée (4 fenêtres) | 134 | 132 |
| Dynamique du véhicule | 59 | 58 |
| Projection locale sur la ligne | 57 | 57 |
| **Tick de décision complet** | **3 547** | **1 863 à 1 902** |

## Passage à l'échelle par nombre de threads (une mesure chacun, 1500 voitures, 60 Hz, pilote de référence)

| Threads | Avant | Après | Gain |
|---|---|---|---|
| 1 | 0,31 M/s | 0,52 M/s | +68 % |
| 4 | 1,05 M/s | 1,78 M/s | +70 % |
| 8 (hyper-threading) | 1,73 M/s | 2,48 M/s | +44 % |

Le gain par thread (+68 à +70 %) est plus grand que le gain à 8 threads (+44 à +48 %) : avec huit threads sur quatre cœurs
physiques, deux threads se partagent les unités de chargement mémoire que les `gather` sollicitent davantage. C'est
l'explication la plus probable, **pas prouvée** (aucune mesure des compteurs matériels). Le plafond actuel est donc
double : les rayons restent 72 % du coût d'une observation (environ douze itérations dépendantes de `gather` par rayon), et
le partage des unités mémoire entre threads d'un même cœur.
