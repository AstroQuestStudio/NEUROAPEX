//! Protocole 10 graines : compare les stratégies d'évolution DANS le jeu avec des statistiques honnêtes.
//! `cargo run --release --example strategy_protocol -- [pop] [générations] [graines] [piste]`
//!
//! Pour chaque stratégie : meilleur tour final de chaque graine (un non-finisseur compte comme le pire),
//! médiane, intervalle de confiance bootstrap à 95 % de la médiane, puis test de Mann-Whitney entre paires
//! (approximation normale, bilatéral). Le résultat est écrit dans `benchmarks/protocol_<piste>.json`.
use neuroapex::presets::default_presets;
use neuroapex::sim::{EvoStrategy, PlayerInput, SimConfig, Simulation};
use neuroapex::track::Track;
use std::time::Instant;

/// Seuils de temps au tour (s) dont on mesure la vitesse d'atteinte, en générations.
const THRESHOLDS: [f32; 3] = [23.5, 23.0, 22.6];

fn median(v: &[f32]) -> f32 {
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    let n = s.len();
    if n % 2 == 1 { s[n / 2] } else { 0.5 * (s[n / 2 - 1] + s[n / 2]) }
}

/// Intervalle bootstrap à 95 % de la médiane (graine fixe : reproductible).
fn bootstrap_ci(v: &[f32]) -> (f32, f32) {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut meds: Vec<f32> = (0..4000)
        .map(|_| {
            let r: Vec<f32> = (0..v.len()).map(|_| v[(next() % v.len() as u64) as usize]).collect();
            median(&r)
        })
        .collect();
    meds.sort_by(f32::total_cmp);
    (meds[(meds.len() as f32 * 0.025) as usize], meds[(meds.len() as f32 * 0.975) as usize])
}

