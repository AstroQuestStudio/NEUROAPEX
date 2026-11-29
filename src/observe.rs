//! Contrat d'observation versionné : ce que voit le cerveau, dans quel ordre, avec quelles
//! normalisations. UNE seule fonction `observe` est utilisée par l'entraînement en jeu, le
//! labo headless, l'imitation, l'inspecteur et le replay : un cerveau ne peut plus recevoir une
//! entrée différente selon le chemin de code.
//!
//! Deux cerveaux de même taille d'entrée mais de schémas différents ne sont PAS compatibles :
//! le schéma est porté par l'artefact (`BrainArtifact`) et vérifié au chargement.

use crate::dynamics::VehicleParams;
use crate::track::Track;
use glam::Vec2;

/// Nombre maximal d'entrées (tampon de pile).
pub const MAX_OBS: usize = 40;

/// Identifiant du schéma courant. Toute modification d'ordre, de normalisation ou de capteur
/// impose un nouvel identifiant.
pub const OBS_SCHEMA_V2: &str = "apex-obs-v2";
/// Ancien schéma v4.0 (rayons + 7 entrées) : identifiable mais non exécuté par le moteur v2.
pub const OBS_SCHEMA_LEGACY_V4: &str = "legacy-v4-rays+7";

/// Facteurs d'anticipation : fenêtres de lecture de la piste exprimées en multiples de la
/// distance de freinage courante (un pilote regarde plus loin quand il va plus vite).
pub const LOOKAHEAD_FACTORS: [f32; 4] = [0.35, 0.8, 1.4, 2.2];

/// Schéma d'observation : géométrie des rayons et liste des entrées dérivées.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObservationSchema {
    pub num_rays: usize,
    pub fov_deg: f32,
    pub max_dist: f32,
}

impl Default for ObservationSchema {
    fn default() -> Self {
        Self { num_rays: 9, fov_deg: 180.0, max_dist: 185.0 }
    }
}

/// Entrées non-LiDAR, dans l'ordre.
pub const DERIVED_LABELS: [&str; 15] = [
    "SPD", "SLIDE", "YAW", "HDG_S", "HDG_C", "OFFSET", "GRIP", "CURV1", "CURV2", "CURV3", "CURV4",
    "BRAKE", "GRIP+", "STEER", "THR",
];

impl ObservationSchema {
    pub const DERIVED: usize = DERIVED_LABELS.len();

    #[inline]
    pub fn input_len(&self) -> usize {
        self.num_rays + Self::DERIVED
    }

    /// Identifiant complet incluant la géométrie des rayons.
    pub fn id(&self) -> String {
        format!(
            "{OBS_SCHEMA_V2}:r{}:f{:.0}:d{:.0}",
            self.num_rays, self.fov_deg, self.max_dist
        )
    }

    /// Étiquette lisible de l'entrée `i` (inspecteur).
    pub fn label(&self, i: usize) -> String {
        if i < self.num_rays {
            format!("RAY{i}")
        } else {
            DERIVED_LABELS
                .get(i - self.num_rays)
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("IN{i}"))
        }
    }

    /// Directions des rayons dans le repère voiture (cos, sin), précalculées.
    pub fn ray_dirs(&self) -> ([f32; 24], [f32; 24]) {
        let n = self.num_rays.min(24);
        let fov = self.fov_deg.to_radians();
        let mut c = [1.0f32; 24];
        let mut s = [0.0f32; 24];
        for i in 0..n {
            let a = if n <= 1 { 0.0 } else { -fov * 0.5 + fov * (i as f32 / (n - 1) as f32) };
            c[i] = a.cos();
            s[i] = a.sin();
        }
        (c, s)
    }
}

/// Entrée de la fonction d'observation : tout ce que le pilote peut savoir à cet instant.
#[derive(Clone, Copy, Debug)]
pub struct ObsInput {
    pub pos: Vec2,
    pub angle: f32,
    pub vel: Vec2,
    pub yaw_rate: f32,
    /// Abscisse normalisée courante sur la piste (projection continue).
    pub progress: f32,
    /// Adhérence effective actuelle (surface × météo × pneus), celle que la physique applique.
    pub grip: f32,
    /// Multiplicateur d'adhérence hors surface (météo × pneus × dégâts) pour estimer l'avant.
    pub grip_env: f32,
    pub last_steer: f32,
    pub last_throttle: f32,
    /// Niveau de la voiture (0 sol, 1 pont) : les rayons lisent le champ de distance de SON niveau, un pont ne voit
    /// pas les murs de la route qui passe dessous (et inversement). Toujours 0 sur une piste sans croisement.
    pub level: u8,
}

