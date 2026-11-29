//! Apex Lab CLI — entraînement, benchmark et références, sans fenêtre ni audio ni GPU.
//!
//! ```sh
//! apex_lab oracle     [--class f1] [--track <nom>]          # référence analytique par piste
//! apex_lab throughput [--population 2000] [--ticks 600] [--hz 30] [--class f1]
//! apex_lab train      [--strategy apex|mirrored|mulambda|ga] [--track <nom>|--bank train]
//!                     [--budget 30000000] [--population 64] [--batch 1] [--seed 42]
//!                     [--class f1] [--init oracle] [--save <nom>]
//! apex_lab compare    [--track <nom>] [--budget 8000000] [--seeds 3] [--class f1]
//! apex_lab bank                                                # partition train/val/test
//! apex_lab certify    [--brain <nom garage>] [--set train|val|test|all]
//! apex_lab strategy   [--brain <nom garage>] [--track <nom>]   # IA vs oracle, virage par virage
//! ```
//! Les résultats sont écrits dans `benchmarks/`.

use neuroapex::brain::Brain;
use neuroapex::lab::{self, Frame, Scenario, Strategy, TrainConfig};
use neuroapex::observe::ObservationSchema;
use neuroapex::oracle::{OraclePilot, RacingLine};
use neuroapex::presets::default_presets;
use neuroapex::rng::FastRng;
use neuroapex::sim::VehicleClass;
use neuroapex::track::Track;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Instant;

struct Args(Vec<String>);
impl Args {
    fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().position(|a| a == k).and_then(|i| self.0.get(i + 1)).map(|s| s.as_str())
    }
    fn num<T: std::str::FromStr>(&self, k: &str, d: T) -> T {
        self.get(k).and_then(|v| v.parse().ok()).unwrap_or(d)
    }
    fn has(&self, k: &str) -> bool {
        self.0.iter().any(|a| a == k)
    }
}

fn class_of(s: &str) -> VehicleClass {
    VehicleClass::ALL.into_iter().find(|c| c.slug() == s).unwrap_or(VehicleClass::F1Modern)
}

fn load_tracks() -> Vec<Arc<Track>> {
    default_presets().into_par_iter().map(|d| Arc::new(Track::from_def(d, 0))).collect()
}

fn find_track(tracks: &[Arc<Track>], name: &str) -> Arc<Track> {
    let low = name.to_lowercase();
    tracks
        .iter()
        .find(|t| t.def.name.to_lowercase().contains(&low))
        .cloned()
        .unwrap_or_else(|| {
            eprintln!("piste « {name} » introuvable, « Circuit du jeu 1 » utilisé");
            tracks[0].clone()
        })
}

/// Partition déterministe train / validation / test des pistes officielles par famille
/// (hash du nom), figée : 25 / 7 / 7 sur les 39 pistes.
fn bank_split(tracks: &[Arc<Track>]) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let mut keyed: Vec<(u64, usize)> = tracks
        .iter()
        .enumerate()
        // Banc gelé : les 39 circuits du jeu (fictifs + Extreme), clé = nom d'origine. Les circuits réels, ajoutés
        // ensuite, n'en font pas partie : ils forment un banc séparé.
        .filter(|(_, t)| t.def.category != neuroapex::track::TrackCategory::Official)
        .map(|(i, t)| {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in neuroapex::circuits_data::bank_key(&t.def.name).bytes() {
                h = (h ^ b as u64).wrapping_mul(0x100000001b3);
            }
            (h, i)
        })
        .collect();
    keyed.sort();
    let idx: Vec<usize> = keyed.iter().map(|k| k.1).collect();
    let test = idx[..7].to_vec();
    let val = idx[7..14].to_vec();
    let train = idx[14..].to_vec();
    (train, val, test)
}

/// Ligne du tableau de certification : piste, jeu, temps de l'IA, temps de l'oracle, écart, glisse.
type CertRow<'a> = (String, &'a str, Option<f32>, Option<f32>, f32);

/// Résultat oracle pour une piste.
struct OracleRef {
    name: String,
    line: &'static str,
    pace: f32,
    est: f32,
    first: Option<f32>,
    flying: Option<f32>,
    pilot: Option<OraclePilot>,
}

