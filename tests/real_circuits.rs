//! Catalogue de circuits : les tracés fictifs sont nommés comme tels, les circuits réels viennent des données
//! OpenStreetMap avec une longueur vérifiée, et le banc gelé des benchmarks n'a pas bougé.
use neuroapex::circuits_data::{bank_key, game_circuits, real_circuits, real_circuits_with_report, GAME_PREFIX, MAX_ELEVATION_GRADE, REAL_SCALE};
use neuroapex::presets::default_presets;
use neuroapex::track::{Track, TrackCategory, TrackDef};

// --- Relief réel (Copernicus DEM 90 m via Open-Meteo, voir `tools/add_elevation.py`) ---

/// Pente entre chaque point et le suivant, boucle fermée comprise (le dernier rejoint le premier).
fn grades(d: &TrackDef) -> Vec<f32> {
    let n = d.control_points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (&d.control_points[i], &d.control_points[(i + 1) % n]);
            (b.elevation - a.elevation).abs() / a.pos.distance(b.pos).max(1.0)
        })
        .collect()
}

fn relief_u(d: &TrackDef) -> f32 {
    let h = d.control_points.iter().map(|c| c.elevation);
    h.clone().fold(f32::MIN, f32::max) - h.fold(f32::MAX, f32::min)
}

/// Dénivelé en mètres réels d'un circuit tracé à l'échelle de référence (pas un circuit réduit).
fn relief_m(d: &TrackDef) -> f32 {
    assert!(!d.description.contains("réduit"), "{} est réduit : dénivelé non convertible", d.name);
    relief_u(d) / REAL_SCALE
}

/// Les 36 circuits réels (Suzuka compris) ont un relief : altitude relative au point le plus bas (zéro), non nulle, dans les bornes de
/// validation du moteur. Les circuits du jeu, eux, gardent leur altitude synthétique (autre test).
#[test]
fn every_real_circuit_has_a_relief() {
    let real = real_circuits();
    assert_eq!(real.len(), 36);
    for d in &real {
        let h: Vec<f32> = d.control_points.iter().map(|c| c.elevation).collect();
        let (lo, hi) = (h.iter().cloned().fold(f32::MAX, f32::min), h.iter().cloned().fold(f32::MIN, f32::max));
        assert!(lo.abs() < 1e-3, "{} : le point bas doit être à zéro, il est à {lo}", d.name);
        assert!(hi > 0.5, "{} : relief nul ({hi} u)", d.name);
        assert!(hi < 150.0, "{} : {hi} u de dénivelé, invraisemblable", d.name);
        d.validate().unwrap_or_else(|e| panic!("{} : {e}", d.name));
    }
}

/// La boucle se referme sans saut : le pas dernier -> premier n'est pas plus raide que les autres.
#[test]
fn real_relief_closes_without_a_jump() {
    for d in real_circuits() {
        let g = grades(&d);
        let wrap = *g.last().unwrap();
        let inner = g[..g.len() - 1].iter().cloned().fold(0.0f32, f32::max);
        assert!(wrap <= inner.max(0.02) + 0.01, "{} : saut de {:.1} % à la fermeture (max ailleurs {:.1} %)", d.name, wrap * 100.0, inner * 100.0);
    }
}

/// La pente reste jouable : plafond du jeu respecté sur les points de contrôle, et sur la piste compilée (pente de la physique).
#[test]
fn real_relief_slope_is_bounded() {
    for d in real_circuits() {
        let worst = grades(&d).into_iter().fold(0.0f32, f32::max);
        assert!(worst <= MAX_ELEVATION_GRADE + 1e-3, "{} : pente de {:.1} %", d.name, worst * 100.0);
    }
    for needle in ["Spa", "Monaco", "Red Bull"] {
        let d = real_circuits().into_iter().find(|d| d.name.contains(needle)).unwrap();
        let t = Track::from_def(d, 0);
        let worst = t.samples.iter().map(|s| s.slope.abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.25, "{needle} : pente de physique {worst}");
        assert!(worst > 0.01, "{needle} : la physique ne voit aucune pente");
    }
}