/// Remplit `out[..schema.input_len()]` et renvoie la longueur écrite.
#[inline]
pub fn observe(
    schema: &ObservationSchema,
    rays: &([f32; 24], [f32; 24]),
    track: &Track,
    params: &VehicleParams,
    o: &ObsInput,
    out: &mut [f32; MAX_OBS],
) -> usize {
    let n = schema.num_rays.min(24);
    let (sin_a, cos_a) = o.angle.sin_cos();
    let fwd = Vec2::new(cos_a, sin_a);
    let right = Vec2::new(-sin_a, cos_a);
    let mut dirs = [Vec2::ZERO; 24];
    for (d, (&rc, &rs)) in dirs.iter_mut().zip(rays.0.iter().zip(rays.1.iter())).take(n) {
        *d = Vec2::new(cos_a * rc - sin_a * rs, sin_a * rc + cos_a * rs);
    }
    track.raycast_wall_batch_lvl(o.level, o.pos, &dirs[..n], schema.max_dist, &mut out[..n]);

    let u = o.vel.dot(fwd);
    let v = o.vel.dot(right);
    let here = track.sample_at_progress(o.progress);
    let normal = Vec2::new(-here.tangent.y, here.tangent.x);
    let offset = (o.pos - here.pos).dot(normal) / here.half_width.max(1.0);
    // Erreur de cap complète (sin, cos) : lève l'ambiguïté avant/arrière.
    let hdg_s = fwd.perp_dot(here.tangent);
    let hdg_c = fwd.dot(here.tangent);

    // Distance de freinage courante → fenêtres d'anticipation.
    let u_pos = u.max(0.0);
    let brake = params.brake_capacity(u_pos, o.grip.max(0.2)).max(20.0);
    let brake_dist = u_pos * u_pos / (2.0 * brake) + 8.0;
    let len = track.total_length.max(1.0);
    let mut curv = [0.0f32; 4];
    let mut urgency = -1.0f32;
    let mut prev_d = 0.0f32;
    for (k, f) in LOOKAHEAD_FACTORS.iter().enumerate() {
        let d = brake_dist * f;
        let c = track.peak_curvature(o.progress + prev_d / len, (d - prev_d).max(4.0));
        curv[k] = (c * 10.0).clamp(-1.0, 1.0);
        // Urgence de freinage : décélération nécessaire pour atteindre la vitesse limite du
        // virage à cette distance, rapportée à la capacité de freinage (> 1 : trop tard).
        let v_lim = params.corner_speed(c, o.grip_env.max(0.2));
        if u_pos > v_lim {
            let need = (u_pos * u_pos - v_lim * v_lim) / (2.0 * d.max(1.0));
            urgency = urgency.max(need / brake);
        }
        prev_d = d;
    }
    let ahead = track.sample_at_progress(o.progress + brake_dist / len);
    let grip_ahead = ahead.surface.grip() * o.grip_env;

    let b = n;
    out[b] = (u / 150.0).clamp(-0.5, 1.3);
    out[b + 1] = (v / 30.0).clamp(-1.5, 1.5);
    out[b + 2] = (o.yaw_rate / 3.0).clamp(-1.5, 1.5);
    out[b + 3] = hdg_s;
    out[b + 4] = hdg_c;
    out[b + 5] = offset.clamp(-1.5, 1.5);
    out[b + 6] = o.grip.clamp(0.0, 1.5);
    out[b + 7] = curv[0];
    out[b + 8] = curv[1];
    out[b + 9] = curv[2];
    out[b + 10] = curv[3];
    out[b + 11] = urgency.clamp(-1.0, 2.0);
    out[b + 12] = grip_ahead.clamp(0.0, 1.5);
    out[b + 13] = o.last_steer.clamp(-1.0, 1.0);
    out[b + 14] = o.last_throttle.clamp(-1.0, 1.0);
    b + ObservationSchema::DERIVED
}

/// Projection CONTINUE sur la ligne centrale : recherche locale autour du dernier indice connu
/// (pas de saut entre portions voisines, contrairement au SDF qui renvoie la plus proche).
/// Renvoie (indice d'échantillon, abscisse normalisée interpolée, écart latéral signé).
#[inline]
pub fn project_local(track: &Track, pos: Vec2, last_idx: usize, window: usize) -> (usize, f32, f32) {
    let m = track.samples.len();
    if m == 0 {
        return (0, 0.0, 0.0);
    }
    let mut best = last_idx % m;
    let mut best_d = f32::INFINITY;
    let w = window.min(m / 2);
    for k in 0..=2 * w {
        let i = (last_idx + m + k - w) % m;
        let d = track.samples[i].pos.distance_squared(pos);
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    // Interpolation sur le segment [best, best+1] ou [best-1, best].
    let s = track.samples[best];
    let rel = pos - s.pos;
    let along = rel.dot(s.tangent);
    let spacing = track.total_length / m as f32;
    let t = (best as f32 + along / spacing) / m as f32;
    let normal = Vec2::new(-s.tangent.y, s.tangent.x);
    (best, t.rem_euclid(1.0), rel.dot(normal))
}

/// Projection globale (initialisation) : échantillon le plus proche sur toute la piste.
pub fn project_global(track: &Track, pos: Vec2) -> usize {
    let mut best = 0;
    let mut best_d = f32::INFINITY;
    for (i, s) in track.samples.iter().enumerate() {
        let d = s.pos.distance_squared(pos);
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best
}
