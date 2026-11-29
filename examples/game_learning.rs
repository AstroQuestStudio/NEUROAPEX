//! Compare les stratégies d'évolution DANS le jeu (même simulation que l'application).
//! `cargo run --release --example game_learning -- [pop] [générations] [graines] [piste]`
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let pop: usize = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(400);
    let gens: u32 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(60);
    let seeds: u64 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(3);
    let want = a.get(4).cloned().unwrap_or("Circuit du jeu 1".into()).to_lowercase();
    let def = default_presets().into_iter().find(|d| d.name.to_lowercase().contains(&want)).expect("piste");
    let track = Track::from_def(def, 0);
    let marks = [10u32, 20, 40, gens];
    println!("piste {} | pop {pop} | {gens} générations | {seeds} graines", track.def.name);
    for strat in EvoStrategy::ALL {
        let mut all: Vec<Vec<Option<f32>>> = Vec::new();
        let t0 = Instant::now();
        for seed in 0..seeds {
            let cfg = SimConfig { population: pop, evo_strategy: strat, seed: 100 + seed, ..SimConfig::default() };
            let mut sim = Simulation::new(cfg, &track);
            let mut row = Vec::new();
            let mut mi = 0;
            while sim.generation <= gens && mi < marks.len() {
                sim.step(&track, false, PlayerInput::default());
                if sim.generation > marks[mi] {
                    row.push(sim.all_time_best_lap);
                    mi += 1;
                }
            }
            all.push(row);
        }
        let med = |k: usize| {
            let mut v: Vec<f32> = all.iter().filter_map(|r| r.get(k).copied().flatten()).collect();
            v.sort_by(f32::total_cmp);
            v.get(v.len() / 2).copied()
        };
        let fmt = |x: Option<f32>| x.map_or("  —  ".into(), |v| format!("{v:.2}"));
        println!(
            "{:<12} meilleur tour (médiane) gen10 {} | gen20 {} | gen40 {} | gen{} {}   [{:.0} s]",
            strat.name(), fmt(med(0)), fmt(med(1)), fmt(med(2)), gens, fmt(med(3)), t0.elapsed().as_secs_f32()
        );
    }
}
