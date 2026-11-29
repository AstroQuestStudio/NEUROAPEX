//! Apex Lab — moteur d'évaluation et d'entraînement headless.
//!
//! - Épisodes déterministes : même cerveau + même scénario = même résultat, quel que soit le
//!   nombre de threads, l'ordre des candidats, la caméra ou les effets visuels.
//! - Chronométrage par franchissement de la ligne avec projection continue et interpolation
//!   sous le tick (`LapTracker`).
//! - Fitness lexicographique : un tour valide bat toujours un non-finisseur ; parmi les
//!   finisseurs, le temps ; parmi les autres, la progression.
//! - Trois optimiseurs comparables à budget égal (car-ticks) : GA témoin (type Darwin v4),
//!   (μ+λ)-ES auto-adaptatif, ES miroir à rangs centrés + Adam.

use crate::brain::{Activation, Brain};
use crate::dynamics::{self, DriveEnv, PHYSICS_VERSION, VehicleParams, VehicleState};
use crate::observe::{self, MAX_OBS, ObsInput, ObservationSchema};
use crate::rng::FastRng;
use crate::sim::{FIXED_DT, TireCompound, VehicleClass};
use crate::track::{SurfaceType, TRACK_GEOMETRY_VERSION, Track};
use rayon::prelude::*;
use std::cmp::Ordering;
use std::sync::Arc;

/// Seuil de sortie de piste (identique au jeu) : distance signée au bord.
pub const OFFTRACK_SD: f32 = -1.6;

// ───────────────────────────── Chronométrage ─────────────────────────────

/// Suivi de progression continue et des tours.
///
/// `s` est la progression absolue en tours : la ligne de départ est aux entiers. Le tour `k`
/// est bouclé quand `s` franchit `k` pour la première fois ; l'instant est interpolé
/// linéairement entre les deux ticks. La projection locale interdit les sauts entre portions
/// voisines : un raccourci ou une marche arrière ne fabriquent pas de tour.
#[derive(Clone, Debug)]
pub struct LapTracker {
    pub idx: usize,
    pub t: f32,
    pub s: f64,
    pub s_max: f64,
    pub laps: u32,
    /// Instants (en ticks, fractionnaires) de chaque franchissement de ligne.
    pub crossings: Vec<f64>,
}

impl LapTracker {
    pub fn new(track: &Track, pos: glam::Vec2) -> Self {
        let idx = observe::project_global(track, pos);
        let (idx, t, _) = observe::project_local(track, pos, idx, 4);
        // Départ juste après la ligne : s ∈ [0, 0.5) ; juste avant : s ∈ (-0.5, 0).
        let s = if t > 0.5 { t as f64 - 1.0 } else { t as f64 };
        Self { idx, t, s, s_max: s, laps: 0, crossings: Vec::new() }
    }

    /// Met à jour avec la nouvelle position au tick `tick` (fin du pas). Renvoie vrai si un
    /// tour vient d'être bouclé.
    pub fn update(&mut self, track: &Track, pos: glam::Vec2, tick: u64) -> bool {
        let (idx, t, _) = observe::project_local(track, pos, self.idx, 12);
        let mut d = t as f64 - self.t as f64;
        if d > 0.5 {
            d -= 1.0;
        } else if d < -0.5 {
            d += 1.0;
        }
        let s_prev = self.s;
        let s_new = s_prev + d;
        self.idx = idx;
        self.t = t;
        self.s = s_new;
        let mut lapped = false;
        let next_line = (self.laps + 1) as f64;
        if s_new >= next_line && s_prev < next_line && s_new > s_prev {
            let frac = (next_line - s_prev) / (s_new - s_prev);
            self.crossings.push(tick as f64 - 1.0 + frac);
            self.laps += 1;
            lapped = true;
        }
        if s_new > self.s_max {
            self.s_max = s_new;
        }
        lapped
    }

    /// Temps du premier tour (départ arrêté → ligne), en secondes.
    pub fn first_lap_s(&self) -> Option<f32> {
        self.crossings.first().map(|&c| (c * FIXED_DT as f64) as f32)
    }

    /// Meilleur tour lancé (ligne → ligne), en secondes.
    pub fn best_flying_lap_s(&self) -> Option<f32> {
        self.crossings
            .windows(2)
            .map(|w| ((w[1] - w[0]) * FIXED_DT as f64) as f32)
            .min_by(f32::total_cmp)
    }
}

// ───────────────────────────── Scénarios ─────────────────────────────

/// Conditions immuables d'un épisode.
#[derive(Clone)]
pub struct Scenario {
    pub track: Arc<Track>,
    pub track_name: String,
    pub class: VehicleClass,
    pub tire: TireCompound,
    /// Multiplicateur d'adhérence global (perturbation de robustesse, 1.0 = nominal).
    pub grip: f32,
    /// Fréquence de décision du cerveau (Hz) : 60, 30 ou 20. Physique toujours à 60 Hz.
    pub control_hz: u32,
    /// Tours à boucler avant arrêt (1 = qualification départ arrêté, 2 = + tour lancé).
    pub laps: u32,
    /// Durée maximale (ticks).
    pub max_ticks: u32,
    /// Décalage latéral initial normalisé (-1..1 de la demi-largeur).
    pub start_offset: f32,
}