/// Test de Mann-Whitney U (approximation normale, correction des égalités ignorée) : p bilatéral.
fn mann_whitney_p(a: &[f32], b: &[f32]) -> f32 {
    let mut u = 0.0f32;
    for &x in a {
        for &y in b {
            u += if x < y { 1.0 } else if x == y { 0.5 } else { 0.0 };
        }
    }
    let (n1, n2) = (a.len() as f32, b.len() as f32);
    let mu = n1 * n2 / 2.0;
    let sigma = (n1 * n2 * (n1 + n2 + 1.0) / 12.0).sqrt();
    let z = ((u - mu).abs() - 0.5).max(0.0) / sigma;
    // 2 * (1 - Phi(z)) avec Phi via erf (Abramowitz-Stegun 7.1.26).
    let t = 1.0 / (1.0 + 0.327_591_1 * z / std::f32::consts::SQRT_2);
    let poly = t * (0.254_829_6 + t * (-0.284_496_74 + t * (1.421_413_7 + t * (-1.453_152_1 + t * 1.061_405_4))));
    let erfc = poly * (-(z * z) / 2.0).exp();
    erfc.clamp(0.0, 1.0)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let pop: usize = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(400);
    let gens: u32 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(60);
    let seeds: u64 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(10);
    let want = a.get(4).cloned().unwrap_or("Circuit du jeu 1".into()).to_lowercase();
    // Cinquième argument optionnel : ne lancer que les stratégies dont le nom contient ce texte.
    let only = a.get(5).cloned().unwrap_or_default().to_lowercase();
    let def = default_presets().into_iter().find(|d| d.name.to_lowercase().contains(&want)).expect("piste");
    let track = Track::from_def(def, 0);
    println!("piste {} | pop {pop} | {gens} générations | {seeds} graines", track.def.name);

    const WORST: f32 = 999.0;
    let mut results: Vec<(EvoStrategy, Vec<f32>)> = Vec::new();
    let mut all_milestones: Vec<Vec<[u32; THRESHOLDS.len()]>> = Vec::new();
    for strat in EvoStrategy::ALL.into_iter().filter(|s| only.is_empty() || s.name().to_lowercase().contains(&only)) {
        let t0 = Instant::now();
        let mut finals = Vec::new();
        let mut milestones: Vec<[u32; THRESHOLDS.len()]> = Vec::new();
        let mut share_sum = [0.0f32; 5];
        for seed in 0..seeds {
            let cfg = SimConfig { population: pop, evo_strategy: strat, seed: 1000 + seed, ..SimConfig::default() };
            let mut sim = Simulation::new(cfg, &track);
            let mut reached = [u32::MAX; THRESHOLDS.len()];
            let mut last_gen = 0;
            while sim.generation <= gens {
                sim.step(&track, false, PlayerInput::default());
                if sim.generation != last_gen {
                    last_gen = sim.generation;
                    if let Some(best) = sim.all_time_best_lap {
                        for (k, th) in THRESHOLDS.iter().enumerate() {
                            if best <= *th && reached[k] == u32::MAX {
                                reached[k] = sim.generation;
                            }
                        }
                    }
                }
            }
            milestones.push(reached);
            if strat == EvoStrategy::Apex {
                for (acc, p) in share_sum.iter_mut().zip(sim.apex_p.iter()) {
                    *acc += p;
                }
            }
            finals.push(sim.all_time_best_lap.unwrap_or(WORST));
            if strat == EvoStrategy::Apex {
                println!("    parts finales des opérateurs : {:?}", sim.apex_p.map(|p| (p * 100.0).round()));
            }
            println!("  {:<10} graine {seed}: {}", strat.name(), sim.all_time_best_lap.map_or("aucun tour".into(), |t| format!("{t:.2} s")));
        }
        println!("{} terminé en {:.0} s", strat.name(), t0.elapsed().as_secs_f32());
        results.push((strat, finals));
        all_milestones.push(milestones);
        if strat == EvoStrategy::Apex {
            let n = seeds as f32;
            println!("parts moyennes des opérateurs en fin d'évolution : {:?}", share_sum.map(|v| (v / n * 100.0).round()));
        }
    }

    println!("\n{:<12} {:>7} {:>8} {:>8} {:>17}", "stratégie", "finis", "médiane", "écart-t", "IC95 % médiane");
    let mut json = format!("{{\n  \"track\": {:?},\n  \"pop\": {pop},\n  \"generations\": {gens},\n  \"seeds\": {seeds},\n  \"strategies\": [\n", track.def.name);
    for (i, (strat, v)) in results.iter().enumerate() {
        let fin = v.iter().filter(|&&x| x < WORST).count();
        let fin_vals: Vec<f32> = v.iter().copied().filter(|&x| x < WORST).collect();
        let m = median(v);
        let (lo, hi) = bootstrap_ci(v);
        let mean = fin_vals.iter().sum::<f32>() / fin_vals.len().max(1) as f32;
        let sd = (fin_vals.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / fin_vals.len().max(1) as f32).sqrt();
        println!("{:<12} {:>4}/{:<2} {:>8.2} {:>8.2} {:>8.2}–{:<8.2}", strat.name(), fin, v.len(), m, sd, lo, hi);
        json += &format!(
            "    {{\"name\": {:?}, \"finished\": {fin}, \"median\": {m:.3}, \"std\": {sd:.3}, \"ci95\": [{lo:.3}, {hi:.3}], \"laps\": {:?}}}{}\n",
            strat.name(), v, if i + 1 < results.len() { "," } else { "" }
        );
    }
    println!("\nGénérations nécessaires pour atteindre un temps (médiane des graines ; « > » = au moins la moitié n'y arrive pas) :");
    println!("{:<14} {:>9} {:>9} {:>9}", "stratégie", "≤ 23.5 s", "≤ 23.0 s", "≤ 22.6 s");
    json += "  ],\n  \"generations_to_reach\": [\n";
    for (i, (strat, _)) in results.iter().enumerate() {
        let mut cells = Vec::new();
        let mut jcells = Vec::new();
        for k in 0..THRESHOLDS.len() {
            let mut g: Vec<u32> = all_milestones[i].iter().map(|m| m[k]).collect();
            g.sort_unstable();
            let m = g[g.len() / 2];
            cells.push(if m == u32::MAX { ">".to_string() } else { format!("{m}") });
            jcells.push(if m == u32::MAX { "null".to_string() } else { m.to_string() });
        }
        println!("{:<14} {:>9} {:>9} {:>9}", strat.name(), cells[0], cells[1], cells[2]);
        json += &format!("    {{\"name\": {:?}, \"thresholds_s\": {:?}, \"median_generation\": [{}]}}{}\n", strat.name(), THRESHOLDS, jcells.join(", "), if i + 1 < results.len() { "," } else { "" });
    }
    json += "  ],\n  \"pairs\": [\n";
    println!("\nMann-Whitney (p bilatéral, plus petit = plus différent) :");
    let mut first = true;
    for i in 0..results.len() {
        for j in i + 1..results.len() {
            let p = mann_whitney_p(&results[i].1, &results[j].1);
            let (ma, mb) = (median(&results[i].1), median(&results[j].1));
            println!("  {:<10} vs {:<10} médianes {:.2} / {:.2}  p = {:.3}", results[i].0.name(), results[j].0.name(), ma, mb, p);
            json += &format!("{}    {{\"a\": {:?}, \"b\": {:?}, \"p\": {p:.4}}}", if first { "" } else { ",\n" }, results[i].0.name(), results[j].0.name());
            first = false;
        }
    }
    json += "\n  ]\n}\n";
    let slug = track.def.name.split_whitespace().last().unwrap_or("t").to_lowercase();
    let _ = std::fs::write(format!("benchmarks/protocol_{slug}.json"), json);
}
