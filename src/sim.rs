use crate::brain::{Activation, Brain, BrainMode, BrainSnapshot};
use crate::rng::FastRng;
use crate::dynamics::{self, DriveEnv};
use crate::observe::{self, MAX_OBS, ObsInput, ObservationSchema};
use crate::track::{SurfaceType, Track};
use glam::Vec2;
use rayon::prelude::*;
use std::time::Instant;

pub const FIXED_DT: f32 = 1.0 / 60.0;
pub const MAX_SKIDMARKS: usize = 2400;
pub const MAX_PARTICLES: usize = 480;
pub const MAX_HEATMAP: usize = 1600;
const HASH_BUCKETS: usize = 2048;
const HASH_MASK: usize = HASH_BUCKETS - 1;
const HASH_CELL_SIZE: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsMode {
    Trajectory,
    F1Collision,
}

impl PhysicsMode {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            PhysicsMode::Trajectory => "Trajectory (Ghost)",
            PhysicsMode::F1Collision => "F1 Real Collisions",
        }
    }
}

/// 6 Distinct Vehicle Classes in the Workshop (from Superkart to F1 Hyper-Aero!).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleClass {
    F1Modern,
    F2Spec,
    GT3,
    LMP1,
    RallyKart,
    Superkart,
}

impl VehicleClass {
    pub const ALL: [VehicleClass; 6] = [
        VehicleClass::F1Modern,
        VehicleClass::F2Spec,
        VehicleClass::GT3,
        VehicleClass::LMP1,
        VehicleClass::RallyKart,
        VehicleClass::Superkart,
    ];

    pub fn name(self) -> &'static str {
        match self {
            VehicleClass::F1Modern => "F1 Hyper",
            VehicleClass::F2Spec => "F2 Spec",
            VehicleClass::GT3 => "GT3 Coupe",
            VehicleClass::LMP1 => "LMP1 Hybrid",
            VehicleClass::RallyKart => "Rally GrpB",
            VehicleClass::Superkart => "Superkart",
        }
    }

    pub fn has_ers(self) -> bool {
        matches!(self, VehicleClass::F1Modern | VehicleClass::LMP1)
    }

    /// Paramètres Apex Dynamics. Caractères voulus :
    /// - F1 / LMP1 / F2 : gros appui, arrière plus adhérent que l'avant (sous-vireuses,
    ///   stables) : glisser coûte du temps, la trajectoire propre gagne ;
    /// - GT3 : peu d'appui, équilibre neutre, un peu de survirage au lever de pied ;
    /// - Rally GrpB : faible adhérence, arrière qui décroche (rear_ratio < 1), forte autorité
    ///   en lacet et glisse peu pénalisante : la dérive contrôlée est la technique rapide ;
    /// - Superkart : beaucoup d'adhérence mécanique, aucun appui, réponse instantanée.
    pub fn params(self) -> crate::dynamics::VehicleParams {
        use crate::dynamics::VehicleParams as P;
        let (max_speed, engine_accel, brake_decel, _, _) = self.specs();
        match self {
            VehicleClass::F1Modern => P { max_speed, engine_accel, brake_decel, mu_lat: 72.0, downforce: 0.0021, wheelbase: 5.0, max_steer: 0.32, steer_rate: 4.2, yaw_tau: 0.06, rear_ratio: 1.12, cornering_stiffness: 46.0, oversteer_gain: 0.25, slide_mu: 0.72, scrub: 0.55 },
            VehicleClass::F2Spec => P { max_speed, engine_accel, brake_decel, mu_lat: 66.0, downforce: 0.0017, wheelbase: 4.9, max_steer: 0.33, steer_rate: 4.0, yaw_tau: 0.065, rear_ratio: 1.07, cornering_stiffness: 40.0, oversteer_gain: 0.35, slide_mu: 0.74, scrub: 0.5 },
            VehicleClass::GT3 => P { max_speed, engine_accel, brake_decel, mu_lat: 61.0, downforce: 0.0008, wheelbase: 4.6, max_steer: 0.36, steer_rate: 3.8, yaw_tau: 0.075, rear_ratio: 0.97, cornering_stiffness: 32.0, oversteer_gain: 0.6, slide_mu: 0.78, scrub: 0.4 },
            VehicleClass::LMP1 => P { max_speed, engine_accel, brake_decel, mu_lat: 70.0, downforce: 0.0019, wheelbase: 5.1, max_steer: 0.31, steer_rate: 4.0, yaw_tau: 0.065, rear_ratio: 1.09, cornering_stiffness: 43.0, oversteer_gain: 0.3, slide_mu: 0.73, scrub: 0.5 },
            VehicleClass::RallyKart => P { max_speed, engine_accel, brake_decel, mu_lat: 52.0, downforce: 0.0002, wheelbase: 4.3, max_steer: 0.44, steer_rate: 5.0, yaw_tau: 0.07, rear_ratio: 0.72, cornering_stiffness: 22.0, oversteer_gain: 2.2, slide_mu: 0.88, scrub: 0.22 },
            VehicleClass::Superkart => P { max_speed, engine_accel, brake_decel, mu_lat: 69.0, downforce: 0.0, wheelbase: 3.6, max_steer: 0.38, steer_rate: 6.0, yaw_tau: 0.045, rear_ratio: 1.0, cornering_stiffness: 52.0, oversteer_gain: 0.6, slide_mu: 0.75, scrub: 0.45 },
        }
    }

    /// Nom court stable (fichiers, rapports).
    pub fn from_slug(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.slug() == s)
    }

    pub fn slug(self) -> &'static str {
        match self {
            VehicleClass::F1Modern => "f1",
            VehicleClass::F2Spec => "f2",
            VehicleClass::GT3 => "gt3",
            VehicleClass::LMP1 => "lmp1",
            VehicleClass::RallyKart => "rally",
            VehicleClass::Superkart => "kart",
        }
    }

    #[inline]
    pub fn specs(self) -> (f32, f32, f32, f32, f32) {
        // (max_speed, accel, brake, turn_rate, base_grip)
        match self {
            VehicleClass::F1Modern => (152.0, 112.0, 185.0, 3.30, 9.8),
            VehicleClass::F2Spec => (136.0, 98.0, 158.0, 3.10, 8.4),
            VehicleClass::GT3 => (128.0, 88.0, 138.0, 2.85, 6.9),
            VehicleClass::LMP1 => (146.0, 118.0, 172.0, 3.15, 9.2),
            VehicleClass::RallyKart => (116.0, 114.0, 142.0, 3.65, 7.4),
            VehicleClass::Superkart => (102.0, 122.0, 155.0, 4.35, 8.8),
        }
    }
}

/// Team Principal Career Mode state (budget & garage upgrades).
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct CareerState {
    pub active: bool,
    pub budget: u32,
    pub engine_lvl: u8, // +4% power per level
    pub aero_lvl: u8,   // +5% grip per level
    pub sensor_lvl: u8, // +20m lidar range per level
    pub tier: u8,       // 1 = F3, 2 = F2, 3 = F1
}

