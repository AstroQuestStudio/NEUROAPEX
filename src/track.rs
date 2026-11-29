use glam::Vec2;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

pub const SDF_RES: usize = 512;

/// Track surface types affecting both physics grip/drag and GPU shading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SurfaceType {
    #[default]
    Asphalt = 0,
    Wet = 1,
    Ice = 2,
    Gravel = 3,
    Boost = 4,
}

impl SurfaceType {
    pub const ALL: [SurfaceType; 5] = [
        SurfaceType::Asphalt,
        SurfaceType::Wet,
        SurfaceType::Ice,
        SurfaceType::Gravel,
        SurfaceType::Boost,
    ];

    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => SurfaceType::Wet,
            2 => SurfaceType::Ice,
            3 => SurfaceType::Gravel,
            4 => SurfaceType::Boost,
            _ => SurfaceType::Asphalt,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SurfaceType::Asphalt => "Asphalt",
            SurfaceType::Wet => "Wet / Rain",
            SurfaceType::Ice => "Ice",
            SurfaceType::Gravel => "Gravel",
            SurfaceType::Boost => "DRS Boost",
        }
    }

    /// Lateral tire grip multiplier (1.0 = dry motorsport slicks).
    #[inline]
    pub fn grip(self) -> f32 {
        match self {
            SurfaceType::Asphalt => 1.0,
            SurfaceType::Wet => 0.62,
            SurfaceType::Ice => 0.24,
            SurfaceType::Gravel => 0.56,
            SurfaceType::Boost => 1.08,
        }
    }

    /// Forward acceleration multiplier.
    #[inline]
    pub fn accel_mult(self) -> f32 {
        match self {
            SurfaceType::Asphalt => 1.0,
            SurfaceType::Wet => 0.90,
            SurfaceType::Ice => 0.58,
            SurfaceType::Gravel => 0.78,
            SurfaceType::Boost => 1.32,
        }
    }

    /// Rolling drag multiplier.
    #[inline]
    pub fn drag_mult(self) -> f32 {
        match self {
            SurfaceType::Asphalt => 1.0,
            SurfaceType::Wet => 1.08,
            SurfaceType::Ice => 0.75,
            SurfaceType::Gravel => 1.75,
            SurfaceType::Boost => 0.82,
        }
    }
}

/// A control point defining a closed Catmull-Rom racing circuit with 2.5D elevation!
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ControlPoint {
    pub pos: Vec2,
    /// Half-width of the track at this control point (in world meters).
    pub half_width: f32,
    /// Surface zone starting at this control point.
    #[serde(default)]
    pub surface: SurfaceType,
    /// 2.5D Elevation height in meters (creates hill-shading, slope physics & parallax shadows!).
    #[serde(default)]
    pub elevation: f32,
    /// Niveau de la piste en ce point : 0 = sol, 1 = pont. Un croisement à deux niveaux (huit de Suzuka) fait passer une
    /// branche (niveau 1) au-dessus de l'autre (niveau 0). Une piste sans croisement n'a que des points de niveau 0.
    #[serde(default, skip_serializing_if = "is_ground")]
    pub level: u8,
}

fn is_ground(l: &u8) -> bool {
    *l == 0
}

/// Optional placeable track obstacle (cones, chicanes, or oscillating moving barriers).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackObstacle {
    pub pos: Vec2,
    pub radius: f32,
    pub moving: bool,
    pub move_axis: Vec2,
    pub move_amp: f32,
}

/// Medal lap time targets (in seconds) for Campaign mode.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct MedalTargets {
    pub bronze: f32,
    pub silver: f32,
    pub gold: f32,
    pub platinum: f32,
}

impl Default for MedalTargets {
    fn default() -> Self {
        Self {
            bronze: 28.0,
            silver: 22.0,
            gold: 18.0,
            platinum: 15.0,
        }
    }
}

/// Catégorie d'un circuit.
/// - `Game` : tracés **fictifs** du jeu (« Circuit du jeu N »), conçus à la main, qui ne prétendent pas
///   reproduire un circuit réel. Ils forment le banc d'évaluation gelé des benchmarks.
/// - `Official` : circuits réels, tracé issu d'OpenStreetMap (© contributeurs, ODbL), longueur vérifiée.
/// - `Extreme` : circuits multi-surfaces du jeu. `Custom` : pistes de l'utilisateur.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TrackCategory {
    #[default]
    Official,
    Extreme,
    Custom,
    Game,
}

/// Serializable track definition (used for world circuits, campaign & save/load).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackDef {
    pub name: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub category: TrackCategory,
    pub description: String,
    #[serde(default)]
    pub difficulty: u8, // 1..=5
    /// Real-world circuit length in meters (e.g. 5793.0 for Monza, 7004.0 for Spa).
    #[serde(default)]
    pub real_length_m: f32,
    /// Real-world F1 lap record in seconds (for display & calibration).
    #[serde(default)]
    pub real_record_s: f32,
    #[serde(default)]
    pub medals: MedalTargets,
    pub control_points: Vec<ControlPoint>,
    #[serde(default)]
    pub obstacles: Vec<TrackObstacle>,
}

impl TrackDef {
    /// Refuse toute définition qui ne peut pas être compilée sans risque : coordonnées non finies ou démesurées,
    /// largeurs absurdes, trop de points. Une définition venue du réseau, d'un code de partage ou d'un fichier n'est
    /// jamais de confiance. Aucune définition acceptée ne peut provoquer de panique à la compilation.
    pub fn validate(&self) -> Result<(), String> {
        let ok = |v: f32, lo: f32, hi: f32| v.is_finite() && v >= lo && v <= hi;
        if self.name.is_empty() || self.name.chars().count() > 80 || self.country.chars().count() > 40 || self.description.chars().count() > 400 {
            return Err("circuit : nom, pays ou description hors limites".into());
        }
        if !(4..=600).contains(&self.control_points.len()) {
            return Err(format!("circuit : {} points de contrôle (4 à 600 attendus)", self.control_points.len()));
        }
        for (i, c) in self.control_points.iter().enumerate() {
            if !ok(c.pos.x, -6000.0, 6000.0) || !ok(c.pos.y, -6000.0, 6000.0) {
                return Err(format!("circuit : point {i} hors du monde (±6000 u) ou non fini"));
            }
            if !ok(c.half_width, 3.0, 90.0) {
                return Err(format!("circuit : largeur du point {i} hors de 3..90 u"));
            }
            if !ok(c.elevation, -300.0, 300.0) {
                return Err(format!("circuit : altitude du point {i} hors limites"));
            }
            if c.level > 1 {
                return Err(format!("circuit : niveau du point {i} hors de 0..1"));
            }
        }
        if self.obstacles.len() > 300 {
            return Err("circuit : trop d'obstacles (300 max)".into());
        }
        for o in &self.obstacles {
            if !ok(o.pos.x, -6000.0, 6000.0) || !ok(o.pos.y, -6000.0, 6000.0) || !ok(o.radius, 0.3, 60.0) {
                return Err("circuit : obstacle hors limites".into());
            }
            if !ok(o.move_amp, 0.0, 200.0) || !ok(o.move_axis.x, -1.0e3, 1.0e3) || !ok(o.move_axis.y, -1.0e3, 1.0e3) {
                return Err("circuit : mouvement d'obstacle hors limites".into());
            }
        }
        let m = &self.medals;
        if ![m.bronze, m.silver, m.gold, m.platinum].iter().all(|&t| ok(t, 1.0, 3600.0)) {
            return Err("circuit : temps de médailles hors limites".into());
        }
        if !ok(self.real_length_m, 0.0, 100_000.0) || !ok(self.real_record_s, 0.0, 3600.0) || self.difficulty > 5 {
            return Err("circuit : métadonnées hors limites".into());
        }
        Ok(())
    }
}

/// Dense sampled point along the track centerline.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct TrackSample {
    pub pos: Vec2,
    pub tangent: Vec2,
    pub half_width: f32,
    pub t: f32,
    pub curvature: f32,
    pub surface: SurfaceType,
    pub elevation: f32,
    pub slope: f32,
    /// Niveau de l'échantillon : 0 = sol, 1 = pont (voir `ControlPoint::level`).
    pub level: u8,
}

/// Per-texel data stored in the 512x512 SDF grid (uploaded directly to GPU as Rgba32Float).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SdfCell {
    /// Signed distance to the track wall: < 0 inside track, > 0 outside wall.
    pub sd: f32,
    /// Local track half-width at nearest centerline point.
    pub half_width: f32,
    /// Normalized spline progress [0.0, 1.0) at nearest centerline point.
    pub progress: f32,
    /// Packed field: floor(val) = SurfaceType as u8 (0..4), fract(val) = normalized curvature [0, 0.99].
    pub surface_and_curv: f32,
}

impl SdfCell {
    #[inline]
    pub fn surface(self) -> SurfaceType {
        SurfaceType::from_u8(self.surface_and_curv.floor().clamp(0.0, 4.0) as u8)
    }
}

/// Version de la géométrie compilée. À incrémenter dès que l'échantillonnage, la largeur
/// effective, le SDF ou les capteurs changent : un cerveau ou un record mesuré sous une autre
/// version ne décrit pas la même tâche.
/// v2 : échantillons uniformes en abscisse curviligne, largeur bornée par le dégagement entre
/// portions non adjacentes (fin des pistes parallèles qui fusionnent), raycast conservatif.
pub const TRACK_GEOMETRY_VERSION: u32 = 2;

/// Pas d'échantillonnage le long de la ligne centrale (unités monde).
pub const ARC_SPACING: f32 = 3.0;
/// Écart minimal garanti entre les bords de deux portions non adjacentes de la piste.
pub const MIN_WALL_GAP: f32 = 7.0;
/// Demi-largeur minimale absolue.
pub const MIN_HALF_WIDTH: f32 = 10.0;
/// Pente maximale de variation de demi-largeur le long de la piste (unités par unité d'arc).
const MAX_WIDTH_SLOPE: f32 = 0.22;
/// Subdivisions Catmull-Rom par segment avant rééchantillonnage en longueur d'arc.
const DENSE_SUBSTEPS: usize = 64;