impl Scenario {
    pub fn new(track: Arc<Track>, class: VehicleClass, laps: u32) -> Self {
        let name = track.def.name.clone();
        // Budget : temps d'un tour à 35 u/s de moyenne, + marge par tour.
        let per_lap = (track.total_length / 35.0).clamp(25.0, 160.0);
        let max_ticks = ((per_lap * laps as f32 + 4.0) / FIXED_DT) as u32;
        Self {
            track,
            track_name: name,
            class,
            tire: TireCompound::Medium,
            grip: 1.0,
            control_hz: 30,
            laps,
            max_ticks,
            start_offset: 0.0,
        }
    }

    /// Identifiant stable : piste (géométrie), physique, classe, pneus, adhérence, cadence.
    pub fn id(&self) -> String {
        format!(
            "{}|g{}|p{}|{}|{:?}|grip{:.3}|{}Hz|{}lap|off{:.2}",
            self.track_name,
            TRACK_GEOMETRY_VERSION,
            PHYSICS_VERSION,
            self.class.slug(),
            self.tire,
            self.grip,
            self.control_hz,
            self.laps,
            self.start_offset
        )
    }
}

/// Construit l'environnement de conduite (identique au jeu, hors effets carrière/Cup).
#[inline]
pub fn drive_env(surface: SurfaceType, tire: TireCompound, grip_mult: f32, slope: f32) -> DriveEnv {
    let (tire_grip, _) = tire.grip_and_wear();
    DriveEnv {
        grip: surface.grip() * tire_grip * grip_mult,
        accel_mult: surface.accel_mult(),
        drag_mult: surface.drag_mult(),
        top_mult: if surface == SurfaceType::Boost { 1.18 } else { 1.0 },
        slope_accel: -slope * 42.0,
        is_player: false,
    }
}

// ───────────────────────────── Épisode ─────────────────────────────

/// Résultat immuable d'un épisode.
#[derive(Clone, Debug, Default)]
pub struct EpisodeResult {
    pub laps: u32,
    pub finished: bool,
    pub first_lap_s: Option<f32>,
    pub flying_lap_s: Option<f32>,
    /// Progression maximale atteinte (tours, depuis la ligne).
    pub progress: f32,
    pub ticks: u32,
    pub crashed: bool,
    pub stalled: bool,
    /// Variation moyenne de volant par décision (régularité).
    pub steer_jerk: f32,
    /// Fraction du temps passée en glissade.
    pub slide_frac: f32,
}

impl EpisodeResult {
    /// Ordre lexicographique : tours bouclés, puis temps (premier tour, puis tour lancé), puis
    /// progression, puis régularité. `Greater` = meilleur.
    pub fn cmp_quality(&self, other: &Self) -> Ordering {
        self.laps
            .cmp(&other.laps)
            .then_with(|| match (self.first_lap_s, other.first_lap_s) {
                (Some(a), Some(b)) => b.total_cmp(&a),
                _ => Ordering::Equal,
            })
            .then_with(|| match (self.flying_lap_s, other.flying_lap_s) {
                (Some(a), Some(b)) => b.total_cmp(&a),
                _ => Ordering::Equal,
            })
            .then_with(|| self.progress.total_cmp(&other.progress))
            .then_with(|| other.steer_jerk.total_cmp(&self.steer_jerk))
    }
}

/// Image d'un tick pour le replay / l'analyse de stratégie.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub tick: u32,
    pub pos: glam::Vec2,
    pub angle: f32,
    pub speed: f32,
    pub slide: f32,
    pub steer: f32,
    pub throttle: f32,
    pub progress: f32,
}

/// Politique de pilotage : un cerveau neuronal ou un contrôleur analytique.
pub trait Policy: Sync {
    fn act(&self, obs: &[f32], ctx: &PolicyCtx) -> (f32, f32, f32);
}

/// Contexte privilégié (carte complète) : utilisé UNIQUEMENT par l'oracle, jamais par un
/// cerveau. L'étudiant ne reçoit que l'observation.
pub struct PolicyCtx<'a> {
    pub track: &'a Track,
    pub state: &'a VehicleState,
    pub tracker: &'a LapTracker,
    pub params: &'a VehicleParams,
    pub grip: f32,
}

impl Policy for Brain {
    #[inline]
    fn act(&self, obs: &[f32], _ctx: &PolicyCtx) -> (f32, f32, f32) {
        self.forward_stack(obs)
    }
}

