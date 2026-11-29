use glam::Vec2;
use neuroapex::presets::default_presets;
use neuroapex::rng::FastRng;
use neuroapex::track::{
    ControlPoint, MIN_WALL_GAP, MedalTargets, RayHit, SurfaceType, Track, TrackCategory, TrackDef,
};

fn def_from(points: &[(f32, f32)], hw: f32) -> TrackDef {
    TrackDef {
        name: "test".into(),
        country: String::new(),
        category: TrackCategory::Custom,
        description: String::new(),
        difficulty: 1,
        real_length_m: 0.0,
        real_record_s: 0.0,
        medals: MedalTargets::default(),
        control_points: points
            .iter()
            .map(|&(x, y)| ControlPoint {
                pos: Vec2::new(x, y),
                half_width: hw,
                surface: SurfaceType::Asphalt,
                elevation: 0.0,
                level: 0,
            })
            .collect(),
        obstacles: Vec::new(),
    }
}

/// Deux longues lignes droites parallèles à 44 unités d'axe en axe, demi-largeur déclarée 30 :
/// les rubans se recouvrent (60 > 44). Avant v2, le SDF fusionnait les deux portions en une seule
/// route de 104 unités de large. Après correction, un mur sépare les deux portions.
#[test]
fn parallel_sections_never_merge() {
    let pts = [
        (0.0, 0.0),
        (300.0, 0.0),
        (600.0, 0.0),
        (640.0, 5.0),
        (664.0, 22.0),
        (640.0, 39.0),
        (600.0, 44.0),
        (300.0, 44.0),
        (0.0, 44.0),
        (-40.0, 39.0),
        (-64.0, 22.0),
        (-40.0, 5.0),
    ];
    let track = Track::from_def(def_from(&pts, 30.0), 0);
    let c = &track.clearance;
    assert!(c.raw_min_gap < 0.0, "le cas de test doit se recouvrir au départ: {c:?}");
    assert!(c.fixed_min_gap >= MIN_WALL_GAP - 0.5, "écart après correction: {c:?}");
    assert_eq!(c.centerline_conflicts, 0);
    // Le milieu entre les deux droites doit être HORS piste (mur), alors qu'il était sur la piste.
    for x in [150.0, 300.0, 450.0] {
        let mid = Vec2::new(x, 22.0);
        assert!(track.sd_exact(mid) > 0.0, "x={x}: la zone entre les deux portions est roulable");
        assert!(track.sample_sd(mid) > 0.0, "x={x}: le SDF bake fusionne encore");
    }
    // Un rayon tiré de la droite du bas vers celle du haut doit toucher un mur avant 44 unités.
    let hit = track.raycast(Vec2::new(300.0, 0.0), Vec2::Y, 185.0);
    match hit {
        RayHit::Hit(d) => assert!(d < 22.0, "mur trop loin: {d}"),
        RayHit::NoHit => panic!("aucun mur entre deux portions parallèles"),
    }
}

/// Un circuit ordinaire n'est pas modifié par la correction.
#[test]
fn separated_track_keeps_declared_width() {
    let pts: Vec<(f32, f32)> = (0..12)
        .map(|i| {
            let a = i as f32 / 12.0 * std::f32::consts::TAU;
            (a.cos() * 300.0, a.sin() * 200.0)
        })
        .collect();
    let track = Track::from_def(def_from(&pts, 25.0), 0);
    assert_eq!(track.clearance.narrowed_samples, 0);
    for s in &track.samples {
        assert!((s.half_width - 25.0).abs() < 0.5);
    }
}