/// Meilleur oracle sur une piste : lignes V1 (centre) et V2 (courbure min), recherche de
/// l'allure du contrôleur. Le temps retenu est le tour lancé (2e tour).
fn best_oracle(track: &Arc<Track>, class: VehicleClass, schema: &ObservationSchema) -> OracleRef {
    let params = class.params();
    let grip = neuroapex::sim::TireCompound::Medium.grip_and_wear().0;
    let lines = [
        ("v1-center", RacingLine::centerline(track, &params, grip)),
        ("v2-mincurv", RacingLine::min_curvature(track, &params, grip, 7.0, 400)),
    ];
    let mut best: Option<OracleRef> = None;
    for (lname, line) in lines {
        for pace in [1.0f32, 0.98, 0.96, 0.94, 0.92, 0.9, 0.87, 0.84, 0.8, 0.75, 0.7, 0.6] {
            let pilot = OraclePilot::new(line.clone(), pace);
            let sc = Scenario::new(track.clone(), class, 2);
            let r = lab::run_episode(&pilot, &sc, schema, None);
            if r.finished {
                let better = match &best {
                    None => true,
                    Some(b) => r.flying_lap_s.unwrap_or(999.0) < b.flying.unwrap_or(999.0),
                };
                if better {
                    best = Some(OracleRef {
                        name: track.def.name.clone(),
                        line: lname,
                        pace,
                        est: line.est_lap_s,
                        first: r.first_lap_s,
                        flying: r.flying_lap_s,
                        pilot: Some(pilot),
                    });
                }
                break;
            }
        }
    }
    best.unwrap_or(OracleRef {
        name: track.def.name.clone(),
        line: "none",
        pace: 0.0,
        est: 0.0,
        first: None,
        flying: None,
        pilot: None,
    })
}

fn cmd_oracle(a: &Args) {
    let class = class_of(a.get("--class").unwrap_or("f1"));
    let schema = ObservationSchema::default();
    let tracks = load_tracks();
    let sel: Vec<Arc<Track>> = match a.get("--track") {
        Some(n) => vec![find_track(&tracks, n)],
        None => tracks.clone(),
    };
    let t0 = Instant::now();
    let refs: Vec<OracleRef> = sel.par_iter().map(|t| best_oracle(t, class, &schema)).collect();
    println!("{:<34} {:>10} {:>5} {:>7} {:>7} {:>7}", "piste", "ligne", "allure", "profil", "tour1", "lancé");
    let mut json = format!("{{\n  \"class\": \"{}\",\n  \"tracks\": [\n", class.slug());
    let mut ok = 0;
    for (k, r) in refs.iter().enumerate() {
        if r.flying.is_some() {
            ok += 1;
        }
        let name: String = r.name.chars().take(34).collect();
        println!(
            "{:<34} {:>10} {:>5.2} {:>7.2} {:>7} {:>7}",
            name,
            r.line,
            r.pace,
            r.est,
            r.first.map_or("DNF".into(), |v| format!("{v:.2}")),
            r.flying.map_or("DNF".into(), |v| format!("{v:.3}"))
        );
        let _ = writeln!(
            json,
            "    {{\"name\": {:?}, \"line\": {:?}, \"pace\": {:.2}, \"profile_s\": {:.3}, \"first_lap_s\": {}, \"flying_lap_s\": {}}}{}",
            r.name,
            r.line,
            r.pace,
            r.est,
            r.first.map_or("null".into(), |v| format!("{v:.3}")),
            r.flying.map_or("null".into(), |v| format!("{v:.4}")),
            if k + 1 < refs.len() { "," } else { "" }
        );
    }
    json.push_str("  ]\n}\n");
    println!("\noracle : {ok}/{} pistes bouclées en {:.1} s", refs.len(), t0.elapsed().as_secs_f32());
    let _ = std::fs::create_dir_all("benchmarks");
    let path = format!("benchmarks/oracle_{}.json", class.slug());
    if let Err(e) = std::fs::write(&path, json) {
        eprintln!("écriture {path} : {e}");
    }
}