/// Exécute un épisode complet. `frames` reçoit une image tous les `frame_every` ticks.
pub fn run_episode<P: Policy + ?Sized>(
    policy: &P,
    scen: &Scenario,
    schema: &ObservationSchema,
    mut frames: Option<(&mut Vec<Frame>, u32)>,
) -> EpisodeResult {
    let track = &*scen.track;
    let params = scen.class.params();
    let rays = schema.ray_dirs();
    let (start_pos, start_angle) = track.start_pose();
    let s0 = track.sample_at_progress(track.samples[(track.samples.len() / 100).max(1)].t);
    let normal = glam::Vec2::new(-s0.tangent.y, s0.tangent.x);
    let mut st = VehicleState {
        pos: start_pos + normal * scen.start_offset * (s0.half_width - 4.0).max(0.0),
        vel: glam::Vec2::ZERO,
        angle: start_angle,
        yaw_rate: 0.0,
        steer: 0.0,
    };
    let mut tracker = LapTracker::new(track, st.pos);
    let decide_every = (60 / scen.control_hz.clamp(1, 60)).max(1) as u64;
    let mut obs = [0.0f32; MAX_OBS];
    let (mut steer_cmd, mut thr_cmd, mut ers_cmd) = (0.0f32, 0.0f32, 0.0f32);
    let mut ers_battery = 1.0f32;
    let mut jerk = 0.0f32;
    let mut decisions = 0u32;
    let mut sliding_ticks = 0u32;
    let mut best_s = tracker.s;
    let mut stall_ticks = 0u32;
    let mut res = EpisodeResult::default();
    let (tire_grip, _) = scen.tire.grip_and_wear();
    let grip_env = tire_grip * scen.grip;

    for tick in 0..scen.max_ticks as u64 {
        let level = track.level_at(tracker.idx);
        let cell = track.sample_cell_lvl(level, st.pos);
        let surface = cell.surface();
        let here = track.sample_at_progress(tracker.t);
        let mut env = drive_env(surface, scen.tire, scen.grip, here.slope);

        if tick % decide_every == 0 {
            let oi = ObsInput {
                pos: st.pos,
                angle: st.angle,
                vel: st.vel,
                yaw_rate: st.yaw_rate,
                progress: tracker.t,
                grip: env.grip,
                grip_env,
                last_steer: steer_cmd,
                last_throttle: thr_cmd,
                level,
            };
            let n = observe::observe(schema, &rays, track, &params, &oi, &mut obs);
            let ctx = PolicyCtx { track, state: &st, tracker: &tracker, params: &params, grip: env.grip };
            let (s, t, e) = policy.act(&obs[..n], &ctx);
            jerk += (s - steer_cmd).abs();
            decisions += 1;
            steer_cmd = s.clamp(-1.0, 1.0);
            thr_cmd = t.clamp(-1.0, 1.0);
            ers_cmd = e;
        }

        // ERS (classes hybrides) : même règle que le jeu.
        if scen.class.has_ers() && ers_cmd > 0.35 && ers_battery > 0.04 && thr_cmd > 0.3 {
            ers_battery = (ers_battery - FIXED_DT * 0.14).max(0.0);
            env.top_mult *= 1.14;
        } else if thr_cmd < -0.15 {
            ers_battery = (ers_battery + FIXED_DT * 0.22).min(1.0);
        } else {
            ers_battery = (ers_battery + FIXED_DT * 0.025).min(1.0);
        }

        let info = dynamics::integrate(&params, &mut st, steer_cmd, thr_cmd, &env, FIXED_DT);
        if info.sliding {
            sliding_ticks += 1;
        }
        if let Some((buf, every)) = frames.as_mut()
            && tick % (*every as u64) == 0 {
                buf.push(Frame {
                    tick: tick as u32,
                    pos: st.pos,
                    angle: st.angle,
                    speed: info.u,
                    slide: info.v,
                    steer: st.steer,
                    throttle: thr_cmd,
                    progress: tracker.s as f32,
                });
            }

        if track.sample_sd_lvl(level, st.pos) >= OFFTRACK_SD {
            res.crashed = true;
            res.ticks = tick as u32 + 1;
            break;
        }
        tracker.update(track, st.pos, tick + 1);
        if tracker.laps >= scen.laps {
            res.finished = true;
            res.ticks = tick as u32 + 1;
            break;
        }
        // Stagnation : aucune progression de 0.2 % de tour en 3 s.
        if tracker.s > best_s + 0.002 {
            best_s = tracker.s;
            stall_ticks = 0;
        } else {
            stall_ticks += 1;
            if stall_ticks > 180 || tracker.s < -0.05 {
                res.stalled = true;
                res.ticks = tick as u32 + 1;
                break;
            }
        }
        res.ticks = tick as u32 + 1;
    }

    res.laps = tracker.laps;
    res.first_lap_s = tracker.first_lap_s();
    res.flying_lap_s = tracker.best_flying_lap_s();
    res.progress = tracker.s_max.max(0.0) as f32;
    res.steer_jerk = jerk / decisions.max(1) as f32;
    res.slide_frac = sliding_ticks as f32 / res.ticks.max(1) as f32;
    res
}

// ───────────────────────────── Fitness multi-scénarios ─────────────────────────────

/// Agrégat d'évaluation d'un candidat sur un panel de scénarios.
#[derive(Clone, Debug, Default)]
pub struct Evaluation {
    pub completed: u32,
    /// Somme des temps normalisés (temps / référence) des scénarios bouclés.
    pub norm_time: f64,
    /// Somme des progressions des scénarios non bouclés.
    pub partial_progress: f64,
    pub ticks: u64,
    pub results: Vec<EpisodeResult>,
}

