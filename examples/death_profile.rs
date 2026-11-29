//! Où butent les graines qui ne bouclent pas ? Pour chaque graine, on entraîne Apex jusqu'à un budget de voiture-ticks, et
//! on relève, à chaque génération, la progression maximale atteinte (fraction du premier tour). Pour les graines qui ne bouclent
//! pas, on affiche où elles en sont à la fin et le rayon de courbure de la piste à cet endroit : si c'est toujours le même
//! virage serré, c'est lui qu'il faut apprendre.
//! `cargo run --release --example death_profile -- [piste] [graines] [budget en M]`
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation, VehicleClass};
use neuroapex::track::Track;
use rayon::prelude::*;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let want = a.get(1).cloned().unwrap_or_else(|| "Hungaroring".into());
    let seeds: u64 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(10);
    let budget: u64 = a.get(3).and_then(|v| v.parse::<u64>().ok()).unwrap_or(12) * 1_000_000;
    let def = default_presets().into_iter().find(|d| d.name.contains(&want)).expect("piste");
    let track = Track::from_def(def, 0);
    // DEATH_CLASS=rally|gt3|... choisit la classe de voiture (défaut f1).
    let class = std::env::var("DEATH_CLASS").ok().and_then(|v| VehicleClass::from_slug(&v)).unwrap_or(VehicleClass::F1Modern);
    let m = track.samples.len();
    println!("{} : {} échantillons, longueur {:.0} u", track.def.name, m, track.total_length);
    let rows: Vec<String> = (0..seeds)
        .into_par_iter()
        .map(|seed| {
            let cfg = SimConfig { population: 150, evo_strategy: EvoStrategy::Apex, vehicle_class: class, seed: 1000 + seed, ..SimConfig::default() };
            let mut sim = Simulation::new(cfg, &track);
            let mut best_prog = 0.0f32;
            let mut per_gen: Vec<f32> = Vec::new();
            let mut last_gen = sim.generation;
            while sim.car_ticks < budget && sim.generation < 800 {
                sim.step(&track, false, PlayerInput::default());
                for c in sim.cars.iter() {
                    best_prog = best_prog.max(c.total_progress);
                }
                if sim.generation != last_gen {
                    per_gen.push(best_prog);
                    best_prog = 0.0;
                    last_gen = sim.generation;
                }
            }
            let finished = sim.all_time_best_lap.is_some();
            let tail: Vec<f32> = per_gen.iter().rev().take(20).cloned().collect();
            let reach = tail.iter().cloned().fold(0.0f32, f32::max).min(1.0);
            let idx = ((reach * m as f32) as usize).min(m - 1);
            // Rayon de courbure minimal dans les 60 u autour du point atteint (courbure = 1/rayon, signée).
            let span = (60.0 / (track.total_length / m as f32)).ceil() as usize;
            let rmin = (0..=2 * span)
                .map(|k| track.samples[(idx + m + k - span) % m].curvature.abs())
                .fold(1e-6f32, f32::max);
            format!(
                "graine {seed:>2} : {} | progression max sur les 20 dernières générations {:.0} % (échantillon {idx}), rayon de courbure à cet endroit {:.0} u, {} générations",
                if finished { format!("boucle, meilleur tour {:.1} s", sim.all_time_best_lap.unwrap()) } else { "NE BOUCLE PAS".to_string() },
                reach * 100.0,
                1.0 / rmin,
                per_gen.len()
            )
        })
        .collect();
    for r in rows {
        println!("{r}");
    }
}
