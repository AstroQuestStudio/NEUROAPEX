//! Croisements à deux niveaux (pont) : un huit synthétique dont une branche passe au-dessus de l'autre.
//! - la piste se compile sans conflit ni auto-intersection (sans les niveaux, elle serait refusée) ;
//! - chaque niveau ne voit que les murs de SON niveau (champ de distance et rayons) ;
//! - une voiture qui suit la ligne centrale boucle deux tours avec une progression monotone, sans mourir au croisement ;
//! - les pistes sans croisement n'ont aucun état de pont, et les rayons du niveau 1 sont identiques au bit près entre
//!   le lancer groupé et le rayon unique.
use glam::Vec2;
use neuroapex::lab::{Scenario, run_episode};
use neuroapex::observe::{ObservationSchema, project_local};
use neuroapex::oracle::{OraclePilot, RacingLine};
use neuroapex::presets::default_presets;
use neuroapex::rng::FastRng;
use neuroapex::sim::{TireCompound, VehicleClass};
use neuroapex::track::{ControlPoint, MedalTargets, SurfaceType, Track, TrackCategory, TrackDef};
use std::sync::Arc;

/// Lemniscate de Gerono : x = a sin t, y = b sin t cos t. Le croisement est à l'origine, sous un angle aigu d'environ 74°.
/// Le premier point est la pointe du lobe droit (la grille de départ est loin du croisement). La branche qui passe par
/// l'origine en `t = 0` (indice 3n/4) est le pont si `bridge`, l'autre (indice n/4) est au sol.
fn figure_eight(bridge: bool) -> TrackDef {
    let n = 48usize;
    let (a, b) = (330.0f32, 250.0f32);
    let control_points = (0..n)
        .map(|k| {
            let t = std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * k as f32 / n as f32;
            let on_bridge = bridge && (k as i32 - (3 * n / 4) as i32).abs() <= 3;
            ControlPoint {
                pos: Vec2::new(a * t.sin(), b * t.sin() * t.cos()),
                half_width: 16.0,
                surface: SurfaceType::Asphalt,
                elevation: 0.0,
                level: u8::from(on_bridge),
            }
        })
        .collect();
    TrackDef {
        name: "Huit synthétique".into(),
        country: "Test".into(),
        category: TrackCategory::Custom,
        description: String::new(),
        difficulty: 1,
        real_length_m: 0.0,
        real_record_s: 0.0,
        medals: MedalTargets::default(),
        control_points,
        obstacles: Vec::new(),
    }
}

/// Indice de l'échantillon le plus proche de `pos` parmi ceux du niveau `level`.
fn nearest(track: &Track, pos: Vec2, level: u8) -> usize {
    (0..track.samples.len())
        .filter(|&i| track.samples[i].level == level)
        .min_by(|&i, &j| track.samples[i].pos.distance_squared(pos).total_cmp(&track.samples[j].pos.distance_squared(pos)))
        .expect("échantillon de ce niveau")
}

#[test]
fn figure_eight_compiles_only_because_of_the_bridge() {
    let t = Track::from_def(figure_eight(true), 0);
    assert!(t.has_bridge);
    assert!(!t.has_self_intersection, "le croisement pont/sol n'est pas une auto-intersection");
    assert_eq!(t.clearance.centerline_conflicts, 0);
    assert_eq!(t.clearance.narrowed_samples, 0, "pas de rétrécissement de piste au croisement");
    assert_eq!(t.sdf_up.len(), t.sdf.len());
    assert_eq!(t.sd_grid_up.len(), t.sd_grid.len());
    let bridge = t.samples.iter().filter(|s| s.level == 1).count() as f32 / t.samples.len() as f32;
    assert!((0.05..0.25).contains(&bridge), "part de pont {bridge}");
    // Sans niveaux, le même tracé est le huit refusé par le moteur 2D : croisement + lignes centrales en conflit.
    let flat = Track::from_def(figure_eight(false), 0);
    assert!(!flat.has_bridge);
    assert!(flat.has_self_intersection && flat.clearance.centerline_conflicts > 0);
    assert!(flat.sdf_up.is_empty() && flat.sd_grid_up.is_empty());
}

