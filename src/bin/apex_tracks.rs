//! Audit géométrique headless des circuits intégrés.
//!
//! ```sh
//! cargo run --release --bin apex_tracks            # tableau + benchmarks/tracks_report.json
//! cargo run --release --bin apex_tracks -- --rays 2000
//! ```
//! Pour chaque piste : longueur, dégagement minimal entre portions non adjacentes avant/après
//! correction, échantillons rétrécis, conflits de ligne centrale, temps de compilation, et
//! erreur du raycast rapide (SDF) contre le raycast de référence (distance exacte).

use glam::Vec2;
use neuroapex::presets::default_presets;
use neuroapex::rng::FastRng;
use neuroapex::track::{RayHit, TRACK_GEOMETRY_VERSION, Track};
use std::fmt::Write as _;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let rays_per_track: usize = args
        .iter()
        .position(|a| a == "--rays")
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(300);
    let max_dist = 185.0f32;

    println!(
        "{:<34} {:>6} {:>5} {:>8} {:>8} {:>6} {:>6} {:>5} {:>7} {:>7} {:>7} {:>6}",
        "piste", "long", "ech", "gap_av", "gap_ap", "retr", "max_r", "conf", "bake_ms", "ray_p95", "ray_max", "faux"
    );
    let mut json = String::from("{\n");
    let _ = writeln!(json, "  \"geometry_version\": {TRACK_GEOMETRY_VERSION},");
    let _ = writeln!(json, "  \"rays_per_track\": {rays_per_track},");
    json.push_str("  \"tracks\": [\n");

    let mut all_err: Vec<f32> = Vec::new();
    let mut total_false = 0usize;
    let presets = default_presets();
    for (k, def) in presets.iter().enumerate() {
        let t0 = Instant::now();
        let track = Track::from_def(def.clone(), 0);
        let bake_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let c = &track.clearance;

        // Rayons déterministes : origine sur la piste (décalage latéral aléatoire), direction
        // quelconque. Stratifié : 1/3 près des murs (|décalage| > 70 % de la demi-largeur).
        let mut rng = FastRng::new(0xC0FFEE ^ k as u64);
        let mut errs = Vec::with_capacity(rays_per_track);
        let mut false_res = 0usize;
        for r in 0..rays_per_track {
            let s = track.samples[rng.next_usize(track.samples.len())];
            let normal = Vec2::new(-s.tangent.y, s.tangent.x);
            let lat = if r % 3 == 0 {
                (0.7 + 0.25 * rng.next_f32()) * if rng.next_f32() < 0.5 { -1.0 } else { 1.0 }
            } else {
                rng.next_signed() * 0.7
            };
            let origin = s.pos + normal * lat * (s.half_width - 1.0);
            let a = rng.next_f32() * std::f32::consts::TAU;
            let dir = Vec2::new(a.cos(), a.sin());
            let fast = track.raycast(origin, dir, max_dist);
            let reference = track.raycast_reference(origin, dir, max_dist);
            match (fast, reference) {
                (RayHit::Hit(f), RayHit::Hit(g)) => errs.push((f - g).abs()),
                (RayHit::NoHit, RayHit::NoHit) => errs.push(0.0),
                (RayHit::Hit(f), RayHit::NoHit) => {
                    errs.push((max_dist - f).abs());
                    if max_dist - f > 3.0 {
                        false_res += 1;
                    }
                }
                (RayHit::NoHit, RayHit::Hit(g)) => {
                    errs.push((max_dist - g).abs());
                    if max_dist - g > 3.0 {
                        false_res += 1;
                    }
                }
            }
        }
        errs.sort_by(f32::total_cmp);
        let p95 = errs[(errs.len() * 95 / 100).min(errs.len() - 1)];
        let emax = *errs.last().unwrap_or(&0.0);
        all_err.extend_from_slice(&errs);
        total_false += false_res;

        let name: String = def.name.chars().take(34).collect();
        println!(
            "{:<34} {:>6.0} {:>5} {:>8.1} {:>8.1} {:>6} {:>6.1} {:>5} {:>7.1} {:>7.2} {:>7.2} {:>6}",
            name,
            track.total_length,
            track.samples.len(),
            c.raw_min_gap,
            c.fixed_min_gap,
            c.narrowed_samples,
            c.max_narrowing,
            c.centerline_conflicts,
            bake_ms,
            p95,
            emax,
            false_res
        );
        let _ = write!(
            json,
            "    {{\"name\": {:?}, \"length\": {:.1}, \"samples\": {}, \"raw_min_gap\": {:.2}, \"fixed_min_gap\": {:.2}, \"narrowed_samples\": {}, \"max_narrowing\": {:.2}, \"centerline_conflicts\": {}, \"self_intersection\": {}, \"bake_ms\": {:.1}, \"ray_err_p95\": {:.3}, \"ray_err_max\": {:.3}, \"ray_false\": {}}}",
            def.name,
            track.total_length,
            track.samples.len(),
            c.raw_min_gap,
            c.fixed_min_gap,
            c.narrowed_samples,
            c.max_narrowing,
            c.centerline_conflicts,
            track.has_self_intersection,
            bake_ms,
            p95,
            emax,
            false_res
        );
        json.push_str(if k + 1 < presets.len() { ",\n" } else { "\n" });
    }
    all_err.sort_by(f32::total_cmp);
    let q = |p: usize| all_err[(all_err.len() * p / 100).min(all_err.len() - 1)];
    println!(
        "\nraycast rapide vs référence sur {} rayons : p50 {:.3}  p95 {:.3}  p99 {:.3}  max {:.3}  faux hit/no-hit {}",
        all_err.len(),
        q(50),
        q(95),
        q(99),
        all_err.last().unwrap_or(&0.0),
        total_false
    );
    let _ = write!(
        json,
        "  ],\n  \"ray_err\": {{\"n\": {}, \"p50\": {:.4}, \"p95\": {:.4}, \"p99\": {:.4}, \"max\": {:.4}, \"false\": {}}}\n}}\n",
        all_err.len(),
        q(50),
        q(95),
        q(99),
        all_err.last().unwrap_or(&0.0),
        total_false
    );
    let _ = std::fs::create_dir_all("benchmarks");
    if let Err(e) = std::fs::write("benchmarks/tracks_report.json", json) {
        eprintln!("écriture benchmarks/tracks_report.json impossible : {e}");
    }
}