/// Points de contrôle très irrégulièrement espacés : les échantillons doivent être uniformes en
/// longueur d'arc et `sample_at_progress(t)` doit tomber à `t * longueur` le long du tracé.
#[test]
fn arc_samples_are_uniform_on_uneven_segments() {
    let pts = [
        (0.0, 0.0),
        (80.0, -5.0),
        (700.0, 0.0),
        (760.0, 150.0),
        (700.0, 300.0),
        (360.0, 420.0),
        (0.0, 300.0),
        (-60.0, 150.0),
    ];
    let track = Track::from_def(def_from(&pts, 20.0), 0);
    let m = track.samples.len();
    let expected = track.total_length / m as f32;
    for i in 0..m {
        let d = track.samples[i].pos.distance(track.samples[(i + 1) % m].pos);
        // Corde ≤ arc : un virage serré raccourcit la corde de quelques %.
        assert!(d <= expected * 1.01 && d > expected * 0.85, "pas {i}: {d} vs {expected}");
        assert!((track.samples[i].t - i as f32 / m as f32).abs() < 1e-5);
    }
    // Continuité autour de t = 0.
    let a = track.sample_at_progress(0.9999).pos;
    let b = track.sample_at_progress(0.0).pos;
    assert!(a.distance(b) < expected * 1.5);
    // Lookahead : 72 unités plus loin = 72 unités d'arc (à la corde près sur une droite).
    let s0 = track.sample_at_progress(0.2);
    let s1 = track.sample_at_progress(0.2 + 72.0 / track.total_length);
    let mut arc = 0.0;
    let steps = 200;
    for k in 0..steps {
        let p = track.sample_at_progress(0.2 + 72.0 / track.total_length * k as f32 / steps as f32).pos;
        let q = track.sample_at_progress(0.2 + 72.0 / track.total_length * (k + 1) as f32 / steps as f32).pos;
        arc += p.distance(q);
    }
    assert!((arc - 72.0).abs() < 1.5, "arc mesuré {arc}");
    assert!(s0.pos.distance(s1.pos) <= 72.5);
}

/// Le raycast rapide doit coller à la référence exacte (cible audit : p95 ≤ 1, p99 ≤ 2,
/// aucun faux hit/no-hit franc).
#[test]
fn raycast_matches_geometric_oracle() {
    let presets = default_presets();
    let mut errs = Vec::new();
    let mut false_results = 0;
    for (k, def) in presets.iter().enumerate().step_by(6) {
        let track = Track::from_def(def.clone(), 0);
        let mut rng = FastRng::new(17 + k as u64);
        for _ in 0..150 {
            let s = track.samples[rng.next_usize(track.samples.len())];
            let n = Vec2::new(-s.tangent.y, s.tangent.x);
            let origin = s.pos + n * rng.next_signed() * 0.9 * (s.half_width - 1.0);
            let a = rng.next_f32() * std::f32::consts::TAU;
            let dir = Vec2::new(a.cos(), a.sin());
            let f = track.raycast(origin, dir, 185.0);
            let g = track.raycast_reference(origin, dir, 185.0);
            let (fv, gv) = match (f, g) {
                (RayHit::Hit(x), RayHit::Hit(y)) => (x, y),
                (RayHit::NoHit, RayHit::NoHit) => (185.0, 185.0),
                (RayHit::Hit(x), RayHit::NoHit) => (x, 185.0),
                (RayHit::NoHit, RayHit::Hit(y)) => (185.0, y),
            };
            if matches!((f, g), (RayHit::Hit(_), RayHit::NoHit) | (RayHit::NoHit, RayHit::Hit(_)))
                && (fv - gv).abs() > 3.0
            {
                false_results += 1;
            }
            errs.push((fv - gv).abs());
        }
    }
    errs.sort_by(f32::total_cmp);
    let p95 = errs[errs.len() * 95 / 100];
    let p99 = errs[errs.len() * 99 / 100];
    assert!(p95 <= 1.0, "p95 {p95}");
    assert!(p99 <= 2.0, "p99 {p99}");
    assert_eq!(false_results, 0);
}

/// Toutes les pistes intégrées compilent : longueur finie, pas de conflit de ligne centrale,
/// départ sur la piste.
#[test]
fn all_builtin_tracks_compile_with_geometry_report() {
    for def in default_presets() {
        let name = def.name.clone();
        let track = Track::from_def(def, 0);
        assert!(track.total_length.is_finite() && track.total_length > 500.0, "{name}");
        assert_eq!(track.clearance.centerline_conflicts, 0, "{name}: {:?}", track.clearance);
        assert!(track.clearance.fixed_min_gap >= MIN_WALL_GAP - 0.5, "{name}: {:?}", track.clearance);
        let (p, _) = track.start_pose();
        assert!(track.sd_exact(p) < -5.0, "{name}: départ hors piste");
    }
}