/// Au croisement les deux routes se recouvrent : la vue sol et la vue pont sont toutes deux « dans la piste ». De part et
/// d'autre, chaque vue ne contient que SA route : un point de la route de sol hors du pont est un mur pour le pont, et
/// inversement.
#[test]
fn each_level_sees_only_its_own_road_at_the_crossing() {
    let t = Track::from_def(figure_eight(true), 0);
    let centre = Vec2::ZERO;
    assert!(t.sample_sd_lvl(0, centre) < -8.0 && t.sample_sd_lvl(1, centre) < -8.0, "le recouvrement est route pour les deux");
    let ig = nearest(&t, centre, 0);
    let ib = nearest(&t, centre, 1);
    let (tg, tb) = (t.samples[ig].tangent, t.samples[ib].tangent);
    let angle = tg.angle_to(tb).abs().to_degrees();
    assert!((50.0..130.0).contains(&angle), "angle de croisement {angle}");
    // Points de la route de sol (puis du pont) à 22 et 26 u de l'axe de l'AUTRE route : au-delà de son bord (16 u), dans le
    // mur de 13 u au moins qui sépare les deux vues. Plus loin, les deux vues se rejoignent (route de l'autre niveau trop
    // éloignée pour qu'une voiture puisse la confondre avec la sienne).
    let (sin_g, sin_b) = (tg.perp_dot(tb).abs(), tg.perp_dot(tb).abs());
    for lateral in [22.0f32, 26.0] {
        for sign in [-1.0f32, 1.0] {
            let pg = t.samples[ig].pos + tg * (lateral / sin_g) * sign;
            assert!(t.sample_sd_lvl(0, pg) < -10.0, "route de sol à {lateral} u de l'axe du pont : {}", t.sample_sd_lvl(0, pg));
            assert!(t.sample_sd_lvl(1, pg) > 0.0, "la vue pont ne doit pas contenir la route de sol à {lateral} u : {}", t.sample_sd_lvl(1, pg));
            let pb = t.samples[ib].pos + tb * (lateral / sin_b) * sign;
            assert!(t.sample_sd_lvl(1, pb) < -10.0, "pont à {lateral} u de l'axe du sol : {}", t.sample_sd_lvl(1, pb));
            assert!(t.sample_sd_lvl(0, pb) > 0.0, "la vue sol ne doit pas contenir le pont à {lateral} u : {}", t.sample_sd_lvl(0, pb));
        }
    }
    // Loin du croisement, la route de l'autre niveau redevient visible dans chaque vue : l'exclusion est locale.
    let far = t.samples[(ig + 30) % t.samples.len()].pos;
    assert!(t.sample_sd_lvl(0, far) < -6.0 && t.sample_sd_lvl(1, far) < -6.0, "vue sol {} / vue pont {}", t.sample_sd_lvl(0, far), t.sample_sd_lvl(1, far));
}

#[test]
fn rays_at_one_level_do_not_see_the_walls_of_the_other() {
    let t = Track::from_def(figure_eight(true), 0);
    let centre = Vec2::ZERO;
    let (ig, ib) = (nearest(&t, centre, 0), nearest(&t, centre, 1));
    let (tg, tb) = (t.samples[ig].tangent, t.samples[ib].tangent);
    let max = 120.0;
    // Du centre, le long du pont : le sol voit le mur latéral de sa route (≈ demi-largeur / sin(angle)), le pont voit loin.
    let ground_view = t.raycast_wall_lvl(0, centre, tb, max) * max;
    let bridge_view = t.raycast_wall_lvl(1, centre, tb, max) * max;
    assert!(ground_view < 30.0, "le sol doit voir le mur de sa route : {ground_view}");
    assert!(bridge_view > 60.0, "le pont ne doit pas voir le mur du sol : {bridge_view}");
    // Le long de la route de sol, c'est l'inverse.
    let ground_view = t.raycast_wall_lvl(0, centre, tg, max) * max;
    let bridge_view = t.raycast_wall_lvl(1, centre, tg, max) * max;
    assert!(ground_view > 60.0, "{ground_view}");
    assert!(bridge_view < 30.0, "{bridge_view}");
    // Le champ « union » (distance exacte à tous les segments) n'a AUCUN mur ici : un point du pont, 6 u au-delà du bord de la
    // route de sol, y est de la route. C'est ce que voyait le moteur sans niveaux, et la raison pour laquelle une voiture
    // pouvait quitter sa route par le côté. La vue sol, elle, y met le mur.
    let q = centre + tb * (22.0 / tg.perp_dot(tb).abs());
    assert!(t.sd_exact(q) < -6.0, "union : {}", t.sd_exact(q));
    assert!(t.sample_sd_lvl(0, q) > 2.0, "vue sol : {}", t.sample_sd_lvl(0, q));
}

