//! Voie SIMD (AVX2) du passage avant du MLP : elle doit rendre exactement les mêmes bits que la voie scalaire de
//! référence, quelles que soient l'architecture, l'activation, les entrées et les mutations directes des poids.
use neuroapex::brain::{Activation, Brain};
use neuroapex::rng::FastRng;

const ACTIVATIONS: [Activation; 3] = [Activation::Tanh, Activation::LeakyRelu, Activation::SiLu];

fn bits(o: (f32, f32, f32)) -> [u32; 3] {
    [o.0.to_bits(), o.1.to_bits(), o.2.to_bits()]
}

/// Entrée tirée parmi plusieurs régimes : valeurs usuelles, grandes (saturation du tanh), minuscules,
/// zéros signés, valeurs entières.
fn random_input(rng: &mut FastRng, n: usize) -> Vec<f32> {
    let regime = rng.next_usize(6);
    (0..n)
        .map(|_| match regime {
            0 => rng.next_signed(),
            1 => rng.next_signed() * 40.0,
            2 => rng.next_signed() * 1.0e-6,
            3 => {
                if rng.next_f32() < 0.5 {
                    0.0
                } else {
                    -0.0
                }
            }
            4 => (rng.next_usize(7) as f32) - 3.0,
            _ => rng.next_gaussian() * 3.0,
        })
        .collect()
}

/// Vérifie que la voie SIMD existe (si AVX2 est là) et qu'elle égale la référence au bit près.
fn assert_same(brain: &Brain, input: &[f32], ctx: &str) {
    let reference = brain.forward_stack_scalar(input);
    let public = brain.forward_stack(input);
    assert_eq!(bits(public), bits(reference), "forward_stack != scalaire ({ctx})");
    if Brain::simd_available() {
        let simd = brain
            .forward_stack_simd(input)
            .unwrap_or_else(|| panic!("la voie SIMD aurait dû s'appliquer ({ctx})"));
        assert_eq!(bits(simd), bits(reference), "SIMD != scalaire ({ctx})");
    } else {
        assert!(brain.forward_stack_simd(input).is_none());
    }
}

/// Variante tolérante pour un cache possiblement périmé : le résultat public doit être juste, et la voie SIMD
/// soit s'abstient, soit rend exactement la référence.
fn assert_correct(brain: &Brain, input: &[f32], ctx: &str) {
    let reference = brain.forward_stack_scalar(input);
    assert_eq!(bits(brain.forward_stack(input)), bits(reference), "forward_stack != scalaire ({ctx})");
    if let Some(simd) = brain.forward_stack_simd(input) {
        assert_eq!(bits(simd), bits(reference), "SIMD != scalaire ({ctx})");
    }
}

/// Architectures variées : couches de tailles non multiples de 8, 1 à 48 entrées, 2 ou 3 sorties.
fn architectures(rng: &mut FastRng) -> Vec<Vec<usize>> {
    let mut v: Vec<Vec<usize>> = vec![
        vec![24, 20, 12, 3],
        vec![24, 20, 12, 2],
        vec![1, 2],
        vec![1, 1, 2],
        vec![48, 48, 48, 3],
        vec![48, 3],
        vec![7, 9, 2],
        vec![8, 8, 8, 3],
        vec![9, 17, 33, 3],
        vec![16, 16, 3],
        vec![25, 41, 47, 5, 3],
        vec![12, 3],
    ];
    for _ in 0..40 {
        let n_layers = 2 + rng.next_usize(4);
        let mut l: Vec<usize> = (0..n_layers - 1).map(|_| 1 + rng.next_usize(48)).collect();
        l.push(2 + rng.next_usize(2));
        v.push(l);
    }
    v
}

#[test]
fn simd_identique_au_scalaire_sur_des_milliers_d_entrees() {
    let mut rng = FastRng::new(0xC0FFEE);
    let mut total = 0usize;
    for (k, layers) in architectures(&mut rng).into_iter().enumerate() {
        for &act in &ACTIVATIONS {
            let mut brain = Brain::new_random(layers.clone(), act, &mut rng);
            // Poids plus grands sur un cerveau sur deux : somme qui sature le tanh, plus d'arrondis marqués.
            if k % 2 == 1 {
                for w in brain.weights.iter_mut().chain(brain.biases.iter_mut()) {
                    *w *= 4.0;
                }
            }
            for _ in 0..60 {
                let input = random_input(&mut rng, layers[0]);
                assert_same(&brain, &input, &format!("{layers:?} {act:?}"));
                total += 1;
            }
        }
    }
    assert!(total >= 8000, "{total} entrées testées");
}

