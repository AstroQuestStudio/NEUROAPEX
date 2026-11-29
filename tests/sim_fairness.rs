use neuroapex::presets::default_presets;
use neuroapex::sim::{PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;

fn monza() -> Track {
    Track::from_def(default_presets().remove(0), 0)
}

/// P0-01 : deux clones exacts obtiennent exactement la même trajectoire, quels que soient leur
/// indice dans le tableau, la population (seuils 800/2200 de la v4) et la voiture suivie.
#[test]
fn same_genome_same_result_across_index_population_and_focus() {
    let track = monza();
    for pop in [40usize, 801, 2201] {
        let cfg = SimConfig { population: pop, ..SimConfig::default() };
        let mut sim = Simulation::new(cfg, &track);
        let far = pop - 1;
        let b = sim.cars[0].brain.clone();
        sim.cars[far].brain = b.clone();
        sim.cars[3].brain = b;
        sim.selected_idx = Some(3);
        for _ in 0..240 {
            sim.step(&track, true, PlayerInput::default());
            if sim.generation > 1 {
                break;
            }
        }
        let (a, z, m) = (&sim.cars[0], &sim.cars[far], &sim.cars[3]);
        assert_eq!(a.pos, z.pos, "pop {pop}: indice 0 vs {far}");
        assert_eq!(a.pos, m.pos, "pop {pop}: voiture suivie");
        assert_eq!(a.fitness, z.fitness);
        assert_eq!(a.last_steer_cmd, z.last_steer_cmd);
    }
}

/// P0-08 : les effets visuels (record_fx) ne modifient pas l'évolution.
#[test]
fn fx_do_not_change_evolution() {
    let track = monza();
    let run = |fx: bool| {
        let cfg = SimConfig { population: 60, ..SimConfig::default() };
        let mut sim = Simulation::new(cfg, &track);
        let mut guard = 0;
        while sim.generation < 3 && guard < 20_000 {
            sim.step(&track, fx, PlayerInput::default());
            guard += 1;
        }
        let mut h: Vec<f32> = Vec::new();
        for c in &sim.cars {
            h.extend_from_slice(&c.brain.weights[..8]);
        }
        (sim.generation, h)
    };
    assert_eq!(run(true), run(false));
}

/// P0-09 : une Cup lancée sans champion ni garage reste active (le warmup ne la désactive
/// plus) et place 20 voitures.
#[test]
fn race_start_without_champion_keeps_cup_active() {
    let track = monza();
    let cfg = SimConfig { population: 50, ..SimConfig::default() };
    let mut sim = Simulation::new(cfg, &track);
    sim.start_cup_race(&track, 0, 3, &[]);
    assert!(sim.cup.active);
    assert_eq!(sim.cars.len(), 20);
}

/// P0-02 : un cerveau v4 (14 entrées, autre sémantique) est refusé sans modifier la session.
#[test]
fn legacy_brain_is_rejected_without_side_effects() {
    let track = monza();
    let cfg = SimConfig { population: 30, ..SimConfig::default() };
    let mut sim = Simulation::new(cfg, &track);
    let before = sim.cars[0].brain.weights.clone();
    let mut rng = neuroapex::rng::FastRng::new(3);
    let legacy = neuroapex::brain::Brain::new_random(vec![14, 16, 10, 3], neuroapex::brain::Activation::Tanh, &mut rng);
    assert!(sim.inject_brain(legacy, &track).is_err());
    assert_eq!(sim.cars[0].brain.weights, before);
    assert_eq!(sim.config.num_rays, 9);
}

/// Deux voitures de fitness quasi égale ne s'échangent pas le leader à chaque tick : sur 20 s de
/// course, le leader change très peu (avant : des centaines d'échanges entre ex æquo).
#[test]
fn leader_does_not_flicker_between_near_ties() {
    let track = monza();
    let cfg = SimConfig { population: 60, ..SimConfig::default() };
    let mut sim = Simulation::new(cfg, &track);
    // Clones exacts : fitness identique à chaque tick, l'ex æquo parfait.
    let b = sim.cars[0].brain.clone();
    for c in sim.cars.iter_mut() {
        c.brain = b.clone();
    }
    let mut changes = 0;
    let mut last = sim.leader_idx;
    for _ in 0..1200 {
        sim.step(&track, true, PlayerInput::default());
        if sim.generation > 1 {
            break;
        }
        if sim.leader_idx != last {
            changes += 1;
            last = sim.leader_idx;
        }
    }
    assert!(changes <= 3, "{changes} changements de leader entre clones identiques");
}

/// Fin de manche de Coupe : le drapeau à damier arrive, les points (25+18+…+1 = 101) sont
/// attribués une seule fois, et plusieurs manches de suite cumulent au classement.
#[test]
fn cup_round_finishes_and_awards_points_once() {
    let track = monza();
    let mut sim = Simulation::new(SimConfig { population: 40, ..SimConfig::default() }, &track);
    for round in 0..2 {
        sim.start_cup_race(&track, round, 2, &[]);
        sim.lights_stage = 0;
        let mut guard = 0;
        while !sim.cup.race_finished && guard < 40_000 {
            sim.step(&track, false, PlayerInput::default());
            guard += 1;
        }
        assert!(sim.cup.race_finished, "manche {round} jamais terminée après {guard} ticks");
        let total: u32 = sim.cup.standings.iter().map(|e| e.points).sum();
        assert_eq!(total, 101 * (round as u32 + 1), "points cumulés après la manche {round}");
        // Continuer de simuler ne doit pas redonner de points.
        for _ in 0..120 {
            sim.step(&track, false, PlayerInput::default());
        }
        let again: u32 = sim.cup.standings.iter().map(|e| e.points).sum();
        assert_eq!(again, total, "points attribués deux fois");
    }
}

/// 0.7-A : l'empreinte d'état est reproductible (même graine, même tick, même empreinte), sensible à la
/// graine, et identique avec ou sans effets visuels. Vérifié sur trois circuits.
#[test]
fn state_hash_is_reproducible_across_runs_and_fx() {
    let presets = default_presets();
    for idx in [0usize, 7, 20] {
        let track = Track::from_def(presets[idx].clone(), 0);
        let run = |seed: u64, fx: bool| {
            let cfg = SimConfig { population: 80, seed, ..SimConfig::default() };
            let mut sim = Simulation::new(cfg, &track);
            let mut trail = Vec::new();
            for tick in 0..900 {
                sim.step(&track, fx, PlayerInput::default());
                if tick % 300 == 299 {
                    trail.push(sim.state_hash());
                }
            }
            trail
        };
        let a = run(11, false);
        assert_eq!(a, run(11, false), "circuit {idx} : deux exécutions divergent");
        assert_eq!(a, run(11, true), "circuit {idx} : les effets visuels changent l'état");
        assert_ne!(a, run(12, false), "circuit {idx} : la graine n'influence pas l'état");
        assert!(a.windows(2).all(|w| w[0] != w[1]), "circuit {idx} : l'empreinte ne bouge pas");
    }
}

/// L'empreinte ne dépend pas du nombre de threads (condition de la course synchronisée).
#[test]
fn state_hash_does_not_depend_on_thread_count() {
    let track = monza();
    let run = || {
        let cfg = SimConfig { population: 200, seed: 5, ..SimConfig::default() };
        let mut sim = Simulation::new(cfg, &track);
        for _ in 0..600 {
            sim.step(&track, false, PlayerInput::default());
        }
        sim.state_hash()
    };
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(run);
    let many = rayon::ThreadPoolBuilder::new().num_threads(6).build().unwrap().install(run);
    assert_eq!(one, many, "1 thread et 6 threads divergent");
}

/// Apex Evolution : les parts d'opérateurs restent une distribution (somme 1, plancher respecté) et les
/// élites sont conservés tels quels, donc le meilleur d'une génération n'est jamais pire que le précédent.
#[test]
fn apex_evolution_keeps_valid_shares_and_never_regresses() {
    use neuroapex::sim::EvoStrategy;
    let track = monza();
    let cfg = SimConfig { population: 120, evo_strategy: EvoStrategy::Apex, seed: 3, ..SimConfig::default() };
    let mut sim = Simulation::new(cfg, &track);
    let mut guard = 0u32;
    while sim.generation < 8 && guard < 400_000 {
        sim.step(&track, false, PlayerInput::default());
        guard += 1;
    }
    assert!(sim.generation >= 8, "huit générations non atteintes");
    let sum: f32 = sim.apex_p.iter().sum();
    assert!((sum - 1.0).abs() < 1e-4, "somme des parts = {sum}");
    assert!(sim.apex_p.iter().all(|p| *p >= 0.035), "plancher non respecté : {:?}", sim.apex_p);
    let best: Vec<f32> = sim.history.iter().map(|g| g.best_fitness).collect();
    for w in best.windows(2) {
        assert!(w[1] + 1e-3 >= w[0], "régression du meilleur : {:?}", best);
    }
}

/// L'élimination en cours de course réduit nettement le travail de simulation (voiture-ticks) sans toucher à la
/// reproductibilité : même graine, même résultat deux fois, et jamais plus de travail qu'en l'absence d'élimination.
#[test]
fn racing_cull_cuts_work_and_stays_deterministic() {
    use neuroapex::sim::EvoStrategy;
    let track = monza();
    let run = |cull: bool| {
        let cfg = SimConfig { population: 150, evo_strategy: EvoStrategy::Apex, seed: 9, live_culling: cull, ..SimConfig::default() };
        let mut sim = Simulation::new(cfg, &track);
        while sim.generation < 10 {
            sim.step(&track, false, PlayerInput::default());
        }
        (sim.car_ticks, sim.state_hash())
    };
    let (with, h1) = run(true);
    let (with_again, h2) = run(true);
    let (without, _) = run(false);
    assert_eq!((with, h1), (with_again, h2), "l'élimination rend la simulation non reproductible");
    assert!(with * 10 < without * 8, "élimination inefficace : {with} contre {without} voiture-ticks");
}

/// Retry round : si l'on restaure le classement copié avant la manche, rejouer la manche ne compte pas les points
/// deux fois (c'est exactement ce que fait l'écran de résultats).
#[test]
fn restoring_the_standings_makes_a_round_replayable_without_double_points() {
    use neuroapex::sim::CupState;
    let track = monza();
    let mut sim = Simulation::new(SimConfig { population: 40, ..SimConfig::default() }, &track);
    sim.cup = CupState::new(2);
    let total = |s: &Simulation| s.cup.standings.iter().map(|e| e.points).sum::<u32>();
    let play = |s: &mut Simulation| {
        s.start_cup_race(&track, 0, 2, &[]);
        s.lights_stage = 0;
        let mut guard = 0;
        while !s.cup.race_finished && guard < 40_000 {
            s.step(&track, false, PlayerInput::default());
            guard += 1;
        }
        assert!(s.cup.race_finished);
    };
    let before = sim.cup.standings.clone();
    play(&mut sim);
    assert_eq!(total(&sim), 101);
    // Sans restauration, un rejeu doublerait les points (c'est le défaut que Retry évite).
    let doubled = {
        let mut other = Simulation::new(SimConfig { population: 40, ..SimConfig::default() }, &track);
        other.cup = sim.cup.clone();
        play(&mut other);
        total(&other)
    };
    assert_eq!(doubled, 202);
    // Avec restauration du classement d'avant la manche : 101, pas 202.
    sim.cup.standings = before;
    assert_eq!(total(&sim), 0);
    play(&mut sim);
    assert_eq!(total(&sim), 101, "le rejeu après restauration ne doit compter qu'une manche");
}