fn cmd_throughput(a: &Args) {
    let class = class_of(a.get("--class").unwrap_or("f1"));
    let pop: usize = a.num("--population", 2000);
    let ticks: u32 = a.num("--ticks", 600);
    let hz: u32 = a.num("--hz", 30);
    let schema = ObservationSchema::default();
    let tracks = load_tracks();
    let track = find_track(&tracks, a.get("--track").unwrap_or("Circuit du jeu 1"));
    let mut rng = FastRng::new(1);
    let brains: Vec<Brain> = (0..pop).map(|_| lab::fresh_brain(&schema, &mut rng)).collect();
    // Politique imitée de l'oracle si possible : des voitures qui roulent vraiment.
    let mut sc = Scenario::new(track.clone(), class, 1);
    sc.control_hz = hz;
    sc.max_ticks = ticks;
    let oracle = best_oracle(&track, class, &schema);
    let t0 = Instant::now();
    let total: u64 = if let Some(p) = &oracle.pilot {
        (0..pop).into_par_iter().map(|_| lab::run_episode(p, &sc, &schema, None).ticks as u64).sum()
    } else {
        brains.par_iter().map(|b| lab::run_episode(b, &sc, &schema, None).ticks as u64).sum()
    };
    let oracle_s = t0.elapsed().as_secs_f64();
    let t1 = Instant::now();
    let total_nn: u64 = brains.par_iter().map(|b| lab::run_episode(b, &sc, &schema, None).ticks as u64).sum();
    let nn_s = t1.elapsed().as_secs_f64();
    let threads = rayon::current_num_threads();
    println!(
        "piste {} | classe {} | pop {pop} | {hz} Hz | threads {threads}",
        track.def.name,
        class.slug()
    );
    println!(
        "oracle (voitures vivantes)  : {total} car-ticks en {oracle_s:.2} s → {:.0} car-ticks/s, RTF/voiture {:.0}×",
        total as f64 / oracle_s,
        total as f64 / oracle_s / 60.0 / pop as f64
    );
    println!(
        "cerveaux aléatoires (réseau) : {total_nn} car-ticks en {nn_s:.2} s → {:.0} car-ticks/s",
        total_nn as f64 / nn_s
    );
    let _ = std::fs::create_dir_all("benchmarks");
    let json = format!(
        "{{\"track\": {:?}, \"class\": \"{}\", \"population\": {pop}, \"control_hz\": {hz}, \"physics_hz\": 60, \"threads\": {threads}, \"oracle_car_ticks\": {total}, \"oracle_seconds\": {oracle_s:.3}, \"oracle_car_ticks_per_s\": {:.0}, \"nn_car_ticks\": {total_nn}, \"nn_seconds\": {nn_s:.3}, \"nn_car_ticks_per_s\": {:.0}}}\n",
        track.def.name,
        class.slug(),
        total as f64 / oracle_s,
        total_nn as f64 / nn_s
    );
    let _ = std::fs::write(format!("benchmarks/throughput_{}_{}hz.json", class.slug(), hz), json);
}

fn main() {
    let a = Args(std::env::args().collect());
    match a.0.get(1).map(|s| s.as_str()) {
        Some("oracle") => cmd_oracle(&a),
        Some("throughput") => cmd_throughput(&a),
        Some("train") => cmd_train(&a),
        Some("compare") => cmd_compare(&a),
        Some("bank") => cmd_bank(),
        Some("strategy") => cmd_strategy(&a),
        Some("certify") => cmd_certify(&a),
        _ => eprintln!("usage : apex_lab oracle|throughput|train|compare|bank (voir l'en-tête du fichier)"),
    }
}

fn cmd_bank() {
    let tracks = load_tracks();
    let (tr, va, te) = bank_split(&tracks);
    for (name, set) in [("train", &tr), ("validation", &va), ("test (gelé)", &te)] {
        println!("{name} ({}) :", set.len());
        for &i in set.iter() {
            println!("  - {}", tracks[i].def.name);
        }
    }
}

/// Imitation de l'oracle : jeu de données (observations, actions) sur les pistes données,
/// puis SGD sur un cerveau neuf. Le coût (ticks) est renvoyé pour être compté dans le budget.
fn imitate_oracle(
    tracks: &[Arc<Track>],
    class: VehicleClass,
    schema: &ObservationSchema,
    seed: u64,
) -> (Brain, u64, usize) {
    use neuroapex::lab::{Policy, PolicyCtx};
    struct Recorder<'a> {
        inner: &'a OraclePilot,
        data: std::sync::Mutex<Vec<(Vec<f32>, f32, f32)>>,
    }
    impl Policy for Recorder<'_> {
        fn act(&self, obs: &[f32], ctx: &PolicyCtx) -> (f32, f32, f32) {
            let out = self.inner.act(obs, ctx);
            self.data.lock().unwrap().push((obs.to_vec(), out.0, out.1));
            out
        }
    }
    let mut data = Vec::new();
    let mut ticks = 0u64;
    for t in tracks {
        let o = best_oracle(t, class, schema);
        let Some(pilot) = o.pilot else { continue };
        // Démonstrations nominales + départs décalés (récupération).
        for off in [0.0f32, 0.45, -0.45] {
            let rec = Recorder { inner: &pilot, data: std::sync::Mutex::new(Vec::new()) };
            let mut sc = Scenario::new(t.clone(), class, 2);
            sc.start_offset = off;
            let r = lab::run_episode(&rec, &sc, schema, None);
            ticks += r.ticks as u64;
            data.extend(rec.data.into_inner().unwrap());
        }
    }
    let mut rng = FastRng::new(seed ^ 0x1717);
    let mut brain = lab::fresh_brain(schema, &mut rng);
    // Mélange déterministe.
    for i in (1..data.len()).rev() {
        let j = rng.next_usize(i + 1);
        data.swap(i, j);
    }
    brain.train_imitation_sgd(&data, 30, 0.02);
    (brain, ticks, data.len())
}