#[test]
fn entrees_trop_courtes_ou_trop_longues() {
    let mut rng = FastRng::new(5);
    let brain = Brain::new_random(vec![24, 20, 12, 3], Activation::Tanh, &mut rng);
    for len in [0usize, 1, 5, 23, 24, 25, 48, 60] {
        let input = random_input(&mut rng, len);
        assert_same(&brain, &input, &format!("longueur {len}"));
    }
}

#[test]
fn le_cache_ne_devient_jamais_perime() {
    let mut rng = FastRng::new(77);
    let mut brain = Brain::new_random(vec![24, 20, 12, 3], Activation::Tanh, &mut rng);
    let input = random_input(&mut rng, 24);
    assert_same(&brain, &input, "initial"); // construit le cache

    // Modification directe d'un poids : le cache périmé est détecté (la voie SIMD s'abstient, jamais de résultat
    // faux), puis `invalidate_cache` le reconstruit.
    brain.weights[137] += 0.37;
    assert_correct(&brain, &input, "poids modifié");
    assert!(brain.forward_stack_simd(&input).is_none(), "cache périmé non détecté");
    brain.invalidate_cache();
    assert_same(&brain, &input, "poids modifié, cache reconstruit");
    // Les biais ne sont pas mis en cache : leur modification directe est prise en compte immédiatement.
    brain.biases[3] -= 0.5;
    assert_same(&brain, &input, "biais modifié");
    for w in brain.weights.iter_mut() {
        *w = -*w * 0.9;
    }
    assert_correct(&brain, &input, "tous les poids");
    assert!(brain.forward_stack_simd(&input).is_none(), "cache périmé non détecté");
    brain.invalidate_cache();
    assert_same(&brain, &input, "tous les poids, cache reconstruit");

    // Mutation officielle, chirurgie, imitation.
    brain.mutate(0.5, 0.3, &mut rng);
    assert_same(&brain, &input, "mutate");
    brain.surgery_neuron(0, 4, 0.0);
    assert_same(&brain, &input, "chirurgie");
    let data = vec![(input.clone(), 0.3f32, 0.9f32), (random_input(&mut rng, 24), -0.5, 0.2)];
    brain.train_imitation_sgd(&data, 3, 0.05);
    assert_same(&brain, &input, "imitation");

    // Clone puis mutation du clone : le parent reste correct, le clone aussi.
    let mut child = brain.clone();
    child.weights[0] += 1.0; // le clone repart d'un cache vide : pas besoin d'invalider
    assert_same(&child, &input, "clone muté");
    assert_same(&brain, &input, "parent après clone");

    // Changement d'architecture direct (couches et poids remplacés ensemble).
    let other = Brain::new_random(vec![24, 9, 2], Activation::LeakyRelu, &mut rng);
    brain.layers = other.layers.clone();
    brain.weights = other.weights.clone();
    brain.biases = other.biases.clone();
    brain.activation = other.activation;
    assert_correct(&brain, &input, "architecture remplacée");
    brain.invalidate_cache();
    assert_same(&brain, &input, "architecture remplacée, cache reconstruit");

    // Cerveau inéligible (poids tronqués) : la voie SIMD s'abstient, la validation le refuse.
    let mut bad = Brain::new_random(vec![24, 20, 12, 3], Activation::Tanh, &mut rng);
    bad.weights.truncate(3);
    assert!(bad.forward_stack_simd(&input).is_none());
    assert!(bad.validate().is_err());
}

#[test]
fn serialisation_inchangee_et_resultat_identique_apres_aller_retour() {
    let mut rng = FastRng::new(3);
    let brain = Brain::new_random(vec![24, 20, 12, 3], Activation::Tanh, &mut rng);
    let input = random_input(&mut rng, 24);
    let _ = brain.forward_stack(&input); // cache construit, ne doit rien changer à la sérialisation
    let json = serde_json::to_string(&brain).unwrap();
    assert!(!json.contains("cache"), "le cache ne doit pas être sérialisé");
    let back: Brain = serde_json::from_str(&json).unwrap();
    assert_eq!(bits(back.forward_stack(&input)), bits(brain.forward_stack_scalar(&input)));
    assert_same(&back, &input, "après désérialisation");
}

#[test]
fn partage_entre_threads() {
    let mut rng = FastRng::new(11);
    let brain = std::sync::Arc::new(Brain::new_random(vec![24, 20, 12, 3], Activation::Tanh, &mut rng));
    let handles: Vec<_> = (0..6)
        .map(|t| {
            let brain = brain.clone();
            std::thread::spawn(move || {
                let mut rng = FastRng::new(100 + t);
                for _ in 0..500 {
                    let input = random_input(&mut rng, 24);
                    assert_same(&brain, &input, "thread");
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}
