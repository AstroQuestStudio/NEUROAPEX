use crate::audio::AudioEngine;
use crate::brain::{Activation, Brain, BrainMode};
use crate::net::{
    decode_brain_code, decode_track_code, encode_brain_code, encode_track_code, LobbyRole,
    OnlineLobby,
};
use crate::presets::{
    default_presets, load_brain, load_campaign, load_custom_tracks, load_garage_brains,
    new_blank_circuit, save_brain, save_campaign, save_custom_track, save_garage_brain,
    CampaignSave,
};
use crate::renderer::{CameraUniform, GpuRenderer, ViewportCallback};
use crate::sim::{EvoStrategy, 
    CupState, PhysicsMode, PlayerInput, SimConfig, Simulation, TireCompound, VehicleClass, FIXED_DT,
};
use crate::track::{
    generate_procedural_circuit, ControlPoint, SdfCell, SurfaceType, Track, TrackCategory,
    TrackDef, TrackObstacle,
};
use crate::ui::{
    apply_motorsport_theme, chamfer_frame, chamfer_poly, draw_car_telemetry, draw_circuit_card, draw_evolution_chart,
    draw_player_race_hud, draw_race_results, ResultsAction,
    draw_f1_leaderboard_tower, draw_lights_out_gantry, draw_minimap, draw_neural_net_widget,
    draw_sector_popup, draw_species_bar, draw_speed_telemetry_chart, draw_tv_broadcast_hud,
    f1_dock_button, f1_menu_button, f1_pill_button, f1_section_header, f1_slider_f32,
    f1_slider_usize, f1_stat_chip, f1_toggle, surface_color, Medal, BRONZE, CRIMSON, ACCENT,
    EMERALD, GOLD, PLATINUM, SILVER, CardAction,
};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, TextureHandle};
use eframe::egui_wgpu;
use glam::Vec2;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

const MENU_BG_BYTES: &[u8] = include_bytes!("../assets/menu_bg.jpg");
const CAMPAIGN_PATH: &str = "saves/campaign.json";

#[derive(Clone, Copy, PartialEq, Eq)]
enum AppScreen {
    Menu,
    Campaign,
    Online,
    Settings,
    Racing,
}

