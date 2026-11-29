//! Généralisation : on entraîne en changeant de circuit d'entraînement tous les `block` générations (population
//! conservée), puis on juge le meilleur pilote sur les 7 circuits de TEST du banc gelé, jamais vus pendant
//! l'entraînement ni pendant le réglage. Mesure : circuits bouclés (sur 7) et tour lancé relatif à l'oracle.
//! `cargo run --release --example generalize -- [pop] [générations] [graines] [bloc]`
use neuroapex::lab::{Scenario, reference_ghost, run_episode};
use neuroapex::observe::ObservationSchema;
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation, VehicleClass};
use neuroapex::track::Track;
use std::sync::Arc;

/// Même partition que `apex_lab` : hash FNV du nom, trié ; 7 test, 7 validation, le reste en entraînement.
fn bank_split(tracks: &[Arc<Track>]) -> (Vec<usize>, Vec<usize>) {
    let mut keyed: Vec<(u64, usize)> = tracks
        .iter()
        .enumerate()
        // Banc gelé : les 39 circuits du jeu (fictifs + Extreme), clé = nom d'origine. Les circuits réels, ajoutés
        // ensuite, n'en font pas partie : ils forment un banc séparé.
        .filter(|(_, t)| t.def.category != neuroapex::track::TrackCategory::Official)
        .map(|(i, t)| {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in neuroapex::circuits_data::bank_key(&t.def.name).bytes() {
                h = (h ^ b as u64).wrapping_mul(0x100000001b3);
            }
            (h, i)
        })
        .collect();
    keyed.sort();
    let idx: Vec<usize> = keyed.iter().map(|k| k.1).collect();
    (idx[14..].to_vec(), idx[..7].to_vec())
}

fn median(v: &mut [f32]) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f32::total_cmp);
    Some(v[v.len() / 2])
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let pop: usize = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(400);
    let gens: u32 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(60);
    let seeds: u64 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(10);
    let block: u32 = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(3);

    let tracks: Vec<Arc<Track>> = default_presets().into_iter().map(|d| Arc::new(Track::from_def(d, 0))).collect();
    let (train, test) = bank_split(&tracks);
    let schema = ObservationSchema::default();
    println!("entraînement sur {} circuits (changement tous les {block} générations), test sur {}", train.len(), test.len());

    // Circuits réels (tracé OpenStreetMap) : jamais vus à l'entraînement, évalués en plus du banc gelé.
    let real: Vec<usize> = (0..tracks.len()).filter(|&i| tracks[i].def.category == neuroapex::track::TrackCategory::Official).collect();
    let oracle_real: Vec<Option<f32>> = real
        .iter()
        .map(|&i| reference_ghost(&tracks[i], VehicleClass::F1Modern, &schema).and_then(|g| g.flying_lap_s))
        .collect();
    println!("circuits réels (hors entraînement) : {}, dont {} bouclés par l'oracle", real.len(), oracle_real.iter().flatten().count());
    // Références de l'oracle sur les circuits de test (calculées une fois).
    let oracle: Vec<Option<f32>> = test
        .iter()
        .map(|&i| reference_ghost(&tracks[i], VehicleClass::F1Modern, &schema).and_then(|g| g.flying_lap_s))
        .collect();

    let mut json = String::from("{\n  \"test_tracks\": [");
    json += &test.iter().map(|&i| format!("{:?}", tracks[i].def.name)).collect::<Vec<_>>().join(", ");
    json += "],\n  \"results\": [\n";
    let strategies = [EvoStrategy::Apex, EvoStrategy::MuLambda, EvoStrategy::Darwin];
    for (si, strat) in strategies.iter().enumerate() {
        let mut completed = Vec::new();
        let mut ratios_all = Vec::new();
        let mut real_done: Vec<f32> = Vec::new();
        for seed in 0..seeds {
            let cfg = SimConfig { population: pop, evo_strategy: *strat, seed: 1000 + seed, ..SimConfig::default() };
            let first = &tracks[train[(seed as usize * 7) % train.len()]];
            let mut sim = Simulation::new(cfg, first);
            let mut ti = (seed as usize * 7) % train.len();
            let mut cur = first.clone();
            let mut last_gen = 0;
            while sim.generation <= gens {
                sim.step(&cur, false, PlayerInput::default());
                if sim.generation != last_gen {
                    last_gen = sim.generation;
                    if last_gen % block == 0 && last_gen <= gens {
                        ti = (ti + 1) % train.len();
                        cur = tracks[train[ti]].clone();
                        sim.transfer_population_to_track(&cur);
                    }
                }
            }
            // Pilote retenu : le meilleur parent de la dernière génération évaluée (première voiture, élite).
            let brain = sim.cars[0].brain.clone();
            let mut done = 0;
            let mut ratios = Vec::new();
            for (k, &i) in test.iter().enumerate() {
                let r = run_episode(&brain, &Scenario::new(tracks[i].clone(), VehicleClass::F1Modern, 2), &schema, None);
                if r.finished {
                    done += 1;
                    if let (Some(f), Some(o)) = (r.flying_lap_s, oracle[k]) {
                        ratios.push(f / o);
                    }
                }
            }
            let rd = real
                .iter()
                .filter(|&&i| run_episode(&brain, &Scenario::new(tracks[i].clone(), VehicleClass::F1Modern, 2), &schema, None).finished)
                .count();
            real_done.push(rd as f32);
            println!("  {:<14} graine {seed}: {done}/{} circuits de test bouclés, {rd}/{} circuits réels bouclés", strat.name(), test.len(), real.len());
            completed.push(done as f32);
            ratios_all.extend(ratios);
        }
        let med_done = median(&mut completed.clone()).unwrap_or(0.0);
        let mean_done = completed.iter().sum::<f32>() / completed.len() as f32;
        let med_ratio = median(&mut ratios_all.clone());
        let med_real = median(&mut real_done.clone()).unwrap_or(0.0);
        println!("{:<14} circuits RÉELS bouclés : médiane {med_real:.0}/{} (hors entraînement)", strat.name(), real.len());
        println!(
            "{:<14} circuits bouclés (médiane {:.0}/7, moyenne {:.2}/7) | tour lancé / oracle (médiane des circuits bouclés) {}",
            strat.name(), med_done, mean_done, med_ratio.map_or("—".into(), |r| format!("{r:.3}"))
        );
        json += &format!(
            "    {{\"name\": {:?}, \"completed_per_seed\": {:?}, \"median_completed\": {:.1}, \"mean_completed\": {:.3}, \"median_lap_vs_oracle\": {}, \"real_completed_per_seed\": {:?}, \"real_total\": {}}}{}\n",
            strat.name(), completed, med_done, mean_done, med_ratio.map_or("null".into(), |r| format!("{r:.4}")), real_done, real.len(),
            if si + 1 < strategies.len() { "," } else { "" }
        );
    }
    json += "  ]\n}\n";
    std::fs::write("benchmarks/generalization.json", json).ok();
}
