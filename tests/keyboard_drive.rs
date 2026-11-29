//! Le ressenti de conduite ne se juge qu'au volant, mais sa condition minimale se mesure : un pilote qui n'a que des
//! touches tout-ou-rien (direction -1/0/+1, gaz -1/0/+1) doit pouvoir boucler des tours sans taper les murs, et le
//! joueur ne doit pas être téléporté au départ pendant qu'il roule.
use glam::Vec2;
use neuroapex::presets::default_presets;
use neuroapex::sim::{PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;

/// Pilote « clavier » : visée devant la voiture, direction tout-ou-rien avec zone morte, vitesse limitée par la courbure.
fn keys(sim: &Simulation, track: &Track) -> PlayerInput {
    let car = sim.player_car.as_ref().unwrap();
    let t = track.sample_at_progress(car.last_progress + (16.0 + car.speed * 0.30) / track.total_length);
    let to = t.pos - car.pos;
    let fwd = Vec2::new(car.angle.cos(), car.angle.sin());
    let err = fwd.perp_dot(to).atan2(fwd.dot(to));
    let steer = if err > 0.05 { 1.0 } else if err < -0.05 { -1.0 } else { 0.0 };
    let curv = track.peak_curvature(car.last_progress, 90.0 + car.speed * 1.6).abs();
    let want = ((95.0 - curv * 5200.0) * 0.8).clamp(30.0, 120.0);
    let throttle = if car.speed < want { 1.0 } else if car.speed > want + 12.0 { -1.0 } else { 0.0 };
    PlayerInput { steer, throttle }
}

fn track_named(n: &str) -> Track {
    Track::from_def(default_presets().into_iter().find(|d| d.name.contains(n)).unwrap(), 0)
}

#[test]
fn a_keys_only_pilot_laps_without_hitting_walls() {
    for name in ["Circuit du jeu 1", "Circuit du jeu 6", "Circuit du jeu 5"] {
        let track = track_named(name);
        let mut sim = Simulation::new(SimConfig { population: 10, ..SimConfig::default() }, &track);
        sim.start_cup_race(&track, 0, 1, &[]); // pas de renouvellement de génération, le mur rebondit
        sim.spawn_player(&track);
        sim.lights_stage = 0;
        let mut contacts = 0;
        for _ in 0..(60 * 150) {
            let input = keys(&sim, &track);
            sim.step(&track, false, input);
            contacts += sim.player_car.as_ref().unwrap().crashed_this_tick as u32;
        }
        let laps = sim.player_car.as_ref().unwrap().laps;
        assert!(laps >= 2, "{name} : seulement {laps} tours en 150 s avec des touches tout-ou-rien");
        assert!(contacts <= 3, "{name} : {contacts} contacts avec les murs");
    }
}

#[test]
fn the_player_is_not_teleported_when_a_generation_ends() {
    let track = track_named("Circuit du jeu 1");
    let mut sim = Simulation::new(SimConfig { population: 10, ..SimConfig::default() }, &track);
    sim.spawn_player(&track);
    sim.lights_stage = 0;
    // Le joueur roule, les IA meurent et la génération change : il ne doit jamais sauter de plus de 5 u par tick.
    let mut max_jump = 0.0f32;
    let mut generations_seen = 0;
    let start_gen = sim.generation;
    let mut prev = sim.player_car.as_ref().unwrap().pos;
    for _ in 0..(60 * 40) {
        let input = keys(&sim, &track);
        sim.step(&track, false, input);
        let car = sim.player_car.as_ref().unwrap();
        if car.alive {
            max_jump = max_jump.max(car.pos.distance(prev));
        }
        prev = car.pos;
        generations_seen = sim.generation - start_gen;
    }
    assert!(generations_seen >= 1, "aucune génération terminée pendant le test");
    assert!(max_jump < 5.0, "le joueur a été téléporté de {max_jump:.1} u");
}

#[test]
fn the_player_respawns_on_the_track_after_a_wall() {
    let track = track_named("Circuit du jeu 1");
    let mut sim = Simulation::new(SimConfig { population: 10, ..SimConfig::default() }, &track);
    sim.spawn_player(&track);
    sim.lights_stage = 0;
    for _ in 0..(60 * 4) {
        let input = keys(&sim, &track);
        sim.step(&track, false, input);
    }
    let before = sim.player_car.as_ref().unwrap().last_progress;
    assert!(before > 0.01, "la voiture n'a pas avancé");
    sim.player_car.as_mut().unwrap().alive = false; // contact mortel avec un mur
    for _ in 0..90 {
        sim.step(&track, false, PlayerInput::default());
    }
    let car = sim.player_car.as_ref().unwrap();
    assert!(car.alive, "la voiture ne réapparaît pas");
    assert!(track.sample_cell(car.pos).sd < -1.6, "réapparition hors de la piste");
    let after = car.last_progress;
    assert!((after - before).abs() < 0.03, "réapparition loin du dernier point valide : {before:.3} -> {after:.3}");
}
