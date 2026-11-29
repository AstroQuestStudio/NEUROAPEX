use std::collections::HashMap;
use std::fs;
use std::path::Path;

use glam::Vec2;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::brain::Brain;
use crate::track::{ControlPoint, MedalTargets, SurfaceType, TrackCategory, TrackDef};

fn cp(x: f32, y: f32, half_width: f32, surface: SurfaceType) -> ControlPoint {
    let elevation = ((x * 0.011).sin() * 8.5 + (y * 0.009).cos() * 6.5).max(0.0);
    ControlPoint {
        pos: Vec2::new(x, y),
        half_width,
        surface,
        elevation,
        level: 0,
    }
}

fn medals(bronze: f32, silver: f32, gold: f32, platinum: f32) -> MedalTargets {
    MedalTargets {
        bronze,
        silver,
        gold,
        platinum,
    }
}

/// Circuits intégrés, dans l'ordre d'affichage : les 36 circuits fictifs « Circuit du jeu N » d'abord (banc
/// d'évaluation gelé), puis les circuits réels (tracé OpenStreetMap), puis les 3 circuits Extreme.
pub fn default_presets() -> Vec<TrackDef> {
    use SurfaceType::*;
    use TrackCategory::*;

    let mut list = crate::circuits_data::game_circuits();
    list.extend(crate::circuits_data::real_circuits());
    list.extend(vec![
        TrackDef {
            name: "Monte-Carlo Ice Rally".to_string(),
            country: "Alps".to_string(),
            category: Extreme,
            description: "Extreme alpine rally stage mixing fast valley Asphalt, loose Gravel switchbacks, and wide glassy Ice drift zones built for huge slip angles.".to_string(),
            difficulty: 4,
            real_length_m: 4820.0,
            real_record_s: 88.5,
            medals: medals(45.0, 34.3, 27.8, 23.7),
            control_points: vec![
                cp(-120.0, -255.0, 29.0, Asphalt),
                cp(20.0, -255.0, 30.0, Asphalt),
                cp(165.0, -255.0, 31.0, Gravel),
                cp(315.0, -195.0, 33.0, Gravel),
                cp(340.0, -45.0, 34.0, Ice),
                cp(275.0, 95.0, 32.0, Ice),
                cp(270.0, 230.0, 32.0, Ice),
                cp(145.0, 280.0, 30.0, Gravel),
                cp(5.0, 200.0, 28.0, Gravel),
                cp(-105.0, 125.0, 29.0, Ice),
                cp(-225.0, 225.0, 33.0, Ice),
                cp(-335.0, 185.0, 33.0, Ice),
                cp(-325.0, 45.0, 30.0, Gravel),
                cp(-270.0, -45.0, 28.0, Gravel),
                cp(-330.0, -155.0, 31.0, Ice),
                cp(-270.0, -255.0, 30.0, Asphalt),
                cp(-195.0, -255.0, 29.0, Asphalt),
            ],
            obstacles: Vec::new(),
        },
        TrackDef {
            name: "Monsoon Typhoon GP".to_string(),
            country: "Pacific".to_string(),
            category: Extreme,
            description: "Technical Pacific storm circuit alternating dry Asphalt braking zones, treacherous standing-water Wet sectors, and high-energy Boost recovery straights.".to_string(),
            difficulty: 4,
            real_length_m: 5120.0,
            real_record_s: 86.2,
            medals: medals(39.5, 30.1, 24.4, 20.8),
            control_points: vec![
                cp(-110.0, -255.0, 29.0, Boost),
                cp(35.0, -255.0, 29.0, Boost),
                cp(175.0, -255.0, 28.0, Asphalt),
                cp(315.0, -195.0, 27.0, Asphalt),
                cp(340.0, -70.0, 28.0, Wet),
                cp(240.0, 35.0, 27.0, Wet),
                cp(310.0, 155.0, 28.0, Wet),
                cp(240.0, 260.0, 29.0, Boost),
                cp(90.0, 265.0, 29.0, Boost),
                cp(-25.0, 185.0, 27.0, Asphalt),
                cp(-135.0, 255.0, 28.0, Wet),
                cp(-275.0, 235.0, 30.0, Wet),
                cp(-340.0, 105.0, 29.0, Wet),
                cp(-265.0, -25.0, 26.0, Asphalt),
                cp(-330.0, -155.0, 28.0, Asphalt),
                cp(-245.0, -255.0, 29.0, Boost),
            ],
            obstacles: Vec::new(),
        },
        TrackDef {
            name: "Hyperion DRS Arena".to_string(),
            country: "Fictional".to_string(),
            category: Extreme,
            description: "Ultra-fast futuristic speedway combining wide banked Asphalt sweepers with blistering high-speed DRS Boost corridors.".to_string(),
            difficulty: 3,
            real_length_m: 5600.0,
            real_record_s: 74.0,
            medals: medals(37.7, 28.7, 23.2, 19.9),
            control_points: vec![
                cp(-120.0, -260.0, 35.0, Boost),
                cp(50.0, -260.0, 36.0, Boost),
                cp(215.0, -260.0, 35.0, Asphalt),
                cp(340.0, -155.0, 36.0, Asphalt),
                cp(345.0, 15.0, 37.0, Boost),
                cp(285.0, 185.0, 35.0, Asphalt),
                cp(145.0, 265.0, 33.0, Asphalt),
                cp(15.0, 165.0, 29.0, Asphalt),
                cp(-115.0, 255.0, 34.0, Boost),
                cp(-275.0, 225.0, 36.0, Boost),
                cp(-345.0, 85.0, 37.0, Asphalt),
                cp(-340.0, -110.0, 36.0, Asphalt),
                cp(-245.0, -260.0, 35.0, Boost),
            ],
            obstacles: Vec::new(),
        },
    ]);
    list
}

