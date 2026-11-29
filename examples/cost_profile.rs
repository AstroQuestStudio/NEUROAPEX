//! Coût de l'évolution en voiture-ticks (le travail de simulation), pas en générations :
//! combien de travail faut-il pour atteindre un temps donné ?
//! `cargo run --release --example cost_profile -- [population] [générations] [graines] [piste]`
//! Variables : APEX_STRAT=mulambda|darwin|mirrored (défaut : apex).
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let pop: usize = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(400);
    let gens: u32 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(60);
    let seeds: u64 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(6);
    let want = a.get(4).cloned().unwrap_or("Circuit du jeu 1".into());
    let strat = match std::env::var("APEX_STRAT").as_deref() {
        Ok("mulambda") => EvoStrategy::MuLambda,
        Ok("darwin") => EvoStrategy::Darwin,
        Ok("mirrored") => EvoStrategy::Mirrored,
        _ => EvoStrategy::Apex,
    };
    let def = default_presets().into_iter().find(|d| d.name.contains(&want)).expect("piste");
    let track = Track::from_def(def, 0);
    const TH: [f32; 3] = [23.5, 23.0, 22.6];
    let mut cost_to: Vec<[Option<u64>; 3]> = Vec::new();
    let mut finals = Vec::new();
    let mut total_ticks = Vec::new();
    let t0 = std::time::Instant::now();
    for seed in 0..seeds {
        let cfg = SimConfig { population: pop, evo_strategy: strat, seed: 2000 + seed, ..SimConfig::default() };
        let mut sim = Simulation::new(cfg, &track);
        let mut reached = [None; 3];
        let mut last_gen = 0;
        while sim.generation <= gens {
            sim.step(&track, false, PlayerInput::default());
            if sim.generation != last_gen {
                last_gen = sim.generation;
                if let Some(b) = sim.all_time_best_lap {
                    for (k, th) in TH.iter().enumerate() {
                        if b <= *th && reached[k].is_none() {
                            reached[k] = Some(sim.car_ticks);
                        }
                    }
                }
            }
        }
        cost_to.push(reached);
        finals.push(sim.all_time_best_lap.unwrap_or(99.0));
        total_ticks.push(sim.car_ticks);
    }
    let med_u = |v: Vec<Option<u64>>| -> String {
        let n = v.len();
        let ok: Vec<u64> = { let mut x: Vec<u64> = v.iter().flatten().copied().collect(); x.sort(); x };
        if ok.len() * 2 <= n { "n/a".into() } else { format!("{:.1} M", ok[ok.len() / 2] as f64 / 1e6) }
    };
    finals.sort_by(f32::total_cmp);
    total_ticks.sort();
    println!(
        "{:?} pop {pop} | final médiane {:.2} s | coût total médian {:.1} M voiture-ticks | pour atteindre 23.5 s: {} | 23.0 s: {} | 22.6 s: {} | {:.0} s de calcul",
        strat, finals[finals.len() / 2], total_ticks[total_ticks.len() / 2] as f64 / 1e6,
        med_u(cost_to.iter().map(|r| r[0]).collect()), med_u(cost_to.iter().map(|r| r[1]).collect()),
        med_u(cost_to.iter().map(|r| r[2]).collect()), t0.elapsed().as_secs_f32()
    );
}