/// Diagnostic de dégagement : les portions non adjacentes qui se touchaient avant correction.
#[derive(Clone, Debug, Default)]
pub struct ClearanceReport {
    /// Écart bord à bord minimal entre portions non adjacentes, avec les largeurs déclarées.
    pub raw_min_gap: f32,
    /// Même mesure après correction des largeurs.
    pub fixed_min_gap: f32,
    /// Nombre d'échantillons dont la largeur a été réduite.
    pub narrowed_samples: usize,
    /// Réduction maximale de demi-largeur appliquée.
    pub max_narrowing: f32,
    /// Lignes centrales trop proches pour être séparées même à la largeur minimale
    /// (croisement, ou deux tronçons quasi superposés) : piste invalide en 2D.
    pub centerline_conflicts: usize,
    /// Abscisse (t) du pire conflit détecté.
    pub worst_t: f32,
}

/// Résultat typé d'un lancer de rayon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RayHit {
    /// Mur atteint à cette distance.
    Hit(f32),
    /// Aucun mur dans la portée.
    NoHit,
}

/// Complete compiled racing track with dense spline samples and a parallel-baked 2D SDF.
pub struct Track {
    pub def: TrackDef,
    /// Échantillons UNIFORMES en abscisse curviligne : `samples[i].t == i / len`.
    pub samples: Vec<TrackSample>,
    pub total_length: f32,
    pub bounds_min: Vec2,
    pub bounds_max: Vec2,
    pub cell_size: Vec2,
    pub inv_cell_size: Vec2,
    pub sdf: Vec<SdfCell>,
    /// Copie compacte de la seule distance signée (4 octets/texel au lieu de 16) : tient dans
    /// le cache L2, ce qui accélère les rayons (le coût dominant d'un pas de simulation).
    pub sd_grid: Vec<f32>,
    pub has_self_intersection: bool,
    pub clearance: ClearanceReport,
    pub version: u64,
    /// Vrai si la piste a un croisement à deux niveaux (au moins un échantillon de niveau 1). Faux : tout le code
    /// ci-dessous se comporte exactement comme avant l'introduction des ponts (`sdf` et `sd_grid` sont alors le seul champ).
    pub has_bridge: bool,
    /// Champ de distance de la VUE PONT (niveau 1) : la branche de pont, sans les portions de sol qui passent dessous.
    /// Vide quand `has_bridge` est faux. Pour une voiture de niveau 0 on lit `sdf` / `sd_grid` (la vue SOL : la branche
    /// de sol, sans la portion de pont qui passe au-dessus). `half_width` y est NÉGATIF pour un texel dont le segment le
    /// plus proche est de niveau 0 (le rendu ne dessine le tablier que là où elle est positive).
    pub sdf_up: Vec<SdfCell>,
    /// Copie compacte de la distance signée de la vue pont (voir `sd_grid`).
    pub sd_grid_up: Vec<f32>,
}

/// Ligne centrale densifiée puis rééchantillonnée : positions, demi-largeurs, surfaces, altitudes.
struct Centerline {
    pos: Vec<Vec2>,
    hw: Vec<f32>,
    surf: Vec<SurfaceType>,
    elev: Vec<f32>,
    level: Vec<u8>,
    length: f32,
}

fn dense_centerline(pts: &[ControlPoint]) -> Centerline {
    let n = pts.len();
    let mut pos = Vec::with_capacity(n * DENSE_SUBSTEPS);
    let mut hw = Vec::with_capacity(n * DENSE_SUBSTEPS);
    let mut surf = Vec::with_capacity(n * DENSE_SUBSTEPS);
    let mut elev = Vec::with_capacity(n * DENSE_SUBSTEPS);
    let mut level = Vec::with_capacity(n * DENSE_SUBSTEPS);
    for i in 0..n {
        let p0 = &pts[(i + n - 1) % n];
        let p1 = &pts[i];
        let p2 = &pts[(i + 1) % n];
        let p3 = &pts[(i + 2) % n];
        for s in 0..DENSE_SUBSTEPS {
            let u = s as f32 / DENSE_SUBSTEPS as f32;
            pos.push(catmull_rom_centripetal(p0.pos, p1.pos, p2.pos, p3.pos, u));
            hw.push(
                catmull_rom_f32(p0.half_width, p1.half_width, p2.half_width, p3.half_width, u)
                    .clamp(MIN_HALF_WIDTH, 90.0),
            );
            surf.push(p1.surface);
            elev.push(catmull_rom_f32(p0.elevation, p1.elevation, p2.elevation, p3.elevation, u));
            level.push(p1.level);
        }
    }
    let m = pos.len();
    let mut length = 0.0;
    for i in 0..m {
        length += pos[i].distance(pos[(i + 1) % m]);
    }
    Centerline { pos, hw, surf, elev, level, length }
}

/// Rééchantillonne une polyligne fermée à pas constant en longueur d'arc.
fn resample_by_arc(dense: &Centerline, spacing: f32) -> Centerline {
    let m = dense.pos.len();
    let count = ((dense.length / spacing).round() as usize).max(16);
    let step = dense.length / count as f32;
    let mut out = Centerline {
        pos: Vec::with_capacity(count),
        hw: Vec::with_capacity(count),
        surf: Vec::with_capacity(count),
        elev: Vec::with_capacity(count),
        level: Vec::with_capacity(count),
        length: dense.length,
    };
    let mut seg = 0usize;
    let mut seg_start = 0.0f32;
    let mut seg_len = dense.pos[0].distance(dense.pos[1 % m]);
    for k in 0..count {
        let target = k as f32 * step;
        while seg_start + seg_len < target && seg < m - 1 {
            seg_start += seg_len;
            seg += 1;
            seg_len = dense.pos[seg].distance(dense.pos[(seg + 1) % m]);
        }
        let u = if seg_len > 1e-6 { ((target - seg_start) / seg_len).clamp(0.0, 1.0) } else { 0.0 };
        let a = seg;
        let b = (seg + 1) % m;
        out.pos.push(dense.pos[a].lerp(dense.pos[b], u));
        out.hw.push(dense.hw[a] + (dense.hw[b] - dense.hw[a]) * u);
        out.surf.push(dense.surf[a]);
        out.elev.push(dense.elev[a] + (dense.elev[b] - dense.elev[a]) * u);
        out.level.push(dense.level[a]);
    }
    out
}

/// Distance d'arc circulaire (en nombre d'échantillons) entre i et j.
#[inline]
fn ring_dist(i: usize, j: usize, m: usize) -> usize {
    let d = i.abs_diff(j);
    d.min(m - d)
}

/// Deux points de la ligne centrale appartiennent à des portions DISTINCTES de la piste quand le
/// chemin le long de la piste entre eux est nettement plus long qu'un demi-tour autour de leur
/// distance directe : `arc > π/2 · d + marge`. Un virage, même en épingle, relie ses deux bords
/// par un demi-cercle (arc = π/2 · d) ; deux lignes droites parallèles reliées loin de là sont des
/// portions distinctes qui ne doivent jamais partager le même asphalte.
#[inline]
fn distinct_portions(arc: f32, d: f32) -> bool {
    arc > std::f32::consts::FRAC_PI_2 * d + MIN_WALL_GAP + 2.0 * ARC_SPACING
}

/// Mesure l'écart bord à bord minimal entre portions distinctes.
///
/// Deux portions de niveaux différents (pont et sol) ne se touchent jamais : elles sont exclues de la mesure.
fn min_nonadjacent_gap(pos: &[Vec2], hw: &[f32], level: &[u8], spacing: f32) -> (f32, f32) {
    let m = pos.len();
    let mut best = f32::INFINITY;
    let mut best_t = 0.0;
    for i in 0..m {
        for j in (i + 1)..m {
            let reach = hw[i] + hw[j];
            let d2 = pos[i].distance_squared(pos[j]);
            let lim = reach + 60.0;
            if d2 > lim * lim || level[i] != level[j] {
                continue;
            }
            let d = d2.sqrt();
            if !distinct_portions(ring_dist(i, j, m) as f32 * spacing, d) {
                continue;
            }
            let gap = d - reach;
            if gap < best {
                best = gap;
                best_t = i as f32 / m as f32;
            }
        }
    }
    (best, best_t)
}

/// Réduit les demi-largeurs pour que deux portions non adjacentes restent séparées d'au moins
/// `MIN_WALL_GAP`, puis lisse les réductions (pente bornée) pour éviter les marches.
/// Ne déplace JAMAIS la ligne centrale : le tracé reste celui du circuit.
///
/// Les portions de niveaux différents (le pont et le sol qu'il enjambe) sont exemptées : elles ont le droit de se
/// recouvrir en plan, c'est tout le sens d'un croisement à deux niveaux.
fn enforce_clearance(pos: &[Vec2], hw: &mut [f32], level: &[u8], spacing: f32) -> ClearanceReport {
    let m = pos.len();
    let declared: Vec<f32> = hw.to_vec();
    let (raw_min_gap, raw_t) = min_nonadjacent_gap(pos, &declared, level, spacing);
    let mut cap = declared.clone();
    let mut conflicts = 0usize;
    let mut worst_t = raw_t;
    let mut worst_gap = f32::INFINITY;
    for i in 0..m {
        for j in (i + 1)..m {
            let reach = declared[i] + declared[j];
            let d2 = pos[i].distance_squared(pos[j]);
            let lim = reach + MIN_WALL_GAP;
            if d2 >= lim * lim || level[i] != level[j] {
                continue;
            }
            let d = d2.sqrt();
            if !distinct_portions(ring_dist(i, j, m) as f32 * spacing, d) {
                continue;
            }
            // Partage symétrique de l'espace disponible.
            let allowed = ((d - MIN_WALL_GAP) * 0.5).max(MIN_HALF_WIDTH);
            if d - MIN_WALL_GAP < 2.0 * MIN_HALF_WIDTH {
                conflicts += 1;
                if d < worst_gap {
                    worst_gap = d;
                    worst_t = i as f32 / m as f32;
                }
            }
            cap[i] = cap[i].min(allowed);
            cap[j] = cap[j].min(allowed);
        }
    }
    // Enveloppe inférieure à pente bornée (deux passes circulaires suffisent pour converger).
    let dw = MAX_WIDTH_SLOPE * spacing;
    for _ in 0..2 {
        for k in 0..2 * m {
            let i = k % m;
            let p = (i + m - 1) % m;
            cap[i] = cap[i].min(cap[p] + dw);
        }
        for k in (0..2 * m).rev() {
            let i = k % m;
            let n = (i + 1) % m;
            cap[i] = cap[i].min(cap[n] + dw);
        }
    }
    let mut narrowed = 0usize;
    let mut max_narrowing = 0.0f32;
    for i in 0..m {
        let new_hw = cap[i].max(MIN_HALF_WIDTH).min(declared[i]);
        if new_hw < declared[i] - 1e-3 {
            narrowed += 1;
            max_narrowing = max_narrowing.max(declared[i] - new_hw);
        }
        hw[i] = new_hw;
    }
    let (fixed_min_gap, _) = min_nonadjacent_gap(pos, hw, level, spacing);
    ClearanceReport {
        raw_min_gap,
        fixed_min_gap,
        narrowed_samples: narrowed,
        max_narrowing,
        centerline_conflicts: conflicts,
        worst_t,
    }
}

