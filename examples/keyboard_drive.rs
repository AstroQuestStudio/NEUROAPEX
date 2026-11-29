//! Un pilote « clavier » : direction et gaz en tout-ou-rien (comme des touches), sans lissage ni anticipation fine.
//! Mesure si la voiture du joueur, avec son aide à la conduite, reste pilotable : tours bouclés, sorties de piste,
//! temps de glisse. `cargo run --release --example keyboard_drive -- [piste ...]`
use neuroapex::presets::default_presets;
use neuroapex::sim::{PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;

fn main() {
    let names: Vec<String> = std::env::args().skip(1).collect();
    let names = if names.is_empty() { vec!["Circuit du jeu 1".into(), "Circuit du jeu 6".into(), "Circuit du jeu 5".into(), "Circuit du jeu 3".into(), "Circuit du jeu 4".into()] } else { names };
    for want in names {
        let Some(def) = default_presets().into_iter().find(|d| d.name.contains(&want)) else { continue };
        let track = Track::from_def(def, 0);
        let mut sim = Simulation::new(SimConfig { population: 10, ..SimConfig::default() }, &track);
        // Course de Coupe : pas de renouvellement de génération (qui replace le joueur au départ), le mur ne tue pas.
        sim.start_cup_race(&track, 0, 1, &[]);
        sim.spawn_player(&track);
        sim.lights_stage = 0;
        let mut lap_times = Vec::new();
        let mut last_laps = 0;
        let mut dead_at = None;
        let mut slide_ticks = 0u32;
        let mut ticks = 0u32;
        let mut crashes = 0u32;
        while ticks < 60 * 200 {
            let car = sim.player_car.as_ref().unwrap();
            if !car.alive {
                dead_at = Some(ticks as f32 / 60.0);
                break;
            }
            // Visée à distance fixe devant la voiture ; direction tout-ou-rien avec une zone morte.
            let t = track.sample_at_progress(car.last_progress + (16.0 + car.speed * 0.30) / track.total_length);
            let to = t.pos - car.pos;
            let fwd = glam::Vec2::new(car.angle.cos(), car.angle.sin());
            let err = fwd.perp_dot(to).atan2(fwd.dot(to));
            let steer = if err > 0.05 { 1.0 } else if err < -0.05 { -1.0 } else { 0.0 };
            let k: f32 = std::env::var("KD_K").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
            let curv = track.peak_curvature(car.last_progress, 90.0 + car.speed * 1.6).abs();
            let want = ((95.0 - curv * 5200.0) * k).clamp(30.0, 120.0);
            let throttle = if car.speed < want { 1.0 } else if car.speed > want + 12.0 { -1.0 } else { 0.0 };
            if car.drifting && car.lateral_speed.abs() > 12.0 {
                slide_ticks += 1;
            }
            if std::env::var("KD_TRACE").is_ok() && ticks.is_multiple_of(600) {
                println!("pos=({:.1},{:.1}) ang={:.2} t={:>5.2}s v={:>5.1} prog={:.3} err={:+.2} want={:.0} steer={:+} thr={:+} sd={:+.1} lat={:+.1} yaw={:+.2}", car.pos.x, car.pos.y, car.angle, ticks as f32 / 60.0, car.speed, car.last_progress, err, want, steer, throttle, track.sample_cell(car.pos).sd, car.lateral_speed, car.angular_vel);
            }
            if car.crashed_this_tick { crashes += 1; }
            sim.step(&track, false, PlayerInput { steer, throttle });
            let laps = sim.player_car.as_ref().unwrap().laps;
            if laps > last_laps {
                last_laps = laps;
                lap_times.push(ticks as f32 / 60.0);
            }
            ticks += 1;
        }
        println!(
            "{:<28} tours {} | contacts murs {} | fin à {:.0}s | glisse forte {:.1} s | mort: {}",
            track.def.name, last_laps, crashes, ticks as f32 / 60.0, slide_ticks as f32 / 60.0,
            dead_at.map_or("non".into(), |t| format!("à {t:.0} s"))
        );
    }
}