/// Only ONE focused floating glass drawer can be open at a time (zero cluttered sidebars!).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveDrawer {
    None,
    AiDarwin,
    GarageModes,
    TelemetryBrain,
    TrackStudio,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CameraMode {
    Overview,
    Director,
    FollowLeader,
    Free,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LightingMode {
    Daylight,
    Twilight,
    NightGp,
}

impl LightingMode {
    fn as_f32(self) -> f32 {
        match self {
            LightingMode::Daylight => 0.0,
            LightingMode::Twilight => 1.0,
            LightingMode::NightGp => 2.0,
        }
    }

    fn label(self) -> &'static str {
        match self {
            LightingMode::Daylight => "Day",
            LightingMode::Twilight => "Dusk",
            LightingMode::NightGp => "Night",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpeedPreset {
    SlowMo,
    Normal,
    Fast5x,
    Fast15x,
    Turbo,
}

impl SpeedPreset {
    fn label(self) -> &'static str {
        match self {
            SpeedPreset::SlowMo => "0.25x",
            SpeedPreset::Normal => "1x",
            SpeedPreset::Fast5x => "5x",
            SpeedPreset::Fast15x => "15x",
            SpeedPreset::Turbo => "TURBO",
        }
    }

    fn multiplier(self) -> f32 {
        match self {
            SpeedPreset::SlowMo => 0.25,
            SpeedPreset::Normal => 1.0,
            SpeedPreset::Fast5x => 5.0,
            SpeedPreset::Fast15x => 15.0,
            SpeedPreset::Turbo => 60.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FpsCap {
    VSync,
    Cap60,
    Cap120,
    Max,
}

impl FpsCap {
    fn label(self) -> &'static str {
        match self {
            FpsCap::VSync => "VSync",
            FpsCap::Cap60 => "60 FPS",
            FpsCap::Cap120 => "120 FPS",
            FpsCap::Max => "MAX",
        }
    }
    fn next(self) -> Self {
        match self {
            FpsCap::VSync => FpsCap::Cap60,
            FpsCap::Cap60 => FpsCap::Cap120,
            FpsCap::Cap120 => FpsCap::Max,
            FpsCap::Max => FpsCap::VSync,
        }
    }
}

/// Résultat du calcul du fantôme de référence : clé (version de piste, classe) et fantôme éventuel.
type OracleMessage = ((u64, &'static str), Option<crate::lab::ReferenceGhost>);

/// Échauffement sur un tracé adouci : tant qu'aucun tour n'est bouclé, la population apprend sur une version douce du circuit réel ;
/// dès le premier tour, elle passe au vrai tracé (cerveaux conservés). Les tours de l'échauffement ne comptent pas pour la campagne.
struct Warmup {
    /// Étapes restantes, de la plus douce à la plus dure ; la dernière est le vrai tracé.
    stages: Vec<TrackDef>,
    soft_version: u64,
}

pub struct NeuroApexApp {
    warmup: Option<Warmup>,
    screen: AppScreen,
    active_drawer: ActiveDrawer,
    campaign_tab: TrackCategory,
    _menu_bg_tex: Option<TextureHandle>,
    audio: AudioEngine,
    campaign: CampaignSave,
    lobby: OnlineLobby,

    transition_alpha: f32,
    fullscreen: bool,
    fps_cap: FpsCap,
    inspector_timer: f32,

    presets: Vec<TrackDef>,
    active_preset_idx: usize,
    track: Track,
    sdf_arc: Arc<Vec<SdfCell>>,
    /// Vue pont de la piste pour le rendu (`None` sans croisement).
    bridge_arc: Option<Arc<Vec<SdfCell>>>,
    sim: Simulation,

    paused: bool,
    speed: SpeedPreset,
    lighting: LightingMode,
    accumulator: f32,
    last_frame: Instant,
    elapsed_time: f32,
    fps_smooth: f32,

    cam_pos: Vec2,
    /// Rotation de la vue (rad). 0 = nord en haut ; en poursuite, le cap de la voiture pointe vers le haut.
    cam_rot: f32,
    /// Tangage de la caméra de poursuite (lissé) : > 0 au freinage (on se rapproche), < 0 en pleine accélération.
    cam_pitch: f32,
    chase_cam: bool,
    cam_zoom: f32,
    cam_mode: CameraMode,
    need_fit_camera: bool,

    cinema_mode: bool,
    multiview_4cam: bool,
    proc_seed: u64,
    show_lidar: bool,
    show_skidmarks: bool,
    show_ghost: bool,
    /// Banc de rendu : `NEUROAPEX_FRAME_BENCH=<images>` mesure le temps par image (hors 120 images d'échauffement).
    bench_target: Option<usize>,
    gpu_name: String,
    bench_frames: usize,
    bench_samples: Vec<f32>,
    /// Classement du championnat avant la manche en cours, pour pouvoir la rejouer sans compter les points deux fois.
    cup_standings_before: Option<Vec<crate::sim::CupStandingsEntry>>,
    /// Calcul du fantôme de référence (pilote analytique) en arrière-plan : clé = (version de piste, classe).
    oracle_key: Option<(u64, &'static str)>,
    oracle_rx: Option<std::sync::mpsc::Receiver<OracleMessage>>,
    oracle_info: Option<(&'static str, f32)>,
    show_ribbons: bool,
    show_heatmap: bool,
    show_dead: bool,

    // 144 FPS Track Studio Pro state
    editor_mode: bool,
    editor_brush_surface: SurfaceType,
    dragging_cp: Option<usize>,
    sdf_dirty: bool,
    undo_stack: Vec<Vec<ControlPoint>>,
    redo_stack: Vec<Vec<ControlPoint>>,
    custom_track_name: String,

    // Pending architecture & Garage
    ui_hidden_1: usize,
    ui_hidden_2: usize,
    ui_num_rays: usize,
    ui_activation: Activation,
    ui_brain_mode: BrainMode,
    ui_population: usize,
    garage_name_input: String,
    garage_count: usize,

    // Online Lobby & Share Codes
    online_team_name: String,
    online_host_addr: String,
    online_port: String,
    online_chat_input: String,
    share_code_input: String,

    toast: Option<(String, Instant)>,
    record_banner: Option<(f32, Instant)>,
    cam_shake: f32,
    circuit_search: String,
    director_zoom_blend: f32,
}

impl NeuroApexApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_motorsport_theme(&cc.egui_ctx);

        if let Some(render_state) = &cc.wgpu_render_state {
            let gpu = GpuRenderer::new(&render_state.device, render_state.target_format);
            render_state.renderer.write().callback_resources.insert(gpu);
        }

        let menu_bg_tex = image::load_from_memory(MENU_BG_BYTES).ok().map(|img| {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color_img = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            cc.egui_ctx
                .load_texture("menu_bg", color_img, egui::TextureOptions::LINEAR)
        });

        let mut presets = default_presets();
        presets.extend(load_custom_tracks());

        // Documentation : `NEUROAPEX_TRACK=<partie du nom>` démarre sur ce circuit (capture d'écran d'un circuit réel).
        let first = std::env::var("NEUROAPEX_TRACK")
            .ok()
            .and_then(|q| presets.iter().position(|p| p.name.to_lowercase().contains(&q.to_lowercase())))
            .unwrap_or(0);
        let track = Track::from_def(presets[first].clone(), 1);
        let sdf_arc = Arc::new(track.sdf.clone());
        let bridge_arc = track.has_bridge.then(|| Arc::new(track.sdf_up.clone()));
        let gpu_name = cc
            .wgpu_render_state
            .as_ref()
            .map(|r| {
                let i = r.adapter.get_info();
                format!("{} ({:?}, {:?})", i.name, i.device_type, i.backend)
            })
            .unwrap_or_default();
        let mut config = SimConfig::default();
        // Documentation et bancs : `NEUROAPEX_POP=<n>` fixe la population de départ.
        if let Some(n) = std::env::var("NEUROAPEX_POP").ok().and_then(|v| v.parse::<usize>().ok()) {
            config.population = n.clamp(10, 5000);
        }
        let ui_hidden_1 = config.hidden_layers.first().copied().unwrap_or(16);
        let ui_hidden_2 = config.hidden_layers.get(1).copied().unwrap_or(10);
        let ui_num_rays = config.num_rays;
        let ui_activation = config.activation;
        let ui_brain_mode = config.brain_mode;
        let ui_population = config.population;

        let mut sim = Simulation::new(config, &track);
        // Documentation : `NEUROAPEX_PRESIM=<ticks>` avance la simulation avant la 1re image.
        if let Some(n) = std::env::var("NEUROAPEX_PRESIM").ok().and_then(|v| v.parse::<u32>().ok()) {
            for _ in 0..n {
                sim.step(&track, false, PlayerInput::default());
            }
        }
        // Documentation : `NEUROAPEX_ORACLE=1` affiche le fantôme de référence dès le départ.
        sim.show_oracle = std::env::var("NEUROAPEX_ORACLE").is_ok();
        if std::env::var("NEUROAPEX_PLAYER").is_ok() {
            sim.spawn_player(&track);
            // Documentation : `NEUROAPEX_PLAYER_AT=<x>,<y>,<niveau>,<recul>` pose le joueur près de ce point, déjà lancé.
            if let Ok(v) = std::env::var("NEUROAPEX_PLAYER_AT") {
                let p: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                if p.len() == 4 {
                    sim.place_player_near(&track, Vec2::new(p[0], p[1]), p[2] as u8, p[3] as usize, 45.0);
                }
            }
        }
        sim.update_inspector_data(&track);

        let campaign = load_campaign(Path::new(CAMPAIGN_PATH));
        let garage_count = load_garage_brains().len();

        let (init_screen, init_drawer, init_editor, init_cup) = match std::env::var("NEUROAPEX_START_SCREEN").as_deref() {
            Ok("sandbox") => (AppScreen::Racing, ActiveDrawer::None, false, false),
            Ok("cup") => (AppScreen::Racing, ActiveDrawer::None, false, true),
            Ok("drawer_lab") => (AppScreen::Racing, ActiveDrawer::AiDarwin, false, false),
            Ok("drawer_modes") => (AppScreen::Racing, ActiveDrawer::GarageModes, false, false),
            Ok("drawer_brain") => (AppScreen::Racing, ActiveDrawer::TelemetryBrain, false, false),
            Ok("editor") => (AppScreen::Racing, ActiveDrawer::TrackStudio, true, false),
            Ok("campaign") => (AppScreen::Campaign, ActiveDrawer::None, false, false),
            Ok("online") => (AppScreen::Online, ActiveDrawer::None, false, false),
            Ok("settings") => (AppScreen::Settings, ActiveDrawer::None, false, false),
            _ => (AppScreen::Menu, ActiveDrawer::None, false, false),
        };
        if init_cup {
            let garage = load_garage_brains();
            sim.start_cup_race(&track, 0, 6, &garage);
            // Documentation : `NEUROAPEX_CUP_FINISH=1` joue la manche jusqu'au drapeau à damier.
            if std::env::var("NEUROAPEX_CUP_FINISH").is_ok() {
                sim.lights_stage = 0;
                for _ in 0..30_000 {
                    if sim.cup.race_finished {
                        break;
                    }
                    sim.step(&track, false, PlayerInput::default());
                }
            }
        }

        let mut app = Self {
            screen: init_screen,
            active_drawer: init_drawer,
            // Documentation : `NEUROAPEX_TAB=real` ouvre l'onglet des circuits réels.
            campaign_tab: if std::env::var("NEUROAPEX_TAB").as_deref() == Ok("real") { TrackCategory::Official } else { TrackCategory::Game },
            _menu_bg_tex: menu_bg_tex,
            audio: AudioEngine::new(),
            campaign,
            lobby: OnlineLobby::new(),
            transition_alpha: 1.0,
            fullscreen: false,
            fps_cap: FpsCap::Cap60,
            inspector_timer: 0.0,
            presets,
            active_preset_idx: 0,
            track,
            sdf_arc,
            bridge_arc,
            sim,
            paused: false,
            speed: SpeedPreset::Normal,
            lighting: LightingMode::Twilight,
            accumulator: 0.0,
            last_frame: Instant::now(),
            elapsed_time: 0.0,
            fps_smooth: 60.0,
            cam_pos: Vec2::ZERO,
            cam_rot: 0.0,
            cam_pitch: 0.0,
            chase_cam: true,
            cam_zoom: 1.2,
            cam_mode: CameraMode::Director,
            need_fit_camera: true,
            cinema_mode: std::env::var("NEUROAPEX_CLEAN").is_ok(),
            multiview_4cam: false,
            proc_seed: 2026,
            show_lidar: true,
            show_skidmarks: true,
            show_ghost: true,
            bench_target: std::env::var("NEUROAPEX_FRAME_BENCH").ok().and_then(|v| v.parse().ok()),
            gpu_name,
            bench_frames: 0,
            bench_samples: Vec::new(),
            cup_standings_before: None,
            oracle_key: None,
            oracle_rx: None,
            oracle_info: None,
            warmup: None,
            show_ribbons: true,
            show_heatmap: false,
            show_dead: true,
            editor_mode: init_editor,
            editor_brush_surface: SurfaceType::Asphalt,
            dragging_cp: None,
            sdf_dirty: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            custom_track_name: "My_GP_Circuit".to_string(),
            ui_hidden_1,
            ui_hidden_2,
            ui_num_rays,
            ui_activation,
            ui_brain_mode,
            ui_population,
            garage_name_input: "Monza_Pro_v1".to_string(),
            garage_count,
            online_team_name: "Apex_Racing".to_string(),
            online_host_addr: "127.0.0.1:7878".to_string(),
            online_port: "7878".to_string(),
            online_chat_input: String::new(),
            share_code_input: String::new(),
            toast: None,
            record_banner: None,
            cam_shake: 0.0,
            circuit_search: String::new(),
            director_zoom_blend: 0.0,
        };
        // Documentation : `NEUROAPEX_CAM=<x>,<y>,<zoom>` fixe la caméra libre (photographier un endroit précis de la piste).
        if let Ok(v) = std::env::var("NEUROAPEX_CAM") {
            let p: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if p.len() == 3 {
                app.cam_mode = CameraMode::Free;
                app.cam_pos = Vec2::new(p[0], p[1]);
                app.cam_zoom = p[2];
                app.need_fit_camera = false;
            }
        }
        // Documentation : `NEUROAPEX_LAUNCH=<partie du nom>` charge ce circuit comme le bouton « Train AI » (échauffement compris).
        if let Ok(q) = std::env::var("NEUROAPEX_LAUNCH")
            && let Some(idx) = app.presets.iter().position(|p| p.name.to_lowercase().contains(&q.to_lowercase()))
        {
            app.load_preset(idx);
        }
        app
    }

    /// Circuits de la GP Cup et de la rotation généraliste : les circuits réels ; à défaut (données absentes),
    /// les circuits du jeu.
    fn cup_circuit_indices(&self) -> Vec<usize> {
        let pick = |cat: TrackCategory| -> Vec<usize> {
            self.presets.iter().enumerate().filter(|(_, p)| p.category == cat).map(|(i, _)| i).collect()
        };
        let real = pick(TrackCategory::Official);
        if real.is_empty() { pick(TrackCategory::Game) } else { real }
    }

    fn rotate_generalist_circuit(&mut self) {
        let official_indices = self.cup_circuit_indices();
        if official_indices.is_empty() {
            return;
        }
        let pos = official_indices
            .iter()
            .position(|&i| i == self.active_preset_idx)
            .unwrap_or(0);
        let next_idx = official_indices[(pos + 1) % official_indices.len()];
        self.active_preset_idx = next_idx;
        let def = self.presets[next_idx].clone();
        let name = def.name.clone();
        let v = self.track.version.wrapping_add(1);
        self.track = Track::from_def(def, v);
        self.refresh_sdf();
        self.sim.transfer_population_to_track(&self.track);
        self.need_fit_camera = true;
        self.set_toast(format!("Generalist Transfer -> {name} (AI Brains Kept!)"));
    }

    fn reload_all_presets(&mut self) {
        let mut all = default_presets();
        all.extend(load_custom_tracks());
        self.presets = all;
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(self.track.def.control_points.clone());
        if self.undo_stack.len() > 40 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn undo_track(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.track.def.control_points.clone());
            self.track.def.control_points = prev;
            self.rebuild_track_and_sdf();
            self.set_toast("Undo track edit");
        }
    }

    fn redo_track(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.track.def.control_points.clone());
            self.track.def.control_points = next;
            self.rebuild_track_and_sdf();
            self.set_toast("Redo track edit");
        }
    }

    fn auto_smooth_track(&mut self) {
        let n = self.track.def.control_points.len();
        if n < 4 {
            return;
        }
        self.push_undo();
        let pts = self.track.def.control_points.clone();
        let mut smoothed = pts.clone();
        for i in 0..n {
            let p_prev = pts[(i + n - 1) % n].pos;
            let p_curr = pts[i].pos;
            let p_next = pts[(i + 1) % n].pos;
            smoothed[i].pos = p_curr * 0.60 + (p_prev + p_next) * 0.20;
        }
        self.track.def.control_points = smoothed;
        self.rebuild_track_and_sdf();
        self.sim.reset_evolution(&self.track);
        self.set_toast("Track smoothed!");
    }

    fn switch_screen(&mut self, next: AppScreen) {
        self.screen = next;
        self.transition_alpha = 1.0;
    }

    fn toggle_drawer(&mut self, d: ActiveDrawer) {
        self.audio.play_click();
        if self.active_drawer == d {
            self.active_drawer = ActiveDrawer::None;
            if d == ActiveDrawer::TrackStudio {
                if self.sdf_dirty {
                    self.rebuild_track_and_sdf();
                    self.sim.reset_evolution(&self.track);
                    self.sdf_dirty = false;
                }
                self.editor_mode = false;
            }
        } else {
            self.active_drawer = d;
            self.editor_mode = d == ActiveDrawer::TrackStudio;
            if self.editor_mode {
                self.sim.despawn_player();
                self.cam_mode = CameraMode::Overview;
                self.need_fit_camera = true;
            }
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn rebuild_track_and_sdf(&mut self) {
        self.track.rebuild();
        self.refresh_sdf();
        self.sdf_dirty = false;
    }

    fn load_preset(&mut self, idx: usize) {
        self.active_preset_idx = idx;
        let def = self.presets[idx].clone();
        self.custom_track_name = def.name.clone();
        let next_ver = self.track.version.wrapping_add(1);
        // Circuit réel : échauffement sur une version douce, puis le vrai tracé dès le premier tour (voir `Warmup`).
        self.warmup = None;
        let start_def = if def.category == TrackCategory::Official {
            // Trois étapes de plus en plus dures (mesuré : Monaco 16 -> 20 graines sur 20 qui bouclent le vrai tracé, Spa 12 -> 17), puis le vrai tracé.
            let mut stages = vec![
                crate::circuits_data::easy_variant(&def, 400, 1.4),
                crate::circuits_data::easy_variant(&def, 266, 1.27),
                crate::circuits_data::easy_variant(&def, 133, 1.13),
                def.clone(),
            ];
            let first = stages.remove(0);
            self.warmup = Some(Warmup { stages, soft_version: next_ver });
            first
        } else {
            def
        };
        self.track = Track::from_def(start_def, next_ver);
        self.refresh_sdf();
        self.sim.reset_evolution(&self.track);
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.need_fit_camera = true;
        self.editor_mode = false;
        self.active_drawer = ActiveDrawer::None;
        if self.warmup.is_some() {
            self.set_toast(format!("{} : warm-up on a gentler layout until the first lap, then the real one", self.track.def.name));
        } else {
            self.set_toast(format!("{} ({})", self.track.def.name, self.track.def.country));
        }
    }

    /// Fin de l'échauffement : premier tour bouclé sur le tracé doux (ou piste changée entre-temps : on abandonne l'échauffement).
    fn poll_warmup(&mut self) {
        let Some(w) = &self.warmup else { return };
        if self.track.version != w.soft_version {
            self.warmup = None;
            return;
        }
        if self.sim.all_time_best_lap.is_none() {
            return;
        }
        let Some(mut w) = self.warmup.take() else { return };
        let next = w.stages.remove(0);
        let last = w.stages.is_empty();
        let v = self.track.version.wrapping_add(1);
        self.track = Track::from_def(next, v);
        self.refresh_sdf();
        self.sim.transfer_population_to_track(&self.track);
        self.sim.all_time_best_lap = None;
        self.need_fit_camera = true;
        if last {
            self.set_toast(format!("{} : warm-up done, now the real layout (brains kept)", self.track.def.name));
        } else {
            w.soft_version = v;
            self.warmup = Some(w);
            self.set_toast("Warm-up: first lap done, next layout is a little harder (brains kept)");
        }
    }

    /// Calcule en arrière-plan le tour de référence du pilote analytique pour la piste et la classe courantes,
    /// uniquement quand le fantôme est affiché (évite un calcul à chaque retouche dans Track Studio).
    fn poll_oracle_ghost(&mut self) {
        if !self.sim.show_oracle || self.editor_mode {
            return;
        }
        let key = (self.track.version, self.sim.config.vehicle_class.slug());
        if self.oracle_key != Some(key) {
            self.oracle_key = Some(key);
            self.sim.oracle_ghost.clear();
            self.sim.oracle_first_lap_s = None;
            self.sim.oracle_flying_lap_s = None;
            self.oracle_info = None;
            let def = self.track.def.clone();
            let class = self.sim.config.vehicle_class;
            let schema = self.sim.config.schema();
            let (tx, rx) = std::sync::mpsc::channel();
            self.oracle_rx = Some(rx);
            std::thread::spawn(move || {
                let track = Arc::new(Track::from_def(def, 0));
                let _ = tx.send((key, crate::lab::reference_ghost(&track, class, &schema)));
            });
        }
        let mut done = false;
        if let Some(rx) = &self.oracle_rx
            && let Ok((k, g)) = rx.try_recv() {
                done = true;
                if Some(k) == self.oracle_key
                    && let Some(g) = g {
                        self.sim.oracle_ghost = g.frames.iter().map(|f| (f.pos, f.angle, f.speed)).collect();
                        self.sim.oracle_first_lap_s = Some(g.first_lap_s);
                        self.sim.oracle_flying_lap_s = g.flying_lap_s;
                        self.oracle_info = Some((g.line, g.pace));
                    }
            }
        if done {
            self.oracle_rx = None;
        }
    }

    /// Recopie les champs de distance de la piste pour le GPU (vue sol, et vue pont s'il y a un croisement).
    fn refresh_sdf(&mut self) {
        self.sdf_arc = Arc::new(self.track.sdf.clone());
        self.bridge_arc = self.track.has_bridge.then(|| Arc::new(self.track.sdf_up.clone()));
    }

    /// 1.0 si la piste a un pont : le shader dessine alors le tablier et son ombre.
    fn bridge_uniform(&self) -> f32 {
        if self.bridge_arc.is_some() { 1.0 } else { 0.0 }
    }

    /// Position et cap de la ligne de départ, pour le shader de piste.
    fn start_uniform(&self) -> [f32; 3] {
        let s = self.track.sample_at_progress(0.0);
        [s.pos.x, s.pos.y, s.tangent.y.atan2(s.tangent.x)]
    }

    fn start_grand_prix_cup(&mut self) {
        let official_indices = self.cup_circuit_indices();
        let total = official_indices.len().max(1);
        self.sim.cup = CupState::new(total);
        self.launch_cup_round(0);
    }

    fn launch_cup_round(&mut self, round: usize) {
        let official_indices = self.cup_circuit_indices();
        if official_indices.is_empty() {
            return;
        }
        let r = round % official_indices.len();
        self.cup_standings_before = Some(self.sim.cup.standings.clone());
        let preset_idx = official_indices[r];
        self.active_preset_idx = preset_idx;
        let def = self.presets[preset_idx].clone();
        let next_ver = self.track.version.wrapping_add(1);
        self.track = Track::from_def(def, next_ver);
        self.refresh_sdf();

        let garage = load_garage_brains();
        self.garage_count = garage.len();
        self.sim
            .start_cup_race(&self.track, r, official_indices.len(), &garage);
        self.editor_mode = false;
        self.active_drawer = ActiveDrawer::None;
        self.speed = SpeedPreset::Normal;
        self.cam_mode = CameraMode::Overview;
        self.need_fit_camera = true;
        self.switch_screen(AppScreen::Racing);
        self.set_toast(format!(
            "ROUND {}/{} — {}",
            r + 1,
            official_indices.len(),
            self.track.def.name
        ));
    }

    fn launch_online_race(&mut self, def: TrackDef, entries: Vec<(String, Brain)>, rules: crate::net::RaceRules) {
        let (Some(class), Some(tire)) = (
            crate::sim::VehicleClass::from_slug(&rules.vehicle_class),
            crate::sim::TireCompound::from_slug(&rules.tire),
        ) else {
            return;
        };
        let next_ver = self.track.version.wrapping_add(1);
        self.track = Track::from_def(def, next_ver);
        self.refresh_sdf();
        self.sim.start_online_race(&self.track, &entries, class, tire, rules.control_hz, rules.seed);
        self.editor_mode = false;
        self.active_drawer = ActiveDrawer::None;
        self.speed = SpeedPreset::Normal;
        self.cam_mode = CameraMode::Overview;
        self.need_fit_camera = true;
        self.switch_screen(AppScreen::Racing);
    }

    fn record_campaign_lap(&mut self, lap_time: f32) {
        if self.warmup.is_some() {
            return; // tour sur le tracé adouci : ne compte pas pour la campagne
        }
        let key = self.track.def.name.clone();
        let entry = self.campaign.best_laps.entry(key).or_insert(f32::INFINITY);
        if lap_time < *entry {
            *entry = lap_time;
            let _ = save_campaign(&self.campaign, Path::new(CAMPAIGN_PATH));
            let medal = Medal::evaluate(Some(lap_time), self.track.def.medals);
            self.set_toast(format!(
                "NEW RECORD: {:.2}s  [{}]",
                lap_time,
                medal.label()
            ));
        }
    }

    fn fit_camera_to_track(&mut self, viewport: egui::Vec2) {
        let size = (self.track.bounds_max - self.track.bounds_min).max(Vec2::splat(100.0));
        self.cam_pos = (self.track.bounds_min + self.track.bounds_max) * 0.5;
        let zx = (viewport.x * 0.90) / size.x;
        let zy = (viewport.y * 0.86) / size.y;
        self.cam_zoom = zx.min(zy).clamp(0.2, 25.0);
    }

    fn screen_to_world(&self, screen_pos: Pos2, rect: Rect) -> Vec2 {
        let rel = Vec2::new(screen_pos.x - rect.center().x, rect.center().y - screen_pos.y);
        let (s, c) = (-self.cam_rot).sin_cos();
        let un = Vec2::new(rel.x * c - rel.y * s, rel.x * s + rel.y * c);
        self.cam_pos + un / self.cam_zoom
    }

    fn world_to_screen(&self, world_pos: Vec2, rect: Rect) -> Pos2 {
        let d = (world_pos - self.cam_pos) * self.cam_zoom;
        let (s, c) = self.cam_rot.sin_cos();
        let r = Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c);
        Pos2::new(rect.center().x + r.x, rect.center().y - r.y)
    }

    fn read_player_input(&self, ctx: &egui::Context) -> PlayerInput {
        if self.sim.player_car.is_none() || ctx.wants_keyboard_input() {
            return PlayerInput::default();
        }
        // Documentation : `NEUROAPEX_PLAYER_BOT=1` pilote la voiture du joueur (poursuite simple).
        if std::env::var("NEUROAPEX_PLAYER_BOT").is_ok()
            && let Some(car) = self.sim.player_car.as_ref() {
                let t = self.track.sample_at_progress(car.last_progress + (14.0 + car.speed * 0.25) / self.track.total_length);
                let to = t.pos - car.pos;
                let fwd = Vec2::new(car.angle.cos(), car.angle.sin());
                let err = fwd.perp_dot(to).atan2(fwd.dot(to));
                let curv = self.track.peak_curvature(car.last_progress, 90.0).abs();
                let want = (95.0 - curv * 5200.0).clamp(38.0, 120.0);
                return PlayerInput {
                    steer: (err * 1.8).clamp(-1.0, 1.0),
                    throttle: if car.speed < want { 1.0 } else { -0.5 },
                };
            }
        ctx.input(|i| {
            let mut thr = 0.0f32;
            if i.key_down(egui::Key::W) || i.key_down(egui::Key::ArrowUp) {
                thr += 1.0;
            }
            if i.key_down(egui::Key::S) || i.key_down(egui::Key::ArrowDown) {
                thr -= 1.0;
            }
            let mut steer = 0.0f32;
            if i.key_down(egui::Key::A) || i.key_down(egui::Key::ArrowLeft) {
                steer += 1.0;
            }
            if i.key_down(egui::Key::D) || i.key_down(egui::Key::ArrowRight) {
                steer -= 1.0;
            }
            PlayerInput { steer, throttle: thr }
        })
    }

    fn step_simulation(&mut self, dt: f32, player_input: PlayerInput) {
        if self.paused || self.editor_mode || (self.sim.cup.active && self.sim.cup.race_finished) {
            return;
        }

        self.sim.update_lights(dt);
        if self.sim.event_beep_red {
            self.sim.event_beep_red = false;
            self.audio.play_beep_red();
        }
        if self.sim.event_beep_go {
            self.sim.event_beep_go = false;
            self.audio.play_beep_go();
        }
        if self.sim.is_lights_holding() {
            return;
        }

        let effective_speed = if self.sim.player_car.is_some() {
            SpeedPreset::Normal
        } else {
            self.speed
        };
        let mult = effective_speed.multiplier();
        self.accumulator += (dt * mult).min(FIXED_DT * 64.0);

        let max_steps = match effective_speed {
            SpeedPreset::Turbo => 56,
            SpeedPreset::Fast15x => 18,
            _ => 10,
        };
        let record_fx = effective_speed != SpeedPreset::Turbo;

        let mut steps = 0;
        let budget_start = Instant::now();
        let budget_ms: u128 = if effective_speed == SpeedPreset::Turbo { 10 } else { 7 };
        while self.accumulator >= FIXED_DT && steps < max_steps {
            self.sim.step(&self.track, record_fx, player_input);
            self.accumulator -= FIXED_DT;
            steps += 1;
            if self.warmup.is_some() {
                self.poll_warmup();
            }
            if budget_start.elapsed().as_millis() >= budget_ms {
                self.accumulator = 0.0;
                break;
            }
        }

        if self.sim.pending_track_rotation && !self.sim.cup.active {
            self.rotate_generalist_circuit();
        }

        self.inspector_timer += dt;
        if steps > 0 && !self.sim.replay_mode && self.inspector_timer >= 0.05 {
            self.inspector_timer = 0.0;
            self.sim.update_inspector_data(&self.track);
        }

        if self.sim.event_record {
            self.sim.event_record = false;
            self.audio.play_record();
            if let Some(lt) = self.sim.all_time_best_lap {
                self.record_campaign_lap(lt);
                self.record_banner = Some((lt, Instant::now()));
            }
        } else if self.sim.event_lap {
            self.sim.event_lap = false;
            self.audio.play_lap();
        }
        if self.sim.event_crash {
            self.sim.event_crash = false;
            self.audio.play_crash();
            if self.sim.player_car.is_some() || self.cam_mode == CameraMode::FollowLeader {
                self.cam_shake = (self.cam_shake + 1.8).min(4.5);
            }
        }
        if self.sim.event_elim {
            self.sim.event_elim = false;
            self.audio.play_elim();
            self.cam_shake = (self.cam_shake + 3.2).min(6.0);
        }
    }

    // ========================================================================
    // SCREEN 1: LIVE ANIMATED MAIN MENU (ZERO UGLY BUTTONS, SILKY HOVER!)
    // ========================================================================
    fn draw_menu_screen(&mut self, ctx: &egui::Context, dt: f32) {
        self.audio.update_telemetry(false, 0.0, 0.0, 0.0);

        self.accumulator += dt.min(FIXED_DT * 2.0);
        while self.accumulator >= FIXED_DT {
            self.sim.step(&self.track, true, PlayerInput::default());
            self.accumulator -= FIXED_DT;
        }
        if let Some(car) = self.sim.focused_car() {
            let target = car.pos + car.vel * 0.25;
            let lerp = 1.0 - (-5.0 * dt).exp();
            self.cam_pos = self.cam_pos.lerp(target, lerp);
            self.cam_zoom += (2.85 - self.cam_zoom) * (1.0 - (-3.0 * dt).exp());
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();

                let uniform = CameraUniform {
                    cam_pos: self.cam_pos.to_array(),
                    zoom: self.cam_zoom,
                    time: self.elapsed_time,
                    viewport: [rect.width().max(1.0), rect.height().max(1.0)],
                    track_length: self.track.total_length,
                    lighting_mode: 2.0,
                    bounds_min: self.track.bounds_min.to_array(),
                    bounds_max: self.track.bounds_max.to_array(),
                    rot: 0.0,
                    start: self.start_uniform(),
                    bridge: self.bridge_uniform(),
                    _pad: 0.0,
                };
                let cars = self.sim.build_car_instances(false, true);
                let segments = self.sim.build_segment_instances(true, true, false, true, false);
                ui.painter().add(egui_wgpu::Callback::new_paint_callback(
                    rect,
                    ViewportCallback {
                        uniform,
                        track_version: self.track.version,
                        sdf_data: Some(Arc::clone(&self.sdf_arc)),
                        bridge_data: self.bridge_arc.clone(),
                        segments,
                        ground_cars: cars.partition_point(|c| c.level < 0.5) as u32,
                        cars,
                    },
                ));

                let painter = ui.painter_at(rect);

                let scrim_w = (rect.width() * 0.43).clamp(430.0, 560.0);
                let left_scrim = Rect::from_min_max(
                    rect.min,
                    Pos2::new(rect.left() + scrim_w, rect.bottom()),
                );
                painter.rect_filled(
                    left_scrim,
                    0.0,
                    Color32::from_rgba_unmultiplied(14, 13, 9, 226),
                );
                // Bord doux : le panneau se fond dans la scène au lieu d'une coupe franche.
                {
                    let (x0, x1) = (left_scrim.right(), left_scrim.right() + 190.0);
                    let a = 226u32;
                    let solid = Color32::from_rgba_premultiplied(
                        (9 * a / 255) as u8,
                        (12 * a / 255) as u8,
                        (18 * a / 255) as u8,
                        a as u8,
                    );
                    let mut mesh = egui::epaint::Mesh::default();
                    // Dégradé en 6 bandes, courbe douce (ease-out) pour éviter une marche visible.
                    let steps = 6;
                    for i in 0..=steps {
                        let t = i as f32 / steps as f32;
                        let k = (1.0 - t).powi(2);
                        let col = Color32::from_rgba_premultiplied(
                            (solid.r() as f32 * k) as u8,
                            (solid.g() as f32 * k) as u8,
                            (solid.b() as f32 * k) as u8,
                            (solid.a() as f32 * k) as u8,
                        );
                        let x = x0 + (x1 - x0) * t;
                        mesh.colored_vertex(Pos2::new(x, rect.top()), col);
                        mesh.colored_vertex(Pos2::new(x, rect.bottom()), col);
                        if i > 0 {
                            let b = (i * 2) as u32;
                            mesh.add_triangle(b - 2, b - 1, b);
                            mesh.add_triangle(b - 1, b, b + 1);
                        }
                    }
                    painter.add(egui::Shape::mesh(mesh));
                    // Fin liseré doré en haut du panneau : repère de marque sans trait vertical dur.
                    painter.rect_filled(
                        Rect::from_min_size(Pos2::new(rect.left() + 48.0, rect.top() + 26.0), egui::Vec2::new(46.0, 3.0)),
                        1.5,
                        GOLD,
                    );
                }

                let live_badge = Rect::from_min_size(
                    Pos2::new(rect.right() - 216.0, rect.top() + 20.0),
                    egui::Vec2::new(192.0, 30.0),
                );
                painter.rect_filled(live_badge, 8.0, Color32::from_rgba_unmultiplied(16, 15, 11, 210));
                painter.rect_stroke(live_badge, 8.0, Stroke::new(1.0_f32, Color32::from_rgb(59, 58, 56)), egui::StrokeKind::Inside);
                painter.circle_filled(Pos2::new(live_badge.left() + 14.0, live_badge.center().y), 4.5, CRIMSON);
                painter.text(
                    Pos2::new(live_badge.left() + 26.0, live_badge.center().y),
                    egui::Align2::LEFT_CENTER,
                    format!("LIVE AI DEMO • GEN {}", self.sim.generation),
                    FontId::monospace(10.5),
                    Color32::WHITE,
                );

                let slide_x = self.transition_alpha * 22.0;
                let content_rect = Rect::from_min_size(
                    Pos2::new(rect.left() + 48.0 - slide_x, rect.top() + (rect.height() * 0.07).max(32.0)),
                    egui::Vec2::new((scrim_w - 76.0).max(360.0), rect.height() - 48.0),
                );

                // Carte « LIVE LAB » : l'état réel de la démo qui tourne à droite.
                if rect.height() > 760.0 {
                    let card_h = 232.0;
                    let card_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + 48.0 - slide_x, rect.bottom() - card_h - 36.0),
                        egui::Vec2::new((scrim_w - 76.0).max(360.0), card_h),
                    );
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                        chamfer_frame(ui, Color32::from_rgba_unmultiplied(21, 20, 16, 232), Stroke::new(1.0_f32, Color32::from_rgb(54, 54, 52)), 24.0, egui::Margin::symmetric(14, 12), |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("LIVE LAB").monospace().strong().size(10.5).color(ACCENT));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(
                                            egui::RichText::new(self.sim.config.evo_strategy.name())
                                                .monospace()
                                                .size(10.0)
                                                .color(GOLD),
                                        );
                                    });
                                });
                                ui.add_space(4.0);
                                draw_evolution_chart(ui, &self.sim.history);
                            });
                    });
                }

                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(content_rect), |ui| {
                    ui.label(
                        egui::RichText::new("NEUROAPEX · APEX 0.6 · NEUROEVOLUTION LAB")
                            .monospace()
                            .size(11.0)
                            .color(ACCENT),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("NEUROAPEX")
                            .strong()
                            .size(58.0)
                            .color(Color32::from_rgb(251, 250, 247)),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(
                            "Evolve neural-network drivers on 36 real circuits, measure them against an analytical reference pilot, and race them wheel-to-wheel.",
                        )
                        .size(13.5)
                        .color(Color32::from_rgb(185, 188, 190)),
                    );

                    ui.add_space(34.0);

                    if f1_menu_button(ui, "PLAY", "36 REAL CIRCUITS • APEX EVOLUTION • GRAND PRIX", GOLD, true).clicked() {
                        self.audio.play_click();
                        self.reload_all_presets();
                        self.switch_screen(AppScreen::Campaign);
                    }
                    ui.add_space(12.0);

                    if f1_menu_button(ui, "MULTIPLAYER", "ONLINE GRAND PRIX LOBBY • DISCORD SHARE CODES", ACCENT, false).clicked() {
                        self.audio.play_click();
                        self.switch_screen(AppScreen::Online);
                    }
                    ui.add_space(12.0);

                    if f1_menu_button(ui, "SETTINGS", "GRAPHICS • AUDIO & MUSIC • ENGINE & CONTROLS", EMERALD, false).clicked() {
                        self.audio.play_click();
                        self.switch_screen(AppScreen::Settings);
                    }

                    ui.add_space(28.0);
                    ui.horizontal(|ui| {
                        if f1_pill_button(ui, "Quick Train", false, ACCENT).clicked() {
                            self.audio.play_click();
                            self.sim.cup.active = false;
                            self.editor_mode = false;
                            self.active_drawer = ActiveDrawer::None;
                            self.need_fit_camera = true;
                            self.switch_screen(AppScreen::Racing);
                        }
                        if f1_pill_button(ui, "Track Studio", false, Color32::from_rgb(235, 130, 75)).clicked() {
                            self.audio.play_click();
                            self.sim.cup.active = false;
                            self.editor_mode = true;
                            self.active_drawer = ActiveDrawer::TrackStudio;
                            self.cam_mode = CameraMode::Overview;
                            self.need_fit_camera = true;
                            self.switch_screen(AppScreen::Racing);
                        }
                        if f1_pill_button(ui, "GP Cup", false, GOLD).clicked() {
                            self.audio.play_click();
                            self.start_grand_prix_cup();
                        }
                    });
                });
            });
    }

    // ========================================================================
    // SCREEN 1B: DEDICATED SETTINGS SCREEN (100% CUSTOM AAA WIDGETS!)
    // ========================================================================
    fn draw_settings_screen(&mut self, ctx: &egui::Context) {
        self.audio.update_telemetry(false, 0.0, 0.0, 0.0);

        egui::TopBottomPanel::top("settings_top")
            .exact_height(56.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if f1_pill_button(ui, "← Back", false, ACCENT).clicked() {
                        self.audio.play_click();
                        self.switch_screen(AppScreen::Menu);
                    }
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("SETTINGS").strong().size(18.0).color(EMERALD));
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(28.0);
            let avail = ui.available_width();
            let area_w = avail.min(980.0);
            let side_pad = ((avail - area_w) * 0.5).max(16.0);
            ui.horizontal(|ui| {
                ui.add_space(side_pad);
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(area_w, ui.available_height()),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        ui.columns(2, |cols| {
                            cols[0].vertical(|ui| {
                                chamfer_frame(ui, Color32::from_rgb(20, 19, 15), Stroke::new(1.2_f32, Color32::from_rgb(56, 56, 54)), 18.0, egui::Margin::same(20), |ui| {
                                        f1_section_header(ui, "DISPLAY & RENDERING", ACCENT);
                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new("Frame Rate Cap").size(12.5).color(Color32::from_rgb(201, 204, 206)));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if f1_pill_button(ui, self.fps_cap.label(), true, GOLD).clicked() {
                                                    self.fps_cap = self.fps_cap.next();
                                                }
                                            });
                                        });
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new("Track Lighting").size(12.5).color(Color32::from_rgb(201, 204, 206)));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if f1_pill_button(ui, self.lighting.label(), false, ACCENT).clicked() {
                                                    self.lighting = match self.lighting {
                                                        LightingMode::Daylight => LightingMode::Twilight,
                                                        LightingMode::Twilight => LightingMode::NightGp,
                                                        LightingMode::NightGp => LightingMode::Daylight,
                                                    };
                                                }
                                            });
                                        });
                                        ui.add_space(6.0);
                                        if f1_toggle(ui, "Fullscreen Mode (F11)", &mut self.fullscreen, EMERALD) {
                                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
                                        }
                                        f1_toggle(ui, "Top-3 Speed Ribbons", &mut self.show_ribbons, ACCENT);
                                        f1_toggle(ui, "Lidar Sensor Rays", &mut self.show_lidar, ACCENT);
                                        f1_toggle(ui, "Champion Ghost Line", &mut self.show_ghost, ACCENT);
                                        f1_toggle(ui, "Show Crashed Cars", &mut self.show_dead, GOLD);
                                    });
                                ui.add_space(14.0);
                                chamfer_frame(ui, Color32::from_rgb(20, 19, 15), Stroke::new(1.2_f32, Color32::from_rgb(56, 56, 54)), 18.0, egui::Margin::same(20), |ui| {
                                        f1_section_header(ui, "DRIVING & CAMERA", GOLD);
                                        ui.add_space(6.0);
                                        f1_toggle(ui, "Chase camera (follows heading)", &mut self.chase_cam, GOLD);
                                        ui.label(
                                            egui::RichText::new("Drive vs AI: the view rotates with your car. Press C in-game to switch to a fixed north-up view.")
                                                .size(10.5)
                                                .color(Color32::from_rgb(134, 139, 144)),
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            egui::RichText::new("Keyboard steering is speed-sensitive with light counter-steer, so full throttle plus a corner no longer spins you.")
                                                .size(10.5)
                                                .color(Color32::from_rgb(134, 139, 144)),
                                        );
                                    });
                            });

                            cols[1].vertical(|ui| {
                                chamfer_frame(ui, Color32::from_rgb(20, 19, 15), Stroke::new(1.2_f32, Color32::from_rgb(56, 56, 54)), 18.0, egui::Margin::same(20), |ui| {
                                        f1_section_header(ui, "AUDIO & SOUNDTRACK (procedural music + music/*.wav)", GOLD);
                                        ui.add_space(8.0);
                                        let mut m_on = self.audio.is_music_enabled();
                                        if f1_toggle(ui, "Background Music", &mut m_on, GOLD) {
                                            self.audio.set_music(m_on);
                                        }
                                        let mut sfx_on = !self.audio.is_muted();
                                        if f1_toggle(ui, "Master Audio & Engine SFX", &mut sfx_on, ACCENT) {
                                            self.audio.set_muted(!sfx_on);
                                        }
                                        ui.add_space(6.0);
                                        let mut master_vol = self.audio.master_volume();
                                        if f1_slider_f32(ui, "Master Volume", &mut master_vol, 0.0..=1.0, 2, "", ACCENT) {
                                            self.audio.set_master_volume(master_vol);
                                        }
                                        let mut music_vol = self.audio.music_volume();
                                        if f1_slider_f32(ui, "Music Volume", &mut music_vol, 0.0..=1.0, 2, "", GOLD) {
                                            self.audio.set_music_volume(music_vol);
                                        }
                                        ui.label(egui::RichText::new(format!("Now Playing: {}", self.audio.current_music_name())).monospace().size(11.0).color(Color32::from_rgb(179, 184, 189)));
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            if f1_pill_button(ui, "Next Track", false, GOLD).clicked() {
                                                let name = self.audio.next_music_track();
                                                self.set_toast(format!("Playing: {name}"));
                                            }
                                            if f1_pill_button(ui, "Scan music/", false, EMERALD).clicked() {
                                                let n = self.audio.reload_custom_music();
                                                self.set_toast(format!("Found {n} WAV track(s) in music/"));
                                            }
                                        });
                                        ui.add_space(12.0);
                                        f1_section_header(ui, "AI & SIMULATION DEFAULTS", EMERALD);
                                        ui.add_space(6.0);
                                        if f1_slider_usize(ui, "Default Population", &mut self.ui_population, 50..=5000, true, ACCENT) {
                                            self.sim.config.population = self.ui_population;
                                        }
                                        f1_toggle(ui, "Auto Adaptive Generation Timer", &mut self.sim.config.auto_gen_time, EMERALD);
                                        f1_toggle(ui, "Multi-Circuit Generalist Mode", &mut self.sim.config.generalist_mode, GOLD);
                                    });
                                ui.add_space(14.0);
                                chamfer_frame(ui, Color32::from_rgb(20, 19, 15), Stroke::new(1.2_f32, Color32::from_rgb(56, 56, 54)), 18.0, egui::Margin::same(20), |ui| {
                                        f1_section_header(ui, "EVOLUTION ENGINE", ACCENT);
                                        ui.add_space(6.0);
                                        ui.label(egui::RichText::new("Apex Evolution").size(12.5).color(Color32::from_rgb(201, 204, 206)));
                                        ui.label(
                                            egui::RichText::new(EvoStrategy::Apex.blurb())
                                                .size(10.0)
                                                .color(Color32::from_rgb(134, 139, 144)),
                                        );
                                        ui.add_space(8.0);
                                        ui.label(egui::RichText::new("Driver decision rate (same for every car)").size(12.5).color(Color32::from_rgb(201, 204, 206)));
                                        ui.horizontal(|ui| {
                                            for hz in [20u32, 30, 60] {
                                                let on = self.sim.config.control_hz == hz;
                                                if f1_pill_button(ui, &format!("{hz} Hz"), on, ACCENT).clicked() {
                                                    self.sim.config.control_hz = hz;
                                                }
                                            }
                                        });
                                        ui.label(
                                            egui::RichText::new("Physics always runs at 60 Hz. Lower decision rates are cheaper; 30 Hz is the tested default.")
                                                .size(10.5)
                                                .color(Color32::from_rgb(134, 139, 144)),
                                        );
                                    });
                            });
                        });
                    },
                );
            });
        });
    }

    // ========================================================================
    // SCREEN 2: ONLINE LEAGUE & DISCORD SHARE CODES
    // ========================================================================
    fn draw_online_screen(&mut self, ctx: &egui::Context) {
        self.audio.update_telemetry(false, 0.0, 0.0, 0.0);

        egui::TopBottomPanel::top("online_top")
            .exact_height(54.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if f1_pill_button(ui, "← Menu", false, ACCENT).clicked() {
                        self.audio.play_click();
                        self.switch_screen(AppScreen::Menu);
                    }
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("ONLINE AI LEAGUE & DISCORD SHARE")
                            .strong()
                            .size(18.0)
                            .color(EMERALD),
                    );
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(28.0);
            let avail = ui.available_width();
            let area_w = avail.min(1040.0);
            let side_pad = ((avail - area_w) * 0.5).max(16.0);
            ui.horizontal(|ui| {
                ui.add_space(side_pad);
                ui.allocate_ui_with_layout(
                    egui::Vec2::new(area_w, ui.available_height()),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
            // Trois étapes, pour que l'écran dise quoi faire avant de montrer des champs de saisie.
            let gap = 14.0;
            let step_w = (ui.available_width() - gap * 2.0) / 3.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (n, title, body, col) in [
                    ("1", "PICK YOUR DRIVER", "Your champion goes in. Train one first: the lobby sends its brain to every player.", ACCENT),
                    ("2", "HOST OR JOIN", "One player hosts and shares IP:port. Everyone else joins. Only valid drivers are accepted.", GOLD),
                    ("3", "RACE", "The host starts the Grand Prix. Each machine simulates the race locally.", EMERALD),
                ] {
                    ui.allocate_ui_with_layout(egui::Vec2::new(step_w, 10.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        ui.set_width(step_w);
                        chamfer_frame(ui, Color32::from_rgb(18, 17, 15), Stroke::new(1.0_f32, Color32::from_rgb(58, 55, 50)), 12.0, egui::Margin::same(12), |ui| {
                            ui.set_width(step_w - 24.0);
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::hover());
                                ui.painter().circle_filled(r.center(), 11.0, col);
                                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n, FontId::monospace(12.0), Color32::from_rgb(18, 16, 12));
                                ui.label(egui::RichText::new(title).monospace().strong().size(11.5).color(col));
                            });
                            ui.add_space(2.0);
                            ui.label(egui::RichText::new(body).size(11.0).color(Color32::from_rgb(170, 172, 170)));
                        });
                    });
                }
            });
            ui.add_space(16.0);
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    chamfer_frame(ui, Color32::from_rgb(21, 20, 16), Stroke::new(1.2_f32, ACCENT), 15.0, egui::Margin::same(18), |ui| {
                            ui.label(egui::RichText::new("DISCORD 1-CLICK SHARE CODES").monospace().strong().size(14.0).color(ACCENT));
                            ui.label(egui::RichText::new("Copy your Champion AI or Custom Track code to send on Discord, or paste a friend's code below.").size(12.0).color(Color32::from_rgb(176, 180, 182)));
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                if f1_pill_button(ui, "Copy AI Code", true, GOLD).clicked() {
                                    let b = self.sim.champion_brain.as_ref().or_else(|| self.sim.focused_ai_car().map(|c| &c.brain));
                                    if let Some(brain) = b
                                        && let Ok(code) = encode_brain_code(brain) {
                                            ctx.copy_text(code);
                                            self.set_toast("Copied NEUROAPEX-AI code!");
                                        }
                                }
                                if f1_pill_button(ui, "Copy Track Code", true, ACCENT).clicked()
                                    && let Ok(code) = encode_track_code(&self.track.def) {
                                        ctx.copy_text(code);
                                        self.set_toast("Copied NEUROAPEX-TRK code!");
                                    }
                            });
                            ui.add_space(12.0);
                            ui.add(egui::TextEdit::multiline(&mut self.share_code_input).desired_rows(4).desired_width(ui.available_width()));
                            ui.add_space(8.0);
                            if f1_pill_button(ui, "Import & Load Code", true, EMERALD).clicked() {
                                let code = self.share_code_input.trim().to_string();
                                if code.starts_with("NEUROAPEX-AI:") {
                                    match decode_brain_code(&code) {
                                        Ok(b) => {
                                            let _ = save_garage_brain("Friend_AI", &b);
                                            self.garage_count = load_garage_brains().len();
                                            match self.sim.inject_brain(b, &self.track) {
                                                Ok(()) => {
                                                    self.switch_screen(AppScreen::Racing);
                                                    self.set_toast("Imported Friend's AI!");
                                                }
                                                Err(e) => self.set_toast(e),
                                            }
                                        }
                                        Err(e) => self.set_toast(e),
                                    }
                                } else if code.starts_with("NEUROAPEX-TRK:") {
                                    match decode_track_code(&code) {
                                        Ok(def) => {
                                            let _ = save_custom_track(&def);
                                            self.reload_all_presets();
                                            let v = self.track.version.wrapping_add(1);
                                            self.track = Track::from_def(def, v);
                                            self.refresh_sdf();
                                            self.sim.reset_evolution(&self.track);
                                            self.need_fit_camera = true;
                                            self.switch_screen(AppScreen::Racing);
                                            self.set_toast("Imported Friend's Circuit!");
                                        }
                                        Err(e) => self.set_toast(e),
                                    }
                                } else {
                                    self.set_toast("Invalid code prefix (NEUROAPEX-AI: or NEUROAPEX-TRK:)");
                                }
                            }
                        });
                });

                cols[1].vertical(|ui| {
                    chamfer_frame(ui, Color32::from_rgb(21, 20, 16), Stroke::new(1.2_f32, EMERALD), 15.0, egui::Margin::same(18), |ui| {
                            ui.label(egui::RichText::new("DIRECT ONLINE GRAND PRIX LOBBY (TCP)").monospace().strong().size(14.0).color(EMERALD));
                            let (role, status, entries, chat) = {
                                let st = crate::net::lock(&self.lobby.shared);
                                (st.role, st.status.clone(), st.entries.clone(), st.chat.clone())
                            };
                            crate::ui::status_pill(
                                ui,
                                match role {
                                    LobbyRole::Offline => Color32::from_rgb(120, 118, 112),
                                    LobbyRole::Host => EMERALD,
                                    LobbyRole::Client => ACCENT,
                                },
                                match role {
                                    LobbyRole::Offline => "OFFLINE",
                                    LobbyRole::Host => "HOSTING",
                                    LobbyRole::Client => "CONNECTED",
                                },
                                &status,
                            );
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.label("Team:");
                                ui.add(egui::TextEdit::singleline(&mut self.online_team_name).desired_width(160.0));
                            });
                            if role == LobbyRole::Offline {
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label("Port:");
                                    ui.add(egui::TextEdit::singleline(&mut self.online_port).desired_width(60.0));
                                    if f1_pill_button(ui, "Host GP", true, GOLD).clicked() {
                                        let port = self.online_port.parse::<u16>().unwrap_or(7878);
                                        let brain = self.sim.champion_brain.clone().unwrap_or_else(|| self.sim.cars[0].brain.clone());
                                        match self.lobby.start_host(port, self.online_team_name.clone(), brain) {
                                            Ok(_) => self.set_toast(format!("Hosting on port {port}!")),
                                            Err(e) => self.set_toast(e),
                                        }
                                    }
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label("IP:Port:");
                                    ui.add(egui::TextEdit::singleline(&mut self.online_host_addr).desired_width(150.0));
                                    if f1_pill_button(ui, "Join Lobby", true, ACCENT).clicked() {
                                        let brain = self.sim.champion_brain.clone().unwrap_or_else(|| self.sim.cars[0].brain.clone());
                                        match self.lobby.join_host(&self.online_host_addr, self.online_team_name.clone(), brain) {
                                            Ok(_) => self.set_toast("Connected to Online Lobby!"),
                                            Err(e) => self.set_toast(e),
                                        }
                                    }
                                });
                            } else {
                                ui.add_space(8.0);
                                for (i, e) in entries.iter().enumerate() {
                                    let tag = if i == 0 { "HOST" } else if e.team_name == self.online_team_name { "YOU" } else { "" };
                                    crate::ui::roster_row(ui, i + 1, &e.team_name, tag);
                                }
                                ui.add_space(6.0);
                                egui::ScrollArea::vertical().max_height(100.0).show(ui, |ui| {
                                    for msg in &chat {
                                        let col = if msg.starts_with('[') { ACCENT } else { Color32::from_rgb(205, 205, 200) };
                                        ui.label(egui::RichText::new(msg).size(11.0).color(col));
                                    }
                                });
                                ui.horizontal(|ui| {
                                    let r = ui.add(egui::TextEdit::singleline(&mut self.online_chat_input).desired_width(200.0));
                                    if f1_pill_button(ui, "Send", false, ACCENT).clicked()
                                        || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                    {
                                        let txt = std::mem::take(&mut self.online_chat_input);
                                        self.lobby.send_chat(self.online_team_name.clone(), txt);
                                    }
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if role == LobbyRole::Host && f1_pill_button(ui, "START ONLINE GP", true, GOLD).clicked() {
                                        // Règles et graine choisies par l'hôte : chaque pair simule la même course.
                                        let seed = std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .map(|d| d.as_nanos() as u64)
                                            .unwrap_or(1);
                                        let rules = crate::net::RaceRules {
                                            vehicle_class: self.sim.config.vehicle_class.slug().to_string(),
                                            tire: self.sim.config.tire_compound.slug().to_string(),
                                            control_hz: self.sim.config.control_hz,
                                            seed,
                                        };
                                        if let Some(list) = self.lobby.host_launch_race(self.track.def.clone(), rules.clone()) {
                                            let pairs = list.into_iter().map(|e| (e.team_name, e.brain)).collect();
                                            self.launch_online_race(self.track.def.clone(), pairs, rules);
                                        }
                                    }
                                    if f1_pill_button(ui, "Disconnect", false, CRIMSON).clicked() {
                                        self.lobby.disconnect();
                                    }
                                });
                            }
                        });
                });
            });
                    },
                );
            });
        });
    }

    // ========================================================================
    // SCREEN 3: WORLD CIRCUITS & MY TRACKS
    // ========================================================================
    fn draw_campaign_screen(&mut self, ctx: &egui::Context) {
        self.audio.update_telemetry(false, 0.0, 0.0, 0.0);

        egui::TopBottomPanel::top("camp_top")
            .exact_height(56.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if f1_pill_button(ui, "← Menu", false, ACCENT).clicked() {
                        self.audio.play_click();
                        self.switch_screen(AppScreen::Menu);
                    }
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("WORLD CIRCUITS").strong().size(18.0).color(GOLD));
                    ui.add_space(12.0);

                    for (cat, lbl, col) in [
                        (TrackCategory::Game, "GAME CIRCUITS (36)", ACCENT),
                        (TrackCategory::Official, "REAL CIRCUITS", GOLD),
                        (TrackCategory::Extreme, "EXTREME", GOLD),
                        (TrackCategory::Custom, "MY TRACKS", EMERALD),
                    ] {
                        if f1_pill_button(ui, lbl, self.campaign_tab == cat, col).clicked() {
                            self.audio.play_click();
                            self.campaign_tab = cat;
                        }
                    }

                    ui.add_space(8.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.circuit_search)
                            .hint_text("Search circuit or country...")
                            .desired_width(190.0),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if f1_pill_button(ui, "GP Cup", true, GOLD).clicked() {
                            self.audio.play_click();
                            self.start_grand_prix_cup();
                        }
                        if f1_pill_button(ui, "Procedural GP", false, ACCENT).clicked() {
                            self.audio.play_click();
                            self.proc_seed = self.proc_seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                            let def = generate_procedural_circuit(self.proc_seed);
                            let v = self.track.version.wrapping_add(1);
                            self.track = Track::from_def(def, v);
                            self.refresh_sdf();
                            self.sim.reset_evolution(&self.track);
                            self.editor_mode = false;
                            self.active_drawer = ActiveDrawer::None;
                            self.need_fit_camera = true;
                            self.switch_screen(AppScreen::Racing);
                        }
                        if f1_pill_button(ui, "+ New Circuit", true, EMERALD).clicked() {
                            self.audio.play_click();
                            let blank = new_blank_circuit("My_GP_Circuit");
                            self.custom_track_name = blank.name.clone();
                            let v = self.track.version.wrapping_add(1);
                            self.track = Track::from_def(blank, v);
                            self.refresh_sdf();
                            self.sim.reset_evolution(&self.track);
                            self.editor_mode = true;
                            self.active_drawer = ActiveDrawer::TrackStudio;
                            self.cam_mode = CameraMode::Overview;
                            self.need_fit_camera = true;
                            self.switch_screen(AppScreen::Racing);
                        }
                    });
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(12.0);
                let q = self.circuit_search.trim().to_lowercase();
                let filtered: Vec<usize> = self
                    .presets
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| {
                        p.category == self.campaign_tab
                            && (q.is_empty()
                                || p.name.to_lowercase().contains(&q)
                                || p.country.to_lowercase().contains(&q))
                    })
                    .map(|(i, _)| i)
                    .collect();

                // Bandeau de progression de l'onglet courant.
                let tab_all: Vec<&TrackDef> = self.presets.iter().filter(|p| p.category == self.campaign_tab).collect();
                let medal_of = |p: &TrackDef| Medal::evaluate(self.campaign.best_laps.get(&p.name).copied(), p.medals);
                let done = tab_all.iter().filter(|p| self.campaign.best_laps.contains_key(&p.name)).count();
                let gold = tab_all.iter().filter(|p| matches!(medal_of(p), Medal::Gold | Medal::Platinum)).count();
                let plat = tab_all.iter().filter(|p| medal_of(p) == Medal::Platinum).count();
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    f1_stat_chip(ui, "COMPLETED", &format!("{} / {}", done, tab_all.len()), ACCENT);
                    f1_stat_chip(ui, "GOLD OR BETTER", &gold.to_string(), GOLD);
                    f1_stat_chip(ui, "PLATINUM", &plat.to_string(), Medal::Platinum.color());
                    ui.add_space(10.0);
                    let w = (ui.available_width() - 8.0).clamp(80.0, 520.0);
                    let (r, _) = ui.allocate_exact_size(egui::Vec2::new(w, 34.0), egui::Sense::hover());
                    let bar = Rect::from_min_max(
                        Pos2::new(r.left(), r.center().y + 2.0),
                        Pos2::new(r.right(), r.center().y + 8.0),
                    );
                    let frac = if tab_all.is_empty() { 0.0 } else { done as f32 / tab_all.len() as f32 };
                    ui.painter().text(
                        Pos2::new(r.left(), r.center().y - 9.0),
                        egui::Align2::LEFT_CENTER,
                        format!("CAMPAIGN PROGRESS  {:.0} %", frac * 100.0),
                        egui::FontId::monospace(10.0),
                        Color32::from_rgb(152, 157, 162),
                    );
                    ui.painter().add(egui::Shape::convex_polygon(chamfer_poly(bar, 3.0), Color32::from_rgb(33, 32, 28), Stroke::NONE));
                    if frac > 0.0 {
                        let fr = Rect::from_min_max(bar.min, Pos2::new(bar.left() + bar.width() * frac, bar.max.y));
                        ui.painter().add(egui::Shape::convex_polygon(chamfer_poly(fr, 3.0), ACCENT, Stroke::NONE));
                    }
                });
                ui.add_space(6.0);
                let note = match self.campaign_tab {
                    TrackCategory::Official => Some("Real layouts: centre line traced from OpenStreetMap (© OpenStreetMap contributors, ODbL). Official length shown; the game draws it smaller and wider so cars fit."),
                    TrackCategory::Game => Some("Made-up layouts for training and benchmarks. They are not real circuits."),
                    _ => None,
                };
                if let Some(n) = note {
                    ui.label(egui::RichText::new(n).size(12.0).color(Color32::from_rgb(152, 157, 162)));
                }
                ui.add_space(8.0);

                if filtered.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(60.0);
                        let msg = if q.is_empty() { "No circuits here yet" } else { "No circuit matches your search" };
                        ui.label(egui::RichText::new(msg).size(18.0).color(Color32::LIGHT_GRAY));
                        if q.is_empty() {
                            ui.label("Click '+ New Circuit' above to create your own circuit in Track Studio Pro.");
                        }
                    });
                    return;
                }

                let gap = 16.0;
                let avail = ui.available_width() - 6.0;
                let cols = ((avail + gap) / (330.0 + gap)).floor().clamp(1.0, 5.0) as usize;
                let card_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
                let mut launch_action: Option<(usize, PhysicsMode)> = None;

                for chunk in filtered.chunks(cols) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &preset_idx in chunk {
                            let p = &self.presets[preset_idx];
                            let best_lap = self.campaign.best_laps.get(&p.name).copied();
                            match draw_circuit_card(ui, p, best_lap, card_w) {
                                CardAction::Train => launch_action = Some((preset_idx, PhysicsMode::Trajectory)),
                                CardAction::Collisions => launch_action = Some((preset_idx, PhysicsMode::F1Collision)),
                                CardAction::None => {}
                            }
                        }
                    });
                    ui.add_space(gap);
                }

                if let Some((idx, mode)) = launch_action {
                    self.audio.play_click();
                    self.sim.config.physics_mode = mode;
                    self.load_preset(idx);
                    self.switch_screen(AppScreen::Racing);
                }
            });
        });
    }

    // ========================================================================
    // SCREEN 4: 100% FULL-SCREEN VIEWPORT + FLOATING DOCK + CLEAN SCORE HUD!
    // ========================================================================
    fn draw_racing_screen(&mut self, ctx: &egui::Context, dt: f32) {
        if !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                self.paused = !self.paused;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::N)) && !self.sim.cup.active {
                self.sim.evolve_next_generation(&self.track);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::F)) {
                self.cam_mode = match self.cam_mode {
                    CameraMode::FollowLeader => CameraMode::Overview,
                    _ => CameraMode::FollowLeader,
                };
            }
            if ctx.input(|i| i.key_pressed(egui::Key::C)) && self.sim.player_car.is_some() {
                self.chase_cam = !self.chase_cam;
                self.set_toast(if self.chase_cam { "Chase camera" } else { "Fixed north-up camera" });
            }
            if ctx.input(|i| i.key_pressed(egui::Key::H)) {
                self.cinema_mode = !self.cinema_mode;
                if self.cinema_mode {
                    self.active_drawer = ActiveDrawer::None;
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::M)) {
                self.multiview_4cam = !self.multiview_4cam;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::R)) && self.sim.player_car.is_some() {
                self.sim.spawn_player(&self.track);
            }
            if self.editor_mode && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
                self.undo_track();
            }
            if self.editor_mode && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y)) {
                self.redo_track();
            }
        }

        let player_input = self.read_player_input(ctx);
        self.step_simulation(dt, player_input);

        let audio_active = !self.paused
            && !self.editor_mode
            && !self.sim.is_lights_holding()
            && self.speed != SpeedPreset::Turbo
            && !(self.sim.cup.active && self.sim.cup.race_finished);
        if let Some(car) = self.sim.focused_car() {
            let spd_n = (car.speed / 145.0).clamp(0.0, 1.25);
            let thr_n = car.throttle.clamp(0.0, 1.0);
            let drf_n = if car.drifting { (car.lateral_speed.abs() / 32.0).clamp(0.0, 1.0) } else { 0.0 };
            self.audio.update_telemetry(audio_active && car.alive, spd_n, thr_n, drf_n);
        } else {
            self.audio.update_telemetry(false, 0.0, 0.0, 0.0);
        }
        // Humeur de la course pour la musique adaptative : lecture seule de l'état, aucune influence sur la simulation.
        let race_live = !self.paused
            && !self.editor_mode
            && !self.sim.is_lights_holding()
            && !(self.sim.cup.active && self.sim.cup.race_finished);
        let lead_speed = self.sim.cars.get(self.sim.leader_idx).map_or(0.0, |c| c.speed / 145.0);
        let focus_speed = self.sim.focused_car().map_or(0.0, |c| c.speed / 145.0);
        let alive_frac = if self.sim.cars.is_empty() {
            1.0
        } else {
            self.sim.alive_count as f32 / self.sim.cars.len() as f32
        };
        self.audio.update_race(race_live, lead_speed.max(focus_speed).clamp(0.0, 1.3), alive_frac.clamp(0.0, 1.0));

        // FULL-SCREEN EDGE-TO-EDGE VIEWPORT (NO CLUTTERED SIDEBARS!)
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.available_rect_before_wrap();
                let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());

                if self.need_fit_camera && rect.width() > 32.0 && rect.height() > 32.0 {
                    self.fit_camera_to_track(rect.size());
                    self.need_fit_camera = false;
                }

                // Caméra de poursuite du joueur : suit la position ET le cap, la voiture reste dans le
                // tiers bas de l'écran pour voir la route devant. `C` bascule vers la vue nord fixe.
                let chase_player = !self.editor_mode
                    && self.chase_cam
                    && self.cam_mode != CameraMode::Free
                    && !self.multiview_4cam
                    && self.sim.player_car.as_ref().is_some_and(|c| c.alive);
                if chase_player {
                    if let Some(car) = self.sim.player_car.as_ref() {
                        let fwd = Vec2::new(car.angle.cos(), car.angle.sin());
                        let spd = (car.speed / 150.0).clamp(0.0, 1.0);
                        // Tangage : le transfert de charge se lit dans la caméra. Freinage = on se rapproche de 6 %,
                        // pleine accélération à basse vitesse = on recule de 2,5 %. Lissé pour rester discret.
                        let brake = (-car.throttle).clamp(0.0, 1.0);
                        let accel = car.throttle.clamp(0.0, 1.0) * (1.0 - spd);
                        let pitch_target = 0.06 * brake - 0.025 * accel;
                        self.cam_pitch += (pitch_target - self.cam_pitch) * (1.0 - (-6.0 * dt).exp());
                        let target_zoom = (7.4 - spd * 2.6) * (1.0 + self.cam_pitch);
                        // Le point regardé est devant la voiture, de plus en plus loin avec la vitesse.
                        let ahead = (rect.height() * 0.17 + spd * rect.height() * 0.07) / self.cam_zoom.max(0.5);
                        let target = car.pos + car.vel * 0.06 + fwd * ahead;
                        let want_rot = std::f32::consts::FRAC_PI_2 - car.angle;
                        let mut d = (want_rot - self.cam_rot) % std::f32::consts::TAU;
                        if d > std::f32::consts::PI {
                            d -= std::f32::consts::TAU;
                        } else if d < -std::f32::consts::PI {
                            d += std::f32::consts::TAU;
                        }
                        self.cam_rot += d * (1.0 - (-9.0 * dt).exp());
                        self.cam_pos = self.cam_pos.lerp(target, 1.0 - (-16.0 * dt).exp());
                        self.cam_zoom += (target_zoom - self.cam_zoom) * (1.0 - (-4.0 * dt).exp());
                    }
                } else if self.cam_rot.abs() > 1e-3 {
                    // Retour progressif au nord en haut quand on quitte la poursuite.
                    let mut d = (0.0 - self.cam_rot) % std::f32::consts::TAU;
                    if d > std::f32::consts::PI {
                        d -= std::f32::consts::TAU;
                    } else if d < -std::f32::consts::PI {
                        d += std::f32::consts::TAU;
                    }
                    self.cam_rot += d * (1.0 - (-7.0 * dt).exp());
                    if self.cam_rot.abs() < 1e-3 {
                        self.cam_rot = 0.0;
                    }
                }

                if !self.editor_mode && !chase_player {
                    match self.cam_mode {
                        CameraMode::FollowLeader => {
                            if let Some(rpos) = self.sim.replay_pos() {
                                let lerp = 1.0 - (-7.5 * dt).exp();
                                self.cam_pos = self.cam_pos.lerp(rpos, lerp);
                                self.cam_zoom += (3.4 - self.cam_zoom) * (1.0 - (-4.0 * dt).exp());
                            } else if let Some(car) = self.sim.focused_car() {
                                let target = car.pos + car.vel * 0.25;
                                let lerp = 1.0 - (-7.0 * dt).exp();
                                self.cam_pos = self.cam_pos.lerp(target, lerp);
                                let spd_ratio = (car.speed / 145.0).clamp(0.0, 1.0);
                                let target_zoom = 3.9 - spd_ratio * 1.45;
                                self.cam_zoom += (target_zoom - self.cam_zoom) * (1.0 - (-3.0 * dt).exp());
                            }
                        }
                        CameraMode::Director => {
                            // Auto-Director Camera: overview while pack is huge, then smoothly zooms onto final contenders!
                            let size = (self.track.bounds_max - self.track.bounds_min).max(Vec2::splat(100.0));
                            let ov_pos = (self.track.bounds_min + self.track.bounds_max) * 0.5;
                            let ov_zoom = ((rect.width() * 0.90) / size.x)
                                .min((rect.height() * 0.86) / size.y)
                                .clamp(0.2, 25.0);

                            let want_zoom = self.sim.player_car.is_some()
                                || self.sim.cup.active
                                || (self.sim.alive_count > 0 && self.sim.alive_count <= 24 && self.sim.gen_time > 2.0);
                            let target_blend = if want_zoom { 1.0 } else { 0.0 };
                            self.director_zoom_blend += (target_blend - self.director_zoom_blend) * (1.0 - (-2.8 * dt).exp());

                            if let Some(car) = self.sim.focused_car() {
                                let fol_pos = car.pos + car.vel * 0.22;
                                let spd_ratio = (car.speed / 145.0).clamp(0.0, 1.0);
                                let fol_zoom = 3.5 - spd_ratio * 1.25;
                                let b = self.director_zoom_blend;
                                let goal_pos = ov_pos.lerp(fol_pos, b);
                                let goal_zoom = ov_zoom + (fol_zoom - ov_zoom) * b;
                                let lerp = 1.0 - (-6.5 * dt).exp();
                                self.cam_pos = self.cam_pos.lerp(goal_pos, lerp);
                                self.cam_zoom += (goal_zoom - self.cam_zoom) * lerp;
                            } else {
                                let lerp = 1.0 - (-7.0 * dt).exp();
                                self.cam_pos = self.cam_pos.lerp(ov_pos, lerp);
                                self.cam_zoom += (ov_zoom - self.cam_zoom) * lerp;
                            }
                        }
                        CameraMode::Overview => {
                            let size = (self.track.bounds_max - self.track.bounds_min).max(Vec2::splat(100.0));
                            let target_pos = (self.track.bounds_min + self.track.bounds_max) * 0.5;
                            let target_zoom = ((rect.width() * 0.90) / size.x)
                                .min((rect.height() * 0.86) / size.y)
                                .clamp(0.2, 25.0);
                            let lerp = 1.0 - (-8.0 * dt).exp();
                            self.cam_pos = self.cam_pos.lerp(target_pos, lerp);
                            self.cam_zoom += (target_zoom - self.cam_zoom) * lerp;
                        }
                        CameraMode::Free => {}
                    }
                    if self.cam_shake > 0.01 {
                        let jitter = Vec2::new(
                            (self.elapsed_time * 73.0).sin(),
                            (self.elapsed_time * 97.0).cos(),
                        ) * (self.cam_shake / self.cam_zoom.max(0.5));
                        self.cam_pos += jitter;
                        self.cam_shake = (self.cam_shake - dt * 11.0).max(0.0);
                    }
                }

                // Viewport Mouse Interaction (only when pointer isn't over a floating UI Area!)
                let pointer_over_ui = ctx.is_pointer_over_area() && !resp.hovered();
                if resp.hovered() && !pointer_over_ui {
                    let scroll = ctx.input(|i| i.raw_scroll_delta.y);
                    if scroll.abs() > 0.1 {
                        let mut adjusted_width = false;
                        if self.editor_mode
                            && let Some(hover_pos) = resp.hover_pos() {
                                let wpos = self.screen_to_world(hover_pos, rect);
                                for cp in &mut self.track.def.control_points {
                                    if cp.pos.distance(wpos) < (18.0 / self.cam_zoom).max(12.0) {
                                        cp.half_width = (cp.half_width + scroll.signum() * 2.5).clamp(12.0, 65.0);
                                        adjusted_width = true;
                                        break;
                                    }
                                }
                                if adjusted_width {
                                    self.track.rebuild_spline_only();
                                    self.sdf_dirty = true;
                                }
                            }
                        if !adjusted_width {
                            let factor = if scroll > 0.0 { 1.12 } else { 1.0 / 1.12 };
                            self.cam_zoom = (self.cam_zoom * factor).clamp(0.25, 22.0);
                            if !self.editor_mode {
                                self.cam_mode = CameraMode::Free;
                            }
                        }
                    }
                }

                // 144 FPS ZERO-LAG TRACK STUDIO INTERACTION!
                if self.editor_mode && !pointer_over_ui {
                    if resp.drag_started_by(egui::PointerButton::Primary)
                        && let Some(p) = resp.interact_pointer_pos() {
                            let wpos = self.screen_to_world(p, rect);
                            let hit_r = (18.0 / self.cam_zoom).max(12.0);
                            self.dragging_cp = self
                                .track
                                .def
                                .control_points
                                .iter()
                                .enumerate()
                                .min_by(|a, b| a.1.pos.distance_squared(wpos).total_cmp(&b.1.pos.distance_squared(wpos)))
                                .filter(|(_, cp)| cp.pos.distance(wpos) <= hit_r)
                                .map(|(idx, _)| idx);
                            if self.dragging_cp.is_some() {
                                self.push_undo();
                            }
                        }
                    if resp.dragged_by(egui::PointerButton::Primary) {
                        if let Some(idx) = self.dragging_cp {
                            if let Some(p) = resp.interact_pointer_pos() {
                                self.track.def.control_points[idx].pos = self.screen_to_world(p, rect);
                                // 0.05ms spline-only update -> 144 FPS BUTTER SMOOTH!
                                self.track.rebuild_spline_only();
                                self.sdf_dirty = true;
                            }
                        } else {
                            let d = resp.drag_delta();
                            self.cam_pos += Vec2::new(-d.x, d.y) / self.cam_zoom;
                        }
                    }
                    if resp.drag_stopped() && self.dragging_cp.is_some() {
                        self.dragging_cp = None;
                        // Bake 512x512 SDF ONCE on mouse release!
                        self.rebuild_track_and_sdf();
                        self.sim.reset_evolution(&self.track);
                    }
                    if resp.clicked_by(egui::PointerButton::Primary)
                        && let Some(p) = resp.interact_pointer_pos() {
                            let wpos = self.screen_to_world(p, rect);
                            let hit_r = (18.0 / self.cam_zoom).max(12.0);
                            // 1. Check if user clicked a `+` midpoint handle to insert a new corner!
                            let mut inserted = false;
                            let n = self.track.def.control_points.len();
                            for i in 0..n {
                                let mid = (self.track.def.control_points[i].pos
                                    + self.track.def.control_points[(i + 1) % n].pos)
                                    * 0.5;
                                if mid.distance(wpos) <= hit_r * 0.9 {
                                    self.push_undo();
                                    let hw = self.track.def.control_points[i].half_width;
                                    let level = self.track.def.control_points[i].level;
                                    self.track.def.control_points.insert(
                                        i + 1,
                                        ControlPoint {
                                            pos: mid,
                                            half_width: hw,
                                            surface: self.editor_brush_surface,
                                            elevation: 4.0,
                                            level,
                                        },
                                    );
                                    self.rebuild_track_and_sdf();
                                    self.sim.reset_evolution(&self.track);
                                    inserted = true;
                                    break;
                                }
                            }
                            if !inserted {
                                // 2. Or clicked an existing node to paint its surface!
                                let mut hit_idx = None;
                                for (i, cp) in self.track.def.control_points.iter().enumerate() {
                                    if cp.pos.distance(wpos) <= hit_r {
                                        hit_idx = Some(i);
                                        break;
                                    }
                                }
                                if let Some(i) = hit_idx {
                                    self.push_undo();
                                    self.track.def.control_points[i].surface = self.editor_brush_surface;
                                    self.rebuild_track_and_sdf();
                                } else if ctx.input(|i| i.modifiers.alt) {
                                    self.track.def.obstacles.push(TrackObstacle {
                                        pos: wpos,
                                        radius: 3.2,
                                        moving: true,
                                        move_axis: Vec2::new(1.0, 0.0),
                                        move_amp: 9.0,
                                    });
                                    self.set_toast("Placed moving obstacle!");
                                }
                            }
                        }
                    if resp.clicked_by(egui::PointerButton::Secondary) && self.track.def.control_points.len() > 4
                        && let Some(p) = resp.interact_pointer_pos() {
                            let wpos = self.screen_to_world(p, rect);
                            let hit_r = (18.0 / self.cam_zoom).max(12.0);
                            if let Some((idx, _)) = self
                                .track
                                .def
                                .control_points
                                .iter()
                                .enumerate()
                                .min_by(|a, b| a.1.pos.distance_squared(wpos).total_cmp(&b.1.pos.distance_squared(wpos)))
                                .filter(|(_, cp)| cp.pos.distance(wpos) <= hit_r)
                            {
                                self.push_undo();
                                self.track.def.control_points.remove(idx);
                                self.rebuild_track_and_sdf();
                                self.sim.reset_evolution(&self.track);
                            }
                        }
                } else if !self.editor_mode && !pointer_over_ui {
                    if resp.dragged_by(egui::PointerButton::Primary) || resp.dragged_by(egui::PointerButton::Middle) {
                        let d = resp.drag_delta();
                        self.cam_pos += Vec2::new(-d.x, d.y) / self.cam_zoom;
                        self.cam_mode = CameraMode::Free;
                    }
                    if resp.clicked_by(egui::PointerButton::Primary)
                        && let Some(p) = resp.interact_pointer_pos() {
                            let wpos = self.screen_to_world(p, rect);
                            let pick_r = (18.0 / self.cam_zoom).max(6.0);
                            if self.sim.pick_car_at(wpos, pick_r) {
                                self.sim.update_inspector_data(&self.track);
                                self.active_drawer = ActiveDrawer::TelemetryBrain;
                            }
                        }
                }

                // RENDER WGPU VIEWPORT (Single or 4-Cam Multiviewer!)
                let packed_lighting = self.lighting.as_f32() + self.sim.weather_wetness * 0.49;
                let cars = self.sim.build_car_instances(self.show_dead, self.show_ghost);
                let segments = self.sim.build_segment_instances(
                    self.show_skidmarks,
                    self.show_ghost,
                    self.show_lidar,
                    self.show_ribbons,
                    self.show_heatmap,
                );

                if self.multiview_4cam && !self.editor_mode {
                    let mid = rect.center();
                    let quads = [
                        Rect::from_min_max(rect.min, mid),
                        Rect::from_min_max(Pos2::new(mid.x, rect.top()), Pos2::new(rect.right(), mid.y)),
                        Rect::from_min_max(Pos2::new(rect.left(), mid.y), Pos2::new(mid.x, rect.bottom())),
                        Rect::from_min_max(mid, rect.max),
                    ];
                    let size_t = (self.track.bounds_max - self.track.bounds_min).max(Vec2::splat(100.0));
                    let center_t = (self.track.bounds_min + self.track.bounds_max) * 0.5;
                    let ov_zoom = ((quads[0].width() * 0.90) / size_t.x).min((quads[0].height() * 0.86) / size_t.y).clamp(0.15, 20.0);
                    let p1 = self.sim.cars.get(self.sim.leader_idx).map(|c| c.pos).unwrap_or(center_t);
                    let p2 = self.sim.cars.iter().enumerate().find(|(i, c)| c.alive && *i != self.sim.leader_idx).map(|(_, c)| c.pos).unwrap_or(p1);
                    let p3 = self.sim.player_car.as_ref().map(|c| c.pos).unwrap_or(p2);
                    let cams = [
                        (center_t, ov_zoom, "CAM 1 • OVERVIEW"),
                        (p1, 2.8, "CAM 2 • P1 LEADER"),
                        (p2, 2.8, "CAM 3 • CHASER"),
                        (p3, 3.2, "CAM 4 • BATTLE / PLAYER"),
                    ];
                    for (qi, qrect) in quads.iter().enumerate() {
                        let u = CameraUniform {
                            cam_pos: cams[qi].0.to_array(),
                            zoom: cams[qi].1,
                            time: self.elapsed_time,
                            viewport: [qrect.width().max(1.0), qrect.height().max(1.0)],
                            track_length: self.track.total_length,
                            lighting_mode: packed_lighting,
                            bounds_min: self.track.bounds_min.to_array(),
                            bounds_max: self.track.bounds_max.to_array(),
                            rot: 0.0,
                            start: self.start_uniform(),
                            bridge: self.bridge_uniform(),
                            _pad: 0.0,
                        };
                        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
                            *qrect,
                            ViewportCallback {
                                uniform: u,
                                track_version: self.track.version,
                                sdf_data: Some(Arc::clone(&self.sdf_arc)),
                                bridge_data: self.bridge_arc.clone(),
                                segments: segments.clone(),
                                ground_cars: cars.partition_point(|c| c.level < 0.5) as u32,
                                cars: cars.clone(),
                            },
                        ));
                    }
                    let p = ui.painter_at(rect);
                    for (qi, qrect) in quads.iter().enumerate() {
                        p.rect_stroke(*qrect, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(49, 48, 46)), egui::StrokeKind::Inside);
                        p.text(Pos2::new(qrect.left() + 12.0, qrect.top() + 62.0), egui::Align2::LEFT_TOP, cams[qi].2, FontId::monospace(10.5), GOLD);
                    }
                } else {
                    let uniform = CameraUniform {
                        cam_pos: self.cam_pos.to_array(),
                        zoom: self.cam_zoom,
                        time: self.elapsed_time,
                        viewport: [rect.width().max(1.0), rect.height().max(1.0)],
                        track_length: self.track.total_length,
                        lighting_mode: packed_lighting,
                        bounds_min: self.track.bounds_min.to_array(),
                        bounds_max: self.track.bounds_max.to_array(),
                        rot: self.cam_rot,
                        start: self.start_uniform(),
                        bridge: self.bridge_uniform(),
                        _pad: 0.0,
                    };
                    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
                        rect,
                        ViewportCallback {
                            uniform,
                            track_version: self.track.version,
                            sdf_data: Some(Arc::clone(&self.sdf_arc)),
                            bridge_data: self.bridge_arc.clone(),
                            segments,
                            ground_cars: cars.partition_point(|c| c.level < 0.5) as u32,
                            cars,
                        },
                    ));
                }

                let painter = ui.painter_at(rect);

                // 144 FPS LIVE VECTOR TRACK PREVIEW WHILE EDITING!
                if self.editor_mode {
                    let m = self.track.samples.len();
                    if m > 4 && self.sdf_dirty {
                        // Draw crisp instant road ribbon preview while dragging before SDF rebakes!
                        for i in 0..m {
                            let a = self.world_to_screen(self.track.samples[i].pos, rect);
                            let b = self.world_to_screen(self.track.samples[(i + 1) % m].pos, rect);
                            let w = (self.track.samples[i].half_width * 2.0 * self.cam_zoom).clamp(4.0, 120.0);
                            painter.line_segment([a, b], Stroke::new(w, Color32::from_rgba_unmultiplied(58, 58, 56, 165)));
                            painter.line_segment([a, b], Stroke::new(2.0_f32, ACCENT));
                        }
                    }

                    let pts = &self.track.def.control_points;
                    let n = pts.len();
                    for i in 0..n {
                        let cp = &pts[i];
                        let sp = self.world_to_screen(cp.pos, rect);
                        let next_sp = self.world_to_screen(pts[(i + 1) % n].pos, rect);
                        let scol = if self.track.has_self_intersection { CRIMSON } else { surface_color(cp.surface) };
                        painter.line_segment(
                            [sp, next_sp],
                            Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(scol.r(), scol.g(), scol.b(), 145)),
                        );

                        // Intuitive clickable `+` midpoint handle to add a new corner effortlessly!
                        let mid_sp = Pos2::new((sp.x + next_sp.x) * 0.5, (sp.y + next_sp.y) * 0.5);
                        painter.circle_filled(mid_sp, 6.5, Color32::from_rgba_unmultiplied(35, 34, 30, 220));
                        painter.circle_stroke(mid_sp, 6.5, Stroke::new(1.2_f32, EMERALD));
                        painter.text(mid_sp, egui::Align2::CENTER_CENTER, "+", FontId::monospace(10.0), EMERALD);

                        // Draggable control point handle
                        let is_drag = self.dragging_cp == Some(i);
                        let r = if is_drag { 11.0 } else { 8.5 };
                        let fill = if i == 0 { EMERALD } else { scol };
                        if is_drag {
                            painter.circle_filled(sp, 18.0, Color32::from_rgba_unmultiplied(245, 190, 48, 60));
                        }
                        painter.circle_filled(sp, r, fill);
                        painter.circle_stroke(sp, r, Stroke::new(2.0_f32, Color32::BLACK));
                        painter.text(
                            Pos2::new(sp.x, sp.y - 14.0),
                            egui::Align2::CENTER_BOTTOM,
                            format!("{:.0}m", cp.half_width * 2.0),
                            FontId::monospace(9.5),
                            Color32::WHITE,
                        );
                    }
                }

                // Dynamic moving obstacles
                let sim_t = self.sim.total_ticks as f32 * FIXED_DT;
                for obs in &self.track.def.obstacles {
                    let opos = if obs.moving { obs.pos + obs.move_axis * (sim_t * 2.2).sin() * obs.move_amp } else { obs.pos };
                    let sp = self.world_to_screen(opos, rect);
                    let r = (obs.radius * self.cam_zoom).max(4.0);
                    painter.circle_filled(sp, r, Color32::from_rgb(255, 115, 25));
                    painter.circle_stroke(sp, r, Stroke::new(1.5_f32, Color32::WHITE));
                }

                draw_lights_out_gantry(&painter, rect, self.sim.lights_stage);
                if let Some((rec_t, t0)) = self.record_banner {
                    let age = t0.elapsed().as_secs_f32();
                    if age < 3.2 && self.sim.lights_stage == 0 {
                        let alpha = if age < 0.25 {
                            age / 0.25
                        } else if age > 2.6 {
                            (3.2 - age) / 0.6
                        } else {
                            1.0
                        };
                        let a = (alpha.clamp(0.0, 1.0) * 238.0) as u8;
                        let b = Rect::from_center_size(
                            Pos2::new(rect.center().x, rect.top() + 86.0),
                            egui::Vec2::new(310.0, 34.0),
                        );
                        painter.rect_filled(b, 8.0, Color32::from_rgba_unmultiplied(24, 20, 19, a));
                        painter.rect_stroke(b, 8.0, Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(244, 196, 48, a)), egui::StrokeKind::Inside);
                        painter.text(
                            b.center(),
                            egui::Align2::CENTER_CENTER,
                            format!("NEW LAP RECORD — {:.2}s ★", rec_t),
                            FontId::monospace(13.0),
                            Color32::from_rgba_unmultiplied(245, 210, 90, a),
                        );
                    }
                }
                if let Some(pop) = &self.sim.sector_popup
                    && self.sim.lights_stage == 0 {
                        draw_sector_popup(&painter, rect, pop);
                    }

                if self.sim.safety_car_timer > 0.0 {
                    let b = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 86.0), egui::Vec2::new(260.0, 28.0));
                    painter.rect_filled(b, 6.0, Color32::from_rgba_unmultiplied(245, 190, 20, 235));
                    painter.text(b.center(), egui::Align2::CENTER_CENTER, format!("SAFETY CAR — {:.1}s", self.sim.safety_car_timer), FontId::monospace(12.5), Color32::BLACK);
                } else if self.sim.config.battle_royale && self.sim.alive_count > 1 {
                    let b = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 86.0), egui::Vec2::new(280.0, 26.0));
                    painter.rect_filled(b, 6.0, Color32::from_rgba_unmultiplied(180, 28, 36, 220));
                    painter.text(b.center(), egui::Align2::CENTER_CENTER, format!("ELIMINATION IN {:.1}s ({} LEFT)", self.sim.br_countdown, self.sim.alive_count), FontId::monospace(11.5), Color32::WHITE);
                }

                // Traits de vitesse en bordure d'écran quand le joueur roule vite en caméra de poursuite.
                if !self.editor_mode && !self.multiview_4cam && self.chase_cam && !self.cinema_mode
                    && let Some(me) = self.sim.player_car.as_ref().filter(|c| c.alive) {
                        let mut k = ((me.speed / 145.0 - 0.45) / 0.55).clamp(0.0, 1.0);
                        if std::env::var("NEUROAPEX_STREAKS").is_ok() {
                            k = 1.0; // documentation : montre l'effet maximal
                        }
                        crate::ui::draw_speed_streaks(&painter, rect, k, self.elapsed_time);
                    }

                if !self.editor_mode && !self.multiview_4cam {
                    if let Some(car) = self.sim.focused_car() {
                        draw_tv_broadcast_hud(&painter, rect, car, self.sim.config.vehicle_class.name());
                    }
                    let leader_p = self.sim.replay_pos().or_else(|| self.sim.focused_ai_car().map(|c| c.pos));
                    let player_p = self.sim.player_car.as_ref().map(|c| c.pos);
                    draw_minimap(&painter, rect, &self.track, leader_p, player_p);
                }

                if let Some((msg, t0)) = &self.toast
                    && t0.elapsed().as_secs_f32() < 3.4 {
                        let y_off = if !self.editor_mode && !self.multiview_4cam { 114.0 } else { 30.0 };
                        let pos = Pos2::new(rect.center().x, rect.bottom() - y_off);
                        let galley = painter.layout_no_wrap(msg.clone(), FontId::proportional(13.0), Color32::WHITE);
                        let bg = Rect::from_center_size(pos, galley.size() + egui::Vec2::new(24.0, 12.0));
                        painter.rect_filled(bg, 8.0, Color32::from_rgba_unmultiplied(18, 17, 13, 232));
                        painter.rect_stroke(bg, 8.0, Stroke::new(1.0_f32, GOLD), egui::StrokeKind::Inside);
                        painter.galley(bg.min + egui::Vec2::new(12.0, 6.0), galley, Color32::WHITE);
                    }
            });

        // ====================================================================
        // FLOATING TOP BROADCAST BAR (CLEAR BEST LAP, GEN, MEDAL, SPEED, PLAY!)
        // ====================================================================
        egui::Area::new(egui::Id::new("floating_top_hud"))
            .anchor(egui::Align2::CENTER_TOP, egui::Vec2::new(0.0, 10.0))
            .show(ctx, |ui| {
                chamfer_frame(ui, Color32::from_rgba_unmultiplied(17, 15, 11, 224), Stroke::new(1.0_f32, Color32::from_rgb(53, 52, 50)), 18.0, egui::Margin::symmetric(10, 6), |ui| {
                        ui.horizontal(|ui| {
                            if f1_pill_button(ui, "☰", false, ACCENT).on_hover_text("Main Menu").clicked() {
                                self.audio.play_click();
                                self.sim.despawn_player();
                                self.switch_screen(AppScreen::Menu);
                            }
                            if f1_pill_button(ui, "🏁", false, GOLD).on_hover_text("Circuits").clicked() {
                                self.audio.play_click();
                                self.sim.despawn_player();
                                self.reload_all_presets();
                                self.switch_screen(AppScreen::Campaign);
                            }
                            if f1_pill_button(ui, if self.paused { "▶" } else { "⏸" }, self.paused, EMERALD).clicked() {
                                self.audio.play_click();
                                self.paused = !self.paused;
                            }
                            if !self.sim.cup.active {
                                for preset in [SpeedPreset::SlowMo, SpeedPreset::Normal, SpeedPreset::Fast5x, SpeedPreset::Fast15x, SpeedPreset::Turbo] {
                                    let sel = self.speed == preset;
                                    let col = if preset == SpeedPreset::Turbo { GOLD } else { ACCENT };
                                    if f1_pill_button(ui, preset.label(), sel, col).clicked() {
                                        self.speed = preset;
                                    }
                                }
                            }

                            ui.add_space(6.0);
                            // PROMINENT AT-A-GLANCE SCORE & RECORD CHIPS!
                            let best_str = self
                                .sim
                                .all_time_best_lap
                                .map_or("--.--s".to_string(), |t| format!("{:.2}s", t));
                            let medal = Medal::evaluate(self.sim.all_time_best_lap, self.track.def.medals);
                            f1_stat_chip(ui, "BEST LAP", &best_str, medal.color());
                            let finish_rate = self.sim.history.last().map_or(0.0, |h| h.finisher_rate) * 100.0;
                            f1_stat_chip(ui, "FINISH", &format!("{finish_rate:.0}%"), GOLD);
                            if self.sim.cup.active {
                                f1_stat_chip(ui, "CUP ROUND", &format!("{}/{}", self.sim.cup.round + 1, self.sim.cup.total_rounds), ACCENT);
                            } else {
                                f1_stat_chip(ui, "GEN", &format!("#{}", self.sim.generation), ACCENT);
                                let t_col = match self.sim.auto_time_tag {
                                    "SURGE" | "OVERTIME" => GOLD,
                                    "QUALIFYING" | "LAP PACE" => EMERALD,
                                    _ => ACCENT,
                                };
                                f1_stat_chip(
                                    ui,
                                    self.sim.auto_time_tag,
                                    &format!("{:.0}/{:.0}s", self.sim.gen_time, self.sim.effective_gen_time),
                                    t_col,
                                );
                                f1_stat_chip(ui, "ALIVE", &format!("{}/{}", self.sim.alive_count, self.sim.cars.len()), EMERALD);
                            }
                            f1_stat_chip(ui, "PERF", &format!("{:.0} FPS", self.fps_smooth), Color32::from_rgb(183, 189, 194));

                            ui.add_space(6.0);
                            let cam_lbl = match self.cam_mode {
                                CameraMode::Director => "Director",
                                CameraMode::Overview => "Fit",
                                CameraMode::FollowLeader => "Follow",
                                CameraMode::Free => "Free",
                            };
                            if f1_pill_button(ui, cam_lbl, self.cam_mode == CameraMode::Director || self.cam_mode == CameraMode::FollowLeader, ACCENT)
                                .on_hover_text("Cycle Camera: Auto-Director / Follow / Fit (F)")
                                .clicked()
                            {
                                self.cam_mode = match self.cam_mode {
                                    CameraMode::Director => CameraMode::FollowLeader,
                                    CameraMode::FollowLeader => CameraMode::Overview,
                                    _ => CameraMode::Director,
                                };
                                if self.cam_mode == CameraMode::Overview {
                                    self.need_fit_camera = true;
                                }
                            }
                            if f1_pill_button(ui, self.lighting.label(), false, GOLD).clicked() {
                                self.audio.play_click();
                                self.lighting = match self.lighting {
                                    LightingMode::Daylight => LightingMode::Twilight,
                                    LightingMode::Twilight => LightingMode::NightGp,
                                    LightingMode::NightGp => LightingMode::Daylight,
                                };
                            }
                            if f1_pill_button(ui, "⊞", self.multiview_4cam, ACCENT).on_hover_text("4-Cam Multiview (M)").clicked() {
                                self.multiview_4cam = !self.multiview_4cam;
                            }
                            if f1_pill_button(ui, "📺", self.cinema_mode, EMERALD).on_hover_text("TV Cinema Mode (H)").clicked() {
                                self.cinema_mode = !self.cinema_mode;
                                if self.cinema_mode { self.active_drawer = ActiveDrawer::None; }
                            }
                            if f1_pill_button(ui, "⚙", false, Color32::from_rgb(183, 189, 194)).on_hover_text("Settings").clicked() {
                                self.audio.play_click();
                                self.switch_screen(AppScreen::Settings);
                            }
                            let muted = self.audio.is_muted();
                            if f1_pill_button(ui, if muted { "🔇" } else { "🔊" }, !muted, ACCENT).clicked() {
                                self.audio.set_muted(!muted);
                            }
                        });
                    });
            });

        // ====================================================================
        // FLOATING LEFT VERTICAL DOCK (5 SLEEK BUTTONS -> OPENS ONLY 1 CARD!)
        // ====================================================================
        if !self.cinema_mode {
            egui::Area::new(egui::Id::new("floating_left_dock"))
                .anchor(egui::Align2::LEFT_CENTER, egui::Vec2::new(12.0, 14.0))
                .show(ctx, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::new(0.0, 8.0);
                        if f1_dock_button(ui, "⚡", "AI", self.active_drawer == ActiveDrawer::AiDarwin, ACCENT).clicked() {
                            self.toggle_drawer(ActiveDrawer::AiDarwin);
                        }
                        if f1_dock_button(ui, "🏁", "RACE", self.active_drawer == ActiveDrawer::GarageModes, GOLD).clicked() {
                            self.toggle_drawer(ActiveDrawer::GarageModes);
                        }
                        if f1_dock_button(ui, "📊", "DATA", self.active_drawer == ActiveDrawer::TelemetryBrain, Color32::from_rgb(222, 112, 142)).clicked() {
                            self.toggle_drawer(ActiveDrawer::TelemetryBrain);
                        }
                        if f1_dock_button(ui, "✏", "TRACK", self.active_drawer == ActiveDrawer::TrackStudio, EMERALD).clicked() {
                            self.toggle_drawer(ActiveDrawer::TrackStudio);
                        }
                    });
                });
        }

        // ====================================================================
        // FLOATING F1 CUP LEADERBOARD (WHEN IN CUP MODE & NO DRAWER OPEN)
        // ====================================================================
        if self.sim.cup.active && self.active_drawer == ActiveDrawer::None {
            egui::Area::new(egui::Id::new("floating_cup_tower"))
                .anchor(egui::Align2::RIGHT_CENTER, egui::Vec2::new(-14.0, 14.0))
                .show(ctx, |ui| {
                    chamfer_frame(ui, Color32::from_rgba_unmultiplied(17, 15, 11, 224), Stroke::new(1.0_f32, Color32::from_rgb(55, 54, 52)), 15.0, egui::Margin::same(10), |ui| {
                            ui.set_width(196.0);
                            egui::ScrollArea::vertical().max_height(460.0).show(ui, |ui| {
                                draw_f1_leaderboard_tower(ui, &mut self.sim);
                            });
                        });
                });
        }

        // Bandeau de course du joueur (position, tour, chrono).
        if self.sim.player_car.is_some() && !self.cinema_mode && !self.editor_mode {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("player_hud")));
            let sw = ctx.screen_rect().width();
            draw_player_race_hud(&painter, Pos2::new(sw - 214.0 - 14.0, 84.0), &self.sim);
        }

        // Écran de résultats de fin de manche (Coupe) : jusqu'ici rien ne s'affichait et la manche suivante
        // ne démarrait jamais.
        if self.sim.cup.active && self.sim.cup.race_finished && !self.editor_mode && !self.sim.boss_mode {
            let dim = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("results_dim")));
            dim.rect_filled(ctx.screen_rect(), 0.0, Color32::from_rgba_unmultiplied(9, 7, 2, 150));
            let mut act = ResultsAction::None;
            egui::Area::new(egui::Id::new("race_results"))
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::new(0.0, 8.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    act = draw_race_results(ui, &self.sim, &self.track.def.name);
                });
            match act {
                ResultsAction::Next => {
                    self.audio.play_click();
                    if self.sim.cup.round + 1 >= self.sim.cup.total_rounds {
                        self.start_grand_prix_cup();
                    } else {
                        let next = self.sim.cup.round + 1;
                        self.launch_cup_round(next);
                    }
                }
                ResultsAction::Retry => {
                    self.audio.play_click();
                    if let Some(before) = self.cup_standings_before.clone() {
                        self.sim.cup.standings = before;
                    }
                    let same = self.sim.cup.round;
                    self.launch_cup_round(same);
                }
                ResultsAction::Circuits => {
                    self.audio.play_click();
                    self.sim.cup.active = false;
                    self.switch_screen(AppScreen::Campaign);
                }
                ResultsAction::Menu => {
                    self.audio.play_click();
                    self.sim.cup.active = false;
                    self.switch_screen(AppScreen::Menu);
                }
                ResultsAction::None => {}
            }
        }

        // ====================================================================
        // SINGLE FOCUSED FLOATING GLASS DRAWER (SILKY SLIDE-IN ANIMATION!)
        // ====================================================================
        let drawer_open = self.active_drawer != ActiveDrawer::None && !self.cinema_mode;
        let drawer_t = ctx.animate_bool_with_time(egui::Id::new("drawer_slide_anim"), drawer_open, 0.15);
        if drawer_open {
            let slide_x = 90.0 - (1.0 - drawer_t) * 28.0;
            egui::Area::new(egui::Id::new("floating_active_drawer"))
                .fixed_pos(egui::Pos2::new(slide_x, 84.0)).constrain(false)
                .show(ctx, |ui| {
                    chamfer_frame(ui, Color32::from_rgba_unmultiplied(18, 17, 13, 236), Stroke::new(1.2_f32, Color32::from_rgb(62, 62, 60)), 18.0, egui::Margin::same(14), |ui| {
                            ui.set_width(308.0);
                            let drawer_h = (ctx.screen_rect().height() - 84.0 - 60.0).clamp(380.0, 900.0);
                            ui.set_max_height(drawer_h);
                            egui::ScrollArea::vertical().max_height(drawer_h).show(ui, |ui| {
                                match self.active_drawer {
                                    ActiveDrawer::AiDarwin => {
                                        f1_section_header(ui, "EVOLUTION & GENERALIZATION", ACCENT);
                                        ui.add_space(4.0);
                                        // Adaptive Sample Duration Card
                                        chamfer_frame(ui, Color32::from_rgb(24, 23, 19), Stroke::new(1.0_f32, Color32::from_rgb(59, 59, 57)), 12.0, egui::Margin::same(8), |ui| {
                                                f1_toggle(ui, "Auto Gen Timer", &mut self.sim.config.auto_gen_time, ACCENT);
                                                let pct = (self.sim.gen_time / self.sim.effective_gen_time.max(1.0)).clamp(0.0, 1.0);
                                                let (bar_rect, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 6.0), egui::Sense::hover());
                                                ui.painter().rect_filled(bar_rect, 3.0, Color32::from_rgb(33, 32, 29));
                                                let fill_rect = Rect::from_min_size(bar_rect.min, egui::Vec2::new(bar_rect.width() * pct, bar_rect.height()));
                                                ui.painter().rect_filled(fill_rect, 3.0, if self.sim.config.auto_gen_time { ACCENT } else { GOLD });
                                                ui.add_space(3.0);
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(format!("{:.1}s / {:.1}s", self.sim.gen_time, self.sim.effective_gen_time))
                                                            .monospace()
                                                            .size(10.0)
                                                            .color(Color32::from_rgb(179, 184, 189)),
                                                    );
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        let t_col = match self.sim.auto_time_tag {
                                                            "SURGE" | "OVERTIME" => GOLD,
                                                            "QUALIFYING" | "LAP PACE" => EMERALD,
                                                            _ => ACCENT,
                                                        };
                                                        ui.label(egui::RichText::new(self.sim.auto_time_tag).monospace().strong().size(10.0).color(t_col));
                                                    });
                                                });
                                                if self.sim.config.auto_gen_time {
                                                    f1_slider_f32(ui, "Target Laps", &mut self.sim.config.target_laps_per_gen, 1.0..=3.0, 2, "laps", ACCENT);
                                                } else {
                                                    f1_slider_f32(ui, "Manual Limit", &mut self.sim.config.max_gen_time, 10.0..=120.0, 0, "s", GOLD);
                                                }
                                            });
                                        ui.add_space(8.0);
                                        crate::ui::draw_apex_card(ui, &self.sim);
                                        ui.add_space(6.0);
                                        f1_toggle(ui, "Multi-Circuit Generalist", &mut self.sim.config.generalist_mode, EMERALD);
                                        f1_toggle(ui, "Micro-Perturbations (+/-6%)", &mut self.sim.config.micro_perturbations, GOLD);
                                        if f1_pill_button(ui, "Test Next Circuit (Keep AI)", false, EMERALD).clicked() {
                                            self.rotate_generalist_circuit();
                                        }
                                        ui.add_space(4.0);
                                        if f1_slider_usize(ui, "Population", &mut self.ui_population, 50..=5000, true, ACCENT) {
                                            self.sim.config.population = self.ui_population;
                                        }
                                        f1_toggle(ui, "Live Culling (Kick Slowest)", &mut self.sim.config.live_culling, ACCENT);
                                        f1_toggle(ui, "Color Cars by Species", &mut self.sim.config.color_by_species, GOLD);
                                        if self.sim.config.brain_mode != BrainMode::Mlp {
                                            f1_toggle(ui, "Adaptive Mutation", &mut self.sim.config.adaptive_mutation, ACCENT);
                                            f1_slider_usize(ui, "Elites Kept", &mut self.sim.config.elite_count, 2..=50, false, GOLD);
                                            f1_slider_f32(ui, "Mutation Rate", &mut self.sim.config.mutation_rate, 0.01..=0.50, 2, "", ACCENT);
                                            f1_slider_f32(ui, "Mutation Strength", &mut self.sim.config.mutation_strength, 0.02..=1.0, 2, "", ACCENT);
                                        }
                                        f1_section_header(ui, "AI COACH", EMERALD);
                                        f1_slider_f32(ui, "Smoothness", &mut self.sim.config.coach_smoothness, 0.0..=2.0, 2, "x", EMERALD);
                                        f1_section_header(ui, "NEURAL ARCHITECTURE", GOLD);
                                        ui.horizontal(|ui| {
                                            if f1_pill_button(ui, "MLP Dense", self.ui_brain_mode == BrainMode::Mlp, ACCENT).clicked() {
                                                self.ui_brain_mode = BrainMode::Mlp;
                                            }
                                            if f1_pill_button(ui, "NEAT Evolving", self.ui_brain_mode == BrainMode::Neat, GOLD).clicked() {
                                                self.ui_brain_mode = BrainMode::Neat;
                                            }
                                        });
                                        f1_slider_usize(ui, "Lidar Rays", &mut self.ui_num_rays, 5..=13, false, ACCENT);
                                        if self.ui_brain_mode == BrainMode::Mlp {
                                            f1_slider_usize(ui, "Hidden Layer 1", &mut self.ui_hidden_1, 4..=24, false, GOLD);
                                            f1_slider_usize(ui, "Hidden Layer 2", &mut self.ui_hidden_2, 0..=20, false, GOLD);
                                        }
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            if f1_pill_button(ui, "Apply & Reset", true, ACCENT).clicked() {
                                                self.sim.config.brain_mode = self.ui_brain_mode;
                                                self.sim.config.num_rays = self.ui_num_rays;
                                                self.sim.config.activation = self.ui_activation;
                                                self.sim.config.hidden_layers = if self.ui_hidden_2 > 0 { vec![self.ui_hidden_1, self.ui_hidden_2] } else { vec![self.ui_hidden_1] };
                                                self.sim.reset_evolution(&self.track);
                                                self.set_toast("Evolution reset with new brain!");
                                            }
                                            if f1_pill_button(ui, "Next Gen", false, GOLD).clicked() {
                                                self.sim.evolve_next_generation(&self.track);
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            if f1_pill_button(ui, "Save AI", false, EMERALD).clicked()
                                                && let Some(b) = self.sim.champion_brain.as_ref().or_else(|| self.sim.focused_ai_car().map(|c| &c.brain)) {
                                                    let _ = save_brain(b, Path::new("saves/champion_brain.json"));
                                                    let _ = save_garage_brain(&self.garage_name_input, b);
                                                    self.garage_count = load_garage_brains().len();
                                                    self.set_toast("Saved Champion AI!");
                                                }
                                            if f1_pill_button(ui, "Load AI", false, ACCENT).clicked() {
                                                match load_brain(Path::new("saves/champion_brain.json")) {
                                                    Ok(b) => match self.sim.inject_brain(b, &self.track) {
                                                        Ok(()) => self.set_toast("Loaded Champion AI!"),
                                                        Err(e) => self.set_toast(e),
                                                    },
                                                    Err(e) => self.set_toast(e),
                                                }
                                            }
                                        });
                                    }
                                    ActiveDrawer::GarageModes => {
                                        f1_section_header(ui, "VEHICLE & TIRES", GOLD);
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            for vc in VehicleClass::ALL {
                                                if f1_pill_button(ui, vc.name(), self.sim.config.vehicle_class == vc, GOLD).clicked() {
                                                    self.sim.config.vehicle_class = vc;
                                                }
                                            }
                                        });
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            for tc in TireCompound::ALL {
                                                if f1_pill_button(ui, tc.name(), self.sim.config.tire_compound == tc, ACCENT).clicked() {
                                                    self.sim.config.tire_compound = tc;
                                                }
                                            }
                                        });
                                        f1_section_header(ui, "RACE CONTROLS", ACCENT);
                                        ui.horizontal_wrapped(|ui| {
                                            let is_col = self.sim.config.physics_mode == PhysicsMode::F1Collision;
                                            if f1_pill_button(ui, if is_col { "Collisions ON" } else { "Ghost Pack" }, is_col, GOLD).clicked() {
                                                self.sim.config.physics_mode = if is_col { PhysicsMode::Trajectory } else { PhysicsMode::F1Collision };
                                            }
                                            let drv = self.sim.player_car.is_some();
                                            if f1_pill_button(ui, if drv { "Stop Driving" } else { "Drive (WASD)" }, drv, CRIMSON).clicked() {
                                                if drv { self.sim.despawn_player(); } else {
                                                    self.editor_mode = false;
                                                    self.speed = SpeedPreset::Normal;
                                                    self.cam_mode = CameraMode::FollowLeader;
                                                    self.sim.spawn_player(&self.track);
                                                    self.sim.trigger_lights_out();
                                                }
                                            }
                                            if f1_pill_button(ui, "Boss Fight", false, Color32::from_rgb(222, 112, 142)).clicked() {
                                                self.sim.start_boss_fight(&self.track);
                                                self.cam_mode = CameraMode::FollowLeader;
                                                self.active_drawer = ActiveDrawer::None;
                                            }
                                            if f1_pill_button(ui, "Learn From Me", false, EMERALD).clicked() {
                                                match self.sim.train_from_imitation(&self.track) {
                                                    Ok(n) => self.set_toast(format!("Trained AI on {n} your driving frames!")),
                                                    Err(e) => self.set_toast(e),
                                                }
                                            }
                                        });
                                        ui.add_space(4.0);
                                        f1_toggle(ui, "Dynamic Rain Weather", &mut self.sim.config.weather_enabled, ACCENT);
                                        f1_toggle(ui, "Battle Royale (Elim 8s)", &mut self.sim.config.battle_royale, CRIMSON);
                                        f1_toggle(ui, "Punitive Pro F1 Physics (glisse pénalisée)", &mut self.sim.config.punitive_physics, GOLD);
                                        f1_section_header(ui, "CAMERA & OVERLAYS", EMERALD);
                                        ui.horizontal_wrapped(|ui| {
                                            if f1_pill_button(ui, "Director", self.cam_mode == CameraMode::Director, GOLD).clicked() { self.cam_mode = CameraMode::Director; }
                                            if f1_pill_button(ui, "Overview", self.cam_mode == CameraMode::Overview, ACCENT).clicked() { self.cam_mode = CameraMode::Overview; }
                                            if f1_pill_button(ui, "Follow", self.cam_mode == CameraMode::FollowLeader, ACCENT).clicked() { self.cam_mode = CameraMode::FollowLeader; }
                                            if f1_pill_button(ui, "Free", self.cam_mode == CameraMode::Free, ACCENT).clicked() { self.cam_mode = CameraMode::Free; }
                                        });
                                        ui.add_space(4.0);
                                        f1_toggle(ui, "Top-3 Speed Ribbons", &mut self.show_ribbons, ACCENT);
                                        f1_toggle(ui, "Live Telemetry Heatmap", &mut self.show_heatmap, GOLD);
                                        f1_toggle(ui, "Lidar Sensor Rays", &mut self.show_lidar, ACCENT);
                                        f1_toggle(ui, "Champion Ghost Line", &mut self.show_ghost, EMERALD);
                                        f1_toggle(ui, "Reference Ghost (analytic pilot)", &mut self.sim.show_oracle, GOLD);
                                        if self.sim.show_oracle {
                                            let lap = self.sim.oracle_flying_lap_s.or(self.sim.oracle_first_lap_s);
                                            match (lap, self.oracle_info) {
                                                (Some(l), Some((line, pace))) => {
                                                    ui.label(
                                                        egui::RichText::new(format!("Reference lap {:.2}s  ·  {} line, pace {:.0} %", l, line, pace * 100.0))
                                                            .monospace()
                                                            .size(10.0)
                                                            .color(Color32::from_rgb(220, 200, 140)),
                                                    );
                                                    if let Some(b) = self.sim.all_time_best_lap {
                                                        let gap = (b / l - 1.0) * 100.0;
                                                        ui.label(
                                                            egui::RichText::new(format!("Best AI lap {:.2}s  ·  {:+.1} % vs reference", b, gap))
                                                                .monospace()
                                                                .size(10.0)
                                                                .color(if gap <= 0.0 { EMERALD } else { Color32::from_rgb(183, 189, 194) }),
                                                        );
                                                    }
                                                }
                                                _ => {
                                                    ui.label(egui::RichText::new("Computing the reference lap…").monospace().size(10.0).color(Color32::from_rgb(152, 157, 162)));
                                                }
                                            }
                                        }
                                        f1_toggle(ui, "Show Crashed Cars", &mut self.show_dead, Color32::from_rgb(183, 189, 194));
                                    }
                                    ActiveDrawer::TelemetryBrain => {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new("LIVE BRAIN & TELEMETRY").monospace().strong().size(12.0).color(ACCENT));
                                            if self.sim.selected_idx.is_some() && f1_pill_button(ui, "Auto #1", false, GOLD).clicked() {
                                                self.sim.selected_idx = None;
                                            }
                                        });
                                        let mut surgery_target = None;
                                        if let Some(ai_car) = self.sim.focused_ai_car() {
                                            surgery_target = draw_neural_net_widget(ui, &ai_car.brain, &self.sim.leader_snapshot);
                                            ui.label(egui::RichText::new("Click any neuron = Live Brain Surgery").monospace().size(9.0).color(Color32::GRAY));
                                        }
                                        if let Some((layer, n_idx)) = surgery_target {
                                            let idx = self.sim.selected_idx.unwrap_or(self.sim.leader_idx);
                                            if let Some(c) = self.sim.cars.get_mut(idx) {
                                                c.brain.surgery_neuron(layer, n_idx, 0.0);
                                                self.set_toast(format!("Muted L{layer} Neuron #{n_idx}"));
                                            }
                                        }
                                        if let Some(car) = self.sim.focused_car() {
                                            ui.add_space(4.0);
                                            draw_car_telemetry(ui, car);
                                        }
                                        ui.separator();
                                        draw_speed_telemetry_chart(ui, &self.sim.leader_speed_trace, &self.sim.best_speed_trace);
                                        ui.add_space(4.0);
                                        draw_species_bar(ui, &self.sim.species_counts);
                                        ui.add_space(4.0);
                                        draw_evolution_chart(ui, &self.sim.history);
                                        ui.add_space(4.0);
                                        let m = self.track.def.medals;
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(format!("Br {:.1}s", m.bronze)).monospace().size(10.0).color(BRONZE));
                                            ui.label(egui::RichText::new(format!("Si {:.1}s", m.silver)).monospace().size(10.0).color(SILVER));
                                            ui.label(egui::RichText::new(format!("Au {:.1}s", m.gold)).monospace().size(10.0).color(GOLD));
                                            ui.label(egui::RichText::new(format!("Pt {:.1}s", m.platinum)).monospace().size(10.0).color(PLATINUM));
                                        });
                                    }
                                    ActiveDrawer::TrackStudio => {
                                        ui.label(egui::RichText::new("TRACK STUDIO PRO (144 FPS)").monospace().strong().size(12.5).color(EMERALD));
                                        if self.track.has_self_intersection {
                                            ui.label(egui::RichText::new("SELF-INTERSECTION DETECTED!").strong().color(CRIMSON));
                                        }
                                        // Live circuit metrics strip
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            let len_m = self.track.total_length;
                                            let nodes = self.track.def.control_points.len();
                                            let est_lap = (len_m / 92.0).max(5.0);
                                            f1_stat_chip(ui, "LENGTH", &format!("{:.0}m", len_m), ACCENT);
                                            f1_stat_chip(ui, "NODES", &format!("{}", nodes), EMERALD);
                                            f1_stat_chip(ui, "EST F1", &format!("{:.1}s", est_lap), GOLD);
                                        });
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            if f1_pill_button(ui, "+ Blank", false, ACCENT).clicked() {
                                                self.push_undo();
                                                let blank = new_blank_circuit(&self.custom_track_name);
                                                let v = self.track.version.wrapping_add(1);
                                                self.track = Track::from_def(blank, v);
                                                self.refresh_sdf();
                                                self.sim.reset_evolution(&self.track);
                                                self.need_fit_camera = true;
                                            }
                                            if f1_pill_button(ui, "Smooth", false, GOLD).clicked() { self.auto_smooth_track(); }
                                            if f1_pill_button(ui, "Undo", false, ACCENT).on_hover_text("Undo").clicked() { self.undo_track(); }
                                            if f1_pill_button(ui, "Redo", false, ACCENT).on_hover_text("Redo").clicked() { self.redo_track(); }
                                        });
                                        ui.add_space(6.0);
                                        ui.label("Surface Brush (Click node to paint):");
                                        ui.horizontal_wrapped(|ui| {
                                            for s in SurfaceType::ALL {
                                                if f1_pill_button(ui, s.name(), self.editor_brush_surface == s, surface_color(s)).clicked() {
                                                    self.editor_brush_surface = s;
                                                }
                                            }
                                        });
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.add(egui::TextEdit::singleline(&mut self.custom_track_name).desired_width(155.0));
                                            if f1_pill_button(ui, "Save", true, EMERALD).clicked() {
                                                self.track.def.name = self.custom_track_name.clone();
                                                if save_custom_track(&self.track.def).is_ok() {
                                                    self.reload_all_presets();
                                                    self.set_toast(format!("Saved '{}' to MY TRACKS!", self.custom_track_name));
                                                }
                                            }
                                        });
                                        ui.add_space(6.0);
                                        ui.label(egui::RichText::new("• Drag nodes smoothly at 144 FPS\n• Click any green (+) to insert a corner\n• Scroll over node = change track width\n• Right-Click node = delete • Alt+Click = obstacle").size(10.5).color(Color32::from_rgb(177, 180, 184)));
                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            if f1_pill_button(ui, "RACE AI", true, GOLD).clicked() {
                                                self.rebuild_track_and_sdf();
                                                self.sim.reset_evolution(&self.track);
                                                self.editor_mode = false;
                                                self.active_drawer = ActiveDrawer::None;
                                            }
                                            if f1_pill_button(ui, "TEST DRIVE", true, EMERALD).clicked() {
                                                self.rebuild_track_and_sdf();
                                                self.sim.reset_evolution(&self.track);
                                                self.sim.spawn_player(&self.track);
                                                self.cam_mode = CameraMode::FollowLeader;
                                                self.editor_mode = false;
                                                self.active_drawer = ActiveDrawer::None;
                                                self.set_toast("WASD / Arrows to drive your custom circuit!");
                                            }
                                        });
                                    }
                                    ActiveDrawer::None => {}
                                }
                            });
                        });
                });
        }
    }
}