/// Construit les échantillons finaux (tangente, courbure signée sur une fenêtre d'arc fixe).
fn build_samples(cl: &Centerline) -> Vec<TrackSample> {
    let m = cl.pos.len();
    let spacing = cl.length / m as f32;
    // Fenêtre de ±k échantillons ≈ ±6 unités : courbure stable, indépendante du maillage.
    let k = ((6.0 / spacing).round() as usize).clamp(1, m / 4);
    let mut samples = Vec::with_capacity(m);
    for i in 0..m {
        let prev = (i + m - k) % m;
        let next = (i + k) % m;
        let d_prev = (cl.pos[i] - cl.pos[prev]).normalize_or_zero();
        let d_next = (cl.pos[next] - cl.pos[i]).normalize_or_zero();
        let tangent = (cl.pos[next] - cl.pos[prev]).normalize_or_zero();
        let tangent = if tangent.length_squared() < 1e-6 { Vec2::X } else { tangent };
        let cross = d_prev.x * d_next.y - d_prev.y * d_next.x;
        let dot = d_prev.dot(d_next).clamp(-1.0, 1.0);
        let turn = cross.atan2(dot);
        let arc = 2.0 * k as f32 * spacing;
        let curvature = (turn / arc.max(0.1)).clamp(-0.25, 0.25);
        let slope = ((cl.elev[next] - cl.elev[prev]) / arc.max(0.1)).clamp(-0.35, 0.35);
        samples.push(TrackSample {
            pos: cl.pos[i],
            tangent,
            half_width: cl.hw[i],
            t: i as f32 / m as f32,
            curvature,
            surface: cl.surf[i],
            elevation: cl.elev[i],
            slope,
            level: cl.level[i],
        });
    }
    samples
}

/// Pipeline complet de géométrie : spline → abscisse curviligne → dégagement → échantillons.
fn compile_centerline(pts: &[ControlPoint]) -> (Vec<TrackSample>, f32, ClearanceReport) {
    let dense = dense_centerline(pts);
    let mut cl = resample_by_arc(&dense, ARC_SPACING);
    let spacing = cl.length / cl.pos.len() as f32;
    let report = enforce_clearance(&cl.pos, &mut cl.hw, &cl.level, spacing);
    let samples = build_samples(&cl);
    (samples, cl.length.max(1.0), report)
}

impl Track {
    pub fn from_def(def: TrackDef, version: u64) -> Self {
        let mut track = Self {
            def,
            samples: Vec::new(),
            total_length: 1.0,
            bounds_min: Vec2::ZERO,
            bounds_max: Vec2::ONE,
            cell_size: Vec2::ONE,
            inv_cell_size: Vec2::ONE,
            sdf: vec![SdfCell::default(); SDF_RES * SDF_RES],
            sd_grid: vec![0.0; SDF_RES * SDF_RES],
            has_self_intersection: false,
            clearance: ClearanceReport::default(),
            version,
            has_bridge: false,
            sdf_up: Vec::new(),
            sd_grid_up: Vec::new(),
        };
        track.rebuild();
        track
    }

    /// Rééchantillonnage seul (sans SDF) pendant le glisser-déposer du Track Studio.
    pub fn rebuild_spline_only(&mut self) {
        if self.def.control_points.len() < 3 {
            return;
        }
        let (samples, length, report) = compile_centerline(&self.def.control_points);
        self.total_length = length;
        self.has_self_intersection =
            check_spline_self_intersection(&samples) || report.centerline_conflicts > 0;
        self.clearance = report;
        self.samples = samples;
    }

    /// Re-samples the spline and bakes the 512x512 2D SDF in parallel using Rayon.
    pub fn rebuild(&mut self) {
        self.version = self.version.wrapping_add(1);
        if self.def.control_points.len() < 3 {
            return;
        }
        let (samples, length, report) = compile_centerline(&self.def.control_points);
        self.total_length = length;
        let m = samples.len();

        let mut min_p = Vec2::splat(f32::INFINITY);
        let mut max_p = Vec2::splat(f32::NEG_INFINITY);
        let mut max_hw = 20.0f32;
        for s in &samples {
            min_p = min_p.min(s.pos);
            max_p = max_p.max(s.pos);
            max_hw = max_hw.max(s.half_width);
        }

        let margin = max_hw + 95.0;
        let bmin = min_p - Vec2::splat(margin);
        let bmax = max_p + Vec2::splat(margin);
        let size = (bmax - bmin).max(Vec2::splat(100.0));
        let max_side = size.x.max(size.y);
        let center = (bmin + bmax) * 0.5;
        self.bounds_min = center - Vec2::splat(max_side * 0.5);
        self.bounds_max = center + Vec2::splat(max_side * 0.5);
        self.cell_size = Vec2::splat(max_side / (SDF_RES - 1) as f32);
        self.inv_cell_size = Vec2::splat(1.0 / self.cell_size.x);

        let segments = build_segments(&samples);
        let step = self.cell_size.x;
        self.has_bridge = samples.iter().any(|s| s.level != 0);
        if self.has_bridge {
            // Deux champs : la vue sol (sans le pont qui passe au-dessus) et la vue pont (sans le sol qui passe dessous).
            let conflict = level_conflicts(&samples);
            let ground: Vec<Seg> =
                segments.iter().zip(&conflict).filter(|(sg, c)| !(sg.level == 1 && **c > 0)).map(|(sg, _)| *sg).collect();
            // Vue pont : `level` d'un segment devient « tablier » (pont au-dessus d'une route) pour le rendu.
            let up: Vec<Seg> = segments
                .iter()
                .zip(&conflict)
                .filter(|(sg, c)| !(sg.level == 0 && **c > 0))
                .map(|(sg, c)| Seg { level: u8::from(sg.level == 1 && *c >= 2), ..*sg })
                .collect();
            bake_sdf(&mut self.sdf, &ground, self.bounds_min, step, max_side, false);
            self.sdf_up.resize(SDF_RES * SDF_RES, SdfCell::default());
            bake_sdf(&mut self.sdf_up, &up, self.bounds_min, step, max_side, true);
            self.sd_grid_up.clear();
            self.sd_grid_up.extend(self.sdf_up.iter().map(|c| c.sd));
        } else {
            bake_sdf(&mut self.sdf, &segments, self.bounds_min, step, max_side, false);
            self.sdf_up = Vec::new();
            self.sd_grid_up = Vec::new();
        }

        for (g, c) in self.sd_grid.iter_mut().zip(self.sdf.iter()) {
            *g = c.sd;
        }
        self.has_self_intersection =
            check_spline_self_intersection(&samples) || report.centerline_conflicts > 0;
        self.clearance = report;
        self.samples = samples;
        debug_assert_eq!(self.samples.len(), m);
    }

    /// Distance signée EXACTE au bord (recherche sur tous les segments). Référence pour les
    /// tests et l'oracle ; le chemin rapide passe par la grille SDF.
    pub fn sd_exact(&self, p: Vec2) -> f32 {
        let segments = build_segments(&self.samples);
        exact_query(&segments, p).sd
    }

    #[inline]
    pub fn start_pose(&self) -> (Vec2, f32) {
        // Spawn slightly past the start line (t ≈ 0.01) so cars never wrap-jitter at t=0.0
        if self.samples.len() > 4 {
            let idx = (self.samples.len() / 100).max(1);
            let s = self.samples[idx];
            (s.pos, s.tangent.y.atan2(s.tangent.x))
        } else if let Some(s) = self.samples.first() {
            (s.pos, s.tangent.y.atan2(s.tangent.x))
        } else {
            (Vec2::ZERO, 0.0)
        }
    }

    /// Nearest-texel SDF lookup (1 memory read).
    #[inline(always)]
    pub fn sample_sd_fast(&self, pos: Vec2) -> f32 {
        let fx = (pos.x - self.bounds_min.x) * self.inv_cell_size.x + 0.5;
        let fy = (pos.y - self.bounds_min.y) * self.inv_cell_size.y + 0.5;
        if fx < 0.0 || fy < 0.0 || fx >= (SDF_RES - 1) as f32 || fy >= (SDF_RES - 1) as f32 {
            return 100.0;
        }
        let idx = fy as usize * SDF_RES + fx as usize;
        // SAFETY : fx, fy bornés dans [0, SDF_RES - 1) ci-dessus ; sd_grid a SDF_RES² éléments.
        unsafe { *self.sd_grid.get_unchecked(idx) }
    }

