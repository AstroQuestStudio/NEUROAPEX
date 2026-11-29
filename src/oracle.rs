//! Apex Oracle — pilote analytique de référence, local et déterministe.
//!
//! 1. Trajectoire : ligne centrale (V1) ou ligne à courbure minimale dans le ruban (V2).
//! 2. Profil de vitesse : limite latérale `v = sqrt(mu / (|κ| − aero))`, passes arrière
//!    (freinage) et avant (accélération) jusqu'à convergence sur la boucle fermée.
//! 3. Contrôle : pure pursuit à anticipation proportionnelle à la vitesse + régulation de
//!    vitesse, avec les MÊMES saturations et la MÊME physique que les IA.
//!
//! L'oracle utilise la carte complète (privilège) : c'est une référence de performance et un
//! professeur, pas un concurrent à perception égale.

use crate::dynamics::VehicleParams;
use crate::lab::{Policy, PolicyCtx};
use crate::track::Track;
use glam::Vec2;

/// Trajectoire de référence échantillonnée comme la piste (mêmes indices).
#[derive(Clone, Debug)]
pub struct RacingLine {
    pub points: Vec<Vec2>,
    /// Décalage latéral par rapport à la ligne centrale (u, positif = normale gauche).
    pub offset: Vec<f32>,
    pub curvature: Vec<f32>,
    /// Abscisse cumulée le long de la trajectoire (u).
    pub s: Vec<f32>,
    pub length: f32,
    /// Vitesse cible (u/s).
    pub speed: Vec<f32>,
    /// Adhérence de surface par point (glace, pluie, gravier…).
    pub surface_grip: Vec<f32>,
    /// Temps estimé par le profil (s), départ lancé.
    pub est_lap_s: f32,
}

fn curvatures(pts: &[Vec2], k: usize) -> Vec<f32> {
    let m = pts.len();
    (0..m)
        .map(|i| {
            let a = pts[(i + m - k) % m];
            let b = pts[i];
            let c = pts[(i + k) % m];
            // Courbure du cercle circonscrit (signée).
            let ab = b - a;
            let bc = c - b;
            let ca = a - c;
            let cross = ab.perp_dot(bc);
            let denom = ab.length() * bc.length() * ca.length();
            if denom < 1e-6 { 0.0 } else { 2.0 * cross / denom }
        })
        .collect()
}

impl RacingLine {
    /// Construit une trajectoire à partir des décalages latéraux, puis son profil de vitesse.
    pub fn from_offsets(track: &Track, offset: Vec<f32>, params: &VehicleParams, grip: f32) -> Self {
        let m = track.samples.len();
        let points: Vec<Vec2> = (0..m)
            .map(|i| {
                let s = &track.samples[i];
                s.pos + Vec2::new(-s.tangent.y, s.tangent.x) * offset[i]
            })
            .collect();
        let k = ((6.0 / (track.total_length / m as f32)).round() as usize).max(1);
        let curvature = curvatures(&points, k);
        let mut s = vec![0.0f32; m];
        for i in 1..m {
            s[i] = s[i - 1] + points[i].distance(points[i - 1]);
        }
        let length = s[m - 1] + points[m - 1].distance(points[0]);
        let surface_grip = track.samples.iter().map(|x| x.surface.grip()).collect();
        let mut line = Self { points, offset, curvature, s, length, speed: vec![0.0; m], surface_grip, est_lap_s: 0.0 };
        line.speed_profile(params, grip);
        line
    }

    /// Profil de vitesse (passes avant/arrière sur boucle fermée, ellipse de friction).
    pub fn speed_profile(&mut self, p: &VehicleParams, grip: f32) {
        let m = self.points.len();
        let g = |i: usize| grip * self.surface_grip[i];
        let mut v: Vec<f32> = (0..m).map(|i| p.corner_speed(self.curvature[i], g(i))).collect();
        let ds = |i: usize| self.points[(i + 1) % m].distance(self.points[i]).max(0.01);
        for _ in 0..3 {
            // Arrière : freinage disponible = ellipse moins l'effort latéral au point.
            for k in (0..2 * m).rev() {
                let i = k % m;
                let n = (i + 1) % m;
                let vn = v[n];
                let lat = vn * vn * self.curvature[n].abs();
                let cap_lat = p.lat_capacity(vn, g(n)).max(1.0);
                let frac = (1.0 - (lat / cap_lat).powi(2)).max(0.05).sqrt();
                let brake = p.brake_capacity(vn, g(n)) * frac;
                v[i] = v[i].min((vn * vn + 2.0 * brake * ds(i)).sqrt());
            }
            // Avant : accélération moteur − traînée, bornée par la motricité et l'ellipse.
            for k in 0..2 * m {
                let i = k % m;
                let pr = (i + m - 1) % m;
                let vp = v[pr];
                let lat = vp * vp * self.curvature[pr].abs();
                let cap_lat = p.lat_capacity(vp, g(pr)).max(1.0);
                let frac = (1.0 - (lat / cap_lat).powi(2)).max(0.05).sqrt();
                let drive = p.engine_accel.min(p.lat_capacity(vp, g(pr))) * frac;
                let acc = (drive - VehicleParams::drag(vp, 1.0)).max(0.0);
                v[i] = v[i].min((vp * vp + 2.0 * acc * ds(pr)).sqrt());
            }
        }
        let mut t = 0.0f32;
        for i in 0..m {
            let n = (i + 1) % m;
            let vm = 0.5 * (v[i] + v[n]);
            t += ds(i) / vm.max(1.0);
        }
        self.speed = v;
        self.est_lap_s = t;
    }

