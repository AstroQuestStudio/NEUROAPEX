//! Protocole à travail égal sur les 6 classes de voiture et 3 circuits : Apex Evolution contre μ+λ, avec la même
//! élimination par rang. Pour chaque (classe, circuit, graine de jugement) on note le meilleur tour atteint avec
//! au plus 4, 8 et 12 millions de voiture-ticks (99 = aucun tour bouclé). Graines de jugement : 1000+.
//! `cargo run --release --example class_protocol -- [graines] [classe|all] [circuit1,circuit5,circuit6]`
//! Écrit `benchmarks/classes/budget_<classe>_jeu<N>.json` (même format que `budget_protocol`, lisible par
//! `tools/budget_stats.py`).
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation, VehicleClass};
use neuroapex::track::Track;
use rayon::prelude::*;

const BUDGETS: [u64; 3] = [4_000_000, 8_000_000, 12_000_000];

fn median(v: &mut [f32]) -> f32 {
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

/// Meilleur tour à chaque budget pour une graine.
fn run(track: &Track, class: VehicleClass, strat: EvoStrategy, pop: usize, seed: u64) -> [f32; 3] {
    let cfg = SimConfig { population: pop, evo_strategy: strat, racing_cull: true, vehicle_class: class, seed, ..SimConfig::default() };
    let mut sim = Simulation::new(cfg, track);
    let mut at = [99.0f32; 3];
    let mut last_gen = sim.generation;
    let mut last_best = 99.0f32;
    let mut last_ticks = 0u64;
    while sim.car_ticks < *BUDGETS.last().unwrap() && sim.generation < 600 {
        sim.step(track, false, PlayerInput::default());
        if sim.generation != last_gen {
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
        at[2] = at[2].min(last_best);
    }
    at
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let seeds: u64 = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(10);
    let class_arg = a.get(2).cloned().unwrap_or_else(|| "all".into());
    let circuits: Vec<u32> = a
        .get(3)
        .map(|s| s.split(',').filter_map(|x| x.trim_start_matches("circuit").parse().ok()).collect())
        .unwrap_or_else(|| vec![1, 5, 6]);
    let classes: Vec<VehicleClass> =
        VehicleClass::ALL.into_iter().filter(|c| class_arg == "all" || c.slug() == class_arg).collect();
    let defs = default_presets();
    std::fs::create_dir_all("benchmarks/classes").ok();
    let all_configs: [(EvoStrategy, usize); 3] = [(EvoStrategy::Apex, 150), (EvoStrategy::MuLambda, 100), (EvoStrategy::MuLambda, 150)];
    // CLASS_ONLY=apex : ne refait que la configuration Apex (après un changement d'Apex) ; fichier suffixé `_apex`.
    let only_apex = std::env::var("CLASS_ONLY").map(|v| v == "apex").unwrap_or(false);
    let configs: Vec<(EvoStrategy, usize)> = all_configs.into_iter().filter(|(s, _)| !only_apex || *s == EvoStrategy::Apex).collect();
    for class in classes {
        for &n in &circuits {
            let name = format!("{}{n}", neuroapex::circuits_data::GAME_PREFIX);
            let def = defs.iter().find(|d| d.name == name).expect("circuit du jeu").clone();
            let track = Track::from_def(def, 0);
            println!("== {} · {} · {seeds} graines", class.slug(), track.def.name);
            let mut entries = Vec::new();
            for &(strat, pop) in &configs {
                // Les graines tournent en parallèle : une population de 150 voitures occupe mal tous les cœurs.
                let res: Vec<[f32; 3]> = (0..seeds).into_par_iter().map(|s| run(&track, class, strat, pop, 1000 + s)).collect();
                let per_budget: Vec<Vec<f32>> = (0..3).map(|k| res.iter().map(|r| r[k]).collect()).collect();
                let mut meds: Vec<f32> = per_budget.iter().map(|v| median(&mut v.clone())).collect();
                let done = res.iter().filter(|r| r[2] < 90.0).count();
                println!("  {:<14} pop {pop:<4} médianes 4/8/12 M : {:.2} {:.2} {:.2}  (tour bouclé dans {done}/{seeds} graines)", strat.name(), meds[0], meds[1], meds[2]);
                entries.push(format!(
                    "    {{\"name\": {:?}, \"population\": {pop}, \"racing_cull\": true, \"median_best_lap\": {:?}, \"per_seed\": {:?}, \"finished_seeds\": {done}}}",
                    strat.name(), meds.as_mut_slice(), per_budget
                ));
            }
            let json = format!(
                "{{\n  \"track\": {:?},\n  \"class\": {:?},\n  \"seeds\": {seeds},\n  \"budgets\": {:?},\n  \"configs\": [\n{}\n  ]\n}}\n",
                track.def.name, class.slug(), BUDGETS, entries.join(",\n")
            );
            let suffix = if only_apex { "_apex" } else { "" };
            let _ = std::fs::write(format!("benchmarks/classes/budget_{}_jeu{n}{suffix}.json", class.slug()), json);
        }
    }
}
