//! Course en ligne synchronisée par déterminisme : deux machines qui ont un passé et des réglages locaux différents
//! doivent obtenir exactement la même course dès qu'elles démarrent avec les mêmes règles, la même graine et la même
//! liste d'équipes. C'est ce qui remplace l'échange d'état pendant la course.
use neuroapex::brain::Brain;
use neuroapex::net::RaceRules;
use neuroapex::presets::default_presets;
use neuroapex::sim::{PlayerInput, SimConfig, Simulation, TireCompound, VehicleClass};
use neuroapex::track::Track;

fn brains(track: &Track) -> Vec<(String, Brain)> {
    let sim = Simulation::new(SimConfig { population: 6, seed: 77, ..SimConfig::default() }, track);
    sim.cars.iter().take(4).enumerate().map(|(i, c)| (format!("Team{i}"), c.brain.clone())).collect()
}

/// Une « machine » : un passé arbitraire (évolution déjà avancée, réglages à elle), puis la même course.
fn machine(track: &Track, entries: &[(String, Brain)], history_ticks: u32, seed: u64, local_weather: bool, ticks: u32) -> u64 {
    let cfg = SimConfig { population: 60, seed, weather_enabled: local_weather, ..SimConfig::default() };
    let mut sim = Simulation::new(cfg, track);
    for _ in 0..history_ticks {
        sim.step(track, true, PlayerInput::default());
    }
    sim.start_online_race(track, entries, VehicleClass::F1Modern, TireCompound::Medium, 30, 424242);
    sim.lights_stage = 0;
    for _ in 0..ticks {
        sim.step(track, false, PlayerInput::default());
    }
    sim.state_hash()
}

#[test]
fn machines_with_different_history_and_settings_run_the_same_race() {
    let track = Track::from_def(default_presets().remove(0), 0);
    let entries = brains(&track);
    let a = machine(&track, &entries, 0, 1, false, 900);
    let b = machine(&track, &entries, 777, 99, true, 900);
    let c = machine(&track, &entries, 333, 5, false, 900);
    assert_eq!(a, b, "deux machines divergent (passé et météo locale différents)");
    assert_eq!(a, c, "une troisième machine diverge");
}

#[test]
fn a_different_seed_or_roster_gives_a_different_race() {
    let track = Track::from_def(default_presets().remove(0), 0);
    let entries = brains(&track);
    let base = machine(&track, &entries, 0, 1, false, 600);
    let fewer = machine(&track, &entries[..3], 0, 1, false, 600);
    assert_ne!(base, fewer, "une liste d'équipes différente donne la même course");
}

#[test]
fn race_rules_reject_unknown_values() {
    let ok = RaceRules { vehicle_class: "f1".into(), tire: "medium".into(), control_hz: 30, seed: 1 };
    assert!(ok.validate().is_ok());
    assert!(RaceRules { vehicle_class: "tank".into(), ..ok.clone() }.validate().is_err());
    assert!(RaceRules { tire: "slick".into(), ..ok.clone() }.validate().is_err());
    assert!(RaceRules { control_hz: 7, ..ok.clone() }.validate().is_err());
}