impl Evaluation {
    /// Ordre lexicographique : scénarios bouclés ↓, temps normalisé total ↑, progression ↓.
    pub fn cmp_quality(&self, other: &Self) -> Ordering {
        self.completed
            .cmp(&other.completed)
            .then_with(|| other.norm_time.total_cmp(&self.norm_time))
            .then_with(|| self.partial_progress.total_cmp(&other.partial_progress))
    }
}

/// Évalue `policy` sur `panel`. `refs[i]` = temps de référence du scénario i (oracle), pour
/// normaliser ; à défaut, la longueur de piste / 100 u/s.
pub fn evaluate<P: Policy + ?Sized>(
    policy: &P,
    panel: &[Scenario],
    refs: &[f32],
    schema: &ObservationSchema,
) -> Evaluation {
    let mut ev = Evaluation::default();
    for (i, sc) in panel.iter().enumerate() {
        let r = run_episode(policy, sc, schema, None);
        ev.ticks += r.ticks as u64;
        if r.finished {
            ev.completed += 1;
            let time = r.flying_lap_s.or(r.first_lap_s).unwrap_or(999.0);
            let reference = refs.get(i).copied().filter(|v| *v > 0.0).unwrap_or(sc.track.total_length / 100.0);
            ev.norm_time += (time / reference) as f64;
        } else {
            ev.partial_progress += r.progress.min(sc.laps as f32) as f64;
        }
        ev.results.push(r);
    }
    ev
}

/// Rangs (0 = pire … n-1 = meilleur), égalités départagées par indice (stable).
pub fn ranks(evals: &[Evaluation]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..evals.len()).collect();
    order.sort_by(|&a, &b| evals[a].cmp_quality(&evals[b]).then(b.cmp(&a)));
    let mut r = vec![0; evals.len()];
    for (rank, &i) in order.iter().enumerate() {
        r[i] = rank;
    }
    r
}

// ───────────────────────────── Paramètres plats ─────────────────────────────

pub fn flatten(b: &Brain) -> Vec<f32> {
    let mut v = Vec::with_capacity(b.weights.len() + b.biases.len());
    v.extend_from_slice(&b.weights);
    v.extend_from_slice(&b.biases);
    v
}

pub fn unflatten(template: &Brain, theta: &[f32]) -> Brain {
    let mut b = template.clone();
    let nw = b.weights.len();
    b.weights.copy_from_slice(&theta[..nw]);
    let nb = b.biases.len();
    b.biases.copy_from_slice(&theta[nw..nw + nb]);
    b
}

/// Architecture par défaut du labo pour un schéma donné.
pub fn default_layers(schema: &ObservationSchema) -> Vec<usize> {
    vec![schema.input_len(), 20, 12, 3]
}

pub fn fresh_brain(schema: &ObservationSchema, rng: &mut FastRng) -> Brain {
    Brain::new_random(default_layers(schema), Activation::Tanh, rng)
}

// ───────────────────────────── Optimiseurs ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    /// Témoin type Darwin v4 : élites, tournoi, croisement uniforme, mutation gaussienne.
    Ga,
    /// (μ+λ)-ES avec pas de mutation auto-adaptatif par individu.
    MuLambda,
    /// ES miroir (perturbations antithétiques), utilités de rang centrées, Adam.
    Mirrored,
    /// Apex Evolution : cinq opérateurs (local, miroir autour du centre, croisement par neurones, gènes, dérive) dont
    /// les parts s'ajustent d'après les enfants qui entrent dans l'élite. Même algorithme que `sim::build_apex_population`,
    /// porté sur des vecteurs de paramètres pour l'entraînement multi-circuits du labo.
    Apex,
}

impl Strategy {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ga" | "legacy" => Some(Strategy::Ga),
            "mulambda" | "es" => Some(Strategy::MuLambda),
            "mirrored" | "mes" => Some(Strategy::Mirrored),
            "apex" => Some(Strategy::Apex),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Strategy::Ga => "ga",
            Strategy::MuLambda => "mulambda",
            Strategy::Mirrored => "mirrored",
            Strategy::Apex => "apex",
        }
    }
}

#[derive(Clone, Debug)]
pub struct TrainConfig {
    pub strategy: Strategy,
    pub population: usize,
    pub seed: u64,
    /// Budget total en car-ticks (toutes évaluations comprises).
    pub budget_ticks: u64,
    /// Scénarios d'entraînement par génération (tirés dans `train_bank`).
    pub batch: usize,
    pub sigma: f32,
    pub lr: f32,
    /// Cerveau initial (imitation de l'oracle, garage…) ; sinon aléatoire.
    pub init: Option<Brain>,
}

#[derive(Clone, Debug)]
pub struct GenLog {
    pub generation: u32,
    pub ticks: u64,
    pub best_completed: u32,
    pub best_norm_time: f64,
    pub best_progress: f64,
    pub panel_size: usize,
    pub sigma: f32,
}