fn cmd_train(a: &Args) {
    let class = class_of(a.get("--class").unwrap_or("f1"));
    let strategy = Strategy::parse(a.get("--strategy").unwrap_or("mirrored")).unwrap_or(Strategy::Mirrored);
    let seed: u64 = a.num("--seed", 42);
    let budget: u64 = a.num("--budget", 30_000_000);
    let population: usize = a.num("--population", 64);
    let schema = ObservationSchema::default();
    let tracks = load_tracks();
    let (train_idx, val_idx, _test) = bank_split(&tracks);
    let (bank_tracks, val_tracks): (Vec<Arc<Track>>, Vec<Arc<Track>>) = if a.has("--bank") {
        (
            train_idx.iter().map(|&i| tracks[i].clone()).collect(),
            val_idx.iter().map(|&i| tracks[i].clone()).collect(),
        )
    } else {
        let t = find_track(&tracks, a.get("--track").unwrap_or("Circuit du jeu 1"));
        (vec![t.clone()], vec![t])
    };
    let batch: usize = a.num("--batch", if a.has("--bank") { 3 } else { 1 });
    println!(
        "entraînement {} | classe {} | {} piste(s) | pop {population} | budget {budget} car-ticks | seed {seed}",
        strategy.name(),
        class.slug(),
        bank_tracks.len()
    );

    // Références oracle (normalisation des temps) et initialisation éventuelle.
    let t0 = Instant::now();
    let oracles: Vec<OracleRef> = bank_tracks.par_iter().map(|t| best_oracle(t, class, &schema)).collect();
    let refs: Vec<f32> = oracles.iter().map(|o| o.flying.unwrap_or(0.0)).collect();
    println!("références oracle calculées en {:.1} s", t0.elapsed().as_secs_f32());
    let mut spent = 0u64;
    let init = if a.get("--init") == Some("oracle") {
        let (b, ticks, n) = imitate_oracle(&bank_tracks, class, &schema, seed);
        spent += ticks;
        println!("imitation oracle : {n} échantillons, {ticks} car-ticks comptés dans le budget");
        Some(b)
    } else {
        None
    };
    let bank: Vec<Scenario> = bank_tracks.iter().map(|t| Scenario::new(t.clone(), class, 2)).collect();
    let cfg = TrainConfig {
        strategy,
        population,
        seed,
        budget_ticks: budget.saturating_sub(spent),
        batch,
        sigma: a.num("--sigma", if strategy == Strategy::Mirrored { 0.04 } else { 0.08 }),
        lr: a.num("--lr", 0.02),
        init,
    };
    let start = Instant::now();
    let out = lab::train(&cfg, &bank, &refs, &schema, |g| {
        if g.generation % 5 == 0 || g.generation <= 2 {
            println!(
                "gen {:>4} | {:>11} ticks | bouclés {}/{} | temps norm {:.4} | prog {:.3} | σ {:.3} | {:.0} s",
                g.generation,
                g.ticks + spent,
                g.best_completed,
                g.panel_size,
                g.best_norm_time / g.best_completed.max(1) as f64,
                g.best_progress,
                g.sigma,
                start.elapsed().as_secs_f32()
            );
        }
    });
    let wall = start.elapsed().as_secs_f64();
    println!(
        "terminé : {} car-ticks en {wall:.1} s ({:.0} car-ticks/s)",
        out.ticks + spent,
        out.ticks as f64 / wall
    );

    // Certification du champion : panel complet entraînement + validation (tour lancé).
    let report = certify(&out.champion, &bank_tracks, &val_tracks, &oracles, class, &schema);
    println!("{report}");
    let name = a.get("--save").map(|s| s.to_string()).unwrap_or_else(|| {
        format!(
            "apex_{}_{}_{}",
            class.slug(),
            strategy.name(),
            if a.has("--bank") { "generalist".to_string() } else { bank_tracks[0].def.name.split_whitespace().last().unwrap_or("track").to_lowercase() }
        )
    });
    match neuroapex::presets::save_brain_artifact(&name, &out.champion, &schema, class, &report) {
        Ok(p) => println!("champion sauvegardé : {p}"),
        Err(e) => eprintln!("sauvegarde impossible : {e}"),
    }
}

