//! Exporte la piste et les trajectoires des meilleurs pilotes à plusieurs générations (JSON), pour dessiner
//! les schémas du dépôt à la main (`tools/draw_traces.py`). Données réelles, aucune mise en scène.
//! `cargo run --release --example export_traces -- [piste] [population] [graine]`
use neuroapex::lab::reference_ghost;
use neuroapex::observe::ObservationSchema;
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation, VehicleClass};
use neuroapex::track::Track;
use std::sync::Arc;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let want = a.get(1).cloned().unwrap_or("Circuit du jeu 1".into());
    let pop: usize = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(400);
    let seed: u64 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(1000);
    let def = default_presets().into_iter().find(|d| d.name.contains(&want)).expect("piste");
    let track = Track::from_def(def.clone(), 0);

    let marks = [1u32, 4, 12, 40];
    let cfg = SimConfig { population: pop, evo_strategy: EvoStrategy::Apex, seed, ..SimConfig::default() };
    let mut sim = Simulation::new(cfg, &track);
    let mut gens_json: Vec<String> = Vec::new();
    let mut mi = 0;
    let mut last_gen = sim.generation;
    // On capture juste avant le passage à la génération suivante : les voitures ont leur trace complète.
    while mi < marks.len() {
        // Instantané des meilleures traces avant que `step` ne déclenche l'évolution.
        let before: Vec<(f32, Vec<[f32; 2]>, Option<f32>)> = {
            let mut v: Vec<(f32, Vec<[f32; 2]>, Option<f32>)> = sim
                .cars
                .iter()
                .filter(|c| !c.trace.is_empty())
                .map(|c| (c.fitness, c.trace.iter().step_by(3).map(|g| [g.pos.x, g.pos.y]).collect(), c.best_lap_time))
                .collect();
            v.sort_by(|x, y| y.0.total_cmp(&x.0));
            v.truncate(14);
            v
        };
        sim.step(&track, true, PlayerInput::default());
        if sim.generation != last_gen {
            if last_gen == marks[mi] {
                let best_lap = before.iter().filter_map(|b| b.2).fold(f32::MAX, f32::min);
                let paths: Vec<String> = before
                    .iter()
                    .map(|(_, p, _)| format!("[{}]", p.iter().map(|q| format!("[{:.1},{:.1}]", q[0], q[1])).collect::<Vec<_>>().join(",")))
                    .collect();
                gens_json.push(format!(
                    "{{\"generation\": {}, \"best_lap\": {}, \"paths\": [{}]}}",
                    last_gen,
                    if best_lap < f32::MAX { format!("{best_lap:.2}") } else { "null".into() },
                    paths.join(",")
                ));
                println!("génération {last_gen} exportée ({} traces)", before.len());
                mi += 1;
            }
            last_gen = sim.generation;
        }
    }

    // Piste : ligne centrale et demi-largeur tous les ~12 m.
    let step = (track.samples.len() / 360).max(1);
    let center: Vec<String> = track.samples.iter().step_by(step).map(|s| format!("[{:.1},{:.1},{:.1}]", s.pos.x, s.pos.y, s.half_width)).collect();

    // Ligne de l'oracle.
    let arc = Arc::new(Track::from_def(def, 0));
    let oracle = reference_ghost(&arc, VehicleClass::F1Modern, &ObservationSchema::default());
    let (oracle_path, oracle_lap) = match &oracle {
        Some(g) => {
            let lap1 = (g.first_lap_s * 60.0) as usize;
            let pts: Vec<String> = g.frames.iter().take(lap1).step_by(3).map(|f| format!("[{:.1},{:.1}]", f.pos.x, f.pos.y)).collect();
            (pts.join(","), g.flying_lap_s.unwrap_or(g.first_lap_s))
        }
        None => (String::new(), 0.0),
    };

    let json = format!(
        "{{\n  \"track\": {:?},\n  \"center\": [{}],\n  \"oracle_path\": [{}],\n  \"oracle_lap\": {:.2},\n  \"generations\": [{}]\n}}\n",
        track.def.name, center.join(","), oracle_path, oracle_lap, gens_json.join(",")
    );
    std::fs::create_dir_all("benchmarks").ok();
    let out = "benchmarks/traces_jeu1.json";
    std::fs::write(out, json).expect("écriture");
    println!("écrit {out}");
}