/// Persistent Campaign progress tracking best lap times (in seconds) per circuit name.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CampaignSave {
    pub best_laps: HashMap<String, f32>,
    /// 0 : sauvegarde d'avant les vrais circuits (les noms de circuits célèbres désignaient des tracés inventés) ;
    /// 1 : noms migrés vers « Circuit du jeu N ».
    #[serde(default)]
    pub names_version: u32,
}

/// Loads `CampaignSave` from disk, returning `CampaignSave::default()` if missing or invalid.
pub fn load_campaign(path: &Path) -> CampaignSave {
    let mut save: CampaignSave = load_json(path).unwrap_or_default();
    migrate_campaign_names(&mut save);
    save
}

/// Les anciens noms de circuits célèbres (tracés inventés) deviennent « Circuit du jeu N » : les médailles déjà
/// gagnées restent sur le tracé sur lequel elles ont été gagnées, et ne sautent pas sur le vrai circuit du même nom.
pub fn migrate_campaign_names(save: &mut CampaignSave) {
    if save.names_version >= 1 {
        return;
    }
    let old = std::mem::take(&mut save.best_laps);
    for (name, lap) in old {
        let key = crate::circuits_data::game_name_of_legacy(&name).unwrap_or(name);
        let e = save.best_laps.entry(key).or_insert(f32::INFINITY);
        *e = e.min(lap);
    }
    save.names_version = 1;
}

/// Saves `CampaignSave` to a pretty-printed JSON file.
pub fn save_campaign(save: &CampaignSave, path: &Path) -> Result<(), String> {
    save_json(save, path)
}

/// Artefact de cerveau versionné : le cerveau ET le contrat sous lequel il a été entraîné.
/// Deux cerveaux de même taille d'entrée mais de schémas différents ne sont pas compatibles.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BrainArtifact {
    pub format: String,
    pub artifact_version: u32,
    /// Identifiant complet du schéma d'observation (`ObservationSchema::id`).
    pub observation_schema: String,
    pub physics_version: u32,
    pub geometry_version: u32,
    pub vehicle_class: String,
    pub layers: Vec<usize>,
    /// Hash FNV-1a des paramètres (intégrité).
    pub param_hash: String,
    /// Rapport de certification (chronos par piste, oracle, validation).
    #[serde(default)]
    pub report: String,
    pub brain: Brain,
}

pub const ARTIFACT_FORMAT: &str = "neuroapex-brain-artifact";