/// Évalue un champion sur des pistes (tour lancé) et compare à l'oracle.
fn certify(
    brain: &Brain,
    train: &[Arc<Track>],
    val: &[Arc<Track>],
    oracles: &[OracleRef],
    class: VehicleClass,
    schema: &ObservationSchema,
) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "{:<34} {:>6} {:>8} {:>8} {:>8} {:>6}", "piste", "set", "IA", "oracle", "écart", "glisse");
    let ref_map: HashMap<String, f32> = oracles.iter().filter_map(|o| o.flying.map(|f| (o.name.clone(), f))).collect();
    let mut rows: Vec<CertRow> = Vec::new();
    let all: Vec<(&Arc<Track>, &str)> = train
        .iter()
        .map(|t| (t, "train"))
        .chain(val.iter().filter(|v| !train.iter().any(|t| Arc::ptr_eq(t, v))).map(|t| (t, "val")))
        .collect();
    let results: Vec<_> = all
        .par_iter()
        .map(|(t, set)| {
            let sc = Scenario::new((*t).clone(), class, 2);
            let r = lab::run_episode(brain, &sc, schema, None);
            let oref = ref_map.get(&t.def.name).copied().or_else(|| best_oracle(t, class, schema).flying);
            (t.def.name.clone(), *set, r.flying_lap_s, oref, r.slide_frac)
        })
        .collect();
    rows.extend(results);
    let mut done = [0usize; 2];
    let mut total = [0usize; 2];
    for (name, set, ia, or, slide) in &rows {
        let k = if *set == "train" { 0 } else { 1 };
        total[k] += 1;
        if ia.is_some() {
            done[k] += 1;
        }
        let gap = match (ia, or) {
            (Some(x), Some(y)) => format!("{:+.2}%", (x / y - 1.0) * 100.0),
            _ => "-".into(),
        };
        let n: String = name.chars().take(34).collect();
        let _ = writeln!(
            s,
            "{:<34} {:>6} {:>8} {:>8} {:>8} {:>5.0}%",
            n,
            set,
            ia.map_or("DNF".into(), |v| format!("{v:.3}")),
            or.map_or("-".into(), |v| format!("{v:.3}")),
            gap,
            slide * 100.0
        );
    }
    let _ = writeln!(s, "tours lancés réussis : train {}/{} · validation {}/{}", done[0], total[0], done[1], total[1]);
    s
}

/// E01/E02 : stratégies comparées à budget égal (car-ticks), graines appariées.
fn cmd_compare(a: &Args) {
    let class = class_of(a.get("--class").unwrap_or("f1"));
    let budget: u64 = a.num("--budget", 8_000_000);
    let seeds: u64 = a.num("--seeds", 3);
    let population: usize = a.num("--population", 64);
    let schema = ObservationSchema::default();
    let tracks = load_tracks();
    let track = find_track(&tracks, a.get("--track").unwrap_or("Circuit du jeu 1"));
    let oracle = best_oracle(&track, class, &schema);
    let refs = vec![oracle.flying.unwrap_or(0.0)];
    let bank = vec![Scenario::new(track.clone(), class, 2)];
    println!(
        "comparaison sur {} | classe {} | budget {budget} | {seeds} graines | oracle {:?}",
        track.def.name,
        class.slug(),
        oracle.flying
    );
    let mut json = String::from("{\n  \"runs\": [\n");
    let mut lines = Vec::new();
    for strat in [Strategy::Ga, Strategy::MuLambda, Strategy::Mirrored] {
        for s in 0..seeds {
            let cfg = TrainConfig {
                strategy: strat,
                population,
                seed: 1000 + s,
                budget_ticks: budget,
                batch: 1,
                sigma: if strat == Strategy::Mirrored { 0.04 } else { 0.08 },
                lr: 0.02,
                init: None,
            };
            let t0 = Instant::now();
            let out = lab::train(&cfg, &bank, &refs, &schema, |_| {});
            let r = lab::run_episode(&out.champion, &bank[0], &schema, None);
            let line = format!(
                "{:<9} seed {:>4} | 1er tour à {:>11} ticks | tour lancé {:>8} | {:.0} s",
                strat.name(),
                cfg.seed,
                out.ticks_to_first_lap.map_or("jamais".into(), |v| v.to_string()),
                r.flying_lap_s.map_or("DNF".into(), |v| format!("{v:.3}")),
                t0.elapsed().as_secs_f32()
            );
            println!("{line}");
            lines.push(format!(
                "    {{\"strategy\": \"{}\", \"seed\": {}, \"budget\": {budget}, \"ticks_to_first_lap\": {}, \"flying_lap_s\": {}, \"first_lap_s\": {}}}",
                strat.name(),
                cfg.seed,
                out.ticks_to_first_lap.map_or("null".into(), |v| v.to_string()),
                r.flying_lap_s.map_or("null".into(), |v| format!("{v:.4}")),
                r.first_lap_s.map_or("null".into(), |v| format!("{v:.4}"))
            ));
        }
    }
    json.push_str(&lines.join(",\n"));
    let _ = write!(
        json,
        "\n  ],\n  \"track\": {:?},\n  \"class\": \"{}\",\n  \"population\": {population},\n  \"oracle_flying_s\": {}\n}}\n",
        track.def.name,
        class.slug(),
        oracle.flying.map_or("null".into(), |v| format!("{v:.4}"))
    );
    let _ = std::fs::create_dir_all("benchmarks");
    let _ = std::fs::write(format!("benchmarks/compare_{}_{}.json", class.slug(), track.def.name.split_whitespace().last().unwrap_or("t").to_lowercase()), json);
}

