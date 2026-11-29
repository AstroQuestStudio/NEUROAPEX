//! Banc de réglage d'Apex Evolution : médiane du meilleur tour sur des graines DISTINCTES de celles du
//! protocole d'évaluation (on règle sur 2000+, on juge sur 1000+). Variables : APEX_STRAT=mulambda pour la référence, APEX_TRACK=<nom de piste>.
//! `cargo run --release --example apex_tune -- [graines] [générations] [population]`
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let seeds: u64 = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(6);
    let gens: u32 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(60);
    let pop: usize = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(400);
    let strat = match std::env::var("APEX_STRAT").as_deref() {
        Ok("mulambda") => EvoStrategy::MuLambda,
        _ => EvoStrategy::Apex,
    };
    let want = std::env::var("APEX_TRACK").unwrap_or("Circuit du jeu 1".into());
    let def = default_presets().into_iter().find(|d| d.name.contains(&want)).expect("piste");
    let track = Track::from_def(def, 0);
    let marks = [5u32, 10, 15, 20, 30, 45, gens];
    let mut curves: Vec<Vec<f32>> = Vec::new();
    for seed in 0..seeds {
        let cfg = SimConfig { population: pop, evo_strategy: strat, seed: 2000 + seed, ..SimConfig::default() };
        let mut sim = Simulation::new(cfg, &track);
        let mut row = Vec::new();
        let mut mi = 0;
        while sim.generation <= gens && mi < marks.len() {
            sim.step(&track, false, PlayerInput::default());
            if sim.generation > marks[mi] {
                row.push(sim.all_time_best_lap.unwrap_or(99.0));
                mi += 1;
            }
        }
        curves.push(row);
    }
    let med = |k: usize| {
        let mut v: Vec<f32> = curves.iter().filter_map(|r| r.get(k).copied()).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    print!("{:<34}", format!("{:?}", strat));
    for (k, m) in marks.iter().enumerate() {
        print!(" g{m}:{:.2}", med(k));
    }
    println!();
}
