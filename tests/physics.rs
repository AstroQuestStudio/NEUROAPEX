use glam::Vec2;
use neuroapex::dynamics::{self, DriveEnv, VehicleState};
use neuroapex::rng::FastRng;
use neuroapex::sim::{FIXED_DT, VehicleClass};

fn env(grip: f32) -> DriveEnv {
    DriveEnv { grip, accel_mult: 1.0, drag_mult: 1.0, top_mult: 1.0, slope_accel: 0.0, is_player: false }
}

/// Invariant central : quelles que soient les commandes (dérive + plein gaz compris), la force
/// transmise par les pneus reste dans l'ellipse d'adhérence.
#[test]
fn tire_force_never_exceeds_friction_ellipse() {
    for class in VehicleClass::ALL {
        let p = class.params();
        let mut rng = FastRng::new(7);
        for grip in [1.0f32, 0.62, 0.24] {
            let mut st = VehicleState { vel: Vec2::new(60.0, 0.0), ..Default::default() };
            for k in 0..6000 {
                let steer = if k % 90 < 45 { 1.0 } else { -1.0 } * rng.next_f32();
                let thr = rng.next_signed();
                let info = dynamics::integrate(&p, &mut st, steer, thr, &env(grip), FIXED_DT);
                let e = (info.a_long / info.cap_x).powi(2) + (info.f_lat / info.cap_y).powi(2);
                assert!(e <= 1.0 + 1e-3, "{class:?} grip {grip}: ellipse {e}");
                assert!(st.vel.is_finite() && st.pos.is_finite());
            }
        }
    }
}

/// Une voiture qui tente de tenir un cercle trop serré pour sa vitesse ne peut pas le tenir :
/// la courbure réelle de sa trajectoire reste bornée par l'adhérence (pas de virage « gratuit »).
#[test]
fn path_curvature_is_grip_limited() {
    for class in VehicleClass::ALL {
        let p = class.params();
        let mut st = VehicleState { vel: Vec2::new(120.0, 0.0), ..Default::default() };
        let mut max_alat = 0.0f32;
        let mut prev_v = st.vel;
        for _ in 0..240 {
            dynamics::integrate(&p, &mut st, 1.0, 1.0, &env(1.0), FIXED_DT);
            let dv = (st.vel - prev_v) / FIXED_DT;
            let dir = prev_v.normalize_or_zero();
            let a_lat = dv.perp_dot(dir).abs();
            let u = prev_v.length();
            let cap = p.lat_capacity(u, 1.0);
            max_alat = max_alat.max(a_lat / cap);
            prev_v = st.vel;
        }
        assert!(max_alat <= 1.02, "{class:?}: accélération latérale {max_alat} × capacité");
    }
}

/// Caractères de classe : à commandes identiques (virage serré à fond), la Rally dérive
/// davantage que la F1.
#[test]
fn rally_slides_more_than_f1() {
    let slide = |class: VehicleClass| {
        let p = class.params();
        let mut st = VehicleState { vel: Vec2::new(70.0, 0.0), ..Default::default() };
        let mut acc = 0.0;
        for _ in 0..180 {
            let info = dynamics::integrate(&p, &mut st, 0.8, 0.6, &env(1.0), FIXED_DT);
            acc += info.v.abs();
        }
        acc / 180.0
    };
    let f1 = slide(VehicleClass::F1Modern);
    let rally = slide(VehicleClass::RallyKart);
    assert!(rally > f1 * 1.3, "rally {rally} vs f1 {f1}");
}

/// Vitesse limite en virage : formule fermée cohérente avec l'appui (plus rapide en grande
/// courbe pour la F1 que pour la Superkart sans appui).
#[test]
fn corner_speed_reflects_downforce() {
    let f1 = VehicleClass::F1Modern.params();
    let kart = VehicleClass::Superkart.params();
    let k_fast = 1.0 / 250.0;
    assert!(f1.corner_speed(k_fast, 1.0) > kart.corner_speed(k_fast, 1.0) * 1.2);
    for c in [1.0 / 20.0, 1.0 / 60.0, 1.0 / 200.0] {
        let v = f1.corner_speed(c, 1.0);
        let need = v * v * c;
        assert!(need <= f1.lat_capacity(v, 1.0) * 1.001 || v >= f1.max_speed - 1e-3);
    }
}