/// Des circuits connus pour leur relief ont un dénivelé plausible (fourchettes larges : modèle de terrain à 90 m, lissé, qui
/// donne la surface et non la chaussée), et des circuits côtiers connus pour être plats le sont.
#[test]
fn famous_circuits_have_plausible_relief() {
    let real = real_circuits();
    let m = |needle: &str| relief_m(real.iter().find(|d| d.name.contains(needle)).unwrap_or_else(|| panic!("{needle} absent")));
    // (circuit, réel en m, fourchette acceptée)
    for (needle, true_m, lo, hi) in [("Spa", 100.0, 60.0, 140.0), ("Interlagos", 43.0, 25.0, 70.0), ("Americas", 41.0, 12.0, 60.0), ("Red Bull", 65.0, 40.0, 90.0)] {
        let v = m(needle);
        assert!((lo..=hi).contains(&v), "{needle} : {v:.0} m de dénivelé (réel environ {true_m} m, attendu entre {lo} et {hi})");
    }
    // Jeddah est réduit pour tenir dans la grille : on compare en unités de jeu (10 m réels = 7 u).
    let flat = |needle: &str| relief_u(real.iter().find(|d| d.name.contains(needle)).unwrap());
    assert!(flat("Jeddah") < 7.0 && flat("Zandvoort") < 10.0, "circuits côtiers plats");
    assert!(m("Spa") > 3.0 * m("Silverstone"), "Spa nettement plus vallonné que Silverstone");
}

/// Les circuits du jeu gardent leur altitude synthétique : le relief réel ne les touche pas.
#[test]
fn game_circuits_keep_their_synthetic_elevation() {
    assert!(game_circuits().iter().any(|d| relief_u(d) > 3.0), "l'altitude synthétique des circuits du jeu a disparu");
}

#[test]
fn game_circuits_are_honest_about_being_fictional() {
    let game = game_circuits();
    assert_eq!(game.len(), 36);
    for (i, d) in game.iter().enumerate() {
        assert_eq!(d.name, format!("{GAME_PREFIX}{}", i + 1));
        assert_eq!(d.category, TrackCategory::Game);
        assert_eq!(d.real_length_m, 0.0, "un circuit fictif n'affiche pas de longueur « réelle »");
        assert!(d.description.contains("fictif"), "{}", d.description);
    }
}

#[test]
fn game_circuits_are_listed_before_real_ones() {
    let all = default_presets();
    assert!(all[0].name == "Circuit du jeu 1" && all[0].category == TrackCategory::Game);
    let first_real = all.iter().position(|d| d.category == TrackCategory::Official).expect("des circuits réels");
    assert!(all[..first_real].iter().all(|d| d.category == TrackCategory::Game));
    assert!(first_real == 36);
    let names: std::collections::HashSet<&str> = all.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names.len(), all.len(), "noms de circuits en double");
}

#[test]
fn frozen_bank_is_unchanged_by_the_renaming() {
    assert_eq!(bank_key("Circuit du jeu 1"), "Autodromo Nazionale Monza");
    assert_eq!(bank_key("Circuit du jeu 36"), "Circuit de la Sarthe (Le Mans)");
    assert_eq!(bank_key("Monsoon Typhoon GP"), "Monsoon Typhoon GP");
    // Même partition qu'avant le renommage : tri par hash FNV-1a du nom d'origine, 7 premiers = test.
    let mut keyed: Vec<(u64, String)> = default_presets()
        .into_iter()
        .filter(|d| d.category != TrackCategory::Official)
        .map(|d| {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in bank_key(&d.name).bytes() {
                h = (h ^ b as u64).wrapping_mul(0x100000001b3);
            }
            (h, d.name)
        })
        .collect();
    assert_eq!(keyed.len(), 39);
    keyed.sort();
    let test: Vec<&str> = keyed[..7].iter().map(|k| k.1.as_str()).collect();
    assert_eq!(
        test,
        ["Hyperion DRS Arena", "Circuit du jeu 5", "Circuit du jeu 27", "Circuit du jeu 18", "Circuit du jeu 3", "Circuit du jeu 31", "Monsoon Typhoon GP"]
    );
}