/// Hash FNV-1a 64 bits des poids, biais et couches (ordre canonique).
pub fn brain_hash(b: &Brain) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for x in b.weights.iter().chain(b.biases.iter()) {
        for byte in x.to_le_bytes() {
            h = (h ^ byte as u64).wrapping_mul(0x100000001b3);
        }
    }
    for l in &b.layers {
        h = (h ^ *l as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

impl BrainArtifact {
    pub fn new(
        brain: &Brain,
        schema: &crate::observe::ObservationSchema,
        class: crate::sim::VehicleClass,
        report: &str,
    ) -> Self {
        Self {
            format: ARTIFACT_FORMAT.into(),
            artifact_version: 1,
            observation_schema: schema.id(),
            physics_version: crate::dynamics::PHYSICS_VERSION,
            geometry_version: crate::track::TRACK_GEOMETRY_VERSION,
            vehicle_class: class.slug().into(),
            layers: brain.layers.clone(),
            param_hash: brain_hash(brain),
            report: report.into(),
            brain: brain.clone(),
        }
    }

    /// Vérifie l'intégrité et la compatibilité avec le moteur courant.
    pub fn check(&self, schema: &crate::observe::ObservationSchema) -> Result<(), String> {
        if self.format != ARTIFACT_FORMAT {
            return Err(format!("format inconnu « {} »", self.format));
        }
        self.brain.validate()?;
        if brain_hash(&self.brain) != self.param_hash {
            return Err("hash des paramètres invalide (fichier modifié ou corrompu)".into());
        }
        if self.observation_schema != schema.id() {
            return Err(format!(
                "schéma d'observation « {} » différent du moteur « {} »",
                self.observation_schema,
                schema.id()
            ));
        }
        if self.physics_version != crate::dynamics::PHYSICS_VERSION {
            return Err(format!(
                "physique v{} différente du moteur v{}",
                self.physics_version,
                crate::dynamics::PHYSICS_VERSION
            ));
        }
        if self.brain.input_size() != schema.input_len() {
            return Err("taille d'entrée incohérente avec le schéma".into());
        }
        Ok(())
    }
}

/// Sauvegarde un champion versionné dans `saves/garage/<nom>.json`. Renvoie le chemin.
pub fn save_brain_artifact(
    name: &str,
    brain: &Brain,
    schema: &crate::observe::ObservationSchema,
    class: crate::sim::VehicleClass,
    report: &str,
) -> Result<String, String> {
    let clean: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    let filename = if clean.trim().is_empty() { "AI_Champion".to_string() } else { clean.trim().replace(' ', "_") };
    let path = std::path::PathBuf::from("saves/garage").join(format!("{filename}.json"));
    save_json(&BrainArtifact::new(brain, schema, class, report), &path)?;
    Ok(path.display().to_string())
}

/// Sauvegarde depuis le jeu (Garage) : artefact versionné au schéma courant.
pub fn save_garage_brain(name: &str, brain: &Brain) -> Result<(), String> {
    let schema = crate::observe::ObservationSchema::default();
    if brain.input_size() != schema.input_len() {
        return Err("ce cerveau n'utilise pas le schéma d'observation courant".into());
    }
    save_brain_artifact(name, brain, &schema, crate::sim::VehicleClass::F1Modern, "").map(|_| ())
}

/// Entrée de garage : artefact compatible, ou fichier refusé avec la raison.
pub struct GarageEntry {
    pub name: String,
    pub artifact: Result<BrainArtifact, String>,
}

/// Liste `saves/garage/*.json` : artefacts compatibles et fichiers refusés (avec raison).
/// Les anciens cerveaux v4 (JSON brut sans schéma) sont refusés : leurs 14 entrées n'ont pas
/// la signification des entrées v2. Aucune conversion approximative n'est faite en silence.
pub fn scan_garage(schema: &crate::observe::ObservationSchema) -> Vec<GarageEntry> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir("saves/garage") else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("AI").replace('_', " ");
        let artifact = match load_json::<BrainArtifact>(&p) {
            Ok(a) => a.check(schema).map(|_| a),
            Err(_) => match load_json::<Brain>(&p) {
                Ok(_) => Err("cerveau v4 sans schéma d'observation : incompatible avec le moteur v2 (ré-entraîner)".into()),
                Err(e) => Err(e),
            },
        };
        out.push(GarageEntry { name, artifact });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Cerveaux compatibles du garage `(nom, Brain)`.
pub fn load_garage_brains() -> Vec<(String, Brain)> {
    let schema = crate::observe::ObservationSchema::default();
    scan_garage(&schema)
        .into_iter()
        .filter_map(|e| e.artifact.ok().map(|a| (e.name, a.brain)))
        .collect()
}

/// Saves a user-created custom circuit into `saves/tracks/<name>.json` for the MY TRACKS tab.
pub fn save_custom_track(def: &TrackDef) -> Result<(), String> {
    let clean: String = def
        .name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    let filename = if clean.trim().is_empty() {
        "My_Circuit".to_string()
    } else {
        clean.trim().replace(' ', "_")
    };
    let mut custom = def.clone();
    custom.category = TrackCategory::Custom;
    let path = std::path::PathBuf::from("saves/tracks").join(format!("{filename}.json"));
    save_track(&custom, &path)
}

/// Loads all user-created circuits from `saves/tracks/*.json`.
pub fn load_custom_tracks() -> Vec<TrackDef> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir("saves/tracks") else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) == Some("json")
            && let Ok(mut def) = load_track(&p) {
                def.category = TrackCategory::Custom;
                out.push(def);
            }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Creates a clean starter blank circuit for Track Studio Pro ("+ New Circuit").
pub fn new_blank_circuit(name: &str) -> TrackDef {
    TrackDef {
        name: name.to_string(),
        country: "Custom".to_string(),
        category: TrackCategory::Custom,
        description: "User-designed custom circuit created in Track Studio Pro.".to_string(),
        difficulty: 3,
        real_length_m: 3800.0,
        real_record_s: 74.0,
        medals: MedalTargets {
            bronze: 34.0,
            silver: 26.0,
            gold: 21.0,
            platinum: 18.0,
        },
        control_points: vec![
            ControlPoint { pos: Vec2::new(-140.0, -110.0), half_width: 28.0, surface: SurfaceType::Asphalt, elevation: 4.0, level: 0 },
            ControlPoint { pos: Vec2::new(140.0, -110.0), half_width: 28.0, surface: SurfaceType::Asphalt, elevation: 4.0, level: 0 },
            ControlPoint { pos: Vec2::new(210.0, 0.0), half_width: 28.0, surface: SurfaceType::Asphalt, elevation: 4.0, level: 0 },
            ControlPoint { pos: Vec2::new(140.0, 120.0), half_width: 28.0, surface: SurfaceType::Asphalt, elevation: 4.0, level: 0 },
            ControlPoint { pos: Vec2::new(-140.0, 120.0), half_width: 28.0, surface: SurfaceType::Asphalt, elevation: 4.0, level: 0 },
            ControlPoint { pos: Vec2::new(-210.0, 0.0), half_width: 28.0, surface: SurfaceType::Asphalt, elevation: 4.0, level: 0 },
        ],
            obstacles: Vec::new(),
    }
}

fn save_json<T: Serialize>(value: &T, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory '{}': {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Failed to serialize JSON for '{}': {e}", path.display()))?;
    // Écriture atomique : fichier temporaire puis renommage.
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("Failed to write file '{}': {e}", tmp.display()))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| format!("Failed to finalize file '{}': {e}", path.display()))
}

