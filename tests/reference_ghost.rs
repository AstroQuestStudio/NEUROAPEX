use neuroapex::lab::reference_ghost;
use neuroapex::observe::ObservationSchema;
use neuroapex::presets::default_presets;
use neuroapex::sim::{SimConfig, Simulation, VehicleClass};
use neuroapex::track::Track;
use std::sync::Arc;

/// Le fantôme de référence boucle bien deux tours, démarre sur la grille et reste sur la piste.
#[test]
fn reference_ghost_laps_and_stays_on_track() {
    let track = Arc::new(Track::from_def(default_presets().remove(0), 0));
    let g = reference_ghost(&track, VehicleClass::F1Modern, &ObservationSchema::default())
        .expect("l'oracle doit boucler Monza");
    assert!(g.first_lap_s > 15.0 && g.first_lap_s < 60.0, "premier tour {}", g.first_lap_s);
    let flying = g.flying_lap_s.expect("tour lancé");
    assert!(flying <= g.first_lap_s + 0.01, "le tour lancé ne peut pas être plus lent que le départ arrêté");
    // Une image par tick à 60 Hz sur deux tours.
    let expected = ((g.first_lap_s + flying) * 60.0) as i64;
    assert!((g.frames.len() as i64 - expected).abs() < 120, "{} images pour ~{expected}", g.frames.len());
    let (start, _) = track.start_pose();
    assert!(g.frames[0].pos.distance(start) < 15.0, "ne démarre pas sur la grille");
    // Le pilote analytique reste dans la piste (sd < 0 = intérieur) ; une tolérance d'1 % pour les vibreurs.
    let outside = g.frames.iter().filter(|f| track.sample_cell(f.pos).sd > 0.0).count();
    assert!(outside * 100 <= g.frames.len(), "{outside}/{} images hors piste", g.frames.len());
}

/// Le fantôme est ajouté au rendu uniquement quand il est activé.
#[test]
fn reference_ghost_is_rendered_only_when_enabled() {
    let track = Track::from_def(default_presets().remove(0), 0);
    let mut sim = Simulation::new(SimConfig { population: 20, ..SimConfig::default() }, &track);
    sim.oracle_ghost = vec![(glam::Vec2::new(1.0, 2.0), 0.3, 80.0); 10];
    let base = sim.build_car_instances(false, false).len();
    sim.show_oracle = true;
    assert_eq!(sim.build_car_instances(false, false).len(), base + 1);
    sim.gen_time = 1.0; // au-delà de la fin du fantôme : plus d'instance
    assert_eq!(sim.build_car_instances(false, false).len(), base);
}