/// Analyse d'un passage de virage sur le tour lancé.
#[derive(Default, Clone, Copy)]
struct CornerPass {
    min_speed: f32,
    /// Écart latéral au point de vitesse minimale, positif = côté intérieur (u).
    apex_inside: f32,
    /// Distance entre le début du freinage et le point de vitesse minimale (u), 0 = pas de frein.
    brake_dist: f32,
    /// Distance entre le point de vitesse minimale et l'apex géométrique (u, > 0 = corde retardée).
    apex_shift: f32,
    exit_speed: f32,
    max_slide: f32,
}

fn analyse_corner(track: &Track, frames: &[Frame], i0: usize, ia: usize, i1: usize) -> Option<CornerPass> {
    let m = track.samples.len();
    let spacing = track.total_length / m as f32;
    let idx_of = |f: &Frame| (((f.progress - 1.0).rem_euclid(1.0)) * m as f32) as usize % m;
    let lap2: Vec<&Frame> = frames.iter().filter(|f| f.progress >= 1.0 && f.progress < 2.0).collect();
    if lap2.is_empty() {
        return None;
    }
    let in_span = |i: usize| if i0 <= i1 { i >= i0 && i <= i1 } else { i >= i0 || i <= i1 };
    let span: Vec<usize> = (0..lap2.len()).filter(|&k| in_span(idx_of(lap2[k]))).collect();
    let &kmin = span.iter().min_by(|&&a, &&b| lap2[a].speed.total_cmp(&lap2[b].speed))?;
    let fmin = lap2[kmin];
    let imin = idx_of(fmin);
    let s = track.samples[imin];
    let normal = glam::Vec2::new(-s.tangent.y, s.tangent.x);
    let inside = track.samples[ia].curvature.signum();
    let apex_inside = (fmin.pos - s.pos).dot(normal) * inside;
    // Début du freinage : on remonte tant que la commande est négative.
    let mut kb = kmin;
    while kb > 0 && lap2[kb - 1].throttle < -0.05 {
        kb -= 1;
    }
    let brake_dist = if kb < kmin || lap2[kmin].throttle < -0.05 {
        let ib = idx_of(lap2[kb]);
        ((imin + m - ib) % m) as f32 * spacing
    } else {
        0.0
    };
    let d_apex = ((imin + m - ia) % m) as i64;
    let d_apex = if d_apex > (m / 2) as i64 { d_apex - m as i64 } else { d_apex };
    let exit_i = (i1 + (30.0 / spacing) as usize) % m;
    let exit_speed = lap2
        .iter()
        .min_by_key(|f| (idx_of(f) as i64 - exit_i as i64).abs())
        .map(|f| f.speed)
        .unwrap_or(0.0);
    let max_slide = span.iter().map(|&k| lap2[k].slide.abs()).fold(0.0, f32::max);
    Some(CornerPass {
        min_speed: fmin.speed,
        apex_inside,
        brake_dist,
        apex_shift: d_apex as f32 * spacing,
        exit_speed,
        max_slide,
    })
}

/// Virages : zones où |courbure| dépasse un seuil, fusionnées ; apex = courbure maximale.
fn find_corners(track: &Track) -> Vec<(usize, usize, usize)> {
    let m = track.samples.len();
    // Virage = rayon < 250 u (les tracés intégrés sont lisses : rayon min ≈ 90 u à Monza).
    let thr = 1.0 / 250.0;
    let hot: Vec<bool> = track.samples.iter().map(|s| s.curvature.abs() > thr).collect();
    let start = (0..m).find(|&i| !hot[i]).unwrap_or(0);
    let mut out = Vec::new();
    let mut k = 0;
    while k < m {
        let i = (start + k) % m;
        if hot[i] {
            let i0 = i;
            let mut j = k;
            while j < m && hot[(start + j) % m] {
                j += 1;
            }
            let i1 = (start + j - 1) % m;
            let mut ia = i0;
            let mut best = 0.0f32;
            for q in k..j {
                let ii = (start + q) % m;
                if track.samples[ii].curvature.abs() > best {
                    best = track.samples[ii].curvature.abs();
                    ia = ii;
                }
            }
            if (j - k) as f32 * track.total_length / m as f32 > 8.0 {
                out.push((i0, ia, i1));
            }
            k = j;
        } else {
            k += 1;
        }
    }
    out
}