pub struct TrainOutcome {
    pub champion: Brain,
    pub champion_eval: Evaluation,
    pub log: Vec<GenLog>,
    pub ticks: u64,
    /// Car-ticks au premier tour valide (sur le panel de la génération), si atteint.
    pub ticks_to_first_lap: Option<u64>,
}

/// Choix déterministe du panel de la génération `g` : `batch` scénarios distincts de la banque.
fn panel_for(bank: &[Scenario], batch: usize, seed: u64, g: u32) -> Vec<usize> {
    let mut rng = FastRng::new(seed ^ 0x9A4E_1000 ^ (g as u64).wrapping_mul(0x9E37_79B9));
    let mut idx: Vec<usize> = (0..bank.len()).collect();
    for i in (1..idx.len()).rev() {
        let j = rng.next_usize(i + 1);
        idx.swap(i, j);
    }
    idx.truncate(batch.clamp(1, bank.len()));
    idx.sort_unstable();
    idx
}

/// Entraîne une politique sur `bank` (scénarios d'entraînement) avec la stratégie choisie.
/// `refs[i]` = temps de référence du scénario i de la banque. `on_gen` reçoit chaque log.
pub fn train(
    cfg: &TrainConfig,
    bank: &[Scenario],
    refs: &[f32],
    schema: &ObservationSchema,
    mut on_gen: impl FnMut(&GenLog),
) -> TrainOutcome {
    let mut rng = FastRng::new(cfg.seed);
    let template = cfg.init.clone().unwrap_or_else(|| fresh_brain(schema, &mut rng));
    let dim = flatten(&template).len();
    let n = cfg.population.max(4);
    let mut ticks: u64 = 0;
    let mut log = Vec::new();
    let mut ticks_to_first_lap = None;

    // Meilleur candidat confirmé : réévalué sur le panel courant à chaque génération.
    let mut champion = template.clone();
    let mut champion_eval = Evaluation::default();

    // État propre à chaque stratégie.
    let center0 = flatten(&template);
    let mut pop: Vec<Vec<f32>> = (0..n)
        .map(|i| {
            if i == 0 || cfg.init.is_some() && i < n / 8 {
                center0.clone()
            } else if cfg.init.is_some() {
                center0.iter().map(|w| w + rng.next_gaussian() * cfg.sigma).collect()
            } else {
                flatten(&fresh_brain(schema, &mut rng))
            }
        })
        .collect();
    let mut sigmas = vec![cfg.sigma; n];
    // Apex : étiquette d'opérateur de chaque candidat (255 = élite conservée), parts, moyennes mobiles des succès, centre précédent.
    let mut tags = vec![254u8; n];
    let mut apex_p = [0.34f32, 0.20, 0.20, 0.10, 0.16];
    let mut apex_ema = [0.12f32; 5];
    let mut prev_center: Option<Vec<f32>> = None;
    let mut center = center0.clone();
    let mut adam_m = vec![0.0f32; dim];
    let mut adam_v = vec![0.0f32; dim];
    let mut adam_t = 0i32;

    let mut g: u32 = 0;
    while ticks < cfg.budget_ticks {
        g += 1;
        let panel_idx = panel_for(bank, cfg.batch, cfg.seed, g);
        let panel: Vec<Scenario> = panel_idx.iter().map(|&i| bank[i].clone()).collect();
        let prefs: Vec<f32> = panel_idx.iter().map(|&i| refs.get(i).copied().unwrap_or(0.0)).collect();

        // Candidats de la génération.
        let (cands, eps): (Vec<Vec<f32>>, Vec<Vec<f32>>) = match cfg.strategy {
            Strategy::Ga | Strategy::MuLambda | Strategy::Apex => (pop.clone(), Vec::new()),
            Strategy::Mirrored => {
                let pairs = n / 2;
                let mut c = Vec::with_capacity(2 * pairs + 1);
                let mut e = Vec::with_capacity(pairs);
                for p in 0..pairs {
                    let mut r = FastRng::new(cfg.seed ^ ((g as u64) << 20) ^ p as u64);
                    let ep: Vec<f32> = (0..dim).map(|_| r.next_gaussian()).collect();
                    c.push(center.iter().zip(&ep).map(|(t, e)| t + cfg.sigma * e).collect());
                    c.push(center.iter().zip(&ep).map(|(t, e)| t - cfg.sigma * e).collect());
                    e.push(ep);
                }
                c.push(center.clone());
                (c, e)
            }
        };

        let evals: Vec<Evaluation> = cands
            .par_iter()
            .map(|theta| evaluate(&unflatten(&template, theta), &panel, &prefs, schema))
            .collect();
        ticks += evals.iter().map(|e| e.ticks).sum::<u64>();
        // Le champion précédent est réévalué sur le même panel (nombres aléatoires communs).
        let champ_now = evaluate(&champion, &panel, &prefs, schema);
        ticks += champ_now.ticks;

        let rk = ranks(&evals);
        let best_i = (0..evals.len()).max_by_key(|&i| rk[i]).unwrap_or(0);
        if evals[best_i].cmp_quality(&champ_now) == Ordering::Greater || g == 1 {
            champion = unflatten(&template, &cands[best_i]);
            champion_eval = evals[best_i].clone();
        } else {
            champion_eval = champ_now;
        }
        if ticks_to_first_lap.is_none() && champion_eval.completed > 0 {
            ticks_to_first_lap = Some(ticks);
        }

        // Mise à jour de la stratégie.
        match cfg.strategy {
            Strategy::Ga => {
                let mut order: Vec<usize> = (0..n).collect();
                order.sort_by(|&a, &b| rk[b].cmp(&rk[a]));
                let elites = (n / 10).max(2);
                let mut next: Vec<Vec<f32>> = order[..elites].iter().map(|&i| pop[i].clone()).collect();
                let mut r = FastRng::new(cfg.seed ^ 0x6A00 ^ g as u64);
                let pick = |r: &mut FastRng| {
                    let mut best = r.next_usize(n);
                    for _ in 0..2 {
                        let c = r.next_usize(n);
                        if rk[c] > rk[best] {
                            best = c;
                        }
                    }
                    best
                };
                while next.len() < n {
                    let a = pick(&mut r);
                    let b = pick(&mut r);
                    let mut child: Vec<f32> = pop[a]
                        .iter()
                        .zip(&pop[b])
                        .map(|(x, y)| if r.next_f32() < 0.5 { *x } else { *y })
                        .collect();
                    for w in child.iter_mut() {
                        if r.next_f32() < 0.14 {
                            *w += r.next_gaussian() * 0.28;
                        }
                    }
                    next.push(child);
                }
                pop = next;
            }
            Strategy::MuLambda => {
                // Sélection (μ+λ) : les parents (indices < μ après tri) ont été réévalués avec
                // les enfants sur le même panel ; on garde les μ meilleurs puis on régénère λ.
                let mu = (n / 6).max(2);
                let mut order: Vec<usize> = (0..n).collect();
                order.sort_by(|&a, &b| rk[b].cmp(&rk[a]));
                let parents: Vec<(Vec<f32>, f32)> =
                    order[..mu].iter().map(|&i| (pop[i].clone(), sigmas[i])).collect();
                let tau = 1.0 / (2.0 * (dim as f32).sqrt()).sqrt();
                let mut next = Vec::with_capacity(n);
                let mut next_s = Vec::with_capacity(n);
                for (p, s) in &parents {
                    next.push(p.clone());
                    next_s.push(*s);
                }
                let mut k = 0usize;
                while next.len() < n {
                    let (p, s) = &parents[k % mu];
                    let mut r = FastRng::new(cfg.seed ^ ((g as u64) << 24) ^ ((next.len() as u64) * 7919));
                    let s_new = (s * (tau * r.next_gaussian()).exp()).clamp(0.005, 0.6);
                    next.push(p.iter().map(|w| w + s_new * r.next_gaussian()).collect());
                    next_s.push(s_new);
                    k += 1;
                }
                pop = next;
                sigmas = next_s;
            }
            Strategy::Apex => {
                const ADAPT: f32 = 0.2;
                const FLOOR: f32 = 0.04;
                let mu = (n / 8).max(2);
                let mut order: Vec<usize> = (0..n).collect();
                order.sort_by(|&a, &b| rk[b].cmp(&rk[a]));
                // 1. Parts des opérateurs d'après la génération qui vient d'être évaluée (crédit pondéré par le rang).
                let (mut tried, mut won) = ([0.0f32; 5], [0.0f32; 5]);
                for (r, &i) in order.iter().enumerate() {
                    let op = tags[i] as usize;
                    if op < 5 {
                        tried[op] += 1.0;
                        if r < mu {
                            let q = 1.0 - r as f32 / mu as f32;
                            won[op] += q * q;
                        }
                    }
                }
                let mut any = false;
                for k in 0..5 {
                    if tried[k] > 0.0 {
                        any = true;
                        apex_ema[k] = (1.0 - ADAPT) * apex_ema[k] + ADAPT * (won[k] / tried[k]);
                    }
                }
                if any {
                    let ema_sum: f32 = apex_ema.iter().sum::<f32>().max(1e-6);
                    for k in 0..5 {
                        apex_p[k] = FLOOR + (1.0 - 5.0 * FLOOR) * apex_ema[k] / ema_sum;
                    }
                }
                // 2. Centre : recombinaison pondérée par le rang des μ meilleurs (poids logarithmiques de type CMA).
                let tau = 1.0 / (2.0 * (dim as f32).sqrt()).sqrt();
                let wts: Vec<f32> = (0..mu).map(|i| ((mu as f32 + 0.5).ln() - ((i + 1) as f32).ln()).max(0.0)).collect();
                let wsum: f32 = wts.iter().sum::<f32>().max(1e-9);
                let mut ctr = vec![0.0f32; dim];
                let mut sigma_c = 0.0f32;
                for (w, &i) in wts.iter().zip(order.iter()) {
                    let wn = w / wsum;
                    for (c, x) in ctr.iter_mut().zip(&pop[i]) {
                        *c += wn * x;
                    }
                    sigma_c += wn * sigmas[i];
                }
                let sigma_c = sigma_c.clamp(0.004, 0.5);
                let drift: Vec<f32> = match &prev_center {
                    Some(prev) if prev.len() == dim => ctr.iter().zip(prev).map(|(c, p)| c - p).collect(),
                    _ => vec![0.0; dim],
                };
                prev_center = Some(ctr.clone());
                let clamp_theta = |t: Vec<f32>| -> Vec<f32> {
                    t.into_iter().map(|w| if w.is_finite() { w.clamp(-12.0, 12.0) } else { 0.0 }).collect()
                };
                // 3. Élites conservés tels quels, puis les enfants de chaque opérateur.
                let mut next: Vec<Vec<f32>> = Vec::with_capacity(n);
                let mut next_s: Vec<f32> = Vec::with_capacity(n);
                let mut next_t: Vec<u8> = Vec::with_capacity(n);
                for &i in order.iter().take(mu) {
                    next.push(pop[i].clone());
                    next_s.push(sigmas[i]);
                    next_t.push(255);
                }
                // Phase d'exploration (comme `sim::build_apex_population`) : tant qu'aucun tour n'est bouclé, les élites n'ont
                // pas de lien de parenté et leur moyenne n'a pas de sens ; la moitié des enfants vient de la mutation locale.
                let mut shares = apex_p;
                if ticks_to_first_lap.is_none() {
                    shares = [0.5, 0.04, 0.04, 0.5 * 0.7, 0.04];
                    let sum: f32 = shares.iter().sum();
                    for v in shares.iter_mut() {
                        *v /= sum;
                    }
                }
                let lambda = n - mu;
                let n1 = (((shares[1] * lambda as f32) / 2.0).round() as usize * 2).min(lambda);
                let n2 = ((shares[2] * lambda as f32).round() as usize).min(lambda - n1);
                let n3 = ((shares[3] * lambda as f32).round() as usize).min(lambda - n1 - n2);
                let n4 = ((shares[4] * lambda as f32).round() as usize).min(lambda - n1 - n2 - n3);
                let n0 = lambda - n1 - n2 - n3 - n4;
                let mut r = FastRng::new(cfg.seed ^ 0xA9E5_0000 ^ ((g as u64) << 24));
                let pick = |r: &mut FastRng, m: usize| -> usize {
                    let u = r.next_f32();
                    ((u * u * m as f32) as usize).min(m - 1)
                };
                // Opérateur 0 : mutation locale auto-adaptative d'un des meilleurs.
                for _ in 0..n0 {
                    let pi = order[pick(&mut r, mu)];
                    let sg = (sigmas[pi] * (tau * r.next_gaussian()).exp()).clamp(0.004, 0.5);
                    next.push(clamp_theta(pop[pi].iter().map(|w| w + sg * r.next_gaussian()).collect()));
                    next_s.push(sg);
                    next_t.push(0);
                }
                // Opérateur 1 : paires miroir autour du centre.
                for _ in 0..n1 / 2 {
                    let sg = (sigma_c * (tau * r.next_gaussian()).exp()).clamp(0.004, 0.5);
                    let eps: Vec<f32> = (0..dim).map(|_| r.next_gaussian()).collect();
                    for sign in [1.0f32, -1.0] {
                        next.push(clamp_theta(ctr.iter().zip(&eps).map(|(c, e)| c + sign * sg * e).collect()));
                        next_s.push(sg);
                        next_t.push(1);
                    }
                }
                // Opérateur 2 : croisement par neurones (une ligne de poids + son biais vient de l'un ou l'autre parent).
                let nw = template.weights.len();
                for _ in 0..n2 {
                    let pool = (2 * mu).min(n);
                    let (a, b) = (order[pick(&mut r, pool)], order[pick(&mut r, pool)]);
                    let mut child = pop[a].clone();
                    let (mut w_off, mut b_off) = (0usize, 0usize);
                    for l in 0..template.layers.len().saturating_sub(1) {
                        let (in_n, out_n) = (template.layers[l], template.layers[l + 1]);
                        for o in 0..out_n {
                            if r.next_f32() < 0.5 {
                                let (lo, hi) = (w_off + o * in_n, w_off + (o + 1) * in_n);
                                child[lo..hi].copy_from_slice(&pop[b][lo..hi]);
                                child[nw + b_off + o] = pop[b][nw + b_off + o];
                            }
                        }
                        w_off += in_n * out_n;
                        b_off += out_n;
                    }
                    let sg = (0.5 * (sigmas[a] + sigmas[b])).clamp(0.004, 0.5);
                    for w in child.iter_mut() {
                        *w += 0.3 * sg * r.next_gaussian();
                    }
                    next.push(clamp_theta(child));
                    next_s.push(sg);
                    next_t.push(2);
                }
                // Opérateur 3 : mutation creuse et forte (8 % des gènes).
                for _ in 0..n3 {
                    let pi = order[pick(&mut r, mu)];
                    let sg = sigmas[pi];
                    let mut child = pop[pi].clone();
                    for w in child.iter_mut() {
                        if r.next_f32() < 0.08 {
                            *w += 3.0 * sg * r.next_gaussian();
                        }
                    }
                    next.push(clamp_theta(child));
                    next_s.push(sg);
                    next_t.push(3);
                }
                // Opérateur 4 : dérive, on prolonge le dernier déplacement du centre (élan).
                for _ in 0..n4 {
                    let k = 0.5 + 1.5 * r.next_f32();
                    let sg = (sigma_c * (tau * r.next_gaussian()).exp()).clamp(0.004, 0.5);
                    next.push(clamp_theta(ctr.iter().zip(&drift).map(|(c, d)| c + k * d + 0.5 * sg * r.next_gaussian()).collect()));
                    next_s.push(sg);
                    next_t.push(4);
                }
                pop = next;
                sigmas = next_s;
                tags = next_t;
            }
            Strategy::Mirrored => {
                let pairs = eps.len();
                let m = 2 * pairs;
                // Utilités de rang centrées sur les 2·pairs perturbations (centre exclu).
                let sub = &evals[..m];
                let r_sub = ranks(sub);
                let util = |i: usize| r_sub[i] as f32 / (m - 1).max(1) as f32 - 0.5;
                let mut grad = vec![0.0f32; dim];
                for (p, ep) in eps.iter().enumerate() {
                    let w = util(2 * p) - util(2 * p + 1);
                    if w != 0.0 {
                        for (gk, e) in grad.iter_mut().zip(ep) {
                            *gk += w * e;
                        }
                    }
                }
                let scale = 1.0 / (pairs as f32 * cfg.sigma);
                adam_t += 1;
                let (b1, b2) = (0.9f32, 0.999f32);
                let bc1 = 1.0 - b1.powi(adam_t);
                let bc2 = 1.0 - b2.powi(adam_t);
                for k in 0..dim {
                    // Ascension de l'utilité + léger weight decay.
                    let gk = grad[k] * scale - 0.005 * center[k];
                    adam_m[k] = b1 * adam_m[k] + (1.0 - b1) * gk;
                    adam_v[k] = b2 * adam_v[k] + (1.0 - b2) * gk * gk;
                    center[k] += cfg.lr * (adam_m[k] / bc1) / ((adam_v[k] / bc2).sqrt() + 1e-8);
                }
            }
        }

        let gl = GenLog {
            generation: g,
            ticks,
            best_completed: champion_eval.completed,
            best_norm_time: champion_eval.norm_time,
            best_progress: champion_eval.partial_progress,
            panel_size: panel.len(),
            sigma: match cfg.strategy {
                Strategy::MuLambda | Strategy::Apex => sigmas.iter().sum::<f32>() / sigmas.len() as f32,
                _ => cfg.sigma,
            },
        };
        on_gen(&gl);
        log.push(gl);
    }

    TrainOutcome { champion, champion_eval, log, ticks, ticks_to_first_lap }
}


