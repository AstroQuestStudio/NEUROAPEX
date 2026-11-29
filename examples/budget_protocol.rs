//! Comparaison à BUDGET ÉGAL de calcul. L'unité est la voiture-tick (somme, à chaque tick, des voitures encore en
//! course) : le temps machine lui est proportionnel. Pour chaque configuration (stratégie, population) et chaque
//! graine de jugement, on note le meilleur tour atteint avec au plus 2, 4, 8 et 12 millions de voiture-ticks.
//! `cargo run --release --example budget_protocol -- [graines] [piste]`
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;
use rayon::prelude::*;

const BUDGETS: [u64; 4] = [2_000_000, 4_000_000, 8_000_000, 12_000_000];

fn median(v: &mut [f32]) -> f32 {
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let seeds: u64 = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(10);
    let want = a.get(2).cloned().unwrap_or("Circuit du jeu 1".into());
    // BUDGET_POPS=100,150 limite les populations testées.
    let pops: Option<Vec<usize>> = std::env::var("BUDGET_POPS").ok().map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect());
    // BUDGET_SEED_BASE=2000 : graines de RÉGLAGE (le jugement utilise 1000+ et ne sert jamais à régler).
    let seed_base: u64 = std::env::var("BUDGET_SEED_BASE").ok().and_then(|v| v.parse().ok()).unwrap_or(1000);
    let only = a.get(3).cloned().unwrap_or_default().to_lowercase();
    let def = default_presets().into_iter().find(|d| d.name.contains(&want)).expect("piste");
    let track = Track::from_def(def, 0);
    // (stratégie, population, élimination par rang). « Ancien réglage » = élimination par rang désactivée.
    let configs: [(EvoStrategy, usize, bool); 7] = [
        (EvoStrategy::Apex, 100, true),
        (EvoStrategy::Apex, 150, true),
        (EvoStrategy::MuLambda, 100, true),
        (EvoStrategy::MuLambda, 150, true),
        (EvoStrategy::MuLambda, 400, false),
        (EvoStrategy::Darwin, 400, false),
        (EvoStrategy::Apex, 400, false),
    ];
    println!("{}: meilleur tour (médiane de {seeds} graines de jugement) à budget de calcul égal", track.def.name);
    println!("{:<22} {:>9} {:>9} {:>9} {:>9}", "configuration", "2 M", "4 M", "8 M", "12 M");
    let mut json = format!("{{\n  \"track\": {:?},\n  \"seeds\": {seeds},\n  \"budgets\": {:?},\n  \"configs\": [\n", track.def.name, BUDGETS);
    let mut entries: Vec<String> = Vec::new();
    for (_ci, (strat, pop, racing)) in configs.iter().enumerate().filter(|(_, (s, p, _))| (only.is_empty() || s.name().to_lowercase().contains(&only)) && pops.as_ref().is_none_or(|l| l.contains(p))) {
        // best[k] = liste (par graine) du meilleur tour à budget k ; 99 = aucun tour bouclé.
        let mut best: Vec<Vec<f32>> = vec![Vec::new(); BUDGETS.len()];
        // Les graines tournent en parallèle (une population de 150 voitures occupe mal tous les cœurs) ; chaque
        // simulation est déterministe, le résultat ne dépend pas de l'ordre d'exécution.
        let results: Vec<[f32; 4]> = (0..seeds)
            .into_par_iter()
            .map(|seed| {
                let cfg = SimConfig { population: *pop, evo_strategy: *strat, racing_cull: *racing, seed: seed_base + seed, ..SimConfig::default() };
                let mut sim = Simulation::new(cfg, &track);
                let mut at = [99.0f32; 4];
                let mut last_gen = sim.generation;
                let mut last_best = 99.0f32;
                let mut last_ticks = 0u64;
                while sim.car_ticks < *BUDGETS.last().unwrap() && sim.generation < 600 {
                    sim.step(&track, false, PlayerInput::default());
                    if sim.generation != last_gen {
                        // Frontière de génération : l'état précédent respecte le budget franchi entre-temps.
                        for (k, b) in BUDGETS.iter().enumerate() {
                            if last_ticks <= *b && sim.car_ticks > *b {
                                at[k] = last_best;
                            }
                        }
                        last_gen = sim.generation;
                        last_best = sim.all_time_best_lap.unwrap_or(99.0);
                        last_ticks = sim.car_ticks;
                        for (k, b) in BUDGETS.iter().enumerate() {
                            if sim.car_ticks <= *b {
                                at[k] = last_best;
                            }
                        }
                    }
                }
                if sim.car_ticks >= *BUDGETS.last().unwrap() {
                    at[3] = at[3].min(last_best);
                }
                at
            })
            .collect();
        for at in results {
            for k in 0..4 {
                best[k].push(at[k]);
            }
        }
        let meds: Vec<f32> = best.iter_mut().map(|v| median(v)).collect();
        let name = format!("{} pop {pop}{}", strat.name(), if *racing { "" } else { " (old rule)" });
        println!("{:<22} {:>9.2} {:>9.2} {:>9.2} {:>9.2}", name, meds[0], meds[1], meds[2], meds[3]);
        entries.push(format!(
            "    {{\"name\": {:?}, \"population\": {pop}, \"racing_cull\": {racing}, \"median_best_lap\": {:?}, \"per_seed\": {:?}}}",
            strat.name(), meds, best
        ));
    }
    json += &entries.join(",
");
    json += "
  ]
}
";
    let slug = match track.def.name.strip_prefix(neuroapex::circuits_data::GAME_PREFIX) {
        Some(n) => format!("jeu{n}"),
        None => track.def.name.split_whitespace().last().unwrap_or("t").to_lowercase(),
    };
    let suffix = if seed_base != 1000 { format!("_tune{seed_base}") } else if only.is_empty() { String::new() } else { format!("_{}", only.replace('+', "").replace('μ', "mu").replace('λ', "l")) };
    let _ = std::fs::write(format!("benchmarks/budget_{slug}{suffix}.json"), json);
}
