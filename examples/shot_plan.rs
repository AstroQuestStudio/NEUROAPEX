//! Aide aux captures d'écran de la documentation : rejoue la simulation EXACTEMENT comme l'application au démarrage
//! (`NEUROAPEX_TRACK`, `NEUROAPEX_PRESIM`, mêmes réglages par défaut) et affiche, pour chaque génération, le tick de départ
//! et le nombre de voitures encore en course à quelques instants de la génération. On en déduit la valeur de
//! `NEUROAPEX_PRESIM` qui tombe sur une image parlante (génération avancée, beaucoup de voitures en piste).
//!
//! `cargo run --release --example shot_plan -- <piste> <générations> [population] [instants en secondes, séparés par des virgules] [x,y,rayon] [min. au sol] [min. sur le pont]`
//! Avec `x,y,rayon` (un croisement à deux niveaux), affiche aussi chaque tick où une voiture au sol ET une voiture sur le pont sont
//! toutes deux (au moins `min` chacune) à moins de `rayon` unités de ce point : ce sont les instants à photographier (`bridge tick=...`).
//! Sortie : une ligne par génération `gen=<n> start_tick=<t> len_ticks=<l> best_lap=<s|-> alive@<s>=<tick>:<vivantes> ...`
use neuroapex::presets::default_presets;
use neuroapex::sim::{PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let want = a.get(1).cloned().unwrap_or("Circuit du jeu 1".into()).to_lowercase();
    let gens: u32 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(30);
    let pop: Option<usize> = a.get(3).and_then(|v| v.parse().ok());
    let marks: Vec<f32> = a
        .get(4)
        .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![4.0, 8.0, 14.0]);
    let bridge: Option<(f32, f32, f32)> = a.get(5).and_then(|s| {
        let v: Vec<f32> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (v.len() == 3).then(|| (v[0], v[1], v[2]))
    });
    let min_g0: usize = a.get(6).and_then(|v| v.parse().ok()).unwrap_or(1);
    let min_g1: usize = a.get(7).and_then(|v| v.parse().ok()).unwrap_or(0);
    let def = default_presets().into_iter().find(|d| d.name.to_lowercase().contains(&want)).expect("piste");
    let track = Track::from_def(def, 1);
    let mut config = SimConfig::default();
    if let Some(n) = pop {
        config.population = n.clamp(10, 5000);
    }
    println!("bounds_min={:?} bounds_max={:?} start={:?}", track.bounds_min, track.bounds_max, track.start_pose());
    let mut sim = Simulation::new(config, &track);
    let mut tick: u64 = 0;
    let mut cur_gen = sim.generation;
    let mut start_tick = 0u64;
    let mut seen = vec![false; marks.len()];
    let mut line: Vec<String> = Vec::new();
    while sim.generation <= gens {
        sim.step(&track, false, PlayerInput::default());
        tick += 1;
        if sim.generation != cur_gen {
            println!(
                "gen={} start_tick={} len_ticks={} best_lap={} {}",
                cur_gen,
                start_tick,
                tick - start_tick,
                sim.all_time_best_lap.map_or("-".into(), |l| format!("{l:.2}")),
                line.join(" ")
            );
            cur_gen = sim.generation;
            start_tick = tick;
            seen.iter_mut().for_each(|s| *s = false);
            line.clear();
        }
        if let Some((bx, by, br)) = bridge {
            let near = |lvl: u8| {
                sim.cars
                    .iter()
                    .filter(|c| c.alive && c.level == lvl && ((c.pos.x - bx).powi(2) + (c.pos.y - by).powi(2)).sqrt() < br)
                    .count()
            };
            let (g0, g1) = (near(0), near(1));
            if g0 >= min_g0 && g1 >= min_g1 && g0 + g1 > 0 {
                println!("bridge tick={tick} gen={} ground={g0} bridge={g1}", sim.generation);
            }
        }
        for (k, m) in marks.iter().enumerate() {
            if !seen[k] && sim.gen_time >= *m {
                seen[k] = true;
                // Barycentre des voitures en course et rayon contenant 80 % d'entre elles (pour cadrer une caméra libre).
                let pts: Vec<_> = sim.cars.iter().filter(|c| c.alive).map(|c| c.pos).collect();
                let n = pts.len().max(1) as f32;
                let (cx, cy) = (pts.iter().map(|p| p.x).sum::<f32>() / n, pts.iter().map(|p| p.y).sum::<f32>() / n);
                let mut d: Vec<f32> = pts.iter().map(|p| ((p.x - cx).powi(2) + (p.y - cy).powi(2)).sqrt()).collect();
                d.sort_by(f32::total_cmp);
                let r80 = d.get(d.len() * 8 / 10).copied().unwrap_or(0.0);
                let best = sim.all_time_best_lap.map_or("-".into(), |l| format!("{l:.2}"));
                line.push(format!("alive@{m}={tick}:{}@({cx:.0},{cy:.0})r80={r80:.0}/best={best}", sim.alive_count));
            }
        }
    }
}
