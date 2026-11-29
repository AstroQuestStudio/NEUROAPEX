//! Exporte, génération par génération, les parts des cinq opérateurs d'Apex Evolution (`Simulation::apex_p`),
//! moyennées sur plusieurs graines, pour dessiner `docs/media/pro/apex_shares.gif` (`tools/draw_apex_shares_gif.py`).
//! Données réelles : la même simulation que l'application, aucune mise en scène.
//!
//! `cargo run --release --example apex_shares -- [piste] [générations] [graines] [population] > benchmarks/apex_shares_jeu1.json`
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let want = a.get(1).cloned().unwrap_or("Circuit du jeu 1".into()).to_lowercase();
    let gens: usize = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(40);
    let seeds: u64 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(6);
    let pop: usize = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(150);
    let def = default_presets().into_iter().find(|d| d.name.to_lowercase().contains(&want)).expect("piste");
    let track = Track::from_def(def, 0);

    // rows[g][k] = somme sur les graines de la part de l'opérateur k après la génération g (1-based -> index g-1)
    let mut sums = vec![[0.0f64; 5]; gens];
    let mut laps = vec![0.0f64; gens];
    let mut lap_n = vec![0u32; gens];
    for seed in 0..seeds {
        let cfg = SimConfig { population: pop, evo_strategy: EvoStrategy::Apex, seed: 1000 + seed, ..SimConfig::default() };
        let mut sim = Simulation::new(cfg, &track);
        let mut last = sim.generation;
        let mut g = 0usize;
        while g < gens {
            sim.step(&track, false, PlayerInput::default());
            if sim.generation != last {
                last = sim.generation;
                for (s, p) in sums[g].iter_mut().zip(sim.apex_p) {
                    *s += p as f64;
                }
                if let Some(l) = sim.all_time_best_lap {
                    laps[g] += l as f64;
                    lap_n[g] += 1;
                }
                g += 1;
            }
        }
    }
    let n = seeds as f64;
    let rows: Vec<String> = sums
        .iter()
        .enumerate()
        .map(|(g, s)| {
            let lap = if lap_n[g] > 0 { format!("{:.3}", laps[g] / lap_n[g] as f64) } else { "null".into() };
            format!(
                "{{\"generation\": {}, \"shares\": [{}], \"mean_best_lap\": {}, \"seeds_with_lap\": {}}}",
                g + 1,
                s.iter().map(|v| format!("{:.4}", v / n)).collect::<Vec<_>>().join(", "),
                lap,
                lap_n[g]
            )
        })
        .collect();
    println!(
        "{{\"track\": \"{}\", \"population\": {pop}, \"seeds\": {seeds}, \"first_seed\": 1000, \"operators\": [\"LOCAL\", \"MIRROR\", \"CROSS\", \"GENES\", \"DRIFT\"], \"rows\": [\n{}\n]}}",
        track.def.name,
        rows.join(",\n")
    );
}