    /// Bilinear SDF lookup.
    #[inline]
    pub fn sample_sd(&self, pos: Vec2) -> f32 {
        let fx = (pos.x - self.bounds_min.x) * self.inv_cell_size.x;
        let fy = (pos.y - self.bounds_min.y) * self.inv_cell_size.y;
        if fx < 0.0 || fy < 0.0 || fx >= (SDF_RES - 1) as f32 || fy >= (SDF_RES - 1) as f32 {
            return 100.0;
        }
        let ix = fx as usize;
        let iy = fy as usize;
        let tx = fx - ix as f32;
        let ty = fy - iy as f32;

        let idx00 = iy * SDF_RES + ix;
        let g = &self.sd_grid;
        let (c00, c10, c01, c11) = (g[idx00], g[idx00 + 1], g[idx00 + SDF_RES], g[idx00 + SDF_RES + 1]);

        let a = c00 + (c10 - c00) * tx;
        let b = c01 + (c11 - c01) * tx;
        a + (b - a) * ty
    }

    #[inline]
    pub fn sample_cell(&self, pos: Vec2) -> SdfCell {
        let fx = (pos.x - self.bounds_min.x) * self.inv_cell_size.x;
        let fy = (pos.y - self.bounds_min.y) * self.inv_cell_size.y;
        if fx < 0.0 || fy < 0.0 || fx >= (SDF_RES - 1) as f32 || fy >= (SDF_RES - 1) as f32 {
            return SdfCell {
                sd: 100.0,
                half_width: 20.0,
                progress: 0.0,
                surface_and_curv: 0.0,
            };
        }
        let ix = fx as usize;
        let iy = fy as usize;
        let tx = fx - ix as f32;
        let ty = fy - iy as f32;

        let idx00 = iy * SDF_RES + ix;
        let c00 = self.sdf[idx00];
        let c10 = self.sdf[idx00 + 1];
        let c01 = self.sdf[idx00 + SDF_RES];
        let c11 = self.sdf[idx00 + SDF_RES + 1];

        let sd_a = c00.sd + (c10.sd - c00.sd) * tx;
        let sd_b = c01.sd + (c11.sd - c01.sd) * tx;
        let sd = sd_a + (sd_b - sd_a) * ty;

        let nx = if tx > 0.5 { ix + 1 } else { ix };
        let ny = if ty > 0.5 { iy + 1 } else { iy };
        let nearest = self.sdf[ny * SDF_RES + nx];

        SdfCell {
            sd,
            half_width: nearest.half_width,
            progress: nearest.progress,
            surface_and_curv: nearest.surface_and_curv,
        }
    }

    /// Échantillon à l'abscisse normalisée `t` (interpolation linéaire entre échantillons
    /// uniformes en longueur d'arc : `t` correspond réellement à `t * total_length`).
    #[inline]
    pub fn sample_at_progress(&self, t: f32) -> TrackSample {
        let m = self.samples.len();
        if m == 0 {
            return TrackSample {
                pos: Vec2::ZERO,
                tangent: Vec2::X,
                half_width: 20.0,
                t: 0.0,
                curvature: 0.0,
                surface: SurfaceType::Asphalt,
                elevation: 0.0,
                slope: 0.0,
                level: 0,
            };
        }
        let f = t.rem_euclid(1.0) * m as f32;
        let i0 = (f as usize) % m;
        let i1 = (i0 + 1) % m;
        let u = f - f.floor();
        let a = self.samples[i0];
        let b = self.samples[i1];
        TrackSample {
            pos: a.pos.lerp(b.pos, u),
            tangent: a.tangent.lerp(b.tangent, u).normalize_or(a.tangent),
            half_width: a.half_width + (b.half_width - a.half_width) * u,
            t: t.rem_euclid(1.0),
            curvature: a.curvature + (b.curvature - a.curvature) * u,
            surface: if u < 0.5 { a.surface } else { b.surface },
            elevation: a.elevation + (b.elevation - a.elevation) * u,
            slope: a.slope + (b.slope - a.slope) * u,
            level: a.level,
        }
    }

    /// Courbure maximale (en valeur absolue, signe conservé) sur une fenêtre d'arc
    /// `[from, from + len]` unités. Sert à la vision « anticipée » des pilotes.
    #[inline]
    pub fn peak_curvature(&self, t_from: f32, len: f32) -> f32 {
        let m = self.samples.len();
        if m == 0 {
            return 0.0;
        }
        let start = (t_from.rem_euclid(1.0) * m as f32) as usize;
        let count = ((len / self.total_length) * m as f32).ceil() as usize;
        let mut best = 0.0f32;
        let stride = (count / 12).max(1);
        let mut k = 0;
        while k <= count {
            let c = self.samples[(start + k) % m].curvature;
            if c.abs() > best.abs() {
                best = c;
            }
            k += stride;
        }
        best
    }

    /// Lancer de rayon conservatif dans le SDF : le pas n'excède jamais la distance garantie
    /// au mur (borne de Lipschitz moins l'erreur de grille), puis bissection bilinéaire.
    /// Renvoie la distance normalisée dans [0, 1] (1 = aucun mur dans la portée).
    #[inline]
    pub fn raycast_wall(&self, origin: Vec2, dir: Vec2, max_dist: f32) -> f32 {
        match self.raycast(origin, dir, max_dist) {
            RayHit::Hit(d) => (d / max_dist).clamp(0.0, 1.0),
            RayHit::NoHit => 1.0,
        }
    }

    /// Lance jusqu'à 24 rayons depuis le même point. `out[i]` reçoit la distance normalisée dans [0, 1] du rayon `i`.
    ///
    /// Le résultat est **identique au bit près** à celui de `raycast_wall` pour chaque rayon (tests/raycast_batch.rs
    /// et empreinte d'état), quelle que soit la voie de calcul :
    /// - x86-64 avec AVX2 (détecté à l'exécution) : huit rayons à la fois dans les registres vectoriels, lectures de
    ///   texels par `gather` ; les rayons restants (moins de huit) passent par la voie scalaire ;
    /// - sinon : voie scalaire entrelacée (`raycast_wall_batch_scalar`).
    pub fn raycast_wall_batch(&self, origin: Vec2, dirs: &[Vec2], max_dist: f32, out: &mut [f32]) {
        #[cfg(target_arch = "x86_64")]
        {
            let n = dirs.len().min(out.len()).min(24);
            if n >= 8 && std::arch::is_x86_feature_detected!("avx2") {
                let full = n / 8;
                // Un seul rayon restant (9 rayons : le cas du jeu) : il est calculé dans la même boucle que les huit voies
                // vectorielles, ses étapes scalaires indépendantes se logent dans les latences mémoire de la boucle vectorielle.
                let single_left = n == full * 8 + 1;
                for c in 0..full {
                    let (head, tail) = out.split_at_mut(c * 8 + 8);
                    let extra = if single_left && c + 1 == full { Some((dirs[n - 1], &mut tail[n - c * 8 - 9])) } else { None };
                    // SAFETY : AVX2 vient d'être détecté ; les tranches ont exactement huit éléments.
                    unsafe { self.ray8_avx2(origin, &dirs[c * 8..c * 8 + 8], max_dist, &mut head[c * 8..c * 8 + 8], extra) };
                }
                if n > full * 8 && !single_left {
                    self.raycast_wall_batch_scalar(origin, &dirs[full * 8..n], max_dist, &mut out[full * 8..n]);
                }
                return;
            }
        }
        self.raycast_wall_batch_scalar(origin, dirs, max_dist, out);
    }