    /// Ligne centrale (Oracle V1).
    pub fn centerline(track: &Track, params: &VehicleParams, grip: f32) -> Self {
        Self::from_offsets(track, vec![0.0; track.samples.len()], params, grip)
    }

    /// Ligne à courbure minimale (Oracle V2) : relaxation itérative des décalages latéraux
    /// vers le milieu de leurs voisins (réduit la courbure), bornée par le ruban moins une
    /// marge de sécurité. Ce n'est PAS un optimum global du temps au tour.
    pub fn min_curvature(track: &Track, params: &VehicleParams, grip: f32, margin: f32, iters: usize) -> Self {
        let m = track.samples.len();
        let mut off = vec![0.0f32; m];
        let lim: Vec<f32> = track.samples.iter().map(|s| (s.half_width - margin).max(0.0)).collect();
        let normals: Vec<Vec2> = track.samples.iter().map(|s| Vec2::new(-s.tangent.y, s.tangent.x)).collect();
        let stride = ((10.0 / (track.total_length / m as f32)).round() as usize).max(1);
        for _ in 0..iters {
            let pts: Vec<Vec2> = (0..m).map(|i| track.samples[i].pos + normals[i] * off[i]).collect();
            let mut next = off.clone();
            for i in 0..m {
                let a = pts[(i + m - stride) % m];
                let c = pts[(i + stride) % m];
                let mid = (a + c) * 0.5;
                let target = (mid - track.samples[i].pos).dot(normals[i]);
                next[i] = (off[i] + 0.5 * (target - off[i])).clamp(-lim[i], lim[i]);
            }
            off = next;
        }
        Self::from_offsets(track, off, params, grip)
    }

    /// Indice de trajectoire le plus proche autour de `hint`.
    fn nearest(&self, pos: Vec2, hint: usize) -> usize {
        let m = self.points.len();
        let mut best = hint % m;
        let mut bd = f32::INFINITY;
        for k in 0..=40 {
            let i = (hint + m + k - 20) % m;
            let d = self.points[i].distance_squared(pos);
            if d < bd {
                bd = d;
                best = i;
            }
        }
        best
    }
}

/// Pilote analytique : pure pursuit + régulation sur un profil de vitesse.
pub struct OraclePilot {
    pub line: RacingLine,
    /// Fraction du profil visée (marge de sécurité du contrôleur).
    pub pace: f32,
    pub lookahead_base: f32,
    pub lookahead_gain: f32,
}

impl OraclePilot {
    pub fn new(line: RacingLine, pace: f32) -> Self {
        Self { line, pace, lookahead_base: 7.0, lookahead_gain: 0.22 }
    }
}

impl Policy for OraclePilot {
    fn act(&self, _obs: &[f32], ctx: &PolicyCtx) -> (f32, f32, f32) {
        let st = ctx.state;
        let p = ctx.params;
        let line = &self.line;
        let m = line.points.len();
        let i = line.nearest(st.pos, ctx.tracker.idx);
        let (sin_a, cos_a) = st.angle.sin_cos();
        let fwd = Vec2::new(cos_a, sin_a);
        let u = st.vel.dot(fwd).max(0.0);

        // Point visé à distance d'anticipation le long de la trajectoire.
        let ld = self.lookahead_base + self.lookahead_gain * u;
        let mut j = i;
        let mut acc = 0.0;
        while acc < ld {
            let n = (j + 1) % m;
            acc += line.points[n].distance(line.points[j]);
            j = n;
        }
        let target = line.points[j];
        let to = target - st.pos;
        let alpha = fwd.perp_dot(to).atan2(fwd.dot(to));
        let pursuit = (2.0 * p.wheelbase * alpha.sin() / to.length().max(1.0)).atan();
        // Anticipation : braquage cinématique de la courbure de trajectoire un peu devant
        // (compense le retard du volant et du lacet), mélangé à la poursuite.
        let lead_i = (i + ((u * 0.08) / (line.length / m as f32)).ceil() as usize) % m;
        let ff = (p.wheelbase * line.curvature[lead_i]).atan();
        let delta = 0.55 * pursuit + 0.45 * ff;
        let steer = (delta / p.max_steer).clamp(-1.0, 1.0);

        // Vitesse cible : minimum du profil sur une courte fenêtre devant (latence volant).
        let mut v_ref = f32::INFINITY;
        let lead = ((u * 0.12) / (line.length / m as f32)).ceil() as usize + 1;
        for k in 0..=lead {
            v_ref = v_ref.min(line.speed[(i + k) % m]);
        }
        let v_ref = v_ref * self.pace;
        let err = v_ref - u;
        // Antipatinage / anti-blocage : l'effort longitudinal reste dans la part d'ellipse
        // laissée libre par le virage en cours (sinon les pneus glissent et la poussée chute).
        let cap = p.lat_capacity(u, ctx.grip).max(1.0);
        let lat_use = ((u * st.yaw_rate).abs() / cap).min(0.99);
        let room = (1.0 - lat_use * lat_use).sqrt() * 0.97;
        let thr_max = (cap * room / (p.engine_accel).max(1.0)).clamp(0.05, 1.0);
        let brk_max = room.clamp(0.1, 1.0);
        let throttle = if err >= 0.0 {
            (err * 0.35 + 0.35).clamp(0.0, thr_max)
        } else {
            (err * 0.25).clamp(-brk_max, 0.0)
        };
        (steer, throttle, if throttle > 0.9 { 1.0 } else { 0.0 })
    }
}