/// Une voiture qui suit la ligne centrale boucle deux tours : progression monotone, sans saut d'une branche à l'autre,
/// sans sortie de piste, et elle franchit le croisement aux deux niveaux.
#[test]
fn a_car_following_the_centreline_loops_the_figure_eight() {
    let t = Arc::new(Track::from_def(figure_eight(true), 0));
    let class = VehicleClass::F1Modern;
    let params = class.params();
    let grip = TireCompound::Medium.grip_and_wear().0;
    let pilot = OraclePilot::new(RacingLine::centerline(&t, &params, grip), 0.8);
    let mut frames = Vec::new();
    let r = run_episode(&pilot, &Scenario::new(t.clone(), class, 2), &ObservationSchema::default(), Some((&mut frames, 1)));
    assert!(r.finished && !r.crashed && !r.stalled, "épisode : {r:?}");
    assert_eq!(r.laps, 2);
    let mut worst_jump = 0.0f32;
    for w in frames.windows(2) {
        let d = w[1].progress - w[0].progress;
        worst_jump = worst_jump.max(d.abs());
        assert!(d > -1e-3, "la progression recule : {} -> {}", w[0].progress, w[1].progress);
    }
    // 150 u/s au plus, 60 Hz : 2,5 u par tick sur ~1700 u = 0,0015 de tour. Un saut de branche serait de l'ordre de 0,3.
    assert!(worst_jump < 0.005, "saut de progression {worst_jump}");
    // Elle est passée par le croisement au sol ET sur le pont (deux tours : deux passages sur chaque branche).
    let (mut at_ground, mut at_bridge) = (0, 0);
    let mut last: Option<u8> = None;
    for f in &frames {
        if f.pos.length() < 12.0 {
            let lvl = t.sample_at_progress(f.progress.rem_euclid(1.0)).level;
            if last != Some(lvl) {
                if lvl == 0 { at_ground += 1 } else { at_bridge += 1 }
            }
            last = Some(lvl);
        } else {
            last = None;
        }
    }
    assert!(at_ground >= 2 && at_bridge >= 2, "passages au croisement : sol {at_ground}, pont {at_bridge}");
}

/// La projection locale ne saute jamais sur l'autre branche, même posée pile au croisement.
#[test]
fn local_projection_stays_on_its_own_branch_at_the_crossing() {
    let t = Track::from_def(figure_eight(true), 0);
    let (ig, ib) = (nearest(&t, Vec2::ZERO, 0), nearest(&t, Vec2::ZERO, 1));
    let m = t.samples.len() as i64;
    let near = |a: usize, b: usize| ((a as i64 - b as i64).rem_euclid(m)).min((b as i64 - a as i64).rem_euclid(m));
    for (start, want) in [(ig, 0u8), (ib, 1u8)] {
        let (idx, _, _) = project_local(&t, Vec2::ZERO, start, 12);
        assert!(near(idx, start) <= 12, "saut de {start} à {idx}");
        assert_eq!(t.level_at(idx), want);
    }
}