/// Stratégies : champion IA contre oracle, virage par virage, sur le tour lancé.
fn cmd_strategy(a: &Args) {
    let class = class_of(a.get("--class").unwrap_or("f1"));
    let schema = ObservationSchema::default();
    let tracks = load_tracks();
    let track = find_track(&tracks, a.get("--track").unwrap_or("Circuit du jeu 1"));
    let want = a.get("--brain").unwrap_or("apex_f1_mirrored_monza").to_lowercase().replace('_', " ");
    let garage = neuroapex::presets::scan_garage(&schema);
    let Some(entry) = garage.iter().find(|e| e.name.to_lowercase().contains(&want)) else {
        eprintln!("cerveau « {want} » introuvable dans saves/garage");
        return;
    };
    let brain = match &entry.artifact {
        Ok(a) => a.brain.clone(),
        Err(e) => {
            eprintln!("{} refusé : {e}", entry.name);
            return;
        }
    };
    let sc = Scenario::new(track.clone(), class, 2);
    let mut f_ai = Vec::new();
    let r_ai = lab::run_episode(&brain, &sc, &schema, Some((&mut f_ai, 1)));
    let oracle = best_oracle(&track, class, &schema);
    let Some(pilot) = oracle.pilot.as_ref() else {
        eprintln!("oracle indisponible sur cette piste");
        return;
    };
    let mut f_or = Vec::new();
    let r_or = lab::run_episode(pilot, &sc, &schema, Some((&mut f_or, 1)));
    println!(
        "{} | {} | IA tour lancé {:?} | oracle {:?} | glisse IA {:.0}% / oracle {:.0}%",
        track.def.name,
        entry.name,
        r_ai.flying_lap_s,
        r_or.flying_lap_s,
        r_ai.slide_frac * 100.0,
        r_or.slide_frac * 100.0
    );
    if r_ai.flying_lap_s.is_none() {
        println!("le champion ne boucle pas de tour lancé ici : analyse impossible");
        return;
    }
    let corners = find_corners(&track);
    let mut csv = String::from(
        "corner,radius_u,ai_min_speed,oracle_min_speed,ai_brake_u,oracle_brake_u,ai_apex_inside_u,oracle_apex_inside_u,ai_apex_shift_u,oracle_apex_shift_u,ai_exit_speed,oracle_exit_speed,ai_max_slide,oracle_max_slide\n",
    );
    println!(
        "{:>3} {:>6} | {:>13} | {:>13} | {:>13} | {:>13} | {:>13} | {:>9}",
        "#", "rayon", "v min IA/or", "frein IA/or", "corde IA/or", "décal. IA/or", "sortie IA/or", "glisse IA"
    );
    let mut insights: Vec<String> = Vec::new();
    for (n, &(i0, ia, i1)) in corners.iter().enumerate() {
        let (Some(x), Some(y)) = (analyse_corner(&track, &f_ai, i0, ia, i1), analyse_corner(&track, &f_or, i0, ia, i1)) else {
            continue;
        };
        let radius = 1.0 / track.samples[ia].curvature.abs().max(1e-4);
        println!(
            "{:>3} {:>6.0} | {:>6.1}/{:<6.1} | {:>6.0}/{:<6.0} | {:>+6.1}/{:<+6.1} | {:>+6.0}/{:<+6.0} | {:>6.1}/{:<6.1} | {:>9.1}",
            n + 1,
            radius,
            x.min_speed,
            y.min_speed,
            x.brake_dist,
            y.brake_dist,
            x.apex_inside,
            y.apex_inside,
            x.apex_shift,
            y.apex_shift,
            x.exit_speed,
            y.exit_speed,
            x.max_slide
        );
        let _ = writeln!(
            csv,
            "{},{:.1},{:.2},{:.2},{:.1},{:.1},{:.2},{:.2},{:.1},{:.1},{:.2},{:.2},{:.2},{:.2}",
            n + 1,
            radius,
            x.min_speed,
            y.min_speed,
            x.brake_dist,
            y.brake_dist,
            x.apex_inside,
            y.apex_inside,
            x.apex_shift,
            y.apex_shift,
            x.exit_speed,
            y.exit_speed,
            x.max_slide,
            y.max_slide
        );
        if x.min_speed > y.min_speed * 1.05 {
            insights.push(format!(
                "virage {} (r≈{radius:.0}) : l'IA y passe {:.0}% plus vite ({:.1} contre {:.1} u/s), corde {:+.1} u, décalage {:+.0} u",
                n + 1,
                (x.min_speed / y.min_speed - 1.0) * 100.0,
                x.min_speed,
                y.min_speed,
                x.apex_inside,
                x.apex_shift
            ));
        }
        if x.brake_dist > 0.0 && y.brake_dist > 0.0 && x.brake_dist < y.brake_dist * 0.7 {
            insights.push(format!(
                "virage {} : freinage {:.0}% plus court que l'oracle ({:.0} u contre {:.0} u), freinage tardif et appuyé",
                n + 1,
                (1.0 - x.brake_dist / y.brake_dist) * 100.0,
                x.brake_dist,
                y.brake_dist
            ));
        }
        if x.brake_dist == 0.0 && y.brake_dist > 0.0 {
            insights.push(format!("virage {} : l'IA ne freine pas (lever de pied seul) là où l'oracle freine", n + 1));
        }
    }
    println!("\nstratégies observées :");
    for i in &insights {
        println!("  - {i}");
    }
    let _ = std::fs::create_dir_all("benchmarks");
    let slug = track.def.name.split_whitespace().last().unwrap_or("t").to_lowercase();
    let _ = std::fs::write(format!("benchmarks/strategy_{}_{}.csv", class.slug(), slug), csv);
}