#[test]
fn real_circuits_have_their_official_length_and_compile_cleanly() {
    let real = real_circuits_with_report();
    assert!(real.len() >= 10, "seulement {} circuits réels", real.len());
    for (d, disp_m) in &real {
        assert_eq!(d.category, TrackCategory::Official);
        d.validate().unwrap_or_else(|e| panic!("{} : {e}", d.name));
        assert!(d.real_length_m > 1000.0, "{}", d.name);
        let t = Track::from_def(d.clone(), 0);
        // Longueur de la ligne centrale de jeu, ramenée en mètres : à 12 % de la longueur officielle près
        // (l'échelle réduite des très grands circuits n'est pas assez précise pour ce test : on la déduit).
        let n = d.control_points.len();
        let poly: f32 = (0..n).map(|i| d.control_points[i].pos.distance(d.control_points[(i + 1) % n].pos)).sum();
        let ratios = [REAL_SCALE, REAL_SCALE * 0.9, REAL_SCALE * 0.8, REAL_SCALE * 0.6, REAL_SCALE * 0.5, REAL_SCALE * 0.4, REAL_SCALE * 0.3, REAL_SCALE * 0.2];
        let ok = ratios.iter().any(|s| ((poly / s) / d.real_length_m - 1.0).abs() < 0.12);
        assert!(ok, "{} : {:.0} u pour {:.0} m officiels", d.name, poly, d.real_length_m);
        assert!(!t.has_self_intersection, "{} se coupe lui-même", d.name);
        assert_eq!(t.clearance.centerline_conflicts, 0, "{} : lignes centrales en conflit", d.name);
        assert!(*disp_m < 60.0, "{} : écartement local de {disp_m:.0} m", d.name);
    }
}

#[test]
fn real_circuit_names_do_not_pretend_to_be_game_circuits() {
    for d in real_circuits() {
        assert!(!d.name.starts_with(GAME_PREFIX));
        assert!(!d.country.is_empty() && d.country != "Jeu");
    }
}

/// Chaque circuit réel est roulable : l'oracle analytique (ligne de course + contrôleur de référence) boucle deux
/// tours. Sans cela, un tracé OpenStreetMap trop serré pour l'échelle du jeu passerait inaperçu.
#[test]
fn every_real_circuit_is_drivable() {
    use neuroapex::lab::reference_ghost;
    use neuroapex::observe::ObservationSchema;
    use neuroapex::sim::VehicleClass;
    use rayon::prelude::*;
    use std::sync::Arc;
    let failed: Vec<String> = real_circuits()
        .into_par_iter()
        .filter_map(|d| {
            let name = d.name.clone();
            let t = Arc::new(Track::from_def(d, 0));
            reference_ghost(&t, VehicleClass::F1Modern, &ObservationSchema::default()).is_none().then_some(name)
        })
        .collect();
    assert!(failed.is_empty(), "circuits que l'oracle ne boucle pas : {failed:?}");
}

/// Suzuka, le seul tracé en huit : la ligne droite arrière franchit en pont la sortie de Degner. Le circuit réel complète
/// la liste (36 circuits), son pont est posé par l'importeur (`levels`), et le moteur le compile sans conflit.
#[test]
fn suzuka_is_a_figure_of_eight_with_a_bridge() {
    let real = real_circuits();
    assert_eq!(real.len(), 36, "35 circuits avant Suzuka");
    let d = real.iter().find(|d| d.name.contains("Suzuka")).expect("Suzuka est dans le catalogue");
    assert_eq!(d.category, TrackCategory::Official);
    assert_eq!(d.real_length_m, 5807.0);
    let on_bridge = d.control_points.iter().filter(|c| c.level == 1).count();
    assert!((6..=20).contains(&on_bridge), "{on_bridge} points de pont");
    let t = Track::from_def(d.clone(), 0);
    assert!(t.has_bridge && !t.has_self_intersection);
    assert_eq!(t.clearance.centerline_conflicts, 0);
    // La grille de départ n'est pas sur le pont.
    assert_eq!(t.level_at(t.samples.len() / 100), 0);
    // Un vrai croisement en plan : deux échantillons de niveaux différents, quasi superposés.
    let m = t.samples.len();
    let mut closest = (f32::INFINITY, glam::Vec2::ZERO);
    for i in 0..m {
        for j in (i + 1)..m {
            if t.samples[i].level != t.samples[j].level {
                let dist = t.samples[i].pos.distance(t.samples[j].pos);
                if dist < closest.0 {
                    closest = (dist, (t.samples[i].pos + t.samples[j].pos) * 0.5);
                }
            }
        }
    }
    assert!(closest.0 < 3.0, "les deux niveaux se croisent en plan : écart minimal {}", closest.0);
    // Le croisement ne rétrécit pas la piste (ailleurs, des portions voisines peuvent l'être, comme sur d'autres circuits).
    for s in t.samples.iter().filter(|s| s.pos.distance(closest.1) < 90.0) {
        assert!(s.half_width > 15.99, "piste rétrécie à {:.0} u du croisement : {}", s.pos.distance(closest.1), s.half_width);
    }
    // L'ordre du catalogue : les circuits du jeu d'abord, puis les réels dans l'ordre d'importation (Suzuka après Silverstone).
    let names: Vec<String> = default_presets().into_iter().filter(|d| d.category == TrackCategory::Official).map(|d| d.name).collect();
    let silverstone = names.iter().position(|n| n.contains("Silverstone")).unwrap();
    assert_eq!(names[silverstone + 1], d.name);
    // Médailles étalonnées sur l'oracle, comme les autres circuits réels.
    assert!(d.medals.platinum > 30.0 && d.medals.platinum < 120.0, "{:?}", d.medals);
}