impl Default for CareerState {
    fn default() -> Self {
        Self {
            active: false,
            budget: 2500,
            engine_lvl: 1,
            aero_lvl: 1,
            sensor_lvl: 1,
            tier: 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DriverIdentity {
    pub code: &'static str,
    pub team: &'static str,
    pub color: [f32; 4],
}

pub const CUP_DRIVERS: [DriverIdentity; 20] = [
    DriverIdentity { code: "APX", team: "Apex Gold", color: [1.00, 0.82, 0.16, 1.0] },
    DriverIdentity { code: "NEO", team: "Apex Gold", color: [0.95, 0.72, 0.12, 1.0] },
    DriverIdentity { code: "LEC", team: "Scuderia", color: [0.95, 0.15, 0.20, 1.0] },
    DriverIdentity { code: "HAM", team: "Scuderia", color: [0.88, 0.12, 0.18, 1.0] },
    DriverIdentity { code: "VER", team: "Cobalt Bull", color: [0.16, 0.36, 0.96, 1.0] },
    DriverIdentity { code: "TSU", team: "Cobalt Bull", color: [0.22, 0.42, 0.98, 1.0] },
    DriverIdentity { code: "NOR", team: "Papaya GP", color: [1.00, 0.52, 0.08, 1.0] },
    DriverIdentity { code: "PIA", team: "Papaya GP", color: [0.96, 0.46, 0.06, 1.0] },
    DriverIdentity { code: "RUS", team: "Silver Arrow", color: [0.76, 0.84, 0.88, 1.0] },
    DriverIdentity { code: "ANT", team: "Silver Arrow", color: [0.68, 0.78, 0.84, 1.0] },
    DriverIdentity { code: "ALO", team: "Emerald F1", color: [0.10, 0.76, 0.56, 1.0] },
    DriverIdentity { code: "STR", team: "Emerald F1", color: [0.08, 0.68, 0.50, 1.0] },
    DriverIdentity { code: "GAS", team: "Alpine", color: [0.18, 0.68, 0.98, 1.0] },
    DriverIdentity { code: "DOO", team: "Alpine", color: [0.95, 0.38, 0.72, 1.0] },
    DriverIdentity { code: "SAI", team: "Williams", color: [0.10, 0.52, 0.92, 1.0] },
    DriverIdentity { code: "ALB", team: "Williams", color: [0.15, 0.58, 0.95, 1.0] },
    DriverIdentity { code: "OCO", team: "Haas", color: [0.90, 0.92, 0.95, 1.0] },
    DriverIdentity { code: "BEA", team: "Haas", color: [0.82, 0.85, 0.90, 1.0] },
    DriverIdentity { code: "HUL", team: "Sauber", color: [0.22, 0.94, 0.32, 1.0] },
    DriverIdentity { code: "BOR", team: "Sauber", color: [0.18, 0.86, 0.28, 1.0] },
];

pub const F1_POINTS: [u32; 10] = [25, 18, 15, 12, 10, 8, 6, 4, 2, 1];

#[derive(Clone, Debug)]
pub struct CupStandingsEntry {
    pub driver_idx: usize,
    pub code: String,
    pub team: String,
    pub points: u32,
    pub wins: u32,
}

#[derive(Clone, Debug)]
pub struct CupState {
    pub active: bool,
    pub round: usize,
    pub total_rounds: usize,
    pub target_laps: u32,
    pub race_finished: bool,
    pub standings: Vec<CupStandingsEntry>,
    pub live_order: Vec<usize>,
}

impl CupState {
    pub fn new(total_rounds: usize) -> Self {
        let standings = CUP_DRIVERS
            .iter()
            .enumerate()
            .map(|(i, d)| CupStandingsEntry {
                driver_idx: i,
                code: d.code.to_string(),
                team: d.team.to_string(),
                points: 0,
                wins: 0,
            })
            .collect();
        Self {
            active: false,
            round: 0,
            total_rounds,
            target_laps: 3,
            race_finished: false,
            standings,
            live_order: (0..20).collect(),
        }
    }
}

/// Stratégie d'évolution du jeu. Toutes évaluent la population sous des conditions identiques ;
/// `Darwin` est l'algorithme historique, les deux ES viennent du labo (`apex_lab compare`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvoStrategy {
    /// Optimiseur hybride unique du jeu : quatre opérateurs dont les proportions s'adaptent seules.
    Apex,
    Darwin,
    MuLambda,
    Mirrored,
}

impl EvoStrategy {
    pub const ALL: [EvoStrategy; 4] = [EvoStrategy::Apex, EvoStrategy::MuLambda, EvoStrategy::Mirrored, EvoStrategy::Darwin];
    pub fn name(self) -> &'static str {
        match self {
            EvoStrategy::Apex => "Apex Evolution",
            EvoStrategy::Darwin => "Darwin",
            EvoStrategy::MuLambda => "μ+λ ES",
            EvoStrategy::Mirrored => "Mirrored ES",
        }
    }
    pub fn blurb(self) -> &'static str {
        match self {
            EvoStrategy::Apex => "One optimiser, five operators: local mutation, mirrored search around the elite centre, neuron-level crossover, sparse gene mutation and drift along the elite centre's last move. Their shares adapt to whichever is winning.",
            EvoStrategy::Darwin => "Elites, crossover and multi-scale mutations (v4 classic).",
            EvoStrategy::MuLambda => "Best drivers breed; each carries its own self-adapting mutation step. Fastest in our tests.",
            EvoStrategy::Mirrored => "Paired opposite perturbations, rank-based update. Smooth and steady.",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SimConfig {
    pub population: usize,
    pub num_rays: usize,
    pub ray_fov_deg: f32,
    pub ray_max_dist: f32,
    pub hidden_layers: Vec<usize>,
    pub activation: Activation,
    pub brain_mode: BrainMode,
    pub vehicle_class: VehicleClass,
    pub elite_count: usize,
    pub mutation_rate: f32,
    pub mutation_strength: f32,
    pub auto_gen_time: bool,
    pub target_laps_per_gen: f32,
    pub max_gen_time: f32,
    pub stall_timeout: f32,
    pub adaptive_mutation: bool,
    pub live_culling: bool,
    /// Élimination par rang en cours de génération (ES uniquement). Faux = ancienne règle (retard d'un quart de tour
    /// sur le leader), gardée pour reproduire les anciennes mesures.
    pub racing_cull: bool,
    pub physics_mode: PhysicsMode,
    /// AI Coach Reward Designer weights (0.0..=2.0)
    pub coach_aggression: f32,
    pub coach_smoothness: f32,
    pub tire_compound: TireCompound,
    pub weather_enabled: bool,
    pub punitive_physics: bool,
    pub battle_royale: bool,
    pub color_by_species: bool,
    /// Multi-Circuit Generalist Training: rotates circuits automatically without resetting brains!
    pub generalist_mode: bool,
    /// Injects subtle live grip micro-modifications (+/- 6%) to test true AI intelligence vs overfitting!
    pub micro_perturbations: bool,
    /// Fréquence de décision des cerveaux (Hz), IDENTIQUE pour toute la population quel que
    /// soit son effectif, son rang ou la caméra (P0-01). Physique toujours à 60 Hz.
    pub control_hz: u32,
    pub evo_strategy: EvoStrategy,
    /// Graine racine de l'évolution (reproductibilité).
    pub seed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TireCompound {
    Soft,
    Medium,
    Hard,
}

impl TireCompound {
    pub const ALL: [TireCompound; 3] = [TireCompound::Soft, TireCompound::Medium, TireCompound::Hard];

    pub fn slug(self) -> &'static str {
        match self {
            TireCompound::Soft => "soft",
            TireCompound::Medium => "medium",
            TireCompound::Hard => "hard",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.slug() == s)
    }
    pub fn name(self) -> &'static str {
        match self {
            TireCompound::Soft => "Soft (Red)",
            TireCompound::Medium => "Med (Yel)",
            TireCompound::Hard => "Hard (Wht)",
        }
    }
    #[inline]
    pub fn grip_and_wear(self) -> (f32, f32) {
        // (initial_grip_mult, wear_per_second)
        match self {
            TireCompound::Soft => (1.10, 0.0055),
            TireCompound::Medium => (1.00, 0.0028),
            TireCompound::Hard => (0.93, 0.0012),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SectorPopup {
    pub sector: u8, // 1, 2, or 3
    pub time: f32,
    pub delta: f32,
    /// 0 = Purple (All-Time Best), 1 = Green (Personal Best), 2 = Yellow (Slower)
    pub kind: u8,
    pub age: f32,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            population: 150,
            num_rays: 9,
            ray_fov_deg: 180.0,
            ray_max_dist: 185.0,
            hidden_layers: vec![16, 10],
            activation: Activation::Tanh,
            brain_mode: BrainMode::Mlp,
            vehicle_class: VehicleClass::F1Modern,
            elite_count: 14,
            mutation_rate: 0.14,
            mutation_strength: 0.28,
            auto_gen_time: true,
            target_laps_per_gen: 1.35,
            max_gen_time: 45.0,
            stall_timeout: 2.8,
            adaptive_mutation: true,
            live_culling: true,
            racing_cull: true,
            physics_mode: PhysicsMode::Trajectory,
            coach_aggression: 1.0,
            coach_smoothness: 1.0,
            tire_compound: TireCompound::Soft,
            weather_enabled: false,
            punitive_physics: false,
            battle_royale: false,
            color_by_species: false,
            generalist_mode: false,
            micro_perturbations: false,
            control_hz: 30,
            evo_strategy: EvoStrategy::Apex,
            seed: 0xA9E0_2026_C0DE_CAFE,
        }
    }
}

impl SimConfig {
    /// Schéma d'observation courant (rayons + entrées dérivées v2).
    pub fn schema(&self) -> ObservationSchema {
        ObservationSchema { num_rays: self.num_rays.clamp(3, 24), fov_deg: self.ray_fov_deg, max_dist: self.ray_max_dist }
    }

    pub fn layer_sizes(&self) -> Vec<usize> {
        let mut v = Vec::with_capacity(self.hidden_layers.len() + 2);
        v.push(self.schema().input_len());
        v.extend_from_slice(&self.hidden_layers);
        v.push(3); // steer, throttle, ers_boost
        v
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerInput {
    pub steer: f32,
    pub throttle: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CarInstance {
    pub pos: [f32; 2],
    pub angle: f32,
    pub speed_norm: f32,
    pub color: [f32; 4],
    pub flags: [f32; 4],
    /// Niveau de la voiture (0 sol, 1 pont) : les voitures de sol passent sous le tablier au rendu.
    pub level: f32,
    pub _pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SegmentInstance {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub width: f32,
    pub _pad: f32,
    pub color: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct GenStats {
    pub best_fitness: f32,
    pub avg_fitness: f32,
    /// Meilleur tour valide de cette génération (s), s'il y en a un.
    pub best_lap: Option<f32>,
    /// Part de la population ayant bouclé au moins un tour.
    pub finisher_rate: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct GhostFrame {
    pub pos: Vec2,
    pub angle: f32,
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max_life: f32,
    width: f32,
    color: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct Car {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub angular_vel: f32,
    pub speed: f32,
    pub lateral_speed: f32,
    pub steer: f32,
    pub throttle: f32,
    pub last_steer_cmd: f32,
    pub last_throttle_cmd: f32,
    pub last_ers_cmd: f32,
    pub alive: bool,
    pub is_elite: bool,
    pub surface: SurfaceType,
    pub fitness: f32,
    pub last_progress: f32,
    pub total_progress: f32,
    pub max_progress: f32,
    pub stall_timer: f32,
    pub laps: u32,
    pub current_lap_time: f32,
    pub best_lap_time: Option<f32>,
    pub time_alive: f32,
    pub speed_accum: f32,
    pub steer_jerk: f32,
    pub tire_wear: f32,
    pub wing_damage: f32,
    pub pit_timer: f32,
    pub ers_battery: f32, // 0.0..=1.0
    pub ers_active: bool,
    pub species_id: u8,
    pub mem: [f32; 2], // Recurrent memory state!
    pub current_sector: u8,
    pub sector_timer: f32,
    pub best_sectors: [Option<f32>; 3],
    pub last_sector_split: Option<(u8, f32)>,
    pub crashed_this_tick: bool,
    pub lap_completed_this_tick: bool,
    pub drifting: bool,
    pub in_slipstream: bool,
    pub team_color: Option<[f32; 4]>,
    pub driver_idx: Option<usize>,
    pub custom_code: Option<String>,
    pub finished_cup: bool,
    pub finish_time: f32,
    pub prev_pos: Vec2,
    /// Continuous per-car trajectory (fixes zig-zag ghost line completely!).
    pub trace: Vec<GhostFrame>,
    pub brain: Brain,
    /// Projection continue sur la ligne centrale (indice d'échantillon).
    pub track_idx: usize,
    /// Niveau de la piste sous la voiture (0 sol, 1 pont) : sert au rendu (les voitures de sol passent sous le tablier).
    pub level: u8,
    pub track_ready: bool,
    /// Temps écoulé depuis le dernier franchissement de ligne, en ticks fractionnaires.
    pub lap_clock: f64,
    /// Nombre de décisions prises (la première a lieu au tick 0).
    pub decisions: u32,
    /// Dernière observation réellement fournie au cerveau (inspecteur fidèle).
    pub last_obs: [f32; MAX_OBS],
    pub obs_len: u8,
    /// Pas de mutation propre à l'individu ((μ+λ)-ES auto-adaptatif).
    pub es_sigma: f32,
    /// Opérateur d'Apex Evolution qui a produit ce candidat (255 = élite / hors Apex).
    pub es_op: u8,
}

impl Car {
    fn new(pos: Vec2, angle: f32, brain: Brain, is_elite: bool) -> Self {
        Self {
            pos,
            vel: Vec2::ZERO,
            angle,
            angular_vel: 0.0,
            speed: 0.0,
            lateral_speed: 0.0,
            steer: 0.0,
            throttle: 0.0,
            last_steer_cmd: 0.0,
            last_throttle_cmd: 0.0,
            last_ers_cmd: 0.0,
            alive: true,
            is_elite,
            surface: SurfaceType::Asphalt,
            fitness: 0.0,
            last_progress: 0.0,
            total_progress: 0.0,
            max_progress: 0.0,
            stall_timer: 0.0,
            laps: 0,
            current_lap_time: 0.0,
            best_lap_time: None,
            time_alive: 0.0,
            speed_accum: 0.0,
            steer_jerk: 0.0,
            tire_wear: 0.0,
            wing_damage: 0.0,
            pit_timer: 0.0,
            ers_battery: 1.0,
            ers_active: false,
            species_id: 0,
            mem: [0.0; 2],
            current_sector: 0,
            sector_timer: 0.0,
            best_sectors: [None; 3],
            last_sector_split: None,
            crashed_this_tick: false,
            lap_completed_this_tick: false,
            drifting: false,
            in_slipstream: false,
            team_color: None,
            driver_idx: None,
            custom_code: None,
            finished_cup: false,
            finish_time: 0.0,
            prev_pos: pos,
            trace: Vec::new(),
            brain,
            track_idx: 0,
            level: 0,
            track_ready: false,
            lap_clock: 0.0,
            decisions: 0,
            last_obs: [0.0; MAX_OBS],
            obs_len: 0,
            es_sigma: 0.08,
            es_op: 255,
        }
    }
}

struct SpatialHash {
    head: [i32; HASH_BUCKETS],
    next: Vec<i32>,
}

impl SpatialHash {
    fn new(cap: usize) -> Self {
        Self {
            head: [-1; HASH_BUCKETS],
            next: vec![-1; cap],
        }
    }

    #[inline]
    fn hash_cell(cx: i32, cy: i32) -> usize {
        ((cx.wrapping_mul(73856093) ^ cy.wrapping_mul(19349663)) as usize) & HASH_MASK
    }

    fn rebuild(&mut self, cars: &[Car]) {
        self.head.fill(-1);
        if self.next.len() < cars.len() {
            self.next.resize(cars.len(), -1);
        }
        for (i, c) in cars.iter().enumerate() {
            if !c.alive {
                continue;
            }
            let cx = (c.pos.x / HASH_CELL_SIZE).floor() as i32;
            let cy = (c.pos.y / HASH_CELL_SIZE).floor() as i32;
            let h = Self::hash_cell(cx, cy);
            self.next[i] = self.head[h];
            self.head[h] = i as i32;
        }
    }
}

pub struct Simulation {
    pub config: SimConfig,
    pub cars: Vec<Car>,
    pub player_car: Option<Car>,
    /// Temps passé hors course par la voiture du joueur : au bout d'une seconde elle réapparaît sur la piste.
    pub player_dead_t: f32,
    pub cup: CupState,
    pub career: CareerState,
    pub weather_wetness: f32, // 0.0 = Dry .. 1.0 = Heavy Storm
    weather_phase: f32,
    pub safety_car_timer: f32,
    pub br_countdown: f32,
    pub boss_mode: bool,
    pub species_counts: [usize; 6],
    pub imitation_dataset: Vec<(Vec<f32>, f32, f32)>,
    pub leader_speed_trace: Vec<(f32, f32)>,
    pub best_speed_trace: Vec<(f32, f32)>,
    pub event_elim: bool,
    pub generation: u32,
    pub gen_time: f32,
    pub effective_gen_time: f32,
    pub auto_time_tag: &'static str,
    best_fitness_this_gen: f32,
    last_progress_time: f32,
    pub pending_track_rotation: bool,
    pub circuits_mastered: u32,
    pub grip_perturbation: f32,
    pub alive_count: usize,
    pub leader_idx: usize,
    pub selected_idx: Option<usize>,

    // Darwin Prime v2: Hall-of-Fame + Qualifying Mode + Live Culling
    pub hall_of_fame: Vec<(f32, Brain)>,
    pub qualifying_mode: bool,
    pub culled_this_gen: usize,
    cull_timer: f32,
    pub all_time_best_fitness: f32,
    pub all_time_best_lap: Option<f32>,
    pub all_time_best_sectors: [Option<f32>; 3],
    pub sector_popup: Option<SectorPopup>,
    pub champion_brain: Option<Brain>,
    pub stagnation_gens: u32,
    pub effective_mutation_rate: f32,
    pub history: Vec<GenStats>,

    // Ghost replay & Best Lap Replay (continuous single-car trace — ZERO zig-zag!)
    pub best_ghost: Vec<GhostFrame>,
    /// Fantôme du pilote analytique de référence (tour 1 et 2 depuis l'arrêt), 60 Hz.
    pub oracle_ghost: Vec<(Vec2, f32, f32)>,
    pub oracle_first_lap_s: Option<f32>,
    pub oracle_flying_lap_s: Option<f32>,
    pub show_oracle: bool,
    ghost_tick_idx: usize,
    pub replay_mode: bool,

    // F1 "Lights Out" Start Sequence (0 = inactive, 1..=5 = red lights lit, 6 = GO flash)
    pub lights_stage: u8,
    pub lights_timer: f32,

    // Visual Juice buffers
    pub skidmarks: Vec<SegmentInstance>,
    skid_cursor: usize,
    pub heatmap: Vec<SegmentInstance>,
    heatmap_cursor: usize,
    particles: Vec<Particle>,
    top_ribbons: [Vec<Vec2>; 3],
    /// Voiture suivie par chaque ruban (stable : ne change que sur dépassement net).
    ribbon_cars: [usize; 3],
    /// Temps depuis le dernier changement de leader (s).
    leader_dwell: f32,
    pub leader_rays: Vec<SegmentInstance>,
    pub leader_snapshot: BrainSnapshot,

    // Audio events
    pub event_lap: bool,
    pub event_record: bool,
    pub event_crash: bool,
    pub event_beep_red: bool,
    pub event_beep_go: bool,

    pub last_tick_us: f32,
    pub total_ticks: u64,
    /// Travail de simulation cumulé : somme, à chaque tick, du nombre de voitures encore en course. C'est l'unité de
    /// coût de l'évolution (le temps machine suit ce nombre), donc celle des comparaisons à budget égal.
    pub car_ticks: u64,

    spatial: SpatialHash,
    rng: FastRng,
    /// Flux aléatoire réservé aux effets visuels : les FX ne modifient jamais l'évolution.
    fx_rng: FastRng,
    /// État de l'ES miroir : centre des paramètres, moments d'Adam, compteur.
    es_center: Option<Vec<f32>>,
    es_m: Vec<f32>,
    es_v: Vec<f32>,
    es_t: i32,
    /// Graine de la génération courante (perturbations reproductibles par paire).
    es_gen_seed: u64,
    es_pairs: usize,
    /// Parts des quatre opérateurs d'Apex Evolution (local, centre miroir, croisement, gènes, dérive), somme = 1.
    pub apex_p: [f32; 5],
    /// Taux de succès lissés par opérateur (moyenne mobile exponentielle sur les générations).
    apex_ema: [f32; 5],
}

impl Simulation {
    pub fn new(config: SimConfig, track: &Track) -> Self {
        let mut rng = FastRng::new(config.seed);
        let (start_pos, start_angle) = track.start_pose();

        let mut cars = Vec::with_capacity(config.population);
        for _ in 0..config.population {
            let brain = Self::make_fresh_brain(&config, &mut rng);
            cars.push(Car::new(start_pos, start_angle, brain, false));
        }

        let effective_mutation_rate = config.mutation_rate;
        let alive_count = cars.len();
        Self {
            config,
            cars,
            player_car: None,
            player_dead_t: 0.0,
            cup: CupState::new(6),
            career: CareerState::default(),
            weather_wetness: 0.0,
            weather_phase: 0.0,
            safety_car_timer: 0.0,
            br_countdown: 10.0,
            boss_mode: false,
            species_counts: [0; 6],
            imitation_dataset: Vec::with_capacity(2000),
            leader_speed_trace: Vec::with_capacity(256),
            best_speed_trace: Vec::with_capacity(256),
            event_elim: false,
            generation: 1,
            gen_time: 0.0,
            effective_gen_time: (track.total_length / 82.0).clamp(12.0, 55.0) * 0.45 + 3.0,
            auto_time_tag: "EXPLORE",
            best_fitness_this_gen: 0.0,
            last_progress_time: 0.0,
            pending_track_rotation: false,
            circuits_mastered: 0,
            grip_perturbation: 1.0,
            alive_count,
            leader_idx: 0,
            selected_idx: None,
            hall_of_fame: Vec::with_capacity(8),
            qualifying_mode: false,
            culled_this_gen: 0,
            cull_timer: 0.0,
            all_time_best_fitness: 0.0,
            all_time_best_lap: None,
            all_time_best_sectors: [None; 3],
            sector_popup: None,
            champion_brain: None,
            stagnation_gens: 0,
            effective_mutation_rate,
            history: Vec::with_capacity(256),
            best_ghost: Vec::new(),
            oracle_ghost: Vec::new(),
            oracle_first_lap_s: None,
            oracle_flying_lap_s: None,
            show_oracle: false,
            ghost_tick_idx: 0,
            replay_mode: false,
            lights_stage: 0,
            lights_timer: 0.0,
            skidmarks: Vec::with_capacity(MAX_SKIDMARKS),
            skid_cursor: 0,
            heatmap: Vec::with_capacity(MAX_HEATMAP),
            heatmap_cursor: 0,
            particles: Vec::with_capacity(MAX_PARTICLES),
            top_ribbons: [Vec::with_capacity(48), Vec::with_capacity(48), Vec::with_capacity(48)],
            ribbon_cars: [usize::MAX; 3],
            leader_dwell: 0.0,
            leader_rays: Vec::new(),
            leader_snapshot: BrainSnapshot::default(),
            event_lap: false,
            event_record: false,
            event_crash: false,
            event_beep_red: false,
            event_beep_go: false,
            last_tick_us: 0.0,
            total_ticks: 0,
            car_ticks: 0,
            spatial: SpatialHash::new(1024),
            rng,
            fx_rng: FastRng::new(0xF1F1_2026),
            es_center: None,
            es_m: Vec::new(),
            es_v: Vec::new(),
            es_t: 0,
            es_gen_seed: 0,
            es_pairs: 0,
            apex_p: APEX_P0,
            apex_ema: [0.12; 5],
        }
    }

    fn make_fresh_brain(config: &SimConfig, rng: &mut FastRng) -> Brain {
        match config.brain_mode {
            BrainMode::Mlp => Brain::new_random(config.layer_sizes(), config.activation, rng),
            BrainMode::Neat => Brain::new_neat(config.schema().input_len(), 2, config.activation, rng),
        }
    }

    /// Transfers the ENTIRE existing evolved population onto a brand-new circuit WITHOUT resetting brains!
    /// Enables Multi-Circuit Generalist AI Training & instant intelligence transfer testing!
    pub fn transfer_population_to_track(&mut self, track: &Track) {
        // Les fitness de deux pistes ne sont pas comparables : archive et records repartent.
        self.hall_of_fame.clear();
        self.champion_brain = None;
        self.cup.active = false;
        self.replay_mode = false;
        let (start_pos, start_angle) = track.start_pose();
        for (i, car) in self.cars.iter_mut().enumerate() {
            let brain = car.brain.clone();
            let elite = car.is_elite;
            let (pos, angle) = if self.config.physics_mode == PhysicsMode::F1Collision && i < 40 {
                Self::grid_pose(track, i)
            } else {
                (start_pos, start_angle)
            };
            *car = Car::new(pos, angle, brain, elite);
        }
        if self.player_car.is_some() {
            self.spawn_player(track);
        }
        self.gen_time = 0.0;
        self.best_fitness_this_gen = 0.0;
        self.last_progress_time = 0.0;
        self.all_time_best_fitness = 0.0;
        self.all_time_best_lap = None;
        self.all_time_best_sectors = [None; 3];
        self.best_ghost.clear();
        self.skidmarks.clear();
        self.skid_cursor = 0;
        self.heatmap.clear();
        self.heatmap_cursor = 0;
        self.particles.clear();
        for r in &mut self.top_ribbons {
            r.clear();
        }
        self.alive_count = self.cars.len();
        self.leader_idx = 0;
        self.ribbon_cars = [usize::MAX; 3];
        self.leader_dwell = 0.0;
        self.selected_idx = None;
        self.pending_track_rotation = false;
        let (eff_t, tag) = self.compute_adaptive_gen_time(track);
        self.effective_gen_time = eff_t;
        self.auto_time_tag = tag;
    }

    /// Imitation Learning ("Learn From Me"): trains an MLP from recorded player driving samples
    /// via fast Rust backpropagation and seeds the population with it!
    pub fn train_from_imitation(&mut self, track: &Track) -> Result<usize, String> {
        let samples = self.imitation_dataset.len();
        if samples < 30 {
            return Err("Drive at least a few seconds first (WASD) to record samples!".to_string());
        }
        self.config.brain_mode = BrainMode::Mlp;
        let mut brain = Brain::new_random(self.config.layer_sizes(), self.config.activation, &mut self.rng);
        let want = self.config.schema().input_len();
        let data: Vec<_> = self.imitation_dataset.iter().filter(|d| d.0.len() == want).cloned().collect();
        if data.len() < 30 {
            return Err("Échantillons enregistrés sous un autre schéma : reconduisez quelques secondes.".to_string());
        }
        brain.train_imitation_sgd(&data, 14, 0.018);
        self.inject_brain(brain, track)?;
        Ok(data.len())
    }

    /// Launches a Boss Fight: forges a Hyper-Trained Boss AI (neon purple/gold) and puts you on the grid!
    pub fn start_boss_fight(&mut self, track: &Track) {
        let boss_brain = self.quick_warmup_brain(track);
        self.cup.active = true;
        self.boss_mode = true;
        self.cup.round = 0;
        self.cup.total_rounds = 1;
        self.cup.race_finished = false;
        self.config.physics_mode = PhysicsMode::F1Collision;

        self.cars.clear();
        let (pos, angle) = Self::grid_pose(track, 0);
        let mut boss = Car::new(pos, angle, boss_brain, true);
        boss.team_color = Some([0.78, 0.25, 1.0, 1.0]); // Electric Boss Purple!
        boss.driver_idx = Some(0);
        boss.custom_code = Some("BOS".to_string());
        self.cars.push(boss);

        // Add 3 wingman AIs
        for (slot, driver) in CUP_DRIVERS.iter().enumerate().take(4).skip(1) {
            let (p, a) = Self::grid_pose(track, slot);
            let mut b = self.cars[0].brain.clone();
            b.mutate(0.06, 0.05, &mut self.rng);
            let mut c = Car::new(p, a, b, false);
            c.team_color = Some(driver.color);
            c.driver_idx = Some(slot);
            self.cars.push(c);
        }
        self.cup.live_order = (0..self.cars.len()).collect();
        self.spawn_player(track);
        self.trigger_lights_out();
    }

    pub fn trigger_lights_out(&mut self) {
        self.lights_stage = 1;
        self.lights_timer = 0.0;
        self.event_beep_red = true;
    }

    pub fn is_lights_holding(&self) -> bool {
        self.lights_stage >= 1 && self.lights_stage <= 5
    }

    /// Advances the F1 5-red-lights countdown sequence in real-time `dt`.
    pub fn update_lights(&mut self, dt: f32) {
        if self.lights_stage == 0 {
            return;
        }
        self.lights_timer += dt;
        if self.lights_stage <= 5 {
            if self.lights_timer >= 0.55 {
                self.lights_timer = 0.0;
                self.lights_stage += 1;
                if self.lights_stage <= 5 {
                    self.event_beep_red = true;
                } else {
                    self.event_beep_go = true; // LIGHTS OUT AND AWAY WE GO!
                }
            }
        } else if self.lights_stage == 6 && self.lights_timer >= 1.1 {
            self.lights_stage = 0;
        }
    }

    fn grid_pose(track: &Track, slot: usize) -> (Vec2, f32) {
        let row = (slot / 2) as f32;
        let side = if slot.is_multiple_of(2) { -1.0 } else { 1.0 };
        let back_m = 4.0 + row * 10.5 + if slot % 2 == 1 { 3.5 } else { 0.0 };
        let t = (1.0 - back_m / track.total_length).rem_euclid(1.0);
        let sample = track.sample_at_progress(t);
        let normal = Vec2::new(-sample.tangent.y, sample.tangent.x);
        let lat_offset = side * (sample.half_width * 0.34).min(6.5);
        let pos = sample.pos + normal * lat_offset;
        let angle = sample.tangent.y.atan2(sample.tangent.x);
        (pos, angle)
    }

    /// Démarre une course en ligne **identique sur chaque machine**. La simulation est déterministe (voir
    /// `state_hash`) : si tous les pairs partent du même état, ils obtiennent la même course sans rien échanger
    /// pendant son déroulement. Tout ce qui pouvait différer d'une machine à l'autre est donc fixé ici :
    /// générateur aléatoire (graine partagée), compteur de ticks (phase de décision des cerveaux), génération,
    /// réglages de simulation qui touchent la course, cerveau de base des voitures de complément.
    pub fn start_online_race(
        &mut self,
        track: &Track,
        entries: &[(String, Brain)],
        vehicle_class: VehicleClass,
        tire: TireCompound,
        control_hz: u32,
        seed: u64,
    ) {
        let default = SimConfig::default();
        self.config.num_rays = default.num_rays;
        self.config.ray_fov_deg = default.ray_fov_deg;
        self.config.ray_max_dist = default.ray_max_dist;
        self.config.brain_mode = BrainMode::Mlp;
        self.config.vehicle_class = vehicle_class;
        self.config.tire_compound = tire;
        self.config.control_hz = control_hz;
        self.config.weather_enabled = false;
        self.config.punitive_physics = false;
        self.config.battle_royale = false;
        self.config.micro_perturbations = false;
        self.config.generalist_mode = false;
        self.config.stall_timeout = default.stall_timeout;
        self.rng = FastRng::new(seed);
        self.total_ticks = 0;
        self.generation = 0;
        self.boss_mode = false;
        self.player_car = None;
        // Les voitures de complément sont des mutations d'un cerveau de base : le même chez tous les pairs.
        self.champion_brain = entries.first().map(|e| e.1.clone());
        self.cup = CupState::new(1);
        self.start_cup_race(track, 0, 1, entries);
    }

    /// Launches a 20-car Grand Prix Cup race, loading any saved AI Garage teams onto the grid!
    pub fn start_cup_race(
        &mut self,
        track: &Track,
        round: usize,
        total_rounds: usize,
        garage_brains: &[(String, Brain)],
    ) {
        // Le cerveau de base est préparé AVANT d'activer la Cup : le warmup tourne dans une
        // simulation temporaire et ne peut plus désactiver la course (P0-09).
        let expected_in = self.config.schema().input_len();
        let seed_brain = match &self.champion_brain {
            Some(b) if b.input_size() == expected_in => b.clone(),
            _ => garage_brains
                .iter()
                .find(|(_, b)| b.input_size() == expected_in)
                .map(|(_, b)| b.clone())
                .unwrap_or_else(|| self.quick_warmup_brain(track)),
        };
        self.cup.active = true;
        self.cup.round = round;
        self.cup.total_rounds = total_rounds;
        self.cup.race_finished = false;
        self.replay_mode = false;
        self.config.physics_mode = PhysicsMode::F1Collision;

        self.cars.clear();
        for (slot, drv) in CUP_DRIVERS.iter().enumerate() {
            let (pos, angle) = Self::grid_pose(track, slot);
            // Pit saved Garage AI champions into the top slots if compatible!
            let (brain, custom_code) = if let Some((gname, gbrain)) = garage_brains.get(slot) {
                if gbrain.input_size() == expected_in {
                    let tag: String = gname
                        .chars()
                        .filter(|c| c.is_alphanumeric())
                        .take(3)
                        .collect::<String>()
                        .to_uppercase();
                    // Deux pilotes du garage ne doivent jamais partager le même code à 3 lettres.
                    let taken = self.cars.iter().any(|c| c.custom_code.as_deref() == Some(tag.as_str()));
                    (gbrain.clone(), Some(if tag.is_empty() || taken { drv.code.to_string() } else { tag }))
                } else {
                    let mut b = seed_brain.clone();
                    if slot > 0 {
                        b.mutate(0.08, 0.02 + slot as f32 * 0.005, &mut self.rng);
                    }
                    (b, None)
                }
            } else {
                let mut b = seed_brain.clone();
                if slot > 0 {
                    b.mutate(0.08, 0.02 + slot as f32 * 0.005, &mut self.rng);
                }
                (b, None)
            };

            let mut car = Car::new(pos, angle, brain, slot < 3);
            car.team_color = Some(drv.color);
            car.driver_idx = Some(slot);
            car.custom_code = custom_code.clone();
            if let Some(code) = custom_code
                && let Some(st) = self.cup.standings.iter_mut().find(|s| s.driver_idx == slot) {
                    st.code = code;
                    st.team = "My AI Garage".to_string();
                }

            self.cars.push(car);
        }

        self.cup.live_order = (0..self.cars.len()).collect();
        self.gen_time = 0.0;
        self.best_fitness_this_gen = 0.0;
        self.last_progress_time = 0.0;
        let (eff_t, tag) = self.compute_adaptive_gen_time(track);
        self.effective_gen_time = eff_t;
        self.auto_time_tag = tag;
        self.alive_count = self.cars.len();
        self.leader_idx = 0;
        self.ribbon_cars = [usize::MAX; 3];
        self.leader_dwell = 0.0;
        self.selected_idx = None;
        self.skidmarks.clear();
        self.skid_cursor = 0;
        self.particles.clear();
        for r in &mut self.top_ribbons {
            r.clear();
        }
        self.trigger_lights_out();
    }

    /// Prépare un cerveau de base quand aucun champion n'existe : entraînement court dans une
    /// simulation TEMPORAIRE (l'état de la partie n'est pas touché), budget fixe en ticks
    /// (indépendant de la machine, P0-08).
    fn quick_warmup_brain(&mut self, track: &Track) -> Brain {
        let mut cfg = self.config.clone();
        cfg.population = 220;
        cfg.physics_mode = PhysicsMode::Trajectory;
        cfg.battle_royale = false;
        let mut tmp = Simulation::new(cfg, track);
        let mut steps = 0u32;
        while tmp.all_time_best_lap.is_none() && tmp.generation < 35 && steps < 9000 {
            tmp.step(track, false, PlayerInput::default());
            steps += 1;
        }
        let best = tmp
            .champion_brain
            .clone()
            .or_else(|| tmp.cars.iter().max_by(|a, b| a.fitness.total_cmp(&b.fitness)).map(|c| c.brain.clone()))
            .unwrap_or_else(|| Self::make_fresh_brain(&self.config, &mut self.rng));
        self.champion_brain = Some(best.clone());
        best
    }

    pub fn spawn_player(&mut self, track: &Track) {
        let (start_pos, start_angle) = track.start_pose();
        let dummy_brain = Brain::new_random(vec![2, 2], Activation::Tanh, &mut self.rng);
        self.player_car = Some(Car::new(start_pos, start_angle, dummy_brain, true));
    }

    /// Documentation (`NEUROAPEX_PLAYER_AT=x,y,niveau,recul`) : pose la voiture du joueur sur la ligne centrale, `back` échantillons
    /// avant l'échantillon du niveau donné le plus proche de `near`, déjà lancée à `speed` (pour photographier un endroit précis de
    /// la piste : un croisement, avec la voiture au sol ou sur le pont).
    pub fn place_player_near(&mut self, track: &Track, near: Vec2, level: u8, back: usize, speed: f32) {
        let m = track.samples.len();
        let Some(idx) = (0..m)
            .filter(|&i| track.samples[i].level == level)
            .min_by(|&a, &b| track.samples[a].pos.distance_squared(near).total_cmp(&track.samples[b].pos.distance_squared(near)))
        else {
            return;
        };
        if let Some(car) = self.player_car.as_mut() {
            let s = track.samples[(idx + m - back % m) % m];
            car.pos = s.pos;
            car.prev_pos = s.pos;
            car.angle = s.tangent.y.atan2(s.tangent.x);
            car.vel = s.tangent * speed;
            car.speed = speed;
            car.track_ready = false;
        }
    }

    pub fn despawn_player(&mut self) {
        self.player_car = None;
    }

    pub fn reset_evolution(&mut self, track: &Track) {
        self.cup.active = false;
        self.replay_mode = false;
        self.lights_stage = 0;
        let (start_pos, start_angle) = track.start_pose();
        self.cars.clear();
        self.cars.reserve(self.config.population);
        for i in 0..self.config.population {
            let (pos, angle) = if self.config.physics_mode == PhysicsMode::F1Collision && i < 40 {
                Self::grid_pose(track, i)
            } else {
                (start_pos, start_angle)
            };
            let brain = Self::make_fresh_brain(&self.config, &mut self.rng);
            self.cars.push(Car::new(pos, angle, brain, false));
        }
        if self.player_car.is_some() {
            self.spawn_player(track);
        }
        self.generation = 1;
        self.gen_time = 0.0;
        self.best_fitness_this_gen = 0.0;
        self.last_progress_time = 0.0;
        self.alive_count = self.cars.len();
        self.leader_idx = 0;
        self.ribbon_cars = [usize::MAX; 3];
        self.leader_dwell = 0.0;
        self.selected_idx = None;
        self.hall_of_fame.clear();
        self.qualifying_mode = false;
        self.culled_this_gen = 0;
        self.cull_timer = 0.0;
        self.all_time_best_fitness = 0.0;
        self.all_time_best_lap = None;
        self.all_time_best_sectors = [None; 3];
        self.sector_popup = None;
        self.champion_brain = None;
        self.es_center = None;
        self.es_m.clear();
        self.es_v.clear();
        self.es_t = 0;
        self.es_pairs = 0;
        self.apex_p = APEX_P0;
        self.apex_ema = [0.12; 5];
        self.stagnation_gens = 0;
        self.effective_mutation_rate = self.config.mutation_rate;
        let (eff_t, tag) = self.compute_adaptive_gen_time(track);
        self.effective_gen_time = eff_t;
        self.auto_time_tag = tag;
        self.history.clear();
        self.best_ghost.clear();
        self.ghost_tick_idx = 0;
        self.skidmarks.clear();
        self.skid_cursor = 0;
        self.heatmap.clear();
        self.heatmap_cursor = 0;
        self.particles.clear();
        for r in &mut self.top_ribbons {
            r.clear();
        }
        self.leader_rays.clear();
    }

    /// Injecte un cerveau dans la population. Refuse (sans rien modifier) un cerveau invalide
    /// ou dont les entrées ne correspondent pas au schéma d'observation courant (P0-02/P0-03).
    pub fn inject_brain(&mut self, brain: Brain, track: &Track) -> Result<(), String> {
        brain.validate()?;
        let in_n = brain.input_size();
        let schema = self.config.schema();
        if in_n != schema.input_len() {
            let rays = in_n.checked_sub(ObservationSchema::DERIVED).filter(|r| (3..=24).contains(r));
            match rays {
                Some(r) if !brain.is_neat() || brain.neat.is_some() => {
                    // Même famille de schéma v2 avec un autre nombre de rayons : on adopte ses rayons.
                    self.config.num_rays = r;
                }
                _ => {
                    return Err(format!(
                        "Cerveau incompatible : {in_n} entrées, le moteur v2 attend {} (schéma {})",
                        schema.input_len(),
                        schema.id()
                    ))
                }
            }
        }
        self.config.brain_mode = if brain.is_neat() {
            BrainMode::Neat
        } else {
            BrainMode::Mlp
        };
        if !brain.is_neat() && brain.layers.len() >= 2 {
            self.config.hidden_layers = brain.layers[1..brain.layers.len() - 1].to_vec();
        }
        self.config.activation = brain.activation;

        let (start_pos, start_angle) = track.start_pose();
        self.cars.clear();
        self.cars.push(Car::new(start_pos, start_angle, brain.clone(), true));
        for i in 1..self.config.population {
            let mut b = brain.clone();
            let scale = if i < self.config.population / 2 { 0.45 } else { 1.25 };
            b.mutate(
                self.config.mutation_rate * scale,
                self.config.mutation_strength * scale,
                &mut self.rng,
            );
            self.cars.push(Car::new(start_pos, start_angle, b, false));
        }
        self.champion_brain = Some(brain.clone());
        self.es_center = None;
        self.es_pairs = 0;
        self.apex_p = APEX_P0;
        self.apex_ema = [0.12; 5];
        self.hall_of_fame = vec![(0.0, brain)];
        self.gen_time = 0.0;
        self.best_fitness_this_gen = 0.0;
        self.last_progress_time = 0.0;
        let (eff_t, tag) = self.compute_adaptive_gen_time(track);
        self.effective_gen_time = eff_t;
        self.auto_time_tag = tag;
        self.alive_count = self.cars.len();
        self.ghost_tick_idx = 0;
        self.skidmarks.clear();
        self.skid_cursor = 0;
        Ok(())
    }

    /// Empreinte canonique de l'état de la simulation (FNV-1a sur les bits exacts des flottants).
    /// Deux exécutions de même graine doivent donner la même empreinte au même tick, quel que soit le
    /// nombre de threads ; c'est la base de la course synchronisée et des rejeux vérifiables.
    /// Les effets visuels (traînées, particules) sont volontairement exclus : ils n'influencent pas la course.
    pub fn state_hash(&self) -> u64 {
        fn mix(h: &mut u64, v: u64) {
            *h ^= v;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            *h ^= *h >> 29;
        }
        fn f(x: f32) -> u64 {
            // -0.0 et 0.0 sont le même état.
            if x == 0.0 { 0 } else { x.to_bits() as u64 }
        }
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        mix(&mut h, self.generation as u64);
        mix(&mut h, self.total_ticks);
        mix(&mut h, self.cars.len() as u64);
        for c in &self.cars {
            for v in [
                c.pos.x, c.pos.y, c.vel.x, c.vel.y, c.angle, c.angular_vel, c.speed, c.lateral_speed,
                c.steer, c.throttle, c.fitness, c.total_progress, c.tire_wear, c.current_lap_time,
            ] {
                mix(&mut h, f(v));
            }
            mix(&mut h, c.laps as u64);
            mix(&mut h, c.alive as u64);
        }
        h
    }

    /// Zero-allocation parallel Rayon physics + AI + O(N) Spatial Hash Collision tick!
    pub fn step(&mut self, track: &Track, record_fx: bool, player_input: PlayerInput) {
        if self.replay_mode {
            if !self.best_ghost.is_empty() {
                self.ghost_tick_idx = (self.ghost_tick_idx + 1) % self.best_ghost.len();
            }
            return;
        }
        if self.is_lights_holding() {
            return;
        }

        let t0 = Instant::now();
        self.car_ticks += self.cars.iter().filter(|c| c.alive).count() as u64;
        let schema = self.config.schema();
        let rays = schema.ray_dirs();
        let stall_timeout = if self.cup.active { 6.0 } else { self.config.stall_timeout };
        let is_cup = self.cup.active;
        let vclass = self.config.vehicle_class;
        let vparams = vclass.params();
        // Cadence de décision commune à toute la population (P0-01) : même phase pour tous.
        let decide_every = (60 / self.config.control_hz.clamp(1, 60)).max(1) as u64;

        // 1. Dynamic Weather & Safety Car timers
        if self.config.weather_enabled {
            self.weather_phase += FIXED_DT * 0.08;
            self.weather_wetness = ((self.weather_phase.sin() * 0.5 + 0.5).powf(1.6)).clamp(0.0, 1.0);
        } else {
            self.weather_wetness = 0.0;
        }
        if self.safety_car_timer > 0.0 {
            self.safety_car_timer = (self.safety_car_timer - FIXED_DT).max(0.0);
        }

        // 2. Parallel Rayon AI inference + vehicle physics
        let qual_mode = self.qualifying_mode;
        let rec_trace = self.total_ticks.is_multiple_of(3);
        let coach_aggr = self.config.coach_aggression;
        let coach_smooth = self.config.coach_smoothness;
        let tire = self.config.tire_compound;
        let wetness = self.weather_wetness;
        let punitive = self.config.punitive_physics;
        let safety_car = self.safety_car_timer > 0.0;
        let career_eng = if self.career.active { 1.0 + (self.career.engine_lvl as f32 - 1.0) * 0.05 } else { 1.0 };
        let career_aero = if self.career.active { 1.0 + (self.career.aero_lvl as f32 - 1.0) * 0.06 } else { 1.0 };
        let pop_len = self.cars.len();
        let tick_now = self.total_ticks;
        let focus_now = self.selected_idx.unwrap_or(self.leader_idx);
        let ribbon_ids = self.ribbon_cars;
        let _ = pop_len;
        let grip_pert = self.grip_perturbation;
        let sim_time = self.total_ticks as f32 * FIXED_DT;

        self.cars.par_iter_mut().enumerate().for_each(|(idx, car)| {
            car.crashed_this_tick = false;
            car.lap_completed_this_tick = false;
            car.last_sector_split = None;
            car.drifting = false;
            if !car.alive || car.finished_cup {
                return;
            }

            // Automatic Pit-Stop hold timer (repairs wing & fits fresh tires!)
            if car.pit_timer > 0.0 {
                // Le chrono tourne aussi au stand (P0-06).
                car.lap_clock += 1.0;
                car.current_lap_time += FIXED_DT;
                car.pit_timer -= FIXED_DT;
                car.vel *= 0.85;
                car.speed *= 0.85;
                if car.pit_timer <= 0.0 {
                    car.tire_wear = 0.0;
                    car.wing_damage = 0.0;
                }
                return;
            }

            car.prev_pos = car.pos;
            if !car.track_ready {
                init_car_tracking(car, track);
            }
            let cell = track.sample_cell_lvl(car.level, car.pos);
            let surf = cell.surface();
            car.surface = surf;
            let spline_sample = track.sample_at_progress(car.last_progress);
            let env = car_env(
                car, surf, vclass, tire, wetness, career_eng, career_aero * grip_pert, spline_sample.slope, false,
            );

            // Décision : au tick 0 puis à cadence fixe, identique pour toutes les voitures.
            let run_ai = car.decisions == 0 || tick_now.is_multiple_of(decide_every);
            let (steer_cmd, throttle_cmd, ers_cmd) = if run_ai {
                let oi = ObsInput {
                    pos: car.pos,
                    angle: car.angle,
                    vel: car.vel,
                    yaw_rate: car.angular_vel,
                    progress: car.last_progress,
                    grip: env.grip,
                    grip_env: env.grip / surf.grip().max(0.05),
                    last_steer: car.last_steer_cmd,
                    last_throttle: car.last_throttle_cmd,
                    level: car.level,
                };
                let n = observe::observe(&schema, &rays, track, &vparams, &oi, &mut car.last_obs);
                car.obs_len = n as u8;
                car.decisions += 1;
                let out = car.brain.forward_stack(&car.last_obs[..n]);
                car.last_steer_cmd = out.0;
                car.last_throttle_cmd = out.1;
                car.last_ers_cmd = out.2;
                out
            } else {
                (car.last_steer_cmd, car.last_throttle_cmd, car.last_ers_cmd)
            };

            // Update recurrent memory & Hybrid ERS battery
            car.mem[0] = car.mem[0] * 0.85 + steer_cmd * 0.15;
            car.mem[1] = car.mem[1] * 0.85 + throttle_cmd * 0.15;
            if vclass.has_ers() && ers_cmd > 0.35 && car.ers_battery > 0.04 && throttle_cmd > 0.3 {
                car.ers_active = true;
                car.ers_battery = (car.ers_battery - FIXED_DT * 0.14).max(0.0);
            } else {
                car.ers_active = false;
                if throttle_cmd < -0.15 {
                    car.ers_battery = (car.ers_battery + FIXED_DT * 0.22).min(1.0);
                } else {
                    car.ers_battery = (car.ers_battery + FIXED_DT * 0.025).min(1.0);
                }
            }

            // Trigger Pit-Stop near start/finish straight if tires worn or wing damaged in Cup!
            if is_cup && (car.tire_wear > 0.32 || car.wing_damage > 0.45) && car.last_progress < 0.04 && car.laps >= 1 {
                car.pit_timer = 1.8;
                return;
            }

            // Check dynamic track obstacles (cones & moving chicanes!)
            for obs in &track.def.obstacles {
                let opos = if obs.moving {
                    obs.pos + obs.move_axis * (sim_time * 2.2).sin() * obs.move_amp
                } else {
                    obs.pos
                };
                if car.pos.distance_squared(opos) < (obs.radius + 1.9).powi(2) {
                    if is_cup {
                        car.vel *= 0.4;
                        car.wing_damage = (car.wing_damage + 0.35).min(1.0);
                        car.crashed_this_tick = true;
                    } else {
                        car.alive = false;
                        car.crashed_this_tick = true;
                        return;
                    }
                }
            }

            step_car_physics(
                car,
                steer_cmd,
                if safety_car { throttle_cmd.min(0.45) } else { throttle_cmd },
                track,
                stall_timeout,
                false,
                is_cup,
                vclass,
                qual_mode,
                coach_aggr,
                coach_smooth,
                tire,
                env,
            );
            // Option « physique punitive » : chaque tick de glisse coûte 0,8 % de vitesse.
            if punitive && car.drifting {
                car.vel *= 0.992;
            }
            car.in_slipstream = false;

            // Trace : uniquement pour l'affichage (n'influence ni commandes ni fitness).
            if rec_trace && car.alive && (car.is_elite || idx < 32 || idx == focus_now || ribbon_ids.contains(&idx)) && car.trace.len() < 1200 {
                car.trace.push(GhostFrame {
                    pos: car.pos,
                    angle: car.angle,
                });
            }
        });

        // 2. O(N) Spatial Hash Real Collisions + Slipstream
        if self.config.physics_mode == PhysicsMode::F1Collision && self.cars.len() > 1 {
            self.resolve_car_collisions_and_slipstream(record_fx);
        }

        // 3. Player Car step
        if let Some(pcar) = &mut self.player_car {
            pcar.crashed_this_tick = false;
            pcar.lap_completed_this_tick = false;
            pcar.drifting = false;
            if pcar.alive {
                pcar.prev_pos = pcar.pos;
                if !pcar.track_ready {
                    init_car_tracking(pcar, track);
                }
                let cell = track.sample_cell_lvl(pcar.level, pcar.pos);
                pcar.surface = cell.surface();
                let ps = track.sample_at_progress(pcar.last_progress);
                let mut penv = car_env(pcar, pcar.surface, vclass, tire, wetness, 1.0, 1.0, ps.slope, true);
                penv.is_player = true;
                // Imitation : MÊME fonction d'observation que les IA (schéma courant).
                if self.total_ticks.is_multiple_of(3) && pcar.speed > 15.0 && self.imitation_dataset.len() < 2500 {
                    let oi = ObsInput {
                        pos: pcar.pos,
                        angle: pcar.angle,
                        vel: pcar.vel,
                        yaw_rate: pcar.angular_vel,
                        progress: pcar.last_progress,
                        grip: penv.grip,
                        grip_env: penv.grip / pcar.surface.grip().max(0.05),
                        last_steer: pcar.last_steer_cmd,
                        last_throttle: pcar.last_throttle_cmd,
                        level: pcar.level,
                    };
                    let mut buf = [0.0f32; MAX_OBS];
                    let n = observe::observe(&schema, &rays, track, &vparams, &oi, &mut buf);
                    self.imitation_dataset.push((buf[..n].to_vec(), player_input.steer, player_input.throttle));
                }
                // Aide à la conduite clavier : le braquage est réduit avec la vitesse (un clavier
                // est tout ou rien) et un léger contre-braquage amortit la glisse. Sans cela, plein
                // gaz + virage = survirage immédiat.
                let u = pcar.speed.max(0.0);
                let authority = (1.0 / (1.0 + (u / 62.0).powi(2) * 1.1)).max(0.22);
                let counter = (-pcar.lateral_speed * 0.020 * (u / 90.0).clamp(0.0, 1.0)).clamp(-0.35, 0.35);
                let steer_in = (player_input.steer * authority + counter).clamp(-1.0, 1.0);
                pcar.last_steer_cmd = steer_in;
                pcar.last_throttle_cmd = player_input.throttle;
                step_car_physics(
                    pcar,
                    steer_in,
                    player_input.throttle,
                    track,
                    9999.0,
                    true,
                    is_cup,
                    vclass,
                    false,
                    1.0,
                    1.0,
                    tire,
                    penv,
                );
                if pcar.crashed_this_tick {
                    self.event_crash = true;
                }
                if pcar.lap_completed_this_tick {
                    self.event_lap = true;
                    if let Some(lt) = pcar.best_lap_time
                        && self.all_time_best_lap.is_none_or(|b| lt < b) {
                            self.all_time_best_lap = Some(lt);
                            self.event_record = true;
                        }
                }
            } else {
                // Réapparition automatique sur la piste, au dernier endroit valide, à l'arrêt : plus besoin de
                // chercher la touche R après chaque contact avec un mur.
                self.player_dead_t += FIXED_DT;
                if self.player_dead_t >= 1.0 {
                    let prog = pcar.last_progress.rem_euclid(1.0);
                    let sample = track.sample_at_progress(prog);
                    let mut fresh = pcar.clone();
                    fresh.pos = sample.pos;
                    fresh.prev_pos = sample.pos;
                    fresh.angle = sample.tangent.y.atan2(sample.tangent.x);
                    fresh.vel = Vec2::ZERO;
                    fresh.speed = 0.0;
                    fresh.lateral_speed = 0.0;
                    fresh.angular_vel = 0.0;
                    fresh.steer = 0.0;
                    fresh.alive = true;
                    fresh.crashed_this_tick = false;
                    fresh.lap_clock = 0.0;
                    fresh.current_lap_time = 0.0;
                    *pcar = fresh;
                    self.player_dead_t = 0.0;
                }
            }
        }

        // 4. Book-keeping, Speed Ribbons, Surface Particles & Heatmap
        let mut alive = 0usize;
        let mut top3: [(usize, f32); 3] = [(0, -1.0); 3];
        let mut best_fit = -1.0f32;
        let mut best_idx = 0usize;
        let cup_target_laps = self.cup.target_laps;

        for (i, car) in self.cars.iter_mut().enumerate() {
            if is_cup && !car.finished_cup && car.laps >= cup_target_laps {
                car.finished_cup = true;
                car.finish_time = self.gen_time;
                car.vel *= 0.3;
            }
            if car.fitness > best_fit {
                best_fit = car.fitness;
                best_idx = i;
            }
            if car.alive {
                alive += 1;
                if car.fitness > top3[0].1 {
                    top3[2] = top3[1];
                    top3[1] = top3[0];
                    top3[0] = (i, car.fitness);
                } else if car.fitness > top3[1].1 {
                    top3[2] = top3[1];
                    top3[1] = (i, car.fitness);
                } else if car.fitness > top3[2].1 {
                    top3[2] = (i, car.fitness);
                }
            }
            if car.lap_completed_this_tick
                && let Some(lt) = car.best_lap_time {
                    if self.all_time_best_lap.is_none_or(|b| lt < b) {
                        self.all_time_best_lap = Some(lt);
                        self.event_record = true;
                    } else if i == self.leader_idx {
                        self.event_lap = true;
                    }
                }

            if record_fx {
                // Live Telemetry Heatmap sampling (braking red, full throttle green, crash amber)
                if car.crashed_this_tick {
                    push_ring(
                        &mut self.heatmap,
                        &mut self.heatmap_cursor,
                        MAX_HEATMAP,
                        SegmentInstance {
                            a: (car.pos - Vec2::splat(1.4)).to_array(),
                            b: (car.pos + Vec2::splat(1.4)).to_array(),
                            width: 2.2,
                            _pad: 0.0,
                            color: [1.0, 0.55, 0.10, 0.52],
                        },
                    );
                } else if self.total_ticks.is_multiple_of(6) && (i == self.leader_idx || (car.is_elite && i % 2 == 0)) {
                    let col = if car.throttle < -0.25 {
                        [0.98, 0.18, 0.22, 0.45] // braking zone
                    } else if car.throttle > 0.65 {
                        [0.18, 0.90, 0.48, 0.28] // full throttle
                    } else {
                        [0.95, 0.80, 0.20, 0.22] // coasting/apex
                    };
                    push_ring(
                        &mut self.heatmap,
                        &mut self.heatmap_cursor,
                        MAX_HEATMAP,
                        SegmentInstance {
                            a: car.prev_pos.to_array(),
                            b: car.pos.to_array(),
                            width: 1.6,
                            _pad: 0.0,
                            color: col,
                        },
                    );
                }

                // Drift skidmarks + surface particles (smoke / water spray / gravel dust)
                if car.drifting && (car.is_elite || i == self.leader_idx || i % 7 == 0) {
                    let right = Vec2::new(-car.angle.sin(), car.angle.cos()) * 1.1;
                    let alpha = (car.lateral_speed.abs() / 30.0).clamp(0.14, 0.44);
                    let mark_col = match car.surface {
                        SurfaceType::Ice => [0.75, 0.92, 1.0, alpha * 0.72],
                        SurfaceType::Gravel => [0.35, 0.25, 0.16, alpha * 0.85],
                        SurfaceType::Wet => [0.55, 0.72, 0.88, alpha * 0.48],
                        _ => [0.03, 0.03, 0.05, alpha],
                    };
                    push_ring(
                        &mut self.skidmarks,
                        &mut self.skid_cursor,
                        MAX_SKIDMARKS,
                        SegmentInstance {
                            a: (car.prev_pos + right).to_array(),
                            b: (car.pos + right).to_array(),
                            width: 0.55,
                            _pad: 0.0,
                            color: mark_col,
                        },
                    );
                    push_ring(
                        &mut self.skidmarks,
                        &mut self.skid_cursor,
                        MAX_SKIDMARKS,
                        SegmentInstance {
                            a: (car.prev_pos - right).to_array(),
                            b: (car.pos - right).to_array(),
                            width: 0.55,
                            _pad: 0.0,
                            color: mark_col,
                        },
                    );

                    // Tire smoke puff for focused / top cars
                    if i == self.leader_idx && self.particles.len() < MAX_PARTICLES - 2 {
                        let back = -Vec2::new(car.angle.cos(), car.angle.sin()) * 2.5;
                        self.particles.push(Particle {
                            pos: car.pos + back,
                            vel: -car.vel * 0.12 + Vec2::new(self.fx_rng.next_signed() * 7.0, self.fx_rng.next_signed() * 7.0),
                            life: 0.35,
                            max_life: 0.35,
                            width: 1.8,
                            color: [0.82, 0.85, 0.90, 0.32],
                        });
                    }
                }

                // Wet rain spray / Gravel dust clouds
                if (car.surface == SurfaceType::Wet || car.surface == SurfaceType::Gravel)
                    && car.speed > 45.0
                    && (i == self.leader_idx || i % 10 == 0)
                    && self.particles.len() < MAX_PARTICLES - 2
                {
                    let back = -Vec2::new(car.angle.cos(), car.angle.sin()) * 2.8;
                    let pcol = if car.surface == SurfaceType::Wet {
                        [0.65, 0.88, 1.0, 0.42]
                    } else {
                        [0.64, 0.48, 0.32, 0.48]
                    };
                    self.particles.push(Particle {
                        pos: car.pos + back,
                        vel: -car.vel * 0.18 + Vec2::new(self.fx_rng.next_signed() * 9.0, self.fx_rng.next_signed() * 9.0),
                        life: 0.28,
                        max_life: 0.28,
                        width: 1.5,
                        color: pcol,
                    });
                }

                // Crash sparks
                if car.crashed_this_tick && self.particles.len() < MAX_PARTICLES - 4 {
                    for _ in 0..4 {
                        let a = self.fx_rng.next_f32() * std::f32::consts::TAU;
                        let spd = 14.0 + self.fx_rng.next_f32() * 38.0;
                        self.particles.push(Particle {
                            pos: car.pos,
                            vel: Vec2::new(a.cos(), a.sin()) * spd,
                            life: 0.25 + self.fx_rng.next_f32() * 0.22,
                            max_life: 0.45,
                            width: 0.65,
                            color: [1.0, 0.62 + self.fx_rng.next_f32() * 0.32, 0.16, 1.0],
                        });
                    }
                }
            }
        }

        // Leader stable : un challenger doit devancer nettement (0,4 % ou 120 pts) ET le leader
        // actuel doit avoir tenu 0,8 s. Sans cela, deux voitures à égalité se volent le titre à
        // chaque tick (caméra, inspecteur et rubans oscillaient).
        let cand = if top3[0].1 >= 0.0 { top3[0].0 } else { best_idx };
        self.leader_dwell += FIXED_DT;
        let cur = self.leader_idx;
        let cur_ok = cur < self.cars.len() && self.cars[cur].alive;
        let switch = if !cur_ok {
            true
        } else if cand == cur {
            false
        } else {
            let (cf, bf) = (self.cars[cur].fitness, self.cars[cand].fitness);
            self.leader_dwell >= 0.8 && bf > cf + (cf * 0.004).max(120.0)
        };
        if switch {
            self.leader_idx = cand;
            self.leader_dwell = 0.0;
        }
        self.alive_count = alive;
        self.gen_time += FIXED_DT;
        self.total_ticks += 1;

        // Rubans de vitesse : chaque ruban reste attaché à SA voiture tant qu'elle est vivante et
        // dans le peloton de tête ; il ne saute pas à chaque échange de position (P : traîne qui
        // oscillait entre deux voitures). Le ruban 0 suit toujours le leader stable.
        if record_fx && self.total_ticks.is_multiple_of(2) {
            let leader = self.leader_idx;
            let third = top3[2].1.min(top3[1].1).min(top3[0].1);
            let margin = (third.abs() * 0.004).max(120.0);
            self.ribbon_cars[0] = leader;
            let mut taken = [leader, usize::MAX];
            for slot in 1..3 {
                let prev = self.ribbon_cars[slot];
                let keep = prev < self.cars.len()
                    && !taken.contains(&prev)
                    && self.cars[prev].alive
                    && self.cars[prev].fitness + margin >= third;
                let pick = if keep {
                    prev
                } else {
                    top3.iter()
                        .filter(|t| t.1 >= 0.0 && !taken.contains(&t.0))
                        .map(|t| t.0)
                        .next()
                        .unwrap_or(usize::MAX)
                };
                self.ribbon_cars[slot] = pick;
                taken[slot - 1] = pick;
            }
            for r_idx in 0..3 {
                let ribbon = &mut self.top_ribbons[r_idx];
                ribbon.clear();
                let id = self.ribbon_cars[r_idx];
                if id < self.cars.len() && self.cars[id].alive {
                    let car = &self.cars[id];
                    let start = car.trace.len().saturating_sub(36);
                    for gp in &car.trace[start..] {
                        ribbon.push(gp.pos);
                    }
                    ribbon.push(car.pos);
                }
            }
        }

        if self.total_ticks.is_multiple_of(2) {
            self.ghost_tick_idx += 1;
        }

        // Age sector split popup and capture leader's latest F1 sector split!
        if let Some(pop) = &mut self.sector_popup {
            pop.age += FIXED_DT;
            if pop.age > 2.6 {
                self.sector_popup = None;
            }
        }
        let focus_i = self.selected_idx.unwrap_or(self.leader_idx);
        if let Some(fcar) = self.cars.get(focus_i)
            && let Some((sec_idx, sec_t)) = fcar.last_sector_split {
                let s = (sec_idx as usize).min(2);
                let prev_all = self.all_time_best_sectors[s];
                let (kind, delta) = match prev_all {
                    None => {
                        self.all_time_best_sectors[s] = Some(sec_t);
                        (0u8, 0.0) // Purple!
                    }
                    Some(best) if sec_t < best => {
                        self.all_time_best_sectors[s] = Some(sec_t);
                        (0u8, sec_t - best) // Purple!
                    }
                    Some(best) => {
                        let pb = fcar.best_sectors[s].unwrap_or(f32::INFINITY);
                        let k = if sec_t <= pb + 0.001 { 1u8 } else { 2u8 };
                        (k, sec_t - best)
                    }
                };
                self.sector_popup = Some(SectorPopup {
                    sector: sec_idx + 1,
                    time: sec_t,
                    delta,
                    kind,
                    age: 0.0,
                });
            }

        // Record Pro Telemetry Speed Trace (Progress vs Speed) for focused car
        if self.total_ticks.is_multiple_of(4)
            && let Some(fcar) = self.cars.get(focus_i)
                && fcar.alive {
                    self.leader_speed_trace.push((fcar.last_progress, fcar.speed * 2.42));
                    if self.leader_speed_trace.len() > 160 {
                        self.leader_speed_trace.remove(0);
                    }
                }

        // BATTLE ROYALE ELIMINATION MODE: every 8 seconds, the last-place alive car EXPLODES!
        if self.config.battle_royale && self.alive_count > 1 {
            self.br_countdown -= FIXED_DT;
            if self.br_countdown <= 0.0 {
                self.br_countdown = 8.0;
                if let Some((worst_i, _)) = self
                    .cars
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.alive)
                    .min_by(|a, b| a.1.total_progress.total_cmp(&b.1.total_progress))
                {
                    let pos = self.cars[worst_i].pos;
                    self.cars[worst_i].alive = false;
                    self.cars[worst_i].vel = Vec2::ZERO;
                    self.alive_count = self.alive_count.saturating_sub(1);
                    self.event_elim = true;
                    for _ in 0..16 {
                        if self.particles.len() < MAX_PARTICLES {
                            let a = self.fx_rng.next_f32() * std::f32::consts::TAU;
                            let spd = 25.0 + self.fx_rng.next_f32() * 55.0;
                            self.particles.push(Particle {
                                pos,
                                vel: Vec2::new(a.cos(), a.sin()) * spd,
                                life: 0.45,
                                max_life: 0.45,
                                width: 1.4,
                                color: [1.0, 0.28, 0.12, 1.0],
                            });
                        }
                    }
                }
            }
        }
        // Course à élimination d'Apex Evolution : seuls les ~12 % meilleurs servent de parents, il est donc inutile
        // de simuler jusqu'au bout les voitures qui ne les rattraperont pas. Toutes les secondes, on ne garde que les
        // 3/8 meilleures (au moins 24). Sans effet sur les autres stratégies, qui gardent l'ancienne règle.
        // Sur un circuit réel, le tour dure deux fois plus longtemps que sur les circuits du jeu (36 à 65 s contre 22 à 30 s)
        // et les virages serrés demandent d'apprendre à freiner : une voiture qui perd du temps tôt n'est pas perdue. Le
        // rythme de l'élimination est donc proportionnel au temps de référence du circuit (platine / 20 s, entre 1 et 3).
        // Mesuré sur 10 graines : Hungaroring 3 → 9 sur 10 qui bouclent un tour à 12 M voiture-ticks, Monaco 4 → 8,
        // Silverstone 5 → 10, Spa 4 → 6. Les circuits du jeu gardent le rythme d'origine (bancs de mesure inchangés).
        let cull_scale = racing_cull_scale(&track.def);
        if !is_cup
            && self.config.live_culling
            && self.config.racing_cull
            && self.config.evo_strategy != EvoStrategy::Darwin
            && self.config.brain_mode == BrainMode::Mlp
            && self.gen_time > 3.5 * cull_scale
        {
            self.cull_timer += FIXED_DT;
            if self.cull_timer >= cull_scale {
                self.cull_timer = 0.0;
                const KEEP_FRAC: f32 = 0.375; // 0,25 a fait échouer des graines ; 0,5 coûte 20 % de plus sans gain mesuré
                let keep = ((self.cars.len() as f32 * KEEP_FRAC) as usize).max(24);
                if self.alive_count > keep {
                    let mut fits: Vec<f32> = self.cars.iter().filter(|c| c.alive).map(|c| c.fitness).collect();
                    let k = fits.len() - keep; // les k plus faibles sortent
                    fits.select_nth_unstable_by(k, |a, b| a.total_cmp(b));
                    let threshold = fits[k];
                    let mut culled = 0usize;
                    for (i, car) in self.cars.iter_mut().enumerate() {
                        // Les élites reportés (es_op = 255) vont au bout : les éliminer tôt ferait perdre leur génome.
                        if car.alive && i != self.leader_idx && car.es_op != 255 && car.fitness < threshold {
                            car.alive = false;
                            culled += 1;
                        }
                    }
                    self.culled_this_gen += culled;
                    self.alive_count = self.alive_count.saturating_sub(culled);
                }
            }
        } else if !is_cup && self.config.live_culling && self.gen_time > 3.5 && self.alive_count > 16 {
            self.cull_timer += FIXED_DT;
            if self.cull_timer >= 1.6 {
                self.cull_timer = 0.0;
                let leader_prog = self
                    .cars
                    .get(self.leader_idx)
                    .map(|c| c.total_progress)
                    .unwrap_or(0.0);
                let cull_threshold = leader_prog - 0.25;
                let mut culled = 0usize;
                for (i, car) in self.cars.iter_mut().enumerate() {
                    if !car.alive || i == self.leader_idx {
                        continue;
                    }
                    if car.total_progress < cull_threshold || (car.speed < 18.0 && self.gen_time > 5.0) {
                        car.alive = false;
                        culled += 1;
                    }
                }
                self.culled_this_gen += culled;
                self.alive_count = self.alive_count.saturating_sub(culled);
            }
        }

        if record_fx && !self.particles.is_empty() {
            let mut i = 0;
            while i < self.particles.len() {
                let s = &mut self.particles[i];
                s.life -= FIXED_DT;
                if s.life <= 0.0 {
                    self.particles.swap_remove(i);
                } else {
                    s.pos += s.vel * FIXED_DT;
                    s.vel *= 0.92;
                    i += 1;
                }
            }
        }

        if is_cup {
            self.cup.live_order.sort_by(|&a, &b| {
                let ca = &self.cars[a];
                let cb = &self.cars[b];
                match (ca.finished_cup, cb.finished_cup) {
                    (true, true) => ca.finish_time.total_cmp(&cb.finish_time),
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    (false, false) => cb.total_progress.total_cmp(&ca.total_progress),
                }
            });
            let finished_count = self.cars.iter().filter(|c| c.finished_cup).count();
            let active_racers = self.cars.iter().filter(|c| c.alive && !c.finished_cup).count();
            if !self.cup.race_finished
                && (finished_count >= 5 || active_racers == 0 || self.gen_time > 140.0)
            {
                self.cup.race_finished = true;
                self.event_record = true;
                for (pos_rank, &car_idx) in self.cup.live_order.iter().take(10).enumerate() {
                    if let Some(drv_idx) = self.cars[car_idx].driver_idx
                        && let Some(entry) =
                            self.cup.standings.iter_mut().find(|e| e.driver_idx == drv_idx)
                        {
                            entry.points += F1_POINTS[pos_rank];
                            if pos_rank == 0 {
                                entry.wins += 1;
                            }
                        }
                }
                self.cup
                    .standings
                    .sort_by(|a, b| b.points.cmp(&a.points).then(b.wins.cmp(&a.wins)));
            }
        } else {
            // Horizon figé au premier tick de la manche (P0-07) : pas de fenêtre qui recule.
            if best_fit > self.best_fitness_this_gen + 12.0 {
                self.best_fitness_this_gen = best_fit;
                self.last_progress_time = self.gen_time;
            }
            if self.gen_time <= FIXED_DT * 1.5 {
                let (limit, tag) = self.compute_adaptive_gen_time(track);
                self.effective_gen_time = limit;
                self.auto_time_tag = tag;
            }
            let limit = self.effective_gen_time;

            // Early-cut if the whole surviving pack has stalled on score for >5.5s
            let pack_stalled = self.config.auto_gen_time
                && self.gen_time > 9.0
                && (self.gen_time - self.last_progress_time) > 5.5;

            if self.alive_count == 0 || self.gen_time >= limit || pack_stalled {
                self.evolve_next_generation(track);
            }
        }

        self.last_tick_us = t0.elapsed().as_secs_f32() * 1_000_000.0;
    }

    fn resolve_car_collisions_and_slipstream(&mut self, record_fx: bool) {
        self.spatial.rebuild(&self.cars);
        let n = self.cars.len();
        let min_dist = 3.6f32;
        let min_dist_sq = min_dist * min_dist;

        for i in 0..n {
            if !self.cars[i].alive || self.cars[i].finished_cup {
                continue;
            }
            let pi = self.cars[i].pos;
            let fi = Vec2::new(self.cars[i].angle.cos(), self.cars[i].angle.sin());
            let cx = (pi.x / HASH_CELL_SIZE).floor() as i32;
            let cy = (pi.y / HASH_CELL_SIZE).floor() as i32;

            for dy in -1..=1 {
                for dx in -1..=1 {
                    let h = SpatialHash::hash_cell(cx + dx, cy + dy);
                    let mut j_i32 = self.spatial.head[h];
                    while j_i32 >= 0 {
                        let j = j_i32 as usize;
                        j_i32 = self.spatial.next[j];
                        // Deux voitures de niveaux différents (une sur le pont, une dessous) ne se touchent pas.
                        if j <= i || !self.cars[j].alive || self.cars[j].finished_cup || self.cars[j].level != self.cars[i].level {
                            continue;
                        }
                        let pj = self.cars[j].pos;
                        let diff = pj - pi;
                        let d2 = diff.length_squared();

                        if d2 > 0.0001 && d2 < min_dist_sq {
                            let d = d2.sqrt();
                            let normal = diff / d;
                            let overlap = (min_dist - d) * 0.52;
                            self.cars[i].pos -= normal * overlap;
                            self.cars[j].pos += normal * overlap;

                            let rel_v = self.cars[j].vel - self.cars[i].vel;
                            let sep_v = rel_v.dot(normal);
                            if sep_v < 0.0 {
                                let impulse = normal * (-sep_v * 0.68);
                                self.cars[i].vel -= impulse;
                                self.cars[j].vel += impulse;
                                // Mechanical Wing Damage & Safety Car trigger on heavy impact!
                                if sep_v < -22.0 {
                                    self.cars[i].wing_damage = (self.cars[i].wing_damage + 0.22).min(1.0);
                                    self.cars[j].wing_damage = (self.cars[j].wing_damage + 0.22).min(1.0);
                                    if self.cup.active && self.safety_car_timer <= 0.0 && sep_v < -34.0 {
                                        self.safety_car_timer = 5.5;
                                    }
                                }
                                if record_fx && sep_v < -10.0 && self.particles.len() < MAX_PARTICLES - 2 {
                                    self.particles.push(Particle {
                                        pos: (pi + pj) * 0.5,
                                        vel: normal * 18.0,
                                        life: 0.18,
                                        max_life: 0.25,
                                        width: 0.65,
                                        color: [1.0, 0.84, 0.35, 1.0],
                                    });
                                }
                            }
                        } else if d2 >= min_dist_sq && d2 < 24.0 * 24.0 {
                            let inv_d = d2.sqrt().recip();
                            let dir_ij = diff * inv_d;
                            if fi.dot(dir_ij) > 0.90 && self.cars[i].speed > 45.0 {
                                self.cars[i].in_slipstream = true;
                            }
                            let fj = Vec2::new(self.cars[j].angle.cos(), self.cars[j].angle.sin());
                            if fj.dot(-dir_ij) > 0.90 && self.cars[j].speed > 45.0 {
                                self.cars[j].in_slipstream = true;
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn update_inspector_data(&mut self, track: &Track) {
        let idx = self
            .selected_idx
            .filter(|&i| i < self.cars.len())
            .unwrap_or(self.leader_idx);
        let Some(car) = self.cars.get(idx) else {
            return;
        };
        let schema = self.config.schema();
        let fov_rad = schema.fov_deg.to_radians();
        let n_rays = schema.num_rays;
        self.leader_rays.clear();
        // Rayons dessinés depuis la position courante (visuel) ; l'activation affichée est celle
        // de la DERNIÈRE observation réellement fournie au cerveau.
        for i in 0..n_rays {
            let offset = if n_rays <= 1 { 0.0 } else { -fov_rad * 0.5 + fov_rad * (i as f32 / (n_rays - 1) as f32) };
            let ra = car.angle + offset;
            let dir = Vec2::new(ra.cos(), ra.sin());
            let d = track.raycast_wall_lvl(car.level, car.pos, dir, schema.max_dist);
            let hit = car.pos + dir * (d * schema.max_dist);
            let r = (1.0 - d).clamp(0.0, 1.0);
            let g = (d * 0.9 + 0.15).clamp(0.0, 1.0);
            let b = d.clamp(0.2, 1.0);
            self.leader_rays.push(SegmentInstance {
                a: car.pos.to_array(),
                b: hit.to_array(),
                width: 0.45,
                _pad: 0.0,
                color: [r, g, b, 0.58],
            });
        }
        let n = car.obs_len as usize;
        if n == car.brain.input_size() && n > 0 {
            self.leader_snapshot = car.brain.forward_with_snapshot(&car.last_obs[..n]);
        }
    }

    /// Computes the optimal Darwin generation duration automatically from track length,
    /// best lap times, qualifying status, and score/progress milestones.
    pub fn compute_adaptive_gen_time(&self, track: &Track) -> (f32, &'static str) {
        if !self.config.auto_gen_time {
            return (self.config.max_gen_time.clamp(8.0, 180.0), "MANUAL");
        }
        // Horizon calculé UNE fois au début de la manche à partir de manches terminées ; il ne
        // change plus pendant l'évaluation (P0-07).
        if let Some(best_lap) = self.all_time_best_lap {
            let base = (best_lap * self.config.target_laps_per_gen + 3.5).clamp(10.0, 120.0);
            return (base, if self.qualifying_mode { "QUALIFYING" } else { "LAP PACE" });
        }
        // Exploration : de quoi parcourir 1,25 tour à 45 u/s de moyenne.
        let explore = (track.total_length / 45.0 * 1.25 + 3.0).clamp(14.0, 110.0);
        (explore, "EXPLORE")
    }

    /// **DARWIN PRIME** Natural Selection:
    /// Preserves an all-time Top-6 Hall-of-Fame, clones top elites untouched, breeds fine-tuned
    /// offspring from the very best performers, and adds multi-scale explorers so fitness climbs relentlessly!
    pub fn evolve_next_generation(&mut self, track: &Track) {
        if self.cars.is_empty() || self.cup.active {
            return;
        }

        let mut ranked: Vec<usize> = (0..self.cars.len()).collect();
        ranked.sort_unstable_by(|&a, &b| {
            self.cars[b]
                .fitness
                .partial_cmp(&self.cars[a].fitness)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let best_car = &self.cars[ranked[0]];
        let best_fitness = best_car.fitness;
        let avg_fitness: f32 =
            self.cars.iter().map(|c| c.fitness).sum::<f32>() / self.cars.len() as f32;
        let gen_best_lap = self
            .cars
            .iter()
            .filter_map(|c| c.best_lap_time)
            .reduce(f32::min);

        if let Some(lt) = gen_best_lap
            && self.all_time_best_lap.is_none_or(|b| lt < b) {
                self.all_time_best_lap = Some(lt);
                self.event_record = true;
            }

        // Update Darwin Prime Hall-of-Fame (top 6 all-time champions)
        for &r_idx in ranked.iter().take(3) {
            let f = self.cars[r_idx].fitness;
            if f > 50.0 {
                let dominated = self
                    .hall_of_fame
                    .iter()
                    .any(|(hf, _)| (hf - f).abs() < 4.0);
                if !dominated {
                    self.hall_of_fame.push((f, self.cars[r_idx].brain.clone()));
                }
            }
        }
        self.hall_of_fame
            .sort_by(|a, b| b.0.total_cmp(&a.0));
        self.hall_of_fame.truncate(6);

        if best_fitness > self.all_time_best_fitness + 2.0 {
            self.all_time_best_fitness = best_fitness;
            self.champion_brain = Some(best_car.brain.clone());
            self.stagnation_gens = 0;
            // Copy ONLY this single winning car's continuous trace -> ZERO zig-zag!
            if !best_car.trace.is_empty() {
                self.best_ghost = best_car.trace.clone();
            }
        } else {
            self.stagnation_gens += 1;
        }

        // Auto-activate QUALIFYING MODE once >= 10% of the population completes a full lap!
        let finishers = self.cars.iter().filter(|c| c.laps >= 1).count();
        self.qualifying_mode = finishers * 10 >= self.cars.len().max(10);

        self.effective_mutation_rate = if self.config.adaptive_mutation && self.stagnation_gens >= 3
        {
            let boost = 1.0 + ((self.stagnation_gens - 2) as f32 * 0.20).min(1.8);
            (self.config.mutation_rate * boost).clamp(0.02, 0.55)
        } else {
            self.config.mutation_rate
        };

        self.history.push(GenStats {
            best_fitness,
            avg_fitness,
            best_lap: gen_best_lap,
            finisher_rate: finishers as f32 / self.cars.len().max(1) as f32,
        });
        if self.history.len() > 500 {
            self.history.remove(0);
        }

        let (start_pos, start_angle) = track.start_pose();
        let pop = self.config.population.max(10);
        let elite_n = self.config.elite_count.min(pop / 2).max(2);
        let mut_rate = self.effective_mutation_rate;
        let mut_str = self.config.mutation_strength;
        let top_pool = (self.cars.len() * 20 / 100).max(3).min(self.cars.len());

        let mut next_cars = Vec::with_capacity(pop);
        let strategy = if self.config.brain_mode == BrainMode::Mlp { self.config.evo_strategy } else { EvoStrategy::Darwin };
        if strategy != EvoStrategy::Darwin {
            next_cars = self.build_es_population(strategy, &ranked, track, pop);
        } else {

        // 1. Hall-of-Fame Immortals (guaranteed zero regression!)
        for (_, hof_brain) in &self.hall_of_fame {
            if next_cars.len() >= elite_n {
                break;
            }
            let (pos, angle) = if self.config.physics_mode == PhysicsMode::F1Collision {
                Self::grid_pose(track, next_cars.len())
            } else {
                (start_pos, start_angle)
            };
            next_cars.push(Car::new(pos, angle, hof_brain.clone(), true));
        }

        // 2. Current generation top elites verbatim
        for i in 0..elite_n {
            if next_cars.len() >= elite_n {
                break;
            }
            let brain = self.cars[ranked[i % ranked.len()]].brain.clone();
            let (pos, angle) = if self.config.physics_mode == PhysicsMode::F1Collision {
                Self::grid_pose(track, next_cars.len())
            } else {
                (start_pos, start_angle)
            };
            next_cars.push(Car::new(pos, angle, brain, true));
        }

        // 3. Darwin Prime v3 Precision Fine-Tuners & Qualifying Lap-Time Snipers!
        // When qualifying_mode is active (cars completing laps), dedicate surgical micro-mutants
        // around the #1 fastest lap champion to shave tenths off every single generation!
        if self.qualifying_mode {
            let sniper_n = (pop * 15 / 100).min(pop.saturating_sub(next_cars.len()));
            let best_lap_brain = self
                .cars
                .iter()
                .filter(|c| c.best_lap_time.is_some())
                .min_by(|a, b| {
                    a.best_lap_time
                        .unwrap_or(f32::INFINITY)
                        .total_cmp(&b.best_lap_time.unwrap_or(f32::INFINITY))
                })
                .map(|c| &c.brain)
                .unwrap_or(&self.cars[ranked[0]].brain);
            for _ in 0..sniper_n {
                let mut child = best_lap_brain.clone();
                child.mutate(mut_rate * 0.25, mut_str * 0.12, &mut self.rng);
                next_cars.push(Car::new(start_pos, start_angle, child, false));
            }
        }

        let fine_pct = if self.qualifying_mode { 20 } else { 30 };
        let fine_target = (pop * fine_pct / 100).min(pop.saturating_sub(next_cars.len()));
        for i in 0..fine_target {
            let base = if !self.hall_of_fame.is_empty() && i % 2 == 0 {
                &self.hall_of_fame[i % self.hall_of_fame.len()].1
            } else {
                &self.cars[ranked[i % ranked.len().min(5)]].brain
            };
            let mut child = base.clone();
            child.mutate(mut_rate * 0.65, mut_str * 0.35, &mut self.rng);
            next_cars.push(Car::new(start_pos, start_angle, child, false));
        }

        // 3b. NES-Hybrid Elite Centroid (15% of population around weighted mean of Top 10% MLP weights!)
        if self.config.brain_mode == BrainMode::Mlp && ranked.len() >= 4 {
            let k = (self.cars.len() / 10).clamp(4, 24).min(ranked.len());
            let mut centroid = self.cars[ranked[0]].brain.clone();
            let w_len = centroid.weights.len();
            let b_len = centroid.biases.len();
            centroid.weights.fill(0.0);
            centroid.biases.fill(0.0);
            let mut w_sum = 0.0f32;
            for (rank, &idx) in ranked.iter().take(k).enumerate() {
                let b = &self.cars[idx].brain;
                if b.weights.len() != w_len || b.biases.len() != b_len {
                    continue;
                }
                let weight = (k - rank) as f32;
                w_sum += weight;
                for j in 0..w_len {
                    centroid.weights[j] += b.weights[j] * weight;
                }
                for j in 0..b_len {
                    centroid.biases[j] += b.biases[j] * weight;
                }
            }
            if w_sum > 0.0 {
                let inv = 1.0 / w_sum;
                for x in &mut centroid.weights {
                    *x *= inv;
                }
                for x in &mut centroid.biases {
                    *x *= inv;
                }
                let nes_n = (pop * 15 / 100).min(pop.saturating_sub(next_cars.len()));
                for _ in 0..nes_n {
                    let mut child = centroid.clone();
                    child.mutate(mut_rate * 0.85, mut_str * 0.55, &mut self.rng);
                    next_cars.push(Car::new(start_pos, start_angle, child, false));
                }
            }
        }

        // 4. Fresh immigrants (5%)
        let immigrant_n = (pop / 20).max(1);
        for _ in 0..immigrant_n {
            if next_cars.len() >= pop {
                break;
            }
            let b = Self::make_fresh_brain(&self.config, &mut self.rng);
            next_cars.push(Car::new(start_pos, start_angle, b, false));
        }

        // 5. Rank-weighted Tournament Crossover + Multi-Scale Mutation
        while next_cars.len() < pop {
            let p1 = self.tournament_pick(&ranked, top_pool);
            let p2 = self.tournament_pick(&ranked, top_pool);
            let mut child = Brain::crossover(&self.cars[p1].brain, &self.cars[p2].brain, &mut self.rng);
            let scale = if next_cars.len() % 4 == 0 { 1.9 } else { 1.0 };
            child.mutate(mut_rate, mut_str * scale, &mut self.rng);
            let (pos, angle) = if self.config.physics_mode == PhysicsMode::F1Collision
                && next_cars.len() < 40
            {
                Self::grid_pose(track, next_cars.len())
            } else {
                (start_pos, start_angle)
            };
            next_cars.push(Car::new(pos, angle, child, false));
        }
        }

        self.cars = next_cars;
        // Le joueur n'est PAS replacé au départ à chaque génération d'IA (il était téléporté en plein tour toutes les
        // 40 à 75 s) : on ne le replace que s'il est hors course.
        if self.player_car.as_ref().is_some_and(|c| !c.alive) {
            self.spawn_player(track);
        }
        self.generation += 1;
        self.gen_time = 0.0;
        self.best_fitness_this_gen = 0.0;
        self.last_progress_time = 0.0;
        // Micro-Perturbations test: subtly shift grip (+/- 6%) each gen to verify true AI adaptability!
        self.grip_perturbation = if self.config.micro_perturbations {
            1.0 + self.rng.next_signed() * 0.06
        } else {
            1.0
        };
        // Multi-Circuit Generalist Training: rotate to a new circuit every 3 generations without resetting brains!
        if self.config.generalist_mode && self.generation > 1 && self.generation % 3 == 1 {
            self.pending_track_rotation = true;
            if gen_best_lap.is_some() {
                self.circuits_mastered += 1;
            }
        }
        let (eff_t, tag) = self.compute_adaptive_gen_time(track);
        self.effective_gen_time = eff_t;
        self.auto_time_tag = tag;
        self.culled_this_gen = 0;
        self.cull_timer = 0.0;
        self.alive_count = self.cars.len();
        self.leader_idx = 0;
        self.ribbon_cars = [usize::MAX; 3];
        self.leader_dwell = 0.0;
        self.selected_idx = None;
        self.ghost_tick_idx = 0;
        if !self.leader_speed_trace.is_empty() && best_fitness >= self.all_time_best_fitness {
            self.best_speed_trace = self.leader_speed_trace.clone();
        }
        self.leader_speed_trace.clear();

        // Assign Real Genetic Species IDs (0..6) based on compatibility distance!
        self.species_counts = [0; 6];
        let mut reps: Vec<Brain> = Vec::with_capacity(6);
        for car in &mut self.cars {
            let mut assigned = None;
            for (sid, rep) in reps.iter().enumerate() {
                if car.brain.genetic_distance(rep) < 0.36 {
                    assigned = Some(sid as u8);
                    break;
                }
            }
            let sid = match assigned {
                Some(s) => s,
                None if reps.len() < 6 => {
                    reps.push(car.brain.clone());
                    (reps.len() - 1) as u8
                }
                None => 5,
            };
            car.species_id = sid;
            self.species_counts[sid as usize] += 1;
        }
        for r in &mut self.top_ribbons {
            r.clear();
        }
        if self.generation.is_multiple_of(3) {
            self.skidmarks.clear();
            self.skid_cursor = 0;
        }
    }

    /// Change de stratégie d'évolution (réinitialise l'état propre aux ES, garde la population).
    pub fn set_strategy(&mut self, s: EvoStrategy) {
        if self.config.evo_strategy != s {
            self.config.evo_strategy = s;
            self.es_center = None;
            self.es_m.clear();
            self.es_v.clear();
            self.es_t = 0;
            self.es_pairs = 0;
        self.apex_p = APEX_P0;
        self.apex_ema = [0.12; 5];
        }
    }

    /// Position de départ du rang `slot` (grille en collisions, ligne de départ sinon).
    fn spawn_pose(&self, track: &Track, slot: usize) -> (Vec2, f32) {
        if self.config.physics_mode == PhysicsMode::F1Collision && slot < 40 {
            Self::grid_pose(track, slot)
        } else {
            track.start_pose()
        }
    }

    /// Population de la génération suivante pour les stratégies ES. Les candidats d'une même
    /// génération partent tous du même état et sont comparés sur la même piste.
    fn build_es_population(&mut self, strategy: EvoStrategy, ranked: &[usize], track: &Track, pop: usize) -> Vec<Car> {
        let mut next: Vec<Car> = Vec::with_capacity(pop);
        match strategy {
            EvoStrategy::MuLambda => {
                // (μ+λ) : les μ meilleurs restent (réévalués avec leurs enfants), le reste est
                // engendré par mutation gaussienne avec un pas auto-adaptatif hérité.
                let mu = (pop / 6).clamp(2, ranked.len());
                let dim = (self.cars[ranked[0]].brain.weights.len() + self.cars[ranked[0]].brain.biases.len()) as f32;
                let tau = 1.0 / (2.0 * dim.sqrt()).sqrt();
                for (k, &i) in ranked.iter().take(mu).enumerate() {
                    let (pos, angle) = self.spawn_pose(track, next.len());
                    let mut c = Car::new(pos, angle, self.cars[i].brain.clone(), k < 3);
                    c.es_sigma = self.cars[i].es_sigma;
                    next.push(c);
                }
                let mut k = 0usize;
                while next.len() < pop {
                    let parent = &self.cars[ranked[k % mu]];
                    let sigma = (parent.es_sigma * (tau * self.rng.next_gaussian()).exp()).clamp(0.004, 0.5);
                    let mut brain = parent.brain.clone();
                    for w in brain.weights.iter_mut().chain(brain.biases.iter_mut()) {
                        *w += sigma * self.rng.next_gaussian();
                    }
                    let (pos, angle) = self.spawn_pose(track, next.len());
                    let mut c = Car::new(pos, angle, brain, false);
                    c.es_sigma = sigma;
                    next.push(c);
                    k += 1;
                }
            }
            EvoStrategy::Mirrored => {
                let template = self.cars[ranked[0]].brain.clone();
                let dim = template.weights.len() + template.biases.len();
                let flat = |b: &Brain| -> Vec<f32> {
                    let mut v = Vec::with_capacity(dim);
                    v.extend_from_slice(&b.weights);
                    v.extend_from_slice(&b.biases);
                    v
                };
                let sigma = 0.04f32;
                let lr = 0.02f32;
                // 1. Mise à jour du centre à partir de la génération qui vient d'être évaluée.
                let pairs_prev = self.es_pairs;
                if let (Some(center), true) = (self.es_center.as_mut(), pairs_prev > 0 && self.cars.len() > 2 * pairs_prev) {
                    let m = 2 * pairs_prev;
                    // Rang de chaque candidat (0 = pire), égalités départagées par indice.
                    let mut order: Vec<usize> = (0..m).collect();
                    order.sort_by(|&a, &b| {
                        self.cars[a].fitness.total_cmp(&self.cars[b].fitness).then(b.cmp(&a))
                    });
                    let mut rank = vec![0usize; m];
                    for (r, &i) in order.iter().enumerate() {
                        rank[i] = r;
                    }
                    let util = |i: usize| rank[i] as f32 / (m - 1).max(1) as f32 - 0.5;
                    let mut grad = vec![0.0f32; dim];
                    for p in 0..pairs_prev {
                        let w = util(2 * p) - util(2 * p + 1);
                        if w == 0.0 {
                            continue;
                        }
                        let mut r = FastRng::new(self.es_gen_seed ^ p as u64);
                        for g in grad.iter_mut() {
                            *g += w * r.next_gaussian();
                        }
                    }
                    if self.es_m.len() != dim {
                        self.es_m = vec![0.0; dim];
                        self.es_v = vec![0.0; dim];
                        self.es_t = 0;
                    }
                    self.es_t += 1;
                    let (b1, b2) = (0.9f32, 0.999f32);
                    let bc1 = 1.0 - b1.powi(self.es_t);
                    let bc2 = 1.0 - b2.powi(self.es_t);
                    let scale = 1.0 / (pairs_prev as f32 * sigma);
                    for k in 0..dim {
                        let gk = grad[k] * scale - 0.005 * center[k];
                        self.es_m[k] = b1 * self.es_m[k] + (1.0 - b1) * gk;
                        self.es_v[k] = b2 * self.es_v[k] + (1.0 - b2) * gk * gk;
                        center[k] += lr * (self.es_m[k] / bc1) / ((self.es_v[k] / bc2).sqrt() + 1e-8);
                    }
                } else if self.es_center.is_none() {
                    self.es_center = Some(flat(&self.cars[ranked[0]].brain));
                }
                // 2. Nouvelle génération : centre ± σ·ε, plus le centre lui-même en dernier.
                let center = self.es_center.clone().unwrap_or_else(|| flat(&template));
                let pairs = (pop.saturating_sub(1)) / 2;
                self.es_pairs = pairs;
                self.es_gen_seed = 0xE5_0000_0000u64 ^ ((self.generation as u64 + 1) << 20) ^ self.rng.next_u64() & 0xFFFF_F000;
                let nw = template.weights.len();
                let build = |theta: &[f32]| -> Brain {
                    let mut b = template.clone();
                    b.weights.copy_from_slice(&theta[..nw]);
                    b.biases.copy_from_slice(&theta[nw..]);
                    b
                };
                for p in 0..pairs {
                    let mut r = FastRng::new(self.es_gen_seed ^ p as u64);
                    let eps: Vec<f32> = (0..dim).map(|_| r.next_gaussian()).collect();
                    for sign in [1.0f32, -1.0] {
                        let theta: Vec<f32> = center.iter().zip(&eps).map(|(c, e)| c + sign * sigma * e).collect();
                        let (pos, angle) = self.spawn_pose(track, next.len());
                        next.push(Car::new(pos, angle, build(&center_clamped(&theta)), false));
                    }
                }
                while next.len() < pop {
                    let (pos, angle) = self.spawn_pose(track, next.len());
                    next.push(Car::new(pos, angle, build(&center), true));
                }
            }
            EvoStrategy::Apex => return self.build_apex_population(ranked, track, pop),
            EvoStrategy::Darwin => {}
        }
        next
    }


    /// Apex Evolution : un seul optimiseur, cinq opérateurs complémentaires.
    ///
    /// 0. **Local** : mutation gaussienne d'un des meilleurs, avec un pas propre à l'individu (auto-adaptatif).
    /// 1. **Centre miroir** : paires symétriques θ ± σε autour du centre des meilleurs (recombinaison pondérée
    ///    par rang) : l'équivalent d'une estimation de gradient sans dérivée.
    /// 2. **Croisement par neurones** : chaque neurone (sa ligne de poids et son biais) vient de l'un de deux
    ///    parents ; un neurone est l'unité fonctionnelle, couper au milieu d'une ligne détruit sa fonction.
    /// 3. **Gènes** : mutation creuse et forte de 8 % des poids, pour explorer sans abîmer le reste.
    /// 4. **Dérive** : on prolonge le dernier déplacement du centre des élites (effet d'élan).
    ///
    /// Les parts des opérateurs se règlent seules : à chaque génération, on mesure la fraction des enfants de
    /// chaque opérateur qui entre parmi les μ meilleurs et on déplace les parts vers les opérateurs gagnants
    /// (plancher de 4 % pour ne jamais en éteindre un). Les μ meilleurs sont conservés tels quels : jamais de
    /// régression.
    fn build_apex_population(&mut self, ranked: &[usize], track: &Track, pop: usize) -> Vec<Car> {
        // Réglages retenus : choisis sur des graines distinctes de celles du
        // protocole de jugement.
        const MU_DIV: f32 = 16.0; // élites = population / 16, au moins 8 (mesuré meilleur que 1/8 sur 3 circuits, graines de réglage puis de jugement)
        const ADAPT: f32 = 0.2; // vitesse de la moyenne mobile des taux de succès
        const FLOOR: f32 = 0.04; // part minimale de chaque opérateur
        let mu = ((pop as f32 / MU_DIV) as usize).max(8).clamp(2, ranked.len());
        // 1. Adaptation des parts d'opérateurs d'après la génération qui vient d'être évaluée.
        let mut tried = [0.0f32; 5];
        let mut won = [0.0f32; 5];
        for (r, &i) in ranked.iter().enumerate() {
            let op = self.cars[i].es_op as usize;
            if op < 5 {
                tried[op] += 1.0;
                if r < mu {
                    // Crédit pondéré par le rang : un enfant qui prend la tête compte plus qu'un enfant qui
                    // se contente d'égaler le dernier élite (sinon les opérateurs qui recopient le centre,
                    // croisement et dérive, étouffent la mutation locale qui fait les derniers gains).
                    let q = 1.0 - r as f32 / mu as f32;
                    won[op] += q * q;
                }
            }
        }
        let rate: [f32; 5] = std::array::from_fn(|k| if tried[k] > 0.0 { won[k] / tried[k] } else { f32::NAN });
        // Taux de succès lissés sur plusieurs générations (un seul tirage est trop bruité en fin d'évolution,
        // quand presque aucun enfant n'entre plus dans l'élite), puis parts proportionnelles au plancher près.
        for (ema, r) in self.apex_ema.iter_mut().zip(rate.iter()) {
            if !r.is_nan() {
                *ema = (1.0 - ADAPT) * *ema + ADAPT * r;
            }
        }
        let ema_sum: f32 = self.apex_ema.iter().sum::<f32>().max(1e-6);
        if rate.iter().any(|r| !r.is_nan()) {
            for k in 0..5 {
                self.apex_p[k] = FLOOR + (1.0 - 5.0 * FLOOR) * self.apex_ema[k] / ema_sum;
            }
        }

        let template = self.cars[ranked[0]].brain.clone();
        let nw = template.weights.len();
        let dim = nw + template.biases.len();
        let tau = 1.0 / (2.0 * (dim as f32).sqrt()).sqrt();
        let mut next: Vec<Car> = Vec::with_capacity(pop);

        // 2. Élites conservés tels quels (μ+λ).
        for (k, &i) in ranked.iter().take(mu).enumerate() {
            let (pos, angle) = self.spawn_pose(track, next.len());
            let mut c = Car::new(pos, angle, self.cars[i].brain.clone(), k < 3);
            c.es_sigma = self.cars[i].es_sigma;
            next.push(c);
        }

        // 3. Centre = recombinaison pondérée par rang des μ meilleurs (poids logarithmiques de type CMA).
        let wts: Vec<f32> = (0..mu).map(|i| ((mu as f32 + 0.5).ln() - ((i + 1) as f32).ln()).max(0.0)).collect();
        let wsum: f32 = wts.iter().sum::<f32>().max(1e-9);
        let mut center = vec![0.0f32; dim];
        let mut sigma_c = 0.0f32;
        for (w, &i) in wts.iter().zip(ranked.iter()) {
            let b = &self.cars[i].brain;
            let wn = w / wsum;
            for (c, x) in center[..nw].iter_mut().zip(&b.weights) {
                *c += wn * x;
            }
            for (c, x) in center[nw..].iter_mut().zip(&b.biases) {
                *c += wn * x;
            }
            sigma_c += wn * self.cars[i].es_sigma;
        }
        let sigma_c = sigma_c.clamp(0.004, 0.5);
        // Déplacement du centre des élites depuis la génération précédente (mémoire d'un pas).
        let drift: Vec<f32> = match &self.es_center {
            Some(prev) if prev.len() == dim => center.iter().zip(prev).map(|(c, p)| c - p).collect(),
            _ => vec![0.0; dim],
        };
        self.es_center = Some(center.clone());
        let build = |theta: &[f32]| -> Brain {
            let mut b = template.clone();
            b.weights.copy_from_slice(&theta[..nw]);
            b.biases.copy_from_slice(&theta[nw..]);
            b
        };

        // 4. Quotas par opérateur. Phase d'exploration : tant qu'aucun tour n'a été bouclé, les élites sont des réseaux
        // sans lien de parenté, dont la moyenne (le centre) n'a pas de sens : les opérateurs qui reposent sur le centre ou
        // le croisement n'ont que le plancher, et la moitié des enfants vient de la mutation locale (le reste des gènes).
        // Mesuré sur les graines de réglage : supprime les graines sans aucun tour bouclé du circuit 5, sans coût visible.
        let mut shares = self.apex_p;
        if self.all_time_best_lap.is_none() {
            let rest = 1.0 - EXPLORE_LOCAL_SHARE;
            shares = [EXPLORE_LOCAL_SHARE, 0.04, 0.04, rest * 0.7, 0.04];
            let sum: f32 = shares.iter().sum();
            for v in shares.iter_mut() {
                *v /= sum;
            }
        }
        let lambda = pop.saturating_sub(mu);
        let n1 = (((shares[1] * lambda as f32) / 2.0).round() as usize * 2).min(lambda);
        let n2 = ((shares[2] * lambda as f32).round() as usize).min(lambda - n1);
        let n3 = ((shares[3] * lambda as f32).round() as usize).min(lambda - n1 - n2);
        let n4 = ((shares[4] * lambda as f32).round() as usize).min(lambda - n1 - n2 - n3);
        let n0 = lambda - n1 - n2 - n3 - n4;

        // Tirage d'un parent biaisé vers les meilleurs (loi u²).
        let pick = |rng: &mut FastRng, m: usize| -> usize {
            let u = rng.next_f32();
            ((u * u * m as f32) as usize).min(m - 1)
        };

        // Opérateur 0 : mutation locale auto-adaptative.
        for _ in 0..n0 {
            let parent = &self.cars[ranked[pick(&mut self.rng, mu)]];
            let sigma = (parent.es_sigma * (tau * self.rng.next_gaussian()).exp()).clamp(0.004, 0.5);
            let mut brain = parent.brain.clone();
            for w in brain.weights.iter_mut().chain(brain.biases.iter_mut()) {
                *w += sigma * self.rng.next_gaussian();
            }
            let (pos, angle) = self.spawn_pose(track, next.len());
            let mut c = Car::new(pos, angle, brain, false);
            c.es_sigma = sigma;
            c.es_op = 0;
            next.push(c);
        }
        // Opérateur 1 : paires miroir autour du centre.
        for _ in 0..n1 / 2 {
            let sigma = (sigma_c * (tau * self.rng.next_gaussian()).exp()).clamp(0.004, 0.5);
            let eps: Vec<f32> = (0..dim).map(|_| self.rng.next_gaussian()).collect();
            for sign in [1.0f32, -1.0] {
                let theta: Vec<f32> = center.iter().zip(&eps).map(|(c, e)| c + sign * sigma * e).collect();
                let (pos, angle) = self.spawn_pose(track, next.len());
                let mut c = Car::new(pos, angle, build(&center_clamped(&theta)), false);
                c.es_sigma = sigma;
                c.es_op = 1;
                next.push(c);
            }
        }
        // Opérateur 2 : croisement par neurones + petite mutation.
        for _ in 0..n2 {
            let pool = (2 * mu).min(ranked.len());
            let a = ranked[pick(&mut self.rng, pool)];
            let b = ranked[pick(&mut self.rng, pool)];
            let (pa, pb) = (&self.cars[a], &self.cars[b]);
            let mut brain = pa.brain.clone();
            let (mut w_off, mut b_off) = (0usize, 0usize);
            for l in 0..brain.layers.len().saturating_sub(1) {
                let (in_n, out_n) = (brain.layers[l], brain.layers[l + 1]);
                for o in 0..out_n {
                    if self.rng.next_f32() < 0.5 {
                        let r = w_off + o * in_n..w_off + (o + 1) * in_n;
                        brain.weights[r.clone()].copy_from_slice(&pb.brain.weights[r]);
                        brain.biases[b_off + o] = pb.brain.biases[b_off + o];
                    }
                }
                w_off += in_n * out_n;
                b_off += out_n;
            }
            let sigma = (0.5 * (pa.es_sigma + pb.es_sigma)).clamp(0.004, 0.5);
            for w in brain.weights.iter_mut().chain(brain.biases.iter_mut()) {
                *w += 0.3 * sigma * self.rng.next_gaussian();
            }
            let (pos, angle) = self.spawn_pose(track, next.len());
            let mut c = Car::new(pos, angle, brain, false);
            c.es_sigma = sigma;
            c.es_op = 2;
            next.push(c);
        }
        // Opérateur 3 : mutation creuse et forte (8 % des gènes).
        for _ in 0..n3 {
            let parent = &self.cars[ranked[pick(&mut self.rng, mu)]];
            let sigma = parent.es_sigma;
            let mut brain = parent.brain.clone();
            for w in brain.weights.iter_mut().chain(brain.biases.iter_mut()) {
                if self.rng.next_f32() < 0.08 {
                    *w += 3.0 * sigma * self.rng.next_gaussian();
                }
            }
            let (pos, angle) = self.spawn_pose(track, next.len());
            let mut c = Car::new(pos, angle, brain, false);
            c.es_sigma = sigma;
            c.es_op = 3;
            next.push(c);
        }
        // Opérateur 4 : dérive. On prolonge le déplacement du centre (élan), avec un bruit réduit.
        for _ in 0..n4 {
            let k = 0.5 + 1.5 * self.rng.next_f32();
            let sigma = (sigma_c * (tau * self.rng.next_gaussian()).exp()).clamp(0.004, 0.5);
            let theta: Vec<f32> = center
                .iter()
                .zip(&drift)
                .map(|(c, d)| c + k * d + 0.5 * sigma * self.rng.next_gaussian())
                .collect();
            let (pos, angle) = self.spawn_pose(track, next.len());
            let mut c = Car::new(pos, angle, build(&center_clamped(&theta)), false);
            c.es_sigma = sigma;
            c.es_op = 4;
            next.push(c);
        }
        while next.len() < pop {
            let (pos, angle) = self.spawn_pose(track, next.len());
            next.push(Car::new(pos, angle, build(&center), false));
        }
        next
    }

    #[inline]
    fn tournament_pick(&mut self, ranked: &[usize], pool_size: usize) -> usize {
        let a = self.rng.next_usize(pool_size);
        let b = self.rng.next_usize(pool_size);
        let c = self.rng.next_usize(pool_size);
        ranked[a.min(b).min(c)]
    }

    pub fn build_car_instances(&self, show_dead: bool, show_ghost: bool) -> Vec<CarInstance> {
        // In Best Lap Replay mode, showcase only the Champion Ghost car!
        if self.replay_mode && !self.best_ghost.is_empty() {
            let gf = self.best_ghost[self.ghost_tick_idx % self.best_ghost.len()];
            return vec![CarInstance {
                pos: gf.pos.to_array(),
                angle: gf.angle,
                speed_norm: 0.92,
                color: [1.0, 0.88, 0.22, 1.0],
                flags: [0.0, 1.0, 1.0, 0.0],
                level: 0.0,
                _pad: [0.0; 3],
            }];
        }

        let mut out = Vec::with_capacity(self.cars.len() + 2);
        let focus_idx = self.selected_idx.unwrap_or(self.leader_idx);

        if show_dead {
            for car in &self.cars {
                if !car.alive {
                    out.push(CarInstance {
                        pos: car.pos.to_array(),
                        angle: car.angle,
                        speed_norm: 0.0,
                        color: [0.22, 0.25, 0.30, 0.20],
                        flags: [0.0, 0.0, 0.20, car.steer],
                        level: car.level as f32,
                        _pad: [0.0; 3],
                    });
                }
            }
        }

        if self.cup.active {
            for (i, car) in self.cars.iter().enumerate() {
                if !car.alive {
                    continue;
                }
                let spd = (car.speed / 145.0).clamp(0.0, 1.0);
                let brake = if car.throttle < -0.15 { (-car.throttle).clamp(0.0, 1.0) } else { 0.0 };
                let col = car.team_color.unwrap_or([0.2, 0.7, 0.95, 1.0]);
                let glow = if i == focus_idx { 0.95 } else if car.in_slipstream { 0.45 } else { 0.15 };
                out.push(CarInstance {
                    pos: car.pos.to_array(),
                    angle: car.angle,
                    speed_norm: spd,
                    color: col,
                    flags: [brake, glow, 1.0, car.steer],
                    level: car.level as f32,
                    _pad: [0.0; 3],
                });
            }
        } else {
            for (i, car) in self.cars.iter().enumerate() {
                if !car.alive || car.is_elite || i == focus_idx {
                    continue;
                }
                let spd = (car.speed / 145.0).clamp(0.0, 1.0);
                let brake = if car.throttle < -0.15 { (-car.throttle).clamp(0.0, 1.0) } else { 0.0 };
                let color = if self.config.color_by_species {
                    let palette = [
                        [0.20, 0.78, 1.00, 0.90],
                        [0.24, 0.92, 0.56, 0.90],
                        [0.98, 0.54, 0.16, 0.90],
                        [0.82, 0.38, 1.00, 0.90],
                        [1.00, 0.34, 0.48, 0.90],
                        [0.98, 0.88, 0.24, 0.90],
                    ];
                    palette[(car.species_id as usize) % palette.len()]
                } else {
                    [0.60 + 0.32 * spd, 0.62 + 0.28 * spd, 0.66 + 0.18 * spd, 0.88]
                };
                out.push(CarInstance {
                    pos: car.pos.to_array(),
                    angle: car.angle,
                    speed_norm: spd,
                    color,
                    flags: [brake, if car.in_slipstream { 0.35 } else { 0.0 }, 0.86, car.steer],
                    level: car.level as f32,
                    _pad: [0.0; 3],
                });
            }

            if self.show_oracle {
                // Le fantôme repart à chaque génération / manche : même départ arrêté que les voitures.
                let idx = (self.gen_time / FIXED_DT) as usize;
                if let Some(&(pos, angle, spd)) = self.oracle_ghost.get(idx) {
                    out.push(CarInstance {
                        pos: pos.to_array(),
                        angle,
                        speed_norm: (spd / 145.0).clamp(0.0, 1.0),
                        color: [1.0, 0.95, 0.72, 0.62],
                        flags: [0.0, 0.9, 0.62, 0.0],
                        level: 0.0,
                        _pad: [0.0; 3],
                    });
                }
            }

            if show_ghost && !self.best_ghost.is_empty() {
                let gf = self.best_ghost[self.ghost_tick_idx % self.best_ghost.len()];
                out.push(CarInstance {
                    pos: gf.pos.to_array(),
                    angle: gf.angle,
                    speed_norm: 0.85,
                    color: [0.56, 0.95, 0.70, 0.42],
                    flags: [0.0, 0.6, 0.42, 0.0],
                    level: 0.0,
                    _pad: [0.0; 3],
                });
            }

            for (i, car) in self.cars.iter().enumerate() {
                if !car.alive || !car.is_elite || i == focus_idx {
                    continue;
                }
                let spd = (car.speed / 145.0).clamp(0.0, 1.0);
                let brake = if car.throttle < -0.15 { (-car.throttle).clamp(0.0, 1.0) } else { 0.0 };
                out.push(CarInstance {
                    pos: car.pos.to_array(),
                    angle: car.angle,
                    speed_norm: spd,
                    color: [1.0, 0.72, 0.14, 0.95],
                    flags: [brake, 0.5, 0.95, car.steer],
                    level: car.level as f32,
                    _pad: [0.0; 3],
                });
            }

            if let Some(car) = self.cars.get(focus_idx) {
                let spd = (car.speed / 145.0).clamp(0.0, 1.0);
                let brake = if car.throttle < -0.15 { (-car.throttle).clamp(0.0, 1.0) } else { 0.0 };
                out.push(CarInstance {
                    pos: car.pos.to_array(),
                    angle: car.angle,
                    speed_norm: spd,
                    color: [1.0, 0.90, 0.22, 1.0],
                    flags: [brake, 1.0, 1.0, car.steer],
                    level: car.level as f32,
                    _pad: [0.0; 3],
                });
            }
        }

        if let Some(pcar) = &self.player_car {
            let spd = (pcar.speed / 145.0).clamp(0.0, 1.0);
            let brake = if pcar.throttle < -0.15 { (-pcar.throttle).clamp(0.0, 1.0) } else { 0.0 };
            let alpha = if pcar.alive { 1.0 } else { 0.4 };
            out.push(CarInstance {
                pos: pcar.pos.to_array(),
                angle: pcar.angle,
                speed_norm: spd,
                color: [0.98, 0.18, 0.24, alpha],
                flags: [brake, 0.95, alpha, pcar.steer],
                level: pcar.level as f32,
                _pad: [0.0; 3],
            });
        }

        // Avec un pont, les voitures de sol sont dessinées avant le tablier, celles du pont après (tri stable : l'ordre
        // d'empilement des autres voitures, la voiture suivie en dernier, ne change pas).
        if out.iter().any(|c| c.level > 0.5) {
            out.sort_by(|a, b| a.level.total_cmp(&b.level));
        }
        out
    }

    pub fn build_segment_instances(
        &self,
        show_skidmarks: bool,
        show_ghost_line: bool,
        show_lidar: bool,
        show_ribbons: bool,
        show_heatmap: bool,
    ) -> Vec<SegmentInstance> {
        let mut segs = Vec::with_capacity(
            self.skidmarks.len() + self.heatmap.len() + self.leader_rays.len() + self.particles.len() + 256,
        );

        if show_heatmap {
            segs.extend_from_slice(&self.heatmap);
        }

        if show_skidmarks {
            segs.extend_from_slice(&self.skidmarks);
        }

        if (show_ghost_line || self.replay_mode) && !self.cup.active && self.best_ghost.len() > 6 {
            let step = 3usize;
            let mut i = 0;
            while i + step < self.best_ghost.len() {
                let a = self.best_ghost[i].pos;
                let b = self.best_ghost[i + step].pos;
                if a.distance_squared(b) < 900.0 {
                    segs.push(SegmentInstance {
                        a: a.to_array(),
                        b: b.to_array(),
                        width: 0.95,
                        _pad: 0.0,
                        color: [0.15, 0.90, 1.0, 0.28],
                    });
                }
                i += step;
            }
        }

        // Dynamic Glowing Speed Ribbons behind Top 3 cars!
        if show_ribbons && !self.replay_mode {
            let ribbon_cols = [
                [1.00, 0.85, 0.20], // P1 Gold
                [0.20, 0.88, 1.00], // P2 Cyan
                [0.24, 0.92, 0.56], // P3 Emerald
            ];
            for (r_idx, ribbon) in self.top_ribbons.iter().enumerate() {
                if ribbon.len() < 2 {
                    continue;
                }
                let n = (ribbon.len() - 1) as f32;
                let c = ribbon_cols[r_idx];
                for (k, w) in ribbon.windows(2).enumerate() {
                    let frac = (k as f32 + 1.0) / n;
                    segs.push(SegmentInstance {
                        a: w[0].to_array(),
                        b: w[1].to_array(),
                        width: 0.4 + frac * 1.15,
                        _pad: 0.0,
                        color: [c[0], c[1], c[2], frac * 0.55],
                    });
                }
            }
        }

        if show_lidar && !self.replay_mode {
            segs.extend_from_slice(&self.leader_rays);
        }

        for s in &self.particles {
            let alpha = (s.life / s.max_life).clamp(0.0, 1.0) * s.color[3];
            let tail = s.pos - s.vel * 0.035;
            segs.push(SegmentInstance {
                a: tail.to_array(),
                b: s.pos.to_array(),
                width: s.width,
                _pad: 0.0,
                color: [s.color[0], s.color[1], s.color[2], alpha],
            });
        }

        segs
    }

    pub fn focused_car(&self) -> Option<&Car> {
        if let Some(pcar) = &self.player_car
            && pcar.alive {
                return Some(pcar);
            }
        let idx = self
            .selected_idx
            .filter(|&i| i < self.cars.len())
            .unwrap_or(self.leader_idx);
        self.cars.get(idx)
    }

    pub fn focused_ai_car(&self) -> Option<&Car> {
        let idx = self
            .selected_idx
            .filter(|&i| i < self.cars.len())
            .unwrap_or(self.leader_idx);
        self.cars.get(idx)
    }

    pub fn replay_pos(&self) -> Option<Vec2> {
        if self.replay_mode && !self.best_ghost.is_empty() {
            Some(self.best_ghost[self.ghost_tick_idx % self.best_ghost.len()].pos)
        } else {
            None
        }
    }

    pub fn pick_car_at(&mut self, world_pos: Vec2, max_radius: f32) -> bool {
        let mut best_d2 = max_radius * max_radius;
        let mut found = None;
        for (i, car) in self.cars.iter().enumerate() {
            let d2 = car.pos.distance_squared(world_pos);
            if d2 < best_d2 {
                best_d2 = d2;
                found = Some(i);
            }
        }
        self.selected_idx = found;
        found.is_some()
    }
}

/// Initialise la projection continue d'une voiture (départ, grille, transfert de piste).
fn init_car_tracking(car: &mut Car, track: &Track) {
    let idx = observe::project_global(track, car.pos);
    let (idx, t, _) = observe::project_local(track, car.pos, idx, 4);
    car.track_idx = idx;
    car.level = track.level_at(idx);
    car.last_progress = t;
    // Juste après la ligne : s ∈ [0, 0.5) ; derrière (grille) : s ∈ (-0.5, 0).
    car.total_progress = if t > 0.5 { t - 1.0 } else { t };
    car.max_progress = car.total_progress;
    car.lap_clock = 0.0;
    car.track_ready = true;
}

/// Environnement de conduite complet d'une voiture du jeu (surface, pneus, usure, pluie,
/// dégâts, carrière, aspiration, ERS, DRS). Sans Cup ni météo, identique au labo headless.
#[inline]
#[allow(clippy::too_many_arguments)]
fn car_env(
    car: &Car,
    surf: SurfaceType,
    _vclass: VehicleClass,
    tire: TireCompound,
    wetness: f32,
    career_eng: f32,
    career_aero: f32,
    slope: f32,
    is_player: bool,
) -> DriveEnv {
    let (tire_grip_base, _) = tire.grip_and_wear();
    let damage_grip = 1.0 - car.wing_damage * 0.38;
    let rain_grip = 1.0 - wetness * 0.36;
    let tire_grip = (tire_grip_base - car.tire_wear * 0.55).max(0.62) * damage_grip * rain_grip * career_aero;
    let slip = car.in_slipstream;
    DriveEnv {
        grip: surf.grip() * tire_grip,
        accel_mult: surf.accel_mult() * if slip { 1.08 } else { 1.0 } * career_eng,
        drag_mult: surf.drag_mult() * if slip { 0.72 } else { 1.0 },
        top_mult: (if surf == SurfaceType::Boost { 1.18 } else { 1.0 })
            * (if slip { 1.12 } else { 1.0 })
            * (if car.ers_active { 1.14 } else { 1.0 })
            * career_eng,
        slope_accel: -slope * 42.0,
        is_player,
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn step_car_physics(
    car: &mut Car,
    steer_cmd: f32,
    throttle_cmd: f32,
    track: &Track,
    stall_timeout: f32,
    is_player: bool,
    is_cup: bool,
    vclass: VehicleClass,
    qualifying_mode: bool,
    coach_aggression: f32,
    coach_smoothness: f32,
    tire: TireCompound,
    env: DriveEnv,
) {
    let _ = (qualifying_mode, coach_aggression);
    let (_, tire_wear_rate) = tire.grip_and_wear();
    let params = vclass.params();

    // Physique Apex Dynamics (ellipse de friction, appui, caractère de classe).
    let mut st = dynamics::VehicleState {
        pos: car.pos,
        vel: car.vel,
        angle: car.angle,
        yaw_rate: car.angular_vel,
        steer: car.steer,
    };
    let prev_steer = car.steer;
    let info = dynamics::integrate(&params, &mut st, steer_cmd, throttle_cmd, &env, FIXED_DT);
    car.pos = st.pos;
    car.vel = st.vel;
    car.angle = st.angle;
    car.angular_vel = st.yaw_rate;
    car.steer = st.steer;
    car.steer_jerk += (car.steer - prev_steer).abs();
    car.throttle = throttle_cmd;
    car.speed = info.u;
    car.lateral_speed = info.v;
    car.drifting = info.sliding || (throttle_cmd < -0.55 && info.u > 35.0);
    // Usure APRÈS le calcul de glisse du pas courant (P1-03).
    if is_cup {
        let extra_wear = if info.sliding { 2.4 } else { 1.0 };
        car.tire_wear = (car.tire_wear + tire_wear_rate * extra_wear * FIXED_DT).clamp(0.0, 0.42);
    }

    let new_cell = track.sample_cell_lvl(car.level, car.pos);
    if new_cell.sd >= -1.6 {
        if is_cup {
            let back = track.samples[car.track_idx % track.samples.len().max(1)].pos;
            let inward = (back - car.pos).normalize_or_zero();
            car.pos += inward * 1.8;
            car.vel *= 0.45;
            car.crashed_this_tick = true;
            // Le chrono continue pendant l'incident (P0-06).
            car.lap_clock += 1.0;
            car.current_lap_time = (car.lap_clock * FIXED_DT as f64) as f32;
            return;
        } else {
            car.alive = false;
            car.crashed_this_tick = true;
            car.vel = Vec2::ZERO;
            return;
        }
    }

    // Projection continue + franchissement de ligne interpolé sous le tick (P0-06).
    let (idx, t, _) = observe::project_local(track, car.pos, car.track_idx, 12);
    let mut delta = t - car.last_progress;
    if delta > 0.5 {
        delta -= 1.0;
    } else if delta < -0.5 {
        delta += 1.0;
    }
    let s_prev = car.total_progress;
    let s_new = s_prev + delta;
    car.track_idx = idx;
    car.level = track.level_at(idx);
    car.last_progress = t;
    car.total_progress = s_new;
    car.lap_clock += 1.0;
    let next_line = (car.laps + 1) as f32;
    if s_new >= next_line && s_prev < next_line && delta > 0.0 {
        let frac = ((next_line - s_prev) / (s_new - s_prev)).clamp(0.0, 1.0) as f64;
        let lap_ticks = car.lap_clock - 1.0 + frac;
        let lt = (lap_ticks * FIXED_DT as f64) as f32;
        car.laps += 1;
        car.lap_completed_this_tick = true;
        if car.best_lap_time.is_none_or(|best| lt < best) {
            car.best_lap_time = Some(lt);
        }
        car.lap_clock = 1.0 - frac;
    }
    car.current_lap_time = (car.lap_clock * FIXED_DT as f64) as f32;
    car.time_alive += FIXED_DT;
    car.sector_timer += FIXED_DT;
    car.speed_accum += car.speed.max(0.0);

    // Secteurs : mêmes frontières que la ligne (tiers de la longueur réelle), en avant seulement.
    let new_sec = if t < 1.0 / 3.0 {
        0u8
    } else if t < 2.0 / 3.0 {
        1u8
    } else {
        2u8
    };
    if new_sec != car.current_sector && delta > 0.0 && car.total_progress > 0.25 {
        let finished_sec = car.current_sector;
        let st = car.sector_timer;
        if st > 1.2 && st < 40.0 {
            if car.best_sectors[finished_sec as usize].is_none_or(|b| st < b) {
                car.best_sectors[finished_sec as usize] = Some(st);
            }
            car.last_sector_split = Some((finished_sec, st));
        }
        car.sector_timer = 0.0;
        car.current_sector = new_sec;
    }

    if !is_player && !is_cup {
        if car.total_progress > car.max_progress + 0.0025 {
            car.max_progress = car.total_progress;
            car.stall_timer = 0.0;
        } else {
            car.stall_timer += FIXED_DT;
            if car.stall_timer > stall_timeout || car.total_progress < -0.025 {
                car.alive = false;
                return;
            }
        }
    } else if car.total_progress > car.max_progress {
        car.max_progress = car.total_progress;
    }

    // Fitness LEXICOGRAPHIQUE (P0-07) : tout tour valide bat tout non-finisseur ; entre
    // finisseurs, le meilleur tour ; entre non-finisseurs, la progression continue. La
    // régularité ne sert que de départage (elle ne peut pas racheter un crash).
    let jerk = car.steer_jerk / (car.time_alive / FIXED_DT).max(1.0);
    car.fitness = match car.best_lap_time {
        Some(bl) => 100_000.0 + 1_000_000.0 / bl.max(5.0) - jerk * 5.0 * coach_smoothness,
        None => car.max_progress.clamp(0.0, 0.999) * 50_000.0 - jerk * 5.0 * coach_smoothness,
    }
    .max(0.0);
}

#[inline]
fn push_ring(buf: &mut Vec<SegmentInstance>, cursor: &mut usize, cap: usize, seg: SegmentInstance) {
    if buf.len() < cap {
        buf.push(seg);
    } else {
        buf[*cursor] = seg;
        *cursor = (*cursor + 1) % cap;
    }
}

/// Parts initiales des opérateurs d'Apex Evolution (local, centre miroir, croisement, gènes, dérive).
/// Part de la mutation locale tant qu'aucun tour n'a été bouclé (phase d'exploration d'Apex).
const EXPLORE_LOCAL_SHARE: f32 = 0.5;
const APEX_P0: [f32; 5] = [0.34, 0.20, 0.20, 0.10, 0.16];

/// Borne les paramètres d'un candidat (jamais de valeur non finie ou démesurée).
fn center_clamped(theta: &[f32]) -> Vec<f32> {
    theta.iter().map(|w| if w.is_finite() { w.clamp(-12.0, 12.0) } else { 0.0 }).collect()
}

/// Facteur de rythme de l'élimination par rang d'Apex pour un circuit : 1 pour les circuits du jeu (mesures inchangées),
/// temps de référence / 20 s, entre 1 et 3, pour un circuit réel (tour plus long, virages plus serrés).
pub fn racing_cull_scale(def: &crate::track::TrackDef) -> f32 {
    if def.category == crate::track::TrackCategory::Official { (def.medals.platinum / 20.0).clamp(1.0, 3.0) } else { 1.0 }
}