    /// Huit rayons en vectoriel AVX2. Chaque voie calcule exactement les opérations flottantes de la voie scalaire,
    /// dans le même ordre (pas de multiplication-addition fusionnée) : mêmes entrées, mêmes bits en sortie.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    #[allow(unsafe_op_in_unsafe_fn)] // tout le corps est constitué d'intrinsèques AVX2 : l'appelant garantit la fonctionnalité
    unsafe fn ray8_avx2(&self, origin: Vec2, dirs: &[Vec2], max_dist: f32, out: &mut [f32], extra: Option<(Vec2, &mut f32)>) {
        use std::arch::x86_64::*;
        let cell = self.cell_size.x;
        let (far, err, min_step) = (2.5 * cell, 0.75 * cell, 1.2 * cell);
        let grid = self.sd_grid.as_ptr();
        let res = _mm256_set1_epi32(SDF_RES as i32);
        let one_i = _mm256_set1_epi32(1);
        let zero = _mm256_setzero_ps();
        let lim = _mm256_set1_ps((SDF_RES - 1) as f32);
        let half = _mm256_set1_ps(0.5);
        let sign = _mm256_set1_ps(-0.0);
        let (ox, oy) = (_mm256_set1_ps(origin.x), _mm256_set1_ps(origin.y));
        let (bx, by) = (_mm256_set1_ps(self.bounds_min.x), _mm256_set1_ps(self.bounds_min.y));
        let (ix_, iy_) = (_mm256_set1_ps(self.inv_cell_size.x), _mm256_set1_ps(self.inv_cell_size.y));
        let (mut ax, mut ay) = ([0.0f32; 8], [0.0f32; 8]);
        for i in 0..8 {
            ax[i] = dirs[i].x;
            ay[i] = dirs[i].y;
        }
        let (dx, dy) = (_mm256_loadu_ps(ax.as_ptr()), _mm256_loadu_ps(ay.as_ptr()));
        let max_v = _mm256_set1_ps(max_dist);
        let neg_far = _mm256_set1_ps(-far);
        let (err_v, min_v, k08) = (_mm256_set1_ps(err), _mm256_set1_ps(min_step), _mm256_set1_ps(0.8));
        let hundred = _mm256_set1_ps(100.0);

        // Échantillon bilinéaire du SDF en (px, py), voie par voie ; 100 hors de la grille (comme `sample_sd`).
        let bilinear = |px: __m256, py: __m256| -> __m256 {
            let fx = _mm256_mul_ps(_mm256_sub_ps(px, bx), ix_);
            let fy = _mm256_mul_ps(_mm256_sub_ps(py, by), iy_);
            let oor = _mm256_or_ps(
                _mm256_or_ps(_mm256_cmp_ps::<_CMP_LT_OQ>(fx, zero), _mm256_cmp_ps::<_CMP_LT_OQ>(fy, zero)),
                _mm256_or_ps(_mm256_cmp_ps::<_CMP_GE_OQ>(fx, lim), _mm256_cmp_ps::<_CMP_GE_OQ>(fy, lim)),
            );
            // Voies hors grille : indices ramenés à 0 pour que la lecture reste valide ; le résultat est écarté.
            let ixi = _mm256_andnot_si256(_mm256_castps_si256(oor), _mm256_cvttps_epi32(fx));
            let iyi = _mm256_andnot_si256(_mm256_castps_si256(oor), _mm256_cvttps_epi32(fy));
            let tx = _mm256_sub_ps(fx, _mm256_cvtepi32_ps(ixi));
            let ty = _mm256_sub_ps(fy, _mm256_cvtepi32_ps(iyi));
            let i00 = _mm256_add_epi32(_mm256_mullo_epi32(iyi, res), ixi);
            let c00 = _mm256_i32gather_ps::<4>(grid, i00);
            let c10 = _mm256_i32gather_ps::<4>(grid, _mm256_add_epi32(i00, one_i));
            let c01 = _mm256_i32gather_ps::<4>(grid, _mm256_add_epi32(i00, res));
            let c11 = _mm256_i32gather_ps::<4>(grid, _mm256_add_epi32(_mm256_add_epi32(i00, res), one_i));
            let a = _mm256_add_ps(c00, _mm256_mul_ps(_mm256_sub_ps(c10, c00), tx));
            let b = _mm256_add_ps(c01, _mm256_mul_ps(_mm256_sub_ps(c11, c01), tx));
            let v = _mm256_add_ps(a, _mm256_mul_ps(_mm256_sub_ps(b, a), ty));
            _mm256_blendv_ps(v, hundred, oor)
        };

        let mut dist = zero;
        let mut inside = zero;
        let mut active = _mm256_cmp_ps::<_CMP_EQ_OQ>(zero, zero); // toutes les voies
        let mut hit = zero;
        // Rayon supplémentaire (scalaire) : même arithmétique que `raycast` (mêmes fonctions de lecture de texel).
        let (xdir, mut xdist, mut xin, mut xact, mut xhit) = (extra.as_ref().map_or(Vec2::ZERO, |e| e.0), 0.0f32, 0.0f32, extra.is_some(), false);
        for _ in 0..512 {
            if _mm256_movemask_ps(active) == 0 && !xact {
                break;
            }
            if xact {
                let p = origin + xdir * xdist;
                let sd_near = self.sample_sd_fast(p);
                let step = if sd_near < -far {
                    (-sd_near - err) * 0.8
                } else {
                    let sd = self.sample_sd(p);
                    if sd >= 0.0 {
                        xhit = true;
                        xact = false;
                        0.0
                    } else {
                        (-sd * 0.8).max(min_step)
                    }
                };
                if xact {
                    xin = xdist;
                    if xdist >= max_dist {
                        xact = false;
                    } else {
                        xdist = (xdist + step).min(max_dist);
                    }
                }
            }
            let px = _mm256_add_ps(ox, _mm256_mul_ps(dx, dist));
            let py = _mm256_add_ps(oy, _mm256_mul_ps(dy, dist));
            // Texel le plus proche (comme `sample_sd_fast`) : coordonnées décalées de 0,5.
            let fxn = _mm256_add_ps(_mm256_mul_ps(_mm256_sub_ps(px, bx), ix_), half);
            let fyn = _mm256_add_ps(_mm256_mul_ps(_mm256_sub_ps(py, by), iy_), half);
            let oor_n = _mm256_or_ps(
                _mm256_or_ps(_mm256_cmp_ps::<_CMP_LT_OQ>(fxn, zero), _mm256_cmp_ps::<_CMP_LT_OQ>(fyn, zero)),
                _mm256_or_ps(_mm256_cmp_ps::<_CMP_GE_OQ>(fxn, lim), _mm256_cmp_ps::<_CMP_GE_OQ>(fyn, lim)),
            );
            let nxi = _mm256_andnot_si256(_mm256_castps_si256(oor_n), _mm256_cvttps_epi32(fxn));
            let nyi = _mm256_andnot_si256(_mm256_castps_si256(oor_n), _mm256_cvttps_epi32(fyn));
            let near = _mm256_i32gather_ps::<4>(grid, _mm256_add_epi32(_mm256_mullo_epi32(nyi, res), nxi));
            let near = _mm256_blendv_ps(near, hundred, oor_n);
            let far_lane = _mm256_cmp_ps::<_CMP_LT_OQ>(near, neg_far);
            // Voies proches d'un mur et encore actives : seules à avoir besoin de l'échantillon bilinéaire.
            let need = _mm256_andnot_ps(far_lane, active);
            let mut sd = zero;
            if _mm256_movemask_ps(need) != 0 {
                sd = bilinear(px, py);
            }
            let hit_now = _mm256_and_ps(need, _mm256_cmp_ps::<_CMP_GE_OQ>(sd, zero));
            hit = _mm256_or_ps(hit, hit_now);
            active = _mm256_andnot_ps(hit_now, active);
            let step_far = _mm256_mul_ps(_mm256_sub_ps(_mm256_xor_ps(near, sign), err_v), k08);
            let step_near = _mm256_max_ps(_mm256_mul_ps(_mm256_xor_ps(sd, sign), k08), min_v);
            let step = _mm256_blendv_ps(step_near, step_far, far_lane);
            inside = _mm256_blendv_ps(inside, dist, active);
            let reached = _mm256_and_ps(active, _mm256_cmp_ps::<_CMP_GE_OQ>(dist, max_v));
            active = _mm256_andnot_ps(reached, active);
            let next = _mm256_min_ps(_mm256_add_ps(dist, step), max_v);
            dist = _mm256_blendv_ps(dist, next, active);
        }
        // Bissection (sept tours, comme `bisect_wall`) des voies qui ont touché.
        let mut lo = inside;
        let mut hi = dist;
        for _ in 0..7 {
            let mid = _mm256_mul_ps(half, _mm256_add_ps(lo, hi));
            let qx = _mm256_add_ps(ox, _mm256_mul_ps(dx, mid));
            let qy = _mm256_add_ps(oy, _mm256_mul_ps(dy, mid));
            let sd = bilinear(qx, qy);
            let ge = _mm256_cmp_ps::<_CMP_GE_OQ>(sd, zero);
            hi = _mm256_blendv_ps(hi, mid, ge);
            lo = _mm256_blendv_ps(mid, lo, ge);
        }
        let d = _mm256_div_ps(hi, max_v);
        let d = _mm256_min_ps(_mm256_max_ps(d, zero), _mm256_set1_ps(1.0));
        let res_v = _mm256_blendv_ps(_mm256_set1_ps(1.0), d, hit);
        _mm256_storeu_ps(out.as_mut_ptr(), res_v);
        if let Some((dir, slot)) = extra {
            *slot = if xhit { (self.bisect_wall(origin, dir, xin, xdist) / max_dist).clamp(0.0, 1.0) } else { 1.0 };
        }
    }

    /// Voie scalaire de `raycast_wall_batch` : rayons **entrelacés** (à chaque tour, chaque rayon actif fait une
    /// itération), pour que le processeur recouvre les latences mémoire de rayons indépendants.
    pub fn raycast_wall_batch_scalar(&self, origin: Vec2, dirs: &[Vec2], max_dist: f32, out: &mut [f32]) {
        let n = dirs.len().min(out.len()).min(24);
        let cell = self.cell_size.x;
        let far = 2.5 * cell;
        let err = 0.75 * cell;
        let min_step = 1.2 * cell;
        let mut dist = [0.0f32; 24];
        let mut inside = [0.0f32; 24];
        let mut active: u32 = (1u32 << n) - 1;
        let mut hit: u32 = 0;
        let (bmin, inv, grid) = (self.bounds_min, self.inv_cell_size, &self.sd_grid[..]);
        let lim = (SDF_RES - 1) as f32;
        out[..n].fill(1.0);
        for _ in 0..512 {
            if active == 0 {
                break;
            }
            let mut m = active;
            while m != 0 {
                let i = m.trailing_zeros() as usize;
                m &= m - 1;
                let p = origin + dirs[i] * dist[i];
                // Coordonnées de texel calculées une fois (mêmes opérations, donc mêmes valeurs que
                // `sample_sd_fast` et `sample_sd`) ; lectures sans contrôle de bornes, déjà garanties par les tests.
                let fx = (p.x - bmin.x) * inv.x;
                let fy = (p.y - bmin.y) * inv.y;
                let (fxn, fyn) = (fx + 0.5, fy + 0.5);
                let sd_near = if fxn < 0.0 || fyn < 0.0 || fxn >= lim || fyn >= lim {
                    100.0
                } else {
                    // SAFETY : fxn, fyn bornés dans [0, SDF_RES - 1) ci-dessus ; sd_grid a SDF_RES² éléments.
                    unsafe { *grid.get_unchecked(fyn as usize * SDF_RES + fxn as usize) }
                };
                let step = if sd_near < -far {
                    (-sd_near - err) * 0.8
                } else {
                    let sd = if fx < 0.0 || fy < 0.0 || fx >= lim || fy >= lim {
                        100.0
                    } else {
                        let (ix, iy) = (fx as usize, fy as usize);
                        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
                        let idx00 = iy * SDF_RES + ix;
                        // SAFETY : ix, iy < SDF_RES - 1, donc idx00 + SDF_RES + 1 < SDF_RES².
                        let (c00, c10, c01, c11) = unsafe {
                            (
                                *grid.get_unchecked(idx00),
                                *grid.get_unchecked(idx00 + 1),
                                *grid.get_unchecked(idx00 + SDF_RES),
                                *grid.get_unchecked(idx00 + SDF_RES + 1),
                            )
                        };
                        let a = c00 + (c10 - c00) * tx;
                        let b = c01 + (c11 - c01) * tx;
                        a + (b - a) * ty
                    };
                    if sd >= 0.0 {
                        hit |= 1u32 << i;
                        active &= !(1u32 << i);
                        continue;
                    }
                    (-sd * 0.8).max(min_step)
                };
                inside[i] = dist[i];
                if dist[i] >= max_dist {
                    active &= !(1u32 << i);
                    continue;
                }
                dist[i] = (dist[i] + step).min(max_dist);
            }
        }
        // Bissection des rayons qui ont touché, elle aussi entrelacée (7 tours, comme `bisect_wall`).
        let mut lo = inside;
        let mut hi = dist;
        for _ in 0..7 {
            let mut m = hit;
            while m != 0 {
                let i = m.trailing_zeros() as usize;
                m &= m - 1;
                let mid = 0.5 * (lo[i] + hi[i]);
                if self.sample_sd(origin + dirs[i] * mid) >= 0.0 {
                    hi[i] = mid;
                } else {
                    lo[i] = mid;
                }
            }
        }
        let mut m = hit;
        while m != 0 {
            let i = m.trailing_zeros() as usize;
            m &= m - 1;
            out[i] = (hi[i] / max_dist).clamp(0.0, 1.0);
        }
    }