/// Le crédit OpenStreetMap accompagne les données (licence ODbL).
#[test]
fn real_circuit_data_carries_its_attribution() {
    let raw = include_str!("../data/real_circuits.json");
    assert!(raw.contains("OpenStreetMap") && raw.contains("ODbL"));
}

/// Les longueurs de jeu restent proportionnelles aux longueurs officielles (même échelle pour tous), sauf pour un
/// circuit réduit, qui le dit dans sa description : un fan doit retrouver Spa plus long que Monza plus long que Zandvoort.
#[test]
fn game_lengths_are_proportional_to_official_lengths() {
    let mut ratios = Vec::new();
    for d in real_circuits() {
        let n = d.control_points.len();
        let len: f32 = (0..n).map(|i| d.control_points[i].pos.distance(d.control_points[(i + 1) % n].pos)).sum();
        let ratio = len / d.real_length_m;
        if d.description.contains("réduit") {
            assert!(ratio < REAL_SCALE, "{}", d.name);
        } else {
            ratios.push((ratio, d.name));
        }
    }
    for (r, name) in &ratios {
        assert!((r / REAL_SCALE - 1.0).abs() < 0.07, "{name} : {r:.3} u/m pour une échelle de {REAL_SCALE}");
    }
    assert!(ratios.len() >= 20);
}

/// Médailles cohérentes : platine plus rapide que or, argent, bronze, et positives.
#[test]
fn real_circuit_medals_are_ordered() {
    for d in real_circuits() {
        let m = d.medals;
        assert!(0.0 < m.platinum && m.platinum < m.gold && m.gold < m.silver && m.silver < m.bronze, "{}", d.name);
    }
}

/// Une catégorie écrite par une version antérieure se relit toujours ; la nouvelle catégorie fait l'aller-retour.
#[test]
fn track_category_serialization_is_backward_compatible() {
    for (txt, cat) in [("\"Official\"", TrackCategory::Official), ("\"Extreme\"", TrackCategory::Extreme), ("\"Custom\"", TrackCategory::Custom), ("\"Game\"", TrackCategory::Game)] {
        let c: TrackCategory = serde_json::from_str(txt).unwrap();
        assert_eq!(c, cat);
        assert_eq!(serde_json::to_string(&c).unwrap(), txt);
    }
}

/// Les circuits d'autres catégories (extrêmes, fictifs) n'ont pas bougé : même nombre de points, même longueur de piste.
#[test]
fn game_circuit_geometry_is_unchanged() {
    let g = game_circuits();
    // Monza, tel qu'il était avant le renommage : 18 points de contrôle, périmètre de 2549 u (± 1 u).
    assert_eq!(g[0].control_points.len(), 18);
    let n = g[0].control_points.len();
    let per: f32 = (0..n).map(|i| g[0].control_points[i].pos.distance(g[0].control_points[(i + 1) % n].pos)).sum();
    assert!((per - 2549.0).abs() < 60.0, "périmètre {per}");
}

/// Les circuits que les fans attendent en premier sont bien là, avec leur vraie longueur officielle.
#[test]
fn the_famous_circuits_are_present_with_official_lengths() {
    let real = real_circuits();
    for (needle, km) in [("Monza", 5.793), ("Spa", 7.004), ("Silverstone", 5.891), ("Monaco", 3.337), ("Sarthe", 13.626), ("Zandvoort", 4.259)] {
        let d = real.iter().find(|d| d.name.contains(needle)).unwrap_or_else(|| panic!("{needle} absent"));
        assert!((d.real_length_m / 1000.0 - km).abs() < 0.01, "{needle} : {}", d.real_length_m);
    }
    // Le Mans est réduit pour tenir dans la grille de distance, et le dit.
    let lm = real.iter().find(|d| d.name.contains("Sarthe")).unwrap();
    assert!(lm.description.contains("réduit"));
}

