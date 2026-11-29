//! Micro-profil par composant du coût d'un car-tick (un seul thread, voiture au milieu d'un tour).
//! `cargo run --release --example profile_tick`
use glam::Vec2;
use neuroapex::dynamics::{self, DriveEnv, VehicleState};
use neuroapex::observe::{self, MAX_OBS, ObsInput, ObservationSchema};
use neuroapex::presets::default_presets;
use neuroapex::rng::FastRng;
use neuroapex::sim::{FIXED_DT, VehicleClass};
use neuroapex::track::Track;
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let track = Track::from_def(default_presets().remove(0), 0);
    let schema = ObservationSchema::default();
    let rays = schema.ray_dirs();
    let params = VehicleClass::F1Modern.params();
    let mut rng = FastRng::new(1);
    let brain = neuroapex::lab::fresh_brain(&schema, &mut rng);
    let m = track.samples.len();
    let n = 400_000usize;
    // Positions réalistes : le long de la ligne centrale, décalées, avec cap tangent.
    let poses: Vec<(Vec2, f32, f32)> = (0..2000)
        .map(|k| {
            let s = track.samples[(k * 7) % m];
            let nrm = Vec2::new(-s.tangent.y, s.tangent.x);
            (s.pos + nrm * ((k % 9) as f32 - 4.0) * 2.5, s.tangent.y.atan2(s.tangent.x), s.t)
        })
        .collect();
    let mut buf = [0.0f32; MAX_OBS];

    let t = Instant::now();
    let mut acc = 0.0f32;
    for k in 0..n {
        let (pos, ang, prog) = poses[k % poses.len()];
        let oi = ObsInput { pos, angle: ang, vel: Vec2::new(ang.cos(), ang.sin()) * 80.0, yaw_rate: 0.1, progress: prog, grip: 1.0, grip_env: 1.0, last_steer: 0.0, last_throttle: 0.5, level: 0 };
        let len = observe::observe(&schema, &rays, &track, &params, &oi, &mut buf);
        acc += buf[len - 1];
    }
    let t_obs = t.elapsed().as_secs_f64() / n as f64 * 1e9;
    black_box(acc);

    // décomposition de l'observation
    let t = Instant::now();
    for k in 0..n {
        let (pos, ang, _) = poses[k % poses.len()];
        for i in 0..schema.num_rays {
            let (c, s) = (rays.0[i], rays.1[i]);
            let (sa, ca) = ang.sin_cos();
            let dir = Vec2::new(ca * c - sa * s, sa * c + ca * s);
            acc += track.raycast_wall(pos, dir, schema.max_dist);
        }
    }
    let t_rays = t.elapsed().as_secs_f64() / n as f64 * 1e9;
    black_box(acc);

    // mêmes rayons, entrelacés (raycast_wall_batch) : même résultat au bit près, latences mémoire recouvertes
    let t = Instant::now();
    let mut ray_out = [0.0f32; 24];
    let mut dirs = [Vec2::ZERO; 24];
    for k in 0..n {
        let (pos, ang, _) = poses[k % poses.len()];
        let (sa, ca) = ang.sin_cos();
        for (d, (&c, &s)) in dirs.iter_mut().zip(rays.0.iter().zip(rays.1.iter())).take(schema.num_rays) {
            *d = Vec2::new(ca * c - sa * s, sa * c + ca * s);
        }
        track.raycast_wall_batch(pos, &dirs[..schema.num_rays], schema.max_dist, &mut ray_out[..schema.num_rays]);
        acc += ray_out[0];
    }
    let t_rays_batch = t.elapsed().as_secs_f64() / n as f64 * 1e9;
    black_box(acc);

    let t = Instant::now();
    for k in 0..n {
        let (_, _, prog) = poses[k % poses.len()];
        for d in [30.0f32, 70.0, 120.0, 190.0] {
            acc += track.peak_curvature(prog + d / track.total_length, 40.0);
        }
    }
    let t_curv = t.elapsed().as_secs_f64() / n as f64 * 1e9;
    black_box(acc);

    // Réseau : voie courante (`forward_stack`, SIMD si AVX2) et voie scalaire de référence, mesurées en alternance
    // sur plusieurs manches ; on garde la meilleure de chaque (la machine peut être chargée par un autre calcul).
    let mut o = 0.0f32;
    let (mut t_nn, mut t_nn_scalar) = (f64::MAX, f64::MAX);
    let n_nn = n / 4;
    for _ in 0..7 {
        let t = Instant::now();
        for k in 0..n_nn {
            buf[0] = (k % 100) as f32 * 0.01;
            let (s, th, e) = brain.forward_stack(&buf[..schema.input_len()]);
            o += s + th + e;
        }
        t_nn = t_nn.min(t.elapsed().as_secs_f64() / n_nn as f64 * 1e9);
        let t = Instant::now();
        for k in 0..n_nn {
            buf[0] = (k % 100) as f32 * 0.01;
            let (s, th, e) = brain.forward_stack_scalar(&buf[..schema.input_len()]);
            o += s + th + e;
        }
        t_nn_scalar = t_nn_scalar.min(t.elapsed().as_secs_f64() / n_nn as f64 * 1e9);
    }
    black_box(o);

    let t = Instant::now();
    let mut st = VehicleState { vel: Vec2::new(60.0, 0.0), ..Default::default() };
    let env = DriveEnv { grip: 1.0, accel_mult: 1.0, drag_mult: 1.0, top_mult: 1.0, slope_accel: 0.0, is_player: false };
    for k in 0..n {
        let info = dynamics::integrate(&params, &mut st, ((k % 50) as f32 - 25.0) * 0.02, 0.6, &env, FIXED_DT);
        acc += info.u;
        if st.vel.length() > 150.0 || !st.pos.is_finite() { st = VehicleState { vel: Vec2::new(60.0, 0.0), ..Default::default() }; }
    }
    let t_phys = t.elapsed().as_secs_f64() / n as f64 * 1e9;
    black_box(acc);

    let t = Instant::now();
    for k in 0..n {
        let (pos, _, _) = poses[k % poses.len()];
        let c = track.sample_cell(pos);
        acc += c.sd + track.sample_sd(pos);
    }
    let t_cell = t.elapsed().as_secs_f64() / n as f64 * 1e9;
    black_box(acc);

    let t = Instant::now();
    for k in 0..n {
        let (pos, _, _) = poses[k % poses.len()];
        let (_, tt, _) = observe::project_local(&track, pos, (k * 7) % m, 12);
        acc += tt;
    }
    let t_proj = t.elapsed().as_secs_f64() / n as f64 * 1e9;
    black_box(acc);

    println!("coût par appel (ns, 1 thread) :");
    println!("  observe complet      {t_obs:>7.0}   dont rayons {t_rays:>6.0}, courbure {t_curv:>6.0}");
    println!("  rayons entrelacés    {t_rays_batch:>7.0}   (rayons un par un : {t_rays:.0})");
    println!("  réseau 24-20-12-3    {t_nn:>7.0}   (voie scalaire de référence : {t_nn_scalar:.0})");
    println!("  dynamique            {t_phys:>7.0}");
    println!("  cellule SDF + bilin  {t_cell:>7.0}");
    println!("  projection locale    {t_proj:>7.0}");
    println!("  par tick de décision {:.0} ns ; par tick sans décision {:.0} ns", t_obs + t_nn + t_phys + t_cell + t_proj, t_phys + t_cell + t_proj);
}