impl eframe::App for NeuroApexApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let raw_dt = (now - self.last_frame).as_secs_f32();
        if let Some(n) = self.bench_target {
            ctx.request_repaint();
            self.bench_frames += 1;
            if self.bench_frames > 120 {
                self.bench_samples.push(raw_dt * 1000.0);
            }
            if self.bench_samples.len() >= n {
                let mut v = self.bench_samples.clone();
                v.sort_by(f32::total_cmp);
                let mean = v.iter().sum::<f32>() / v.len() as f32;
                println!(
                    "BENCH gpu=\"{}\" images={} moyenne={:.2} ms ({:.0} img/s) p50={:.2} p95={:.2} p99={:.2}",
                    self.gpu_name, v.len(), mean, 1000.0 / mean, v[v.len() / 2], v[v.len() * 95 / 100], v[(v.len() * 99 / 100).min(v.len() - 1)]
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                self.bench_target = None;
            }
        }
        let dt = raw_dt.clamp(0.0001, 0.08);
        self.last_frame = now;
        self.elapsed_time += dt;
        self.fps_smooth = self.fps_smooth * 0.92 + (1.0 / dt) * 0.08;

        self.poll_oracle_ghost();

        let pending_online = {
            let mut st = crate::net::lock(&self.lobby.shared);
            st.pending_race_start.take()
        };
        if let Some((track_def, entries, rules)) = pending_online {
            let pairs: Vec<(String, Brain)> = entries.into_iter().map(|e| (e.team_name, e.brain)).collect();
            self.launch_online_race(track_def, pairs, rules);
        }

        if self.transition_alpha > 0.0 {
            self.transition_alpha = (self.transition_alpha - dt * 4.5).max(0.0);
        }

        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }

        self.audio.set_race_screen(self.screen == AppScreen::Racing);
        match self.screen {
            AppScreen::Menu => self.draw_menu_screen(ctx, dt),
            AppScreen::Campaign => self.draw_campaign_screen(ctx),
            AppScreen::Online => self.draw_online_screen(ctx),
            AppScreen::Settings => self.draw_settings_screen(ctx),
            AppScreen::Racing => self.draw_racing_screen(ctx, dt),
        }

        if self.transition_alpha > 0.01 {
            let a = (self.transition_alpha * self.transition_alpha * 220.0) as u8;
            let screen_rect = ctx.screen_rect();
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("screen_fade")))
                .rect_filled(screen_rect, 0.0, Color32::from_rgba_unmultiplied(13, 11, 7, a));
        }

        capture_screenshot_if_requested(ctx);

        let has_active_toast = self.toast.as_ref().is_some_and(|(_, t0)| t0.elapsed().as_secs_f32() < 3.5);
        let online_active = self.screen == AppScreen::Online
            && crate::net::lock(&self.lobby.shared).role != LobbyRole::Offline;
        let actively_simulating = self.screen == AppScreen::Menu
            || (self.screen == AppScreen::Racing
                && !self.paused
                && !self.editor_mode
                && !(self.sim.cup.active && self.sim.cup.race_finished));

        if actively_simulating || self.transition_alpha > 0.01 {
            match self.fps_cap {
                FpsCap::Cap60 => ctx.request_repaint_after(std::time::Duration::from_micros(16_400)),
                FpsCap::Cap120 => ctx.request_repaint_after(std::time::Duration::from_micros(8_200)),
                FpsCap::VSync | FpsCap::Max => ctx.request_repaint(),
            }
        } else if online_active || has_active_toast {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

/// Capture automatique pour la documentation et les tests visuels :
/// `NEUROAPEX_SHOT=chemin.png` (+ `NEUROAPEX_SHOT_FRAMES=N`, défaut 150) enregistre l'écran
/// après N images puis ferme le jeu. Sans variable, ne fait rien.
fn capture_screenshot_if_requested(ctx: &egui::Context) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static FRAME: AtomicU32 = AtomicU32::new(0);
    static SAVED: AtomicU32 = AtomicU32::new(0);
    let Ok(path) = std::env::var("NEUROAPEX_SHOT") else {
        return;
    };
    let wait: u32 = std::env::var("NEUROAPEX_SHOT_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(150);
    // Documentation : `NEUROAPEX_SEQ=<nombre>,<intervalle en images>` enregistre une série (pour les GIF) ;
    // le chemin doit contenir `{n}`, remplacé par le numéro de l'image.
    let seq: Option<(u32, u32)> = std::env::var("NEUROAPEX_SEQ").ok().and_then(|v| {
        let mut it = v.split(',');
        Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
    });
    let f = FRAME.fetch_add(1, Ordering::Relaxed);
    ctx.request_repaint();
    let (count, every) = seq.unwrap_or((1, 1));
    let saved = SAVED.load(Ordering::Relaxed);
    if f >= wait && (f - wait).is_multiple_of(every) && saved < count && (f - wait) / every == saved {
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
    }
    let shot = ctx.input(|i| {
        i.raw.events.iter().find_map(|e| match e {
            egui::Event::Screenshot { image, .. } => Some(image.clone()),
            _ => None,
        })
    });
    if let Some(img) = shot {
        let [w, h] = img.size;
        let mut buf = Vec::with_capacity(w * h * 4);
        for px in &img.pixels {
            buf.extend_from_slice(&px.to_array());
        }
        let n = SAVED.fetch_add(1, Ordering::Relaxed);
        let target = path.replace("{n}", &format!("{n:03}"));
        if let Some(parent) = std::path::Path::new(&target).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Some(rgba) = image::RgbaImage::from_raw(w as u32, h as u32, buf) {
            let _ = rgba.save(&target);
        }
        if n + 1 >= count {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    } else if f > wait + 600 + count * every {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