// ───────────────────────────── Fantôme de référence ─────────────────────────────

/// Tour de référence du pilote analytique (« oracle ») : positions image par image à 60 Hz, pour l'afficher
/// comme un fantôme et mesurer l'écart de l'IA à la ligne idéale.
#[derive(Clone, Debug)]
pub struct ReferenceGhost {
    pub frames: Vec<Frame>,
    /// Temps du premier tour (départ arrêté) en secondes.
    pub first_lap_s: f32,
    /// Temps du tour lancé (le plus représentatif du rythme de pointe).
    pub flying_lap_s: Option<f32>,
    pub line: &'static str,
    pub pace: f32,
}

/// Cherche le meilleur oracle (ligne centrale ou courbure minimale, plus grande allure qui finit)
/// et enregistre son parcours. `None` si aucun réglage ne boucle deux tours.
pub fn reference_ghost(track: &Arc<Track>, class: VehicleClass, schema: &ObservationSchema) -> Option<ReferenceGhost> {
    use crate::oracle::{OraclePilot, RacingLine};
    let params = class.params();
    let grip = TireCompound::Medium.grip_and_wear().0;
    let lines = [
        ("centerline", RacingLine::centerline(track, &params, grip)),
        ("min-curvature", RacingLine::min_curvature(track, &params, grip, 7.0, 400)),
    ];
    let mut best: Option<(f32, &'static str, f32, OraclePilot)> = None;
    for (name, line) in lines {
        for pace in [1.0f32, 0.98, 0.96, 0.94, 0.92, 0.9, 0.87, 0.84, 0.8, 0.75, 0.7, 0.6] {
            let pilot = OraclePilot::new(line.clone(), pace);
            let r = run_episode(&pilot, &Scenario::new(track.clone(), class, 2), schema, None);
            if r.finished {
                let t = r.flying_lap_s.unwrap_or(f32::MAX);
                if best.as_ref().is_none_or(|b| t < b.0) {
                    best = Some((t, name, pace, pilot));
                }
                break;
            }
        }
    }
    let (_, line, pace, pilot) = best?;
    let mut frames = Vec::new();
    let r = run_episode(&pilot, &Scenario::new(track.clone(), class, 2), schema, Some((&mut frames, 1)));
    Some(ReferenceGhost {
        frames,
        first_lap_s: r.first_lap_s?,
        flying_lap_s: r.flying_lap_s,
        line,
        pace,
    })
}