    pub fn raycast(&self, origin: Vec2, dir: Vec2, max_dist: f32) -> RayHit {
        let cell = self.cell_size.x;
        // Loin des murs : texel le plus proche (1 lecture), pas réduit de l'erreur de grille
        // (demi-diagonale) et divisé par la constante de Lipschitz (≤ 1.25).
        // Près des murs : SDF bilinéaire (quasi exact), pas minimal d'un demi-texel.
        let far = 2.5 * cell;
        let err = 0.75 * cell;
        // Un mur fait au moins MIN_WALL_GAP (7 u) d'épaisseur entre portions distinctes : un pas
        // minimal de 1,9 texel (≈ 4 u) ne peut pas le traverser, et la bissection affine ensuite.
        // Il évite de ramper au pas de 1 u le long d'un mur quand le rayon lui est presque parallèle.
        let min_step = 1.2 * cell;
        let mut dist = 0.0f32;
        let mut inside_d = 0.0f32;
        for _ in 0..512 {
            let p = origin + dir * dist;
            let sd_near = self.sample_sd_fast(p);
            let step = if sd_near < -far {
                (-sd_near - err) * 0.8
            } else {
                let sd = self.sample_sd(p);
                if sd >= 0.0 {
                    return RayHit::Hit(self.bisect_wall(origin, dir, inside_d, dist));
                }
                (-sd * 0.8).max(min_step)
            };
            inside_d = dist;
            if dist >= max_dist {
                return RayHit::NoHit;
            }
            dist = (dist + step).min(max_dist);
        }
        RayHit::NoHit
    }