/// Certification d'un champion du garage sur un jeu de pistes (train | val | test | all).
/// Le jeu TEST est gelé : à n'exécuter qu'une fois le pipeline choisi sur validation.
fn cmd_certify(a: &Args) {
    let class = class_of(a.get("--class").unwrap_or("f1"));
    let schema = ObservationSchema::default();
    let tracks = load_tracks();
    let (tr, va, te) = bank_split(&tracks);
    let set_name = a.get("--set").unwrap_or("val");
    let idx: Vec<usize> = match set_name {
        "train" => tr,
        "test" => te,
        "all" => (0..tracks.len()).collect(),
        _ => va,
    };
    let want = a.get("--brain").unwrap_or("apex_f1_generalist").to_lowercase().replace('_', " ");
    let garage = neuroapex::presets::scan_garage(&schema);
    let Some(entry) = garage.iter().find(|e| e.name.to_lowercase().contains(&want)) else {
        eprintln!("cerveau « {want} » introuvable dans saves/garage");
        return;
    };
    let brain = match &entry.artifact {
        Ok(a) => a.brain.clone(),
        Err(e) => {
            eprintln!("{} refusé : {e}", entry.name);
            return;
        }
    };
    println!("certification de « {} » sur le jeu {set_name} ({} pistes), classe {}", entry.name, idx.len(), class.slug());
    println!("{:<34} {:>8} {:>8} {:>8} {:>9} {:>9} {:>6}", "piste", "IA", "oracle", "profil", "vs oracle", "vs profil", "glisse");
    let rows: Vec<_> = idx
        .par_iter()
        .map(|&i| {
            let t = &tracks[i];
            let sc = Scenario::new(t.clone(), class, 2);
            let r = lab::run_episode(&brain, &sc, &schema, None);
            let o = best_oracle(t, class, &schema);
            (t.def.name.clone(), r, o.flying, o.est)
        })
        .collect();
    let mut json = format!(
        "{{\n  \"brain\": {:?},\n  \"set\": {:?},\n  \"class\": \"{}\",\n  \"tracks\": [\n",
        entry.name,
        set_name,
        class.slug()
    );
    let mut done = 0;
    let mut ratios = Vec::new();
    for (k, (name, r, oracle, est)) in rows.iter().enumerate() {
        if r.flying_lap_s.is_some() {
            done += 1;
        }
        let vs = |x: Option<f32>, y: f32| match x {
            Some(v) if y > 0.0 => format!("{:+.1}%", (v / y - 1.0) * 100.0),
            _ => "-".into(),
        };
        if let Some(v) = r.flying_lap_s
            && *est > 0.0 {
                ratios.push(v / est);
            }
        let n: String = name.chars().take(34).collect();
        println!(
            "{:<34} {:>8} {:>8} {:>8.2} {:>9} {:>9} {:>5.0}%",
            n,
            r.flying_lap_s.map_or("DNF".into(), |v| format!("{v:.3}")),
            oracle.map_or("-".into(), |v| format!("{v:.3}")),
            est,
            vs(r.flying_lap_s, oracle.unwrap_or(0.0)),
            vs(r.flying_lap_s, *est),
            r.slide_frac * 100.0
        );
        let _ = writeln!(
            json,
            "    {{\"name\": {:?}, \"flying_lap_s\": {}, \"oracle_flying_s\": {}, \"oracle_profile_s\": {:.3}, \"slide_frac\": {:.3}, \"crashed\": {}}}{}",
            name,
            r.flying_lap_s.map_or("null".into(), |v| format!("{v:.4}")),
            oracle.map_or("null".into(), |v| format!("{v:.4}")),
            est,
            r.slide_frac,
            r.crashed,
            if k + 1 < rows.len() { "," } else { "" }
        );
    }
    ratios.sort_by(f32::total_cmp);
    let med = ratios.get(ratios.len() / 2).copied().unwrap_or(0.0);
    println!(
        "tours lancés réussis : {done}/{} · médiane temps IA / profil oracle : {:.3}",
        rows.len(),
        med
    );
    let _ = write!(json, "  ],\n  \"completed\": {done},\n  \"median_ratio_vs_profile\": {med:.4}\n}}\n");
    let _ = std::fs::create_dir_all("benchmarks");
    let slug = entry.name.replace(' ', "_");
    let _ = std::fs::write(format!("benchmarks/certify_{slug}_{set_name}.json"), json);
}

#[cfg(test)]
mod tests {
    #[test]
    fn corners_found_on_monza() {
        let t = neuroapex::track::Track::from_def(neuroapex::presets::default_presets().remove(0), 0);
        let c = super::find_corners(&t);
        let maxk = t.samples.iter().map(|s| s.curvature.abs()).fold(0.0f32, f32::max);
        assert!(!c.is_empty(), "aucun virage, courbure max {maxk}");
    }
}
