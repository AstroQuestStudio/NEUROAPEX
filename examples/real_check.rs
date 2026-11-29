//! Contrôle des circuits réels importés : compilation, dégagement, intersections, et un tour de l'oracle analytique
//! (ligne de course + contrôleur de référence) pour vérifier que chaque tracé est réellement roulable.
//! `cargo run --release --example real_check [catégorie: official|game] [filtre sur le nom, ex. Suzuka]`
use neuroapex::lab::reference_ghost;
use neuroapex::observe::ObservationSchema;
use neuroapex::circuits_data::real_circuits_with_report;
use neuroapex::presets::default_presets;
use neuroapex::sim::VehicleClass;
use neuroapex::track::{Track, TrackCategory};
use rayon::prelude::*;
use std::sync::Arc;

fn main() {
    let which = std::env::args().nth(1).unwrap_or_else(|| "official".into());
    let cat = if which == "game" { TrackCategory::Game } else { TrackCategory::Official };
    let disp: std::collections::HashMap<String, f32> =
        real_circuits_with_report().into_iter().map(|(d, m)| (d.name, m)).collect();
    let name_filter = std::env::args().nth(2);
    let defs: Vec<_> = default_presets()
        .into_iter()
        .filter(|d| d.category == cat && name_filter.as_ref().is_none_or(|f| d.name.contains(f.as_str())))
        .collect();
    println!("{} circuits ({which})", defs.len());
    println!("{:<44} {:>7} {:>7} {:>6} {:>6} {:>5} {:>7} {:>7}  oracle", "circuit", "km réel", "long. u", "conf.", "réduit", "croise", "écart m", "R min u");
    let rows: Vec<String> = defs
        .into_par_iter()
        .map(|d| {
            let km = d.real_length_m / 1000.0;
            let t = Arc::new(Track::from_def(d.clone(), 0));
            let ghost = reference_ghost(&t, VehicleClass::F1Modern, &ObservationSchema::default());
            let oracle = match ghost {
                Some(g) => format!("boucle, tour lancé {:.1} s", g.flying_lap_s.unwrap_or(g.first_lap_s)),
                None => "NE BOUCLE PAS".to_string(),
            };
            format!(
                "{:<44} {:>7.2} {:>7.0} {:>6} {:>6} {:>5} {:>7.1} {:>7.1}  {}",
                d.name, km, t.total_length, t.clearance.centerline_conflicts, t.clearance.narrowed_samples, t.has_self_intersection,
                disp.get(&d.name).copied().unwrap_or(0.0), 1.0 / t.samples.iter().map(|x| x.curvature.abs()).fold(1e-6f32, f32::max), oracle
            )
        })
        .collect();
    for r in rows {
        println!("{r}");
    }
}