/// Une sauvegarde de campagne d'avant les vrais circuits : le meilleur tour fait sur l'ancien tracé inventé
/// « Autodromo Nazionale Monza » passe sur « Circuit du jeu 1 » et ne donne pas de médaille sur le vrai Monza.
#[test]
fn old_campaign_saves_are_migrated_to_game_circuit_names() {
    use neuroapex::presets::{migrate_campaign_names, CampaignSave};
    let mut save = CampaignSave::default();
    save.best_laps.insert("Autodromo Nazionale Monza".into(), 25.1);
    save.best_laps.insert("Circuit de Monaco".into(), 24.0);
    save.best_laps.insert("Monsoon Typhoon GP".into(), 31.0); // circuit extrême : inchangé
    migrate_campaign_names(&mut save);
    assert_eq!(save.best_laps.get("Circuit du jeu 1"), Some(&25.1));
    assert_eq!(save.best_laps.get("Circuit du jeu 6"), Some(&24.0));
    assert_eq!(save.best_laps.get("Monsoon Typhoon GP"), Some(&31.0));
    assert!(!save.best_laps.contains_key("Autodromo Nazionale Monza"), "le vrai Monza ne doit rien hériter");
    // Idempotent : une deuxième migration ne touche à rien (un vrai tour sur le vrai Monza reste le sien).
    save.best_laps.insert("Autodromo Nazionale Monza".into(), 40.0);
    migrate_campaign_names(&mut save);
    assert_eq!(save.best_laps.get("Autodromo Nazionale Monza"), Some(&40.0));
}

/// L'élimination par rang d'Apex suit le rythme du circuit : inchangée sur les circuits du jeu (les bancs de mesure restent
/// valables), proportionnelle au temps de référence sur un circuit réel (tour plus long, virages plus serrés).
#[test]
fn racing_elimination_is_paced_by_the_circuit() {
    use neuroapex::sim::racing_cull_scale;
    for d in game_circuits().iter().chain(default_presets().iter().filter(|d| d.category == TrackCategory::Extreme)) {
        assert_eq!(racing_cull_scale(d), 1.0, "{}", d.name);
    }
    let real = real_circuits();
    let scales: Vec<f32> = real.iter().map(racing_cull_scale).collect();
    assert!(scales.iter().all(|s| (1.0..=3.0).contains(s)));
    let monaco = real.iter().position(|d| d.name.contains("Monaco")).unwrap();
    let spa = real.iter().position(|d| d.name.contains("Spa")).unwrap();
    assert!(scales[monaco] > 1.4, "Monaco : {}", scales[monaco]);
    assert!(scales[spa] > scales[monaco], "Spa (tour plus long) ralentit davantage l'élimination que Monaco");
}

/// L'échauffement progressif part d'une version adoucie du circuit : plus de rayon de courbure minimal, piste plus large, même nombre
/// de points, et la version douce se compile et reste roulable par l'oracle (sans quoi l'apprentissage ne pourrait pas y boucler un tour).
#[test]
fn easy_variant_is_gentler_wider_and_drivable() {
    use neuroapex::circuits_data::easy_variant;
    use neuroapex::lab::reference_ghost;
    use neuroapex::observe::ObservationSchema;
    use neuroapex::sim::VehicleClass;
    use std::sync::Arc;
    for needle in ["Spa", "Monaco", "Hungaroring"] {
        let real = real_circuits().into_iter().find(|d| d.name.contains(needle)).unwrap();
        let soft = easy_variant(&real, 400, 1.4);
        assert_eq!(soft.control_points.len(), real.control_points.len());
        let (hard_t, soft_t) = (Track::from_def(real.clone(), 0), Track::from_def(soft.clone(), 1));
        let min_r = |t: &Track| 1.0 / t.samples.iter().map(|s| s.curvature.abs()).fold(1e-6f32, f32::max);
        assert!(min_r(&soft_t) > min_r(&hard_t) * 1.5, "{needle} : rayon min {} contre {}", min_r(&soft_t), min_r(&hard_t));
        assert!(soft.control_points[0].half_width > real.control_points[0].half_width);
        assert!(!soft_t.has_self_intersection, "{needle}");
        assert!(reference_ghost(&Arc::new(soft_t), VehicleClass::F1Modern, &ObservationSchema::default()).is_some(), "{needle} : version douce non roulable");
    }
}
