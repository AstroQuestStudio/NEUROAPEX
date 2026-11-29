//! Apex Dynamics — modèle véhicule à ellipse de friction, appui aérodynamique et caractère
//! propre à chaque classe (sous-vireuse, survireuse, glisse efficace ou pénalisante).
//!
//! Le modèle reste volontairement petit (un seul corps rigide, deux axes de force) mais il
//! respecte les invariants qui rendent les stratégies de pilotage réelles et exploitables :
//! - la force latérale disponible est bornée : un virage a une vitesse maximale ;
//! - freinage et virage partagent la même adhérence (ellipse) : freiner en tournant coûte ;
//! - l'appui aéro fait croître l'adhérence avec v² : les grandes courbes passent à fond ;
//! - une classe dont l'arrière décroche (Rally) tourne plus vite en glissant, une F1 perd du
//!   temps dès qu'elle glisse.
//!
//! Unités : unités monde (u) et secondes. Pas fixe `FIXED_DT`.

use glam::Vec2;

/// Version de la physique : tout record, cerveau ou benchmark est rattaché à cette version.
pub const PHYSICS_VERSION: u32 = 2;

/// Profil de physique : `ApexDynamics` est la référence, `ArcadeLegacy` reproduit la v4.0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PhysicsProfile {
    #[default]
    ApexDynamics,
    ArcadeLegacy,
}

/// Paramètres d'une classe de véhicule.
#[derive(Clone, Copy, Debug)]
pub struct VehicleParams {
    /// Vitesse de pointe (u/s), plafond dur.
    pub max_speed: f32,
    /// Accélération moteur maximale à basse vitesse (u/s²).
    pub engine_accel: f32,
    /// Décélération de freinage maximale à basse vitesse (u/s²).
    pub brake_decel: f32,
    /// Adhérence latérale mécanique (u/s²) sur asphalte sec, pneus neufs.
    pub mu_lat: f32,
    /// Appui aérodynamique : adhérence additionnelle = `downforce · v²` (u/s² par (u/s)²).
    pub downforce: f32,
    /// Empattement (u) : rayon de virage cinématique = empattement / tan(braquage).
    pub wheelbase: f32,
    /// Braquage maximal (rad).
    pub max_steer: f32,
    /// Vitesse maximale de rotation du volant (unités de commande par seconde).
    pub steer_rate: f32,
    /// Constante de temps de la réponse en lacet (s).
    pub yaw_tau: f32,
    /// Équilibre avant/arrière. L'adhérence avant vaut `adhérence / rear_ratio`.
    /// < 1 : l'avant accroche plus que l'arrière, qui décroche en premier (survireur, dérive) ;
    /// > 1 : l'avant sature en premier (sous-vireur, stable).
    pub rear_ratio: f32,
    /// Rigidité de dérive (1/s) : rapidité avec laquelle les pneus annulent la glisse.
    pub cornering_stiffness: f32,
    /// Couple de lacet induit quand l'arrière glisse (rad/s² par unité de saturation).
    pub oversteer_gain: f32,
    /// Fraction d'adhérence conservée en glissade (0..1).
    pub slide_mu: f32,
    /// Perte de vitesse longitudinale due à la glisse (1/s · |v_lat|).
    pub scrub: f32,
}

impl VehicleParams {
    /// Vitesse maximale théorique en virage de courbure `kappa` (1/u) pour un facteur
    /// d'adhérence `grip`. Base de l'oracle et des capteurs « vitesse cible ».
    #[inline]
    pub fn corner_speed(&self, kappa: f32, grip: f32) -> f32 {
        let k = kappa.abs().max(1e-6);
        let mu = self.mu_lat * grip;
        let aero = self.downforce * grip;
        // v²·k = mu + aero·v²  =>  v² = mu / (k - aero)
        if k <= aero * 1.0001 {
            return self.max_speed;
        }
        (mu / (k - aero)).sqrt().min(self.max_speed)
    }

    /// Adhérence latérale disponible à la vitesse `u`.
    #[inline]
    pub fn lat_capacity(&self, u: f32, grip: f32) -> f32 {
        grip * (self.mu_lat + self.downforce * u * u)
    }

