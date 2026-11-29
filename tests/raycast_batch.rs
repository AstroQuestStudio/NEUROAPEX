//! Le lancer de rayons entrelacé donne exactement les mêmes distances que le lancer de rayon unique.
use glam::Vec2;
use neuroapex::presets::default_presets;
use neuroapex::rng::FastRng;
use neuroapex::track::Track;

#[test]
fn batch_raycast_is_bit_identical_to_single_rays() {
    let mut rng = FastRng::new(7);
    // Un circuit fictif, un circuit réel (courbes serrées, rayons plus longs) et un circuit multi-surfaces.
    for idx in [0usize, 5, 40, 60] {
        let defs = default_presets();
        let track = Track::from_def(defs[idx % defs.len()].clone(), 0);
        let m = track.samples.len();
        for trial in 0..400 {
            let s = track.samples[(trial * 13 + rng.next_usize(m)) % m];
            let nrm = Vec2::new(-s.tangent.y, s.tangent.x);
            let origin = s.pos + nrm * (rng.next_f32() - 0.5) * 2.0 * s.half_width;
            let n = 1 + rng.next_usize(24);
            let max_dist = 60.0 + rng.next_f32() * 200.0;
            let base = rng.next_f32() * std::f32::consts::TAU;
            let dirs: Vec<Vec2> = (0..n).map(|k| { let a = base + k as f32 * 0.37; Vec2::new(a.cos(), a.sin()) }).collect();
            let mut batch = vec![0.0f32; n];
            track.raycast_wall_batch(origin, &dirs, max_dist, &mut batch);
            for (k, d) in dirs.iter().enumerate() {
                let single = track.raycast_wall(origin, *d, max_dist);
                assert_eq!(single.to_bits(), batch[k].to_bits(), "circuit {idx}, essai {trial}, rayon {k}: {single} contre {}", batch[k]);
            }
        }
    }
}

/// Cas limites : origines hors de la grille, dans les murs, rayons sortant de la grille, portées très courtes ou très
/// longues, 8 / 16 / 24 rayons. La voie vectorielle, la voie scalaire entrelacée et le rayon unique donnent les mêmes bits.
#[test]
fn vector_and_scalar_paths_agree_on_edge_cases() {
    let mut rng = FastRng::new(99);
    for idx in [0usize, 7, 36, 50, 69] {
        let defs = default_presets();
        let track = Track::from_def(defs[idx % defs.len()].clone(), 0);
        let span = (track.bounds_max - track.bounds_min).max_element();
        for trial in 0..600 {
            // Origine : dans la piste, dans un mur, autour de la grille, ou très loin.
            let spread = [0.4, 1.0, 1.6, 6.0][trial % 4];
            let origin = track.bounds_min + Vec2::new(rng.next_f32(), rng.next_f32()) * span * spread - Vec2::splat(span * (spread - 1.0).max(0.0) * 0.5);
            let n = [8usize, 16, 24, 9, 17][trial % 5];
            let max_dist = [3.0f32, 40.0, 185.0, 600.0][(trial / 5) % 4];
            let dirs: Vec<Vec2> = (0..n).map(|_| { let a = rng.next_f32() * std::f32::consts::TAU; Vec2::new(a.cos(), a.sin()) }).collect();
            let (mut v, mut sc) = (vec![0.0f32; n], vec![0.0f32; n]);
            track.raycast_wall_batch(origin, &dirs, max_dist, &mut v);
            track.raycast_wall_batch_scalar(origin, &dirs, max_dist, &mut sc);
            for k in 0..n {
                let single = track.raycast_wall(origin, dirs[k], max_dist);
                assert_eq!(single.to_bits(), v[k].to_bits(), "vectoriel : circuit {idx}, essai {trial}, rayon {k}");
                assert_eq!(single.to_bits(), sc[k].to_bits(), "scalaire : circuit {idx}, essai {trial}, rayon {k}");
            }
        }
    }
}