/// Taille maximale d'un fichier JSON lu (cerveau, piste, campagne).
const MAX_JSON_BYTES: u64 = 4 * 1024 * 1024;

fn load_json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
    let meta = fs::metadata(path).map_err(|e| format!("Failed to read file '{}': {e}", path.display()))?;
    if meta.len() > MAX_JSON_BYTES {
        return Err(format!("'{}' trop volumineux ({} octets)", path.display(), meta.len()));
    }
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Failed to read file '{}': {e}", path.display()))?;
    serde_json::from_str(&raw)
        .map_err(|e| format!("Failed to parse JSON in '{}': {e}", path.display()))
}

/// Saves a neural network `Brain` to a pretty-printed JSON file.
pub fn save_brain(brain: &Brain, path: &Path) -> Result<(), String> {
    save_json(brain, path)
}

/// Loads a neural network `Brain` from a JSON file.
pub fn load_brain(path: &Path) -> Result<Brain, String> {
    let b: Brain = load_json(path)?;
    b.validate()?;
    Ok(b)
}

/// Saves a `TrackDef` to a pretty-printed JSON file.
pub fn save_track(track: &TrackDef, path: &Path) -> Result<(), String> {
    save_json(track, path)
}

/// Loads a `TrackDef` from a JSON file.
pub fn load_track(path: &Path) -> Result<TrackDef, String> {
    let def: TrackDef = load_json(path)?;
    def.validate()?;
    Ok(def)
}