    /// Décélération de freinage disponible à la vitesse `u` (amplifiée par l'appui).
    #[inline]
    pub fn brake_capacity(&self, u: f32, grip: f32) -> f32 {
        let aero_gain = 1.0 + self.downforce * u * u / self.mu_lat.max(1.0);
        grip.max(0.2) * self.brake_decel * aero_gain
    }

    /// Accélération de traînée à la vitesse `u` (identique à la v4 pour la vitesse de pointe).
    #[inline]
    pub fn drag(u: f32, drag_mult: f32) -> f32 {
        (0.0040 * u * u.abs() + 0.18 * u) * drag_mult
    }
}

/// Environnement instantané d'un véhicule (surface, météo, pneus, dégâts, réglages).
#[derive(Clone, Copy, Debug)]
pub struct DriveEnv {
    /// Multiplicateur global d'adhérence (surface × pneus × pluie × dégâts × aéro carrière).
    pub grip: f32,
    /// Multiplicateur d'accélération (surface, aspiration).
    pub accel_mult: f32,
    /// Multiplicateur de traînée (surface, aspiration).
    pub drag_mult: f32,
    /// Multiplicateur de vitesse de pointe (DRS, ERS, aspiration, moteur carrière).
    pub top_mult: f32,
    /// Accélération due à la pente (u/s², négative en montée).
    pub slope_accel: f32,
    /// Le joueur pilote : volant direct (pas de limiteur de vitesse de braquage IA).
    pub is_player: bool,
}

/// État dynamique minimal d'un véhicule.
#[derive(Clone, Copy, Debug, Default)]
pub struct VehicleState {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub yaw_rate: f32,
    /// Position actuelle du volant (-1..1), après limiteur.
    pub steer: f32,
}

/// Grandeurs dérivées d'un pas de physique (télémétrie, capteurs, effets).
#[derive(Clone, Copy, Debug, Default)]
pub struct StepInfo {
    /// Vitesse longitudinale (repère voiture).
    pub u: f32,
    /// Vitesse latérale (repère voiture) : glisse.
    pub v: f32,
    /// Fraction de l'adhérence latérale utilisée (0..1+, > 1 = glissade).
    pub grip_usage: f32,
    /// Vrai si le véhicule glisse (dérive notable ou arrière saturé).
    pub sliding: bool,
    /// Accélération longitudinale transmise par les pneus (u/s²).
    pub a_long: f32,
    /// Force latérale transmise par les pneus (u/s²).
    pub f_lat: f32,
    /// Bornes de l'ellipse utilisées à ce pas (longitudinale, latérale).
    pub cap_x: f32,
    pub cap_y: f32,
}