/// Les rayons du niveau 1 : le lancer groupé et le rayon unique donnent les mêmes bits ; le niveau 0 reste la voie d'origine.
#[test]
fn level_rays_batch_matches_single_rays_bit_for_bit() {
    let t = Track::from_def(figure_eight(true), 0);
    let mut rng = FastRng::new(11);
    let m = t.samples.len();
    for level in [0u8, 1u8] {
        for trial in 0..300 {
            let s = t.samples[(trial * 7 + rng.next_usize(m)) % m];
            let nrm = Vec2::new(-s.tangent.y, s.tangent.x);
            let origin = s.pos + nrm * (rng.next_f32() - 0.5) * 2.0 * s.half_width;
            let n = [9usize, 8, 17, 24, 3][trial % 5];
            let max_dist = 60.0 + rng.next_f32() * 200.0;
            let base = rng.next_f32() * std::f32::consts::TAU;
            let dirs: Vec<Vec2> = (0..n).map(|k| { let a = base + k as f32 * 0.37; Vec2::new(a.cos(), a.sin()) }).collect();
            let mut batch = vec![0.0f32; n];
            t.raycast_wall_batch_lvl(level, origin, &dirs, max_dist, &mut batch);
            for (k, d) in dirs.iter().enumerate() {
                let single = t.raycast_wall_lvl(level, origin, *d, max_dist);
                assert_eq!(single.to_bits(), batch[k].to_bits(), "niveau {level}, essai {trial}, rayon {k}");
            }
        }
    }
}

/// Une piste sans croisement n'a aucun état de pont, et le niveau demandé n'y change rien (repli sur la voie d'origine).
#[test]
fn tracks_without_a_crossing_carry_no_bridge_state() {
    let defs = default_presets();
    for idx in [0usize, 7, 36, 41, 60, defs.len() - 1] {
        let def = defs[idx % defs.len()].clone();
        if def.control_points.iter().any(|c| c.level != 0) {
            continue; // Suzuka : testé ailleurs
        }
        let t = Track::from_def(def, 0);
        assert!(!t.has_bridge && t.sdf_up.is_empty() && t.sd_grid_up.is_empty(), "{}", t.def.name);
        assert!(t.samples.iter().all(|s| s.level == 0));
        let s = t.samples[3];
        let dirs = [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y, Vec2::ONE.normalize(), Vec2::new(1.0, -1.0).normalize(), Vec2::new(-1.0, 1.0).normalize(), Vec2::NEG_ONE.normalize(), Vec2::new(0.3, 0.9).normalize()];
        let (mut a, mut b) = ([0.0f32; 9], [0.0f32; 9]);
        t.raycast_wall_batch(s.pos, &dirs, 185.0, &mut a);
        t.raycast_wall_batch_lvl(1, s.pos, &dirs, 185.0, &mut b);
        assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
        assert_eq!(t.sample_sd_lvl(1, s.pos).to_bits(), t.sample_sd(s.pos).to_bits());
    }
}

/// Le niveau fait l'aller-retour dans la sérialisation (sauvegardes, codes de partage), reste absent pour le sol (formats
/// existants inchangés) et la validation refuse un niveau inconnu.
#[test]
fn level_serialization_is_backward_compatible_and_validated() {
    let def = figure_eight(true);
    def.validate().unwrap();
    let json = serde_json::to_string(&def).unwrap();
    assert!(json.contains("\"level\":1"));
    let back: TrackDef = serde_json::from_str(&json).unwrap();
    assert_eq!(back.control_points.iter().filter(|c| c.level == 1).count(), 7);
    // Un circuit sans pont ne porte pas le champ : octets identiques à ceux d'avant.
    let flat = serde_json::to_string(&figure_eight(false)).unwrap();
    assert!(!flat.contains("level"));
    let old: TrackDef = serde_json::from_str(&flat).unwrap();
    assert!(old.control_points.iter().all(|c| c.level == 0));
    let mut bad = def.clone();
    bad.control_points[0].level = 2;
    assert!(bad.validate().is_err());
}
