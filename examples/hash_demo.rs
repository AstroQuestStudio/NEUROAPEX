//! Affiche l'empreinte d'état après 600 ticks sur 1 puis 6 threads (même graine) : les deux doivent être égales.
use neuroapex::presets::default_presets;
use neuroapex::sim::{PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;

fn main() {
    let track = Track::from_def(default_presets().remove(0), 0);
    let run = || {
        let mut sim = Simulation::new(SimConfig { population: 200, seed: 5, ..SimConfig::default() }, &track);
        for _ in 0..600 {
            sim.step(&track, false, PlayerInput::default());
        }
        sim.state_hash()
    };
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(run);
    let six = rayon::ThreadPoolBuilder::new().num_threads(6).build().unwrap().install(run);
    println!("1 thread : {one:016x}\n6 threads: {six:016x}\négal : {}", one == six);
}