/// Fait avancer `state` d'un pas `dt` avec les commandes `steer_cmd` et `throttle_cmd`
/// (−1..1 ; throttle < 0 = frein, puis marche arrière à l'arrêt).
#[inline]
pub fn integrate(
    p: &VehicleParams,
    state: &mut VehicleState,
    steer_cmd: f32,
    throttle_cmd: f32,
    env: &DriveEnv,
    dt: f32,
) -> StepInfo {
    let steer_cmd = steer_cmd.clamp(-1.0, 1.0);
    let throttle_cmd = throttle_cmd.clamp(-1.0, 1.0);

    // 1. Volant : limiteur de vitesse de braquage (le joueur au clavier passe aussi par un
    //    limiteur plus rapide pour rester pilotable).
    let rate = if env.is_player { p.steer_rate * 1.6 } else { p.steer_rate };
    let max_d = rate * dt;
    state.steer += (steer_cmd - state.steer).clamp(-max_d, max_d);

    let (sin_a, cos_a) = state.angle.sin_cos();
    let fwd = Vec2::new(cos_a, sin_a);
    let right = Vec2::new(-sin_a, cos_a);
    let u = state.vel.dot(fwd);
    let v = state.vel.dot(right);
    let speed_abs = u.abs();

    // 2. Capacités d'adhérence.
    let grip = env.grip.max(0.05);
    let cap_lat = p.lat_capacity(speed_abs, grip);
    let cap_brake = p.brake_capacity(speed_abs, grip);
    // Motricité : même disque d'adhérence que le virage (appui compris).
    let cap_drive = cap_lat.max(8.0);

    // 3. Demande longitudinale (moteur ou frein), avant partage d'adhérence.
    let a_long_req = if throttle_cmd >= 0.0 {
        throttle_cmd * p.engine_accel * env.accel_mult
    } else if u > 2.0 {
        throttle_cmd * cap_brake
    } else {
        throttle_cmd * 42.0
    };
    let cx = if a_long_req >= 0.0 { cap_drive } else { cap_brake };
    let drive_use = (a_long_req / cx.max(1.0)).clamp(0.0, 1.0);

    // 4. Lacet : cible cinématique bornée par l'adhérence avant. Accélérer décharge l'avant
    //    (sous-virage à la remise des gaz) ; le freinage le charge (pas de pénalité ici).
    let delta = state.steer * p.max_steer;
    let r_kin = u * delta.tan() / p.wheelbase;
    // Équilibre : avant = adhérence / rear_ratio. Une survireuse (rear_ratio < 1) a un avant
    // plus accrocheur que l'arrière : elle peut lacer plus que l'arrière ne tient → dérive.
    let front_cap = cap_lat / p.rear_ratio.max(0.3) * (1.0 - drive_use * drive_use).max(0.1).sqrt();
    let r_front_max = if speed_abs > 1.0 { front_cap / speed_abs } else { f32::INFINITY };
    let r_target = r_kin.clamp(-r_front_max * 1.05, r_front_max * 1.05);
    state.yaw_rate += (r_target - state.yaw_rate) * (dt / p.yaw_tau.max(dt)).min(1.0);

    // 5. Ellipse de friction COMBINÉE : la force longitudinale (moteur/frein) et la force
    //    latérale (dérive) partagent la même adhérence. Hors ellipse, les pneus glissent : les
    //    deux composantes sont ramenées sur le bord et réduites au frottement de glissement.
    //    Aucune combinaison (dérive + gaz) ne peut produire plus de force que l'adhérence.
    let c = p.cornering_stiffness * grip.sqrt();
    let f_lin = -c * v / (1.0 + c * dt);
    let cy = cap_lat.max(1.0);
    let e = ((a_long_req / cx.max(1.0)).powi(2) + (f_lin / cy).powi(2)).sqrt();
    let saturated = e > 1.0;
    let (a_tire, f_lat) = if saturated {
        let k = p.slide_mu / e;
        (a_long_req * k, f_lin * k)
    } else {
        (a_long_req, f_lin)
    };
    if saturated && speed_abs > 6.0 && (f_lin / cy).abs() > 0.6 {
        // L'arrière décroche latéralement : couple de survirage dans le sens de la glisse.
        let excess = (e - 1.0).min(2.0);
        state.yaw_rate += -v.signum() * p.oversteer_gain * excess * dt * u.signum();
    }

    // 6. Longitudinal : force pneu, traînée, pente, frottement de glisse.
    let drag = VehicleParams::drag(u, env.drag_mult);
    let scrub = p.scrub * v.abs() * u.signum();
    let a_x = a_tire - drag + env.slope_accel - scrub;

    // 7. Intégration semi-implicite dans le repère monde : la rotation du vecteur vitesse
    //    provient uniquement de la force latérale (pas de double application du braquage).
    state.vel += (fwd * a_x + right * f_lat) * dt;
    state.angle += state.yaw_rate * dt;

    // Plafond de vitesse de pointe et marche arrière lente.
    let (sin_n, cos_n) = state.angle.sin_cos();
    let fwd_n = Vec2::new(cos_n, sin_n);
    let right_n = Vec2::new(-sin_n, cos_n);
    let mut u_n = state.vel.dot(fwd_n);
    let v_n = state.vel.dot(right_n);
    let top = p.max_speed * env.top_mult;
    if u_n > top {
        u_n = top;
    } else if u_n < -22.0 {
        u_n = -22.0;
    }
    state.vel = fwd_n * u_n + right_n * v_n;
    state.pos += state.vel * dt;

    StepInfo {
        u: u_n,
        v: v_n,
        grip_usage: e,
        // Glisse LATÉRALE (dérive) : le patinage longitudinal n'est pas compté comme glisse.
        sliding: (saturated && (f_lin / cy).abs() > 0.6) || v_n.abs() > 9.0,
        a_long: a_tire,
        f_lat,
        cap_x: cx.max(1.0),
        cap_y: cy,
    }
}