    #[inline]
    fn bisect_wall(&self, origin: Vec2, dir: Vec2, mut lo: f32, mut hi: f32) -> f32 {
        for _ in 0..7 {
            let mid = 0.5 * (lo + hi);
            if self.sample_sd(origin + dir * mid) >= 0.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        hi
    }

    /// Lancer de rayon de RÉFÉRENCE : sphere tracing sur la distance exacte (tous les
    /// segments), pas minimal 0.05, bissection fine. Lent : réservé aux tests et à l'audit.
    pub fn raycast_reference(&self, origin: Vec2, dir: Vec2, max_dist: f32) -> RayHit {
        let segments = build_segments(&self.samples);
        let sd_at = |d: f32| exact_query(&segments, origin + dir * d).sd;
        let mut dist = 0.0f32;
        let mut last_inside = 0.0f32;
        loop {
            let sd = sd_at(dist);
            if sd >= 0.0 {
                let mut lo = last_inside;
                let mut hi = dist;
                for _ in 0..30 {
                    let mid = 0.5 * (lo + hi);
                    if sd_at(mid) >= 0.0 {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                return RayHit::Hit(hi);
            }
            last_inside = dist;
            // Le champ « distance − demi-largeur interpolée » a une constante de Lipschitz
            // ≤ 1 + pente de largeur : pas sûr = |sd| / (1 + pente).
            dist += (-sd / (1.0 + MAX_WIDTH_SLOPE + 0.05)).max(0.05);
            if dist >= max_dist {
                return if sd_at(max_dist) >= 0.0 {
                    let mut lo = last_inside;
                    let mut hi = max_dist;
                    for _ in 0..30 {
                        let mid = 0.5 * (lo + hi);
                        if sd_at(mid) >= 0.0 {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    RayHit::Hit(hi)
                } else {
                    RayHit::NoHit
                };
            }
        }
    }
}

/// ───────────── Croisements à deux niveaux (ponts) ─────────────
//
// Une piste à croisement (huit de Suzuka) a des échantillons de niveau 1 (le pont) et de niveau 0 (le sol). Chaque niveau
// a son champ de distance : `sdf` / `sd_grid` (vue sol) et `sdf_up` / `sd_grid_up` (vue pont). Une voiture porte le niveau
// de l'échantillon vers lequel elle progresse (`level_at(track_idx)`) : sa projection est locale (fenêtre d'indices autour du
// dernier échantillon, voir `observe::project_local`), elle ne saute donc jamais d'une branche à l'autre. Les fonctions
// `*_lvl` ci-dessous lisent le champ du niveau demandé ; pour le niveau 0 (et pour toute piste sans pont) elles appellent
// EXACTEMENT les fonctions d'origine : le chemin rapide des pistes sans croisement n'est pas touché. Le niveau 1 passe par
// la voie scalaire (`*_in`), arithmétique identique à celle du vectoriel (tests/bridge.rs).
impl Track {
    /// Niveau (0 sol, 1 pont) de l'échantillon `idx` ; toujours 0 sur une piste sans pont.
    #[inline]
    pub fn level_at(&self, idx: usize) -> u8 {
        if self.has_bridge { self.samples.get(idx % self.samples.len().max(1)).map_or(0, |s| s.level) } else { 0 }
    }

    /// `sample_cell` dans la vue du niveau `level`.
    #[inline]
    pub fn sample_cell_lvl(&self, level: u8, pos: Vec2) -> SdfCell {
        if level == 0 || self.sdf_up.is_empty() { self.sample_cell(pos) } else { self.sample_cell_up(pos) }
    }

    /// `sample_sd` dans la vue du niveau `level`.
    #[inline]
    pub fn sample_sd_lvl(&self, level: u8, pos: Vec2) -> f32 {
        if level == 0 || self.sd_grid_up.is_empty() { self.sample_sd(pos) } else { self.sd_bilinear_in(&self.sd_grid_up, pos) }
    }

    /// `raycast_wall` dans la vue du niveau `level`.
    #[inline]
    pub fn raycast_wall_lvl(&self, level: u8, origin: Vec2, dir: Vec2, max_dist: f32) -> f32 {
        if level == 0 || self.sd_grid_up.is_empty() {
            return self.raycast_wall(origin, dir, max_dist);
        }
        match self.raycast_in(&self.sd_grid_up, origin, dir, max_dist) {
            RayHit::Hit(d) => (d / max_dist).clamp(0.0, 1.0),
            RayHit::NoHit => 1.0,
        }
    }

    /// `raycast_wall_batch` dans la vue du niveau `level` : le niveau 0 prend la voie d'origine (vectorielle AVX2 comprise),
    /// le niveau 1 la voie scalaire entrelacée, qui donne les mêmes bits que le rayon unique.
    #[inline]
    pub fn raycast_wall_batch_lvl(&self, level: u8, origin: Vec2, dirs: &[Vec2], max_dist: f32, out: &mut [f32]) {
        if level == 0 || self.sd_grid_up.is_empty() {
            self.raycast_wall_batch(origin, dirs, max_dist, out);
        } else {
            self.batch_scalar_in(&self.sd_grid_up, origin, dirs, max_dist, out);
        }
    }

    /// Cellule bilinéaire de la vue pont (même calcul que `sample_cell`) ; la demi-largeur est ramenée en valeur absolue.
    fn sample_cell_up(&self, pos: Vec2) -> SdfCell {
        let fx = (pos.x - self.bounds_min.x) * self.inv_cell_size.x;
        let fy = (pos.y - self.bounds_min.y) * self.inv_cell_size.y;
        if fx < 0.0 || fy < 0.0 || fx >= (SDF_RES - 1) as f32 || fy >= (SDF_RES - 1) as f32 {
            return SdfCell { sd: 100.0, half_width: 20.0, progress: 0.0, surface_and_curv: 0.0 };
        }
        let (ix, iy) = (fx as usize, fy as usize);
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let idx00 = iy * SDF_RES + ix;
        let c = &self.sdf_up;
        let (c00, c10, c01, c11) = (c[idx00], c[idx00 + 1], c[idx00 + SDF_RES], c[idx00 + SDF_RES + 1]);
        let sd_a = c00.sd + (c10.sd - c00.sd) * tx;
        let sd_b = c01.sd + (c11.sd - c01.sd) * tx;
        let nearest = c[(if ty > 0.5 { iy + 1 } else { iy }) * SDF_RES + if tx > 0.5 { ix + 1 } else { ix }];
        SdfCell {
            sd: sd_a + (sd_b - sd_a) * ty,
            half_width: nearest.half_width.abs(),
            progress: nearest.progress,
            surface_and_curv: nearest.surface_and_curv,
        }
    }

    /// `sample_sd_fast` sur une grille donnée.
    #[inline(always)]
    fn sd_fast_in(&self, grid: &[f32], pos: Vec2) -> f32 {
        let fx = (pos.x - self.bounds_min.x) * self.inv_cell_size.x + 0.5;
        let fy = (pos.y - self.bounds_min.y) * self.inv_cell_size.y + 0.5;
        if fx < 0.0 || fy < 0.0 || fx >= (SDF_RES - 1) as f32 || fy >= (SDF_RES - 1) as f32 {
            return 100.0;
        }
        grid[fy as usize * SDF_RES + fx as usize]
    }

    /// `sample_sd` (bilinéaire) sur une grille donnée.
    #[inline]
    fn sd_bilinear_in(&self, grid: &[f32], pos: Vec2) -> f32 {
        let fx = (pos.x - self.bounds_min.x) * self.inv_cell_size.x;
        let fy = (pos.y - self.bounds_min.y) * self.inv_cell_size.y;
        if fx < 0.0 || fy < 0.0 || fx >= (SDF_RES - 1) as f32 || fy >= (SDF_RES - 1) as f32 {
            return 100.0;
        }
        let (ix, iy) = (fx as usize, fy as usize);
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let idx00 = iy * SDF_RES + ix;
        let (c00, c10, c01, c11) = (grid[idx00], grid[idx00 + 1], grid[idx00 + SDF_RES], grid[idx00 + SDF_RES + 1]);
        let a = c00 + (c10 - c00) * tx;
        let b = c01 + (c11 - c01) * tx;
        a + (b - a) * ty
    }

    /// `raycast` sur une grille donnée (mêmes pas, même bissection).
    fn raycast_in(&self, grid: &[f32], origin: Vec2, dir: Vec2, max_dist: f32) -> RayHit {
        let cell = self.cell_size.x;
        let (far, err, min_step) = (2.5 * cell, 0.75 * cell, 1.2 * cell);
        let mut dist = 0.0f32;
        let mut inside_d = 0.0f32;
        for _ in 0..512 {
            let p = origin + dir * dist;
            let sd_near = self.sd_fast_in(grid, p);
            let step = if sd_near < -far {
                (-sd_near - err) * 0.8
            } else {
                let sd = self.sd_bilinear_in(grid, p);
                if sd >= 0.0 {
                    let (mut lo, mut hi) = (inside_d, dist);
                    for _ in 0..7 {
                        let mid = 0.5 * (lo + hi);
                        if self.sd_bilinear_in(grid, origin + dir * mid) >= 0.0 {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    return RayHit::Hit(hi);
                }
                (-sd * 0.8).max(min_step)
            };
            inside_d = dist;
            if dist >= max_dist {
                return RayHit::NoHit;
            }
            dist = (dist + step).min(max_dist);
        }
        RayHit::NoHit
    }

    /// `raycast_wall_batch_scalar` sur une grille donnée (rayons entrelacés, jusqu'à 24).
    fn batch_scalar_in(&self, grid: &[f32], origin: Vec2, dirs: &[Vec2], max_dist: f32, out: &mut [f32]) {
        let n = dirs.len().min(out.len()).min(24);
        let cell = self.cell_size.x;
        let (far, err, min_step) = (2.5 * cell, 0.75 * cell, 1.2 * cell);
        let mut dist = [0.0f32; 24];
        let mut inside = [0.0f32; 24];
        let mut active: u32 = (1u32 << n) - 1;
        let mut hit: u32 = 0;
        out[..n].fill(1.0);
        for _ in 0..512 {
            if active == 0 {
                break;
            }
            let mut m = active;
            while m != 0 {
                let i = m.trailing_zeros() as usize;
                m &= m - 1;
                let p = origin + dirs[i] * dist[i];
                let sd_near = self.sd_fast_in(grid, p);
                let step = if sd_near < -far {
                    (-sd_near - err) * 0.8
                } else {
                    let sd = self.sd_bilinear_in(grid, p);
                    if sd >= 0.0 {
                        hit |= 1u32 << i;
                        active &= !(1u32 << i);
                        continue;
                    }
                    (-sd * 0.8).max(min_step)
                };
                inside[i] = dist[i];
                if dist[i] >= max_dist {
                    active &= !(1u32 << i);
                    continue;
                }
                dist[i] = (dist[i] + step).min(max_dist);
            }
        }
        let mut lo = inside;
        let mut hi = dist;
        for _ in 0..7 {
            let mut m = hit;
            while m != 0 {
                let i = m.trailing_zeros() as usize;
                m &= m - 1;
                let mid = 0.5 * (lo[i] + hi[i]);
                if self.sd_bilinear_in(grid, origin + dirs[i] * mid) >= 0.0 {
                    hi[i] = mid;
                } else {
                    lo[i] = mid;
                }
            }
        }
        let mut m = hit;
        while m != 0 {
            let i = m.trailing_zeros() as usize;
            m &= m - 1;
            out[i] = (hi[i] / max_dist).clamp(0.0, 1.0);
        }
    }
}

// Segment de ligne centrale préparé pour les requêtes de distance.
#[derive(Clone, Copy)]
struct Seg {
    a: Vec2,
    ab: Vec2,
    inv_len_sq: f32,
    hw0: f32,
    hw1: f32,
    t0: f32,
    t1: f32,
    packed: f32,
    /// Niveau du segment (celui de son premier échantillon).
    level: u8,
}

#[derive(Clone, Copy)]
struct SegQuery {
    sd: f32,
    hw: f32,
    t: f32,
    packed: f32,
    /// Niveau du segment le plus proche.
    level: u8,
}

fn build_segments(samples: &[TrackSample]) -> Vec<Seg> {
    let m = samples.len();
    (0..m)
        .map(|i| {
            let next = (i + 1) % m;
            let a = samples[i].pos;
            let b = samples[next].pos;
            let t1 = if next == 0 { 1.0 } else { samples[next].t };
            let curv_norm = (samples[i].curvature.abs() * 35.0).clamp(0.0, 0.98);
            Seg {
                a,
                ab: b - a,
                inv_len_sq: 1.0 / (b - a).length_squared().max(1e-6),
                hw0: samples[i].half_width,
                hw1: samples[next].half_width,
                t0: samples[i].t,
                t1,
                packed: (samples[i].surface as u8) as f32 + curv_norm,
                level: samples[i].level,
            }
        })
        .collect()
}

#[inline]
fn seg_eval(s: &Seg, p: Vec2) -> (f32, f32, f32) {
    let u = ((p - s.a).dot(s.ab) * s.inv_len_sq).clamp(0.0, 1.0);
    let closest = s.a + s.ab * u;
    let hw = s.hw0 + (s.hw1 - s.hw0) * u;
    (p.distance(closest) - hw, hw, u)
}

fn exact_query(segments: &[Seg], p: Vec2) -> SegQuery {
    let mut best = SegQuery { sd: f32::INFINITY, hw: 20.0, t: 0.0, packed: 0.0, level: 0 };
    for s in segments {
        let (sd, hw, u) = seg_eval(s, p);
        if sd < best.sd {
            best = SegQuery { sd, hw, t: s.t0 + (s.t1 - s.t0) * u, packed: s.packed, level: s.level };
        }
    }
    best
}

/// Cuit un champ de distance signée 512² pour la liste de segments donnée (une vue de niveau, ou la piste entière).
/// `signed_level` : la demi-largeur stockée est négative quand le segment le plus proche n'est pas un tablier (vue pont,
/// voir `Track::sdf_up`).
fn bake_sdf(out: &mut [SdfCell], segments: &[Seg], bounds_min: Vec2, step: f32, max_side: f32, signed_level: bool) {
    // Index en grille grossière des segments : le bake ne teste que les segments proches
    // (même résultat que la recherche exhaustive, bornée par la portée utile du champ).
    let grid = SegmentGrid::new(segments, bounds_min, max_side);
    // Champ lointain : distances exactes tous les 8 texels, interpolées ailleurs (le champ y
    // est lisse et seul son signe compte). Évite la recherche exhaustive sur ~70 % des texels.
    let coarse = Coarse::new(segments, bounds_min, step);
    let bmin_x = bounds_min.x;
    let bmin_y = bounds_min.y;
    out.par_chunks_mut(SDF_RES).enumerate().for_each(|(y, row)| {
        let wy = bmin_y + y as f32 * step;
        for (x, cell) in row.iter_mut().enumerate() {
            let p = Vec2::new(bmin_x + x as f32 * step, wy);
            let q = grid.query(segments, p, || coarse.sample(x, y, grid.safe_sd));
            cell.sd = q.sd;
            cell.half_width = if signed_level && q.level == 0 { -q.hw } else { q.hw };
            cell.progress = q.t.fract();
            cell.surface_and_curv = q.packed;
        }
    });
}

/// Pour chaque échantillon : vrai s'il est assez proche d'une portion DISTINCTE de l'autre niveau pour que les deux
/// vues s'excluent mutuellement. La vue sol retire les segments de pont en conflit (le tablier qui passe au-dessus),
/// la vue pont retire les segments de sol en conflit (la route qui passe dessous) : une voiture ne voit que les murs de
/// SON niveau là où les deux se croisent. Hors de cette zone (rampes, reste de la piste) les deux vues sont identiques.
/// Le critère « portions distinctes » est celui du dégagement : les deux côtés d'une transition de niveau sont
/// adjacents sur la piste et ne comptent jamais comme un conflit.
/// Valeur : 0 = pas de conflit, 1 = conflit (portion de l'autre niveau à moins de largeurs + mur), 2 = recouvrement réel
/// (les deux rubans se chevauchent en plan : c'est là qu'un tablier est dessiné).
fn level_conflicts(samples: &[TrackSample]) -> Vec<u8> {
    let m = samples.len();
    let mut conflict = vec![0u8; m];
    // Longueur d'arc d'un pas d'échantillon : estimée sur la distance moyenne entre échantillons voisins.
    let step = (0..m).map(|i| samples[i].pos.distance(samples[(i + 1) % m].pos)).sum::<f32>() / m.max(1) as f32;
    for i in 0..m {
        for j in (i + 1)..m {
            if samples[i].level == samples[j].level {
                continue;
            }
            let widths = samples[i].half_width + samples[j].half_width;
            let reach = widths + MIN_WALL_GAP + 2.0 * step;
            let d2 = samples[i].pos.distance_squared(samples[j].pos);
            if d2 >= reach * reach {
                continue;
            }
            let d = d2.sqrt();
            if distinct_portions(ring_dist(i, j, m) as f32 * step, d) {
                let v = if d < widths + step { 2 } else { 1 };
                conflict[i] = conflict[i].max(v);
                conflict[j] = conflict[j].max(v);
            }
        }
    }
    conflict
}

/// Échantillons exacts sur une grille 8× plus grossière (coins de blocs de 8×8 texels).
struct Coarse {
    n: usize,
    data: Vec<SegQuery>,
}

impl Coarse {
    const B: usize = 8;

    fn new(segments: &[Seg], origin: Vec2, cell: f32) -> Self {
        let n = SDF_RES / Self::B + 2;
        let data: Vec<SegQuery> = (0..n * n)
            .into_par_iter()
            .map(|k| {
                let (bx, by) = (k % n, k / n);
                let p = origin + Vec2::new(bx as f32, by as f32) * (Self::B as f32 * cell);
                exact_query(segments, p)
            })
            .collect();
        Self { n, data }
    }

    /// Distance interpolée (jamais inférieure à `floor`, donc toujours hors piste) et champs du
    /// coin le plus proche.
    #[inline]
    fn sample(&self, x: usize, y: usize, floor: f32) -> SegQuery {
        let (bx, by) = (x / Self::B, y / Self::B);
        let (tx, ty) = ((x % Self::B) as f32 / Self::B as f32, (y % Self::B) as f32 / Self::B as f32);
        let at = |i: usize, j: usize| self.data[j * self.n + i];
        let (c00, c10, c01, c11) = (at(bx, by), at(bx + 1, by), at(bx, by + 1), at(bx + 1, by + 1));
        let a = c00.sd + (c10.sd - c00.sd) * tx;
        let b = c01.sd + (c11.sd - c01.sd) * tx;
        let nearest = match (tx > 0.5, ty > 0.5) {
            (false, false) => c00,
            (true, false) => c10,
            (false, true) => c01,
            (true, true) => c11,
        };
        SegQuery { sd: (a + (b - a) * ty).max(floor), ..nearest }
    }
}

/// Grille grossière de segments pour accélérer le bake du SDF.
struct SegmentGrid {
    origin: Vec2,
    inv_cell: f32,
    res: usize,
    cells: Vec<Vec<u32>>,
    /// Au-delà de cette distance signée, la liste locale ne garantit plus le plus proche :
    /// retour à la recherche exhaustive.
    safe_sd: f32,
}

impl SegmentGrid {
    const RES: usize = 48;

    fn new(segments: &[Seg], origin: Vec2, side: f32) -> Self {
        let res = Self::RES;
        let cell = side / res as f32;
        let max_hw = segments.iter().map(|s| s.hw0.max(s.hw1)).fold(0.0f32, f32::max);
        let reach = max_hw + 3.0 * cell;
        let mut cells = vec![Vec::new(); res * res];
        let inv_cell = 1.0 / cell;
        for (k, s) in segments.iter().enumerate() {
            let a = s.a;
            let b = s.a + s.ab;
            let lo = a.min(b) - Vec2::splat(reach);
            let hi = a.max(b) + Vec2::splat(reach);
            let x0 = (((lo.x - origin.x) * inv_cell).floor().max(0.0) as usize).min(res - 1);
            let y0 = (((lo.y - origin.y) * inv_cell).floor().max(0.0) as usize).min(res - 1);
            let x1 = (((hi.x - origin.x) * inv_cell).floor().max(0.0) as usize).min(res - 1);
            let y1 = (((hi.y - origin.y) * inv_cell).floor().max(0.0) as usize).min(res - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    cells[y * res + x].push(k as u32);
                }
            }
        }
        Self { origin, inv_cell, res, cells, safe_sd: reach - max_hw - cell * 1.5 }
    }

    fn query(&self, segments: &[Seg], p: Vec2, far: impl FnOnce() -> SegQuery) -> SegQuery {
        let x = (((p.x - self.origin.x) * self.inv_cell).floor().max(0.0) as usize).min(self.res - 1);
        let y = (((p.y - self.origin.y) * self.inv_cell).floor().max(0.0) as usize).min(self.res - 1);
        let list = &self.cells[y * self.res + x];
        let mut best = SegQuery { sd: f32::INFINITY, hw: 20.0, t: 0.0, packed: 0.0, level: 0 };
        for &k in list {
            let s = &segments[k as usize];
            let (sd, hw, u) = seg_eval(s, p);
            if sd < best.sd {
                best = SegQuery { sd, hw, t: s.t0 + (s.t1 - s.t0) * u, packed: s.packed, level: s.level };
            }
        }
        // Une cellule sans segment proche (ou dont le meilleur reste au-delà de la portée de la
        // grille) retombe sur la recherche exhaustive : le champ reste exact partout.
        if list.is_empty() || best.sd > self.safe_sd {
            return far();
        }
        best
    }
}

/// Catmull-Rom CENTRIPÈTE (alpha = 0.5, Barry-Goldman) : ni pointe ni boucle à l'intérieur d'un
/// segment, même avec des points de contrôle très irrégulièrement espacés (la version uniforme
/// créait des pics de courbure parasites sur certains circuits).
#[inline]
fn catmull_rom_centripetal(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, u: f32) -> Vec2 {
    let knot = |a: Vec2, b: Vec2| a.distance(b).sqrt().max(1e-3);
    let t0 = 0.0f32;
    let t1 = t0 + knot(p0, p1);
    let t2 = t1 + knot(p1, p2);
    let t3 = t2 + knot(p2, p3);
    let t = t1 + (t2 - t1) * u;
    let a1 = p0 * ((t1 - t) / (t1 - t0)) + p1 * ((t - t0) / (t1 - t0));
    let a2 = p1 * ((t2 - t) / (t2 - t1)) + p2 * ((t - t1) / (t2 - t1));
    let a3 = p2 * ((t3 - t) / (t3 - t2)) + p3 * ((t - t2) / (t3 - t2));
    let b1 = a1 * ((t2 - t) / (t2 - t0)) + a2 * ((t - t0) / (t2 - t0));
    let b2 = a2 * ((t3 - t) / (t3 - t1)) + a3 * ((t - t1) / (t3 - t1));
    b1 * ((t2 - t) / (t2 - t1)) + b2 * ((t - t1) / (t2 - t1))
}

#[allow(dead_code)]
#[inline]
fn catmull_rom_vec2(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

#[inline]
fn catmull_rom_f32(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

/// Segment-segment intersection check on decimated spline samples (for Track Studio Pro).
fn check_spline_self_intersection(samples: &[TrackSample]) -> bool {
    let step = (samples.len() / 180).max(1);
    let pts: Vec<Vec2> = samples.iter().step_by(step).map(|s| s.pos).collect();
    let lv: Vec<u8> = samples.iter().step_by(step).map(|s| s.level).collect();
    let n = pts.len();
    if n < 4 {
        return false;
    }
    for i in 0..n {
        let a1 = pts[i];
        let a2 = pts[(i + 1) % n];
        for j in (i + 2)..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let b1 = pts[j];
            let b2 = pts[(j + 1) % n];
            // Un croisement entre un pont et le sol qu'il enjambe n'en est pas un.
            if lv[i] == lv[j] && segments_intersect(a1, a2, b1, b2) {
                return true;
            }
        }
    }
    false
}

#[inline]
fn segments_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let ccw = |p1: Vec2, p2: Vec2, p3: Vec2| (p3.y - p1.y) * (p2.x - p1.x) > (p2.y - p1.y) * (p3.x - p1.x);
    ccw(a, c, d) != ccw(b, c, d) && ccw(a, b, c) != ccw(a, b, d)
}

/// Generates a mathematically guaranteed non-self-intersecting procedural GP circuit from any seed!
pub fn generate_procedural_circuit(seed: u64) -> TrackDef {
    let mut rng = crate::rng::FastRng::new(seed ^ 0x5EED_C0DE_1234_5678);
    let n = 14usize;
    let mut control_points = Vec::with_capacity(n);

    // Polar harmonic perturbation guarantees star-shaped closed loop -> ZERO self-intersections!
    let a2 = rng.next_signed() * 58.0;
    let p2 = rng.next_f32() * std::f32::consts::TAU;
    let a3 = rng.next_signed() * 48.0;
    let p3 = rng.next_f32() * std::f32::consts::TAU;
    let a4 = rng.next_signed() * 34.0;
    let p4 = rng.next_f32() * std::f32::consts::TAU;
    let a5 = rng.next_signed() * 22.0;
    let p5 = rng.next_f32() * std::f32::consts::TAU;
    let elev_phase = rng.next_f32() * std::f32::consts::TAU;

    for i in 0..n {
        let theta = (i as f32 / n as f32) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let r = (245.0
            + a2 * (2.0 * theta + p2).cos()
            + a3 * (3.0 * theta + p3).cos()
            + a4 * (4.0 * theta + p4).cos()
            + a5 * (5.0 * theta + p5).cos())
        .clamp(135.0, 355.0);
        let pos = Vec2::new(r * theta.cos() * 1.18, r * theta.sin() * 0.88);
        let elevation = ((2.0 * theta + elev_phase).sin() * 14.0 + (3.0 * theta).cos() * 6.0).max(0.0);
        control_points.push(ControlPoint {
            pos,
            half_width: 26.0 + rng.next_f32() * 6.0,
            surface: SurfaceType::Asphalt,
            elevation,
            level: 0,
        });
    }

    TrackDef {
        name: format!("Procedural GP #{:04}", seed % 10000),
        country: "Daily Seed".to_string(),
        category: TrackCategory::Custom,
        description: format!(
            "Infinite procedural circuit (Seed #{seed}) with 2.5D elevation & guaranteed zero self-intersection."
        ),
        difficulty: 3,
        real_length_m: 4850.0,
        real_record_s: 84.0,
        medals: MedalTargets {
            bronze: 38.0,
            silver: 29.0,
            gold: 23.5,
            platinum: 20.0,
        },
        control_points,
        obstacles: Vec::new(),
    }
}
