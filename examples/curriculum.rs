//! Apprentissage progressif : d'abord une version ADOUCIE du circuit (virages lissés, piste plus large), puis le vrai tracé dès que
//! la population a bouclé un tour sur la version douce. On compte les graines qui bouclent un tour sur le VRAI tracé avec un
//! budget total de voiture-ticks identique, contre l'entraînement direct.
//! `cargo run --release --example curriculum -- [piste] [graines] [budget en M] [passes de lissage] [facteur de largeur] [direct]`
//! (le dernier argument `direct` ne mesure que l'entraînement direct ; les meilleurs tours des graines qui bouclent sont affichés)
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;
use rayon::prelude::*;

use neuroapex::circuits_data::easy_variant as easy;

/// `stages` : pistes de plus en plus dures (la dernière est le vrai tracé). On passe à la suivante quand la population a bouclé un tour.
fn run(stages: &[&Track], seed: u64, budget: u64) -> (Option<f32>, u64) {
    let cfg = SimConfig { population: 150, evo_strategy: EvoStrategy::Apex, seed: 1000 + seed, ..SimConfig::default() };
    let mut stage = 0usize;
    let mut sim = Simulation::new(cfg, stages[0]);
    let mut switched_at = 0u64;
    while sim.car_ticks < budget && sim.generation < 900 {
        sim.step(stages[stage], false, PlayerInput::default());
        if stage + 1 < stages.len() && sim.all_time_best_lap.is_some() {
            stage += 1;
            switched_at = sim.car_ticks;
            sim.transfer_population_to_track(stages[stage]);
            sim.all_time_best_lap = None;
        }
    }
    (if stage + 1 < stages.len() { None } else { sim.all_time_best_lap }, switched_at)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let want = a.get(1).cloned().unwrap_or_else(|| "Spa".into());
    let seeds: u64 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(10);
    let budget: u64 = a.get(3).and_then(|v| v.parse::<u64>().ok()).unwrap_or(12) * 1_000_000;
    let passes: usize = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(30);
    let widen: f32 = a.get(5).and_then(|v| v.parse().ok()).unwrap_or(1.3);
    let def = default_presets().into_iter().find(|d| d.name.contains(&want)).expect("piste");
    let hard = Track::from_def(def.clone(), 0);
    let softs: Vec<Track> = (0..3)
        .map(|k| {
            let f = 1.0 - k as f32 / 3.0; // 1, 2/3, 1/3 des passes et de l'élargissement
            Track::from_def(easy(&def, (passes as f32 * f) as usize, 1.0 + (widen - 1.0) * f), 1)
        })
        .collect();
    println!("{} : étapes de lissage {}, {}, {} passes puis le vrai tracé, budget {} M", hard.def.name, passes, passes * 2 / 3, passes / 3, budget / 1_000_000);
    let direct_only = a.get(6).is_some_and(|v| v == "direct");
    let direct: Vec<Option<f32>> = (0..seeds).into_par_iter().map(|s| run(&[&hard], s, budget).0).collect();
    let n = |v: &[Option<f32>]| v.iter().flatten().count();
    let laps = |v: &[Option<f32>]| {
        let mut l: Vec<f32> = v.iter().flatten().copied().collect();
        l.sort_by(f32::total_cmp);
        l.iter().map(|t| format!("{t:.1}")).collect::<Vec<_>>().join(" ")
    };
    println!("direct           : {}/{seeds}   meilleurs tours (s) : {}", n(&direct), laps(&direct));
    if !direct_only {
        let one: Vec<Option<f32>> = (0..seeds).into_par_iter().map(|s| run(&[&softs[0], &hard], s, budget).0).collect();
        let three: Vec<(Option<f32>, u64)> = (0..seeds).into_par_iter().map(|s| run(&[&softs[0], &softs[1], &softs[2], &hard], s, budget)).collect();
        println!("une étape douce  : {}/{seeds}   meilleurs tours (s) : {}", n(&one), laps(&one));
        let three_laps: Vec<Option<f32>> = three.iter().map(|c| c.0).collect();
        println!("trois étapes     : {}/{seeds}   meilleurs tours (s) : {}", n(&three_laps), laps(&three_laps));
    }
}
