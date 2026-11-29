//! Apex Evolution dans le labo d'entraînement (`apex_lab train --strategy apex`) : déterministe pour une graine, et il
//! apprend (la progression du champion augmente au fil des générations).
use neuroapex::lab::{Scenario, Strategy, TrainConfig, train};
use neuroapex::observe::ObservationSchema;
use neuroapex::presets::default_presets;
use neuroapex::sim::VehicleClass;
use neuroapex::track::Track;
use std::sync::Arc;

fn cfg(seed: u64) -> TrainConfig {
    TrainConfig { strategy: Strategy::Apex, population: 24, seed, budget_ticks: 1_500_000, batch: 2, sigma: 0.08, lr: 0.05, init: None }
}

fn bank() -> Vec<Scenario> {
    default_presets()
        .into_iter()
        .take(3)
        .map(|d| Scenario::new(Arc::new(Track::from_def(d, 0)), VehicleClass::F1Modern, 1))
        .collect()
}

#[test]
fn apex_training_in_the_lab_is_deterministic_and_learns() {
    let schema = ObservationSchema::default();
    let bank = bank();
    let refs = vec![0.0f32; bank.len()];
    let a = train(&cfg(5), &bank, &refs, &schema, |_| {});
    let b = train(&cfg(5), &bank, &refs, &schema, |_| {});
    assert_eq!(a.ticks, b.ticks, "même graine, même travail");
    assert_eq!(a.champion.weights, b.champion.weights, "même graine, même champion");
    assert!(a.log.len() >= 5, "{} générations", a.log.len());
    let first = a.log.first().unwrap().best_progress;
    let best = a.log.iter().map(|g| g.best_progress).fold(0.0f64, f64::max);
    assert!(best > first, "le champion ne progresse pas : {first} puis {best}");
    // Une autre graine donne un autre champion.
    let c = train(&cfg(6), &bank, &refs, &schema, |_| {});
    assert_ne!(a.champion.weights, c.champion.weights);
}
