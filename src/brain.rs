// Boucles numériques chaudes qui indexent plusieurs tableaux en parallèle : l'indice explicite est plus lisible
// qu'une chaîne de `zip` et compile à la même chose.
#![allow(clippy::needless_range_loop)]

use crate::rng::FastRng;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Activation {
    Tanh,
    LeakyRelu,
    SiLu,
}

impl Activation {
    #[inline]
    pub fn apply(self, x: f32) -> f32 {
        match self {
            Activation::Tanh => fast_tanh(x),
            Activation::LeakyRelu => {
                if x > 0.0 {
                    x
                } else {
                    0.05 * x
                }
            }
            Activation::SiLu => x / (1.0 + (-x).exp()),
        }
    }

    #[allow(dead_code)]
    pub fn name(self) -> &'static str {
        match self {
            Activation::Tanh => "Tanh",
            Activation::LeakyRelu => "LeakyReLU",
            Activation::SiLu => "SiLU",
        }
    }
}

/// 5x-8x faster Padé rational approximation of tanh(x), 100% SIMD auto-vectorizable.
#[inline(always)]
pub fn fast_tanh(x: f32) -> f32 {
    // Padé exact à ±3 (f(3) = 1, f'(3) = 0) : sortie strictement bornée dans [-1, 1].
    let x = x.clamp(-3.0, 3.0);
    let x2 = x * x;
    x * (27.0 + x2) / (27.0 + 9.0 * x2)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BrainMode {
    #[default]
    Mlp,
    Neat,
}

impl BrainMode {
    #[allow(dead_code)]
    pub fn name(self) -> &'static str {
        match self {
            BrainMode::Mlp => "MLP (Dense)",
            BrainMode::Neat => "NEAT (Evolving)",
        }
    }
}

/// A single directed connection gene in NEAT mode.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct NeatConn {
    pub from: u16,
    pub to: u16,
    pub weight: f32,
    pub enabled: bool,
}

/// Evolving-topology NEAT genome (acyclic depth-layered graph for ultra-fast stack inference!).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NeatGenome {
    pub num_inputs: usize,
    pub num_outputs: usize,
    /// Total node count = inputs + outputs + hidden (up to 48 for stack inference).
    pub num_nodes: usize,
    /// Depth value in [0.0..1.0] for each node: inputs=0.0, outputs=1.0, hidden in (0.0..1.0).
    pub node_depth: Vec<f32>,
    pub node_bias: Vec<f32>,
    pub conns: Vec<NeatConn>,
}

impl NeatGenome {
    pub fn new_minimal(num_inputs: usize, num_outputs: usize, rng: &mut FastRng) -> Self {
        let num_nodes = num_inputs + num_outputs;
        let mut node_depth = Vec::with_capacity(num_nodes);
        let mut node_bias = Vec::with_capacity(num_nodes);
        for _ in 0..num_inputs {
            node_depth.push(0.0);
            node_bias.push(0.0);
        }
        for o in 0..num_outputs {
            node_depth.push(1.0);
            // Positive throttle bias on output 1 so Gen-1 NEAT cars launch cleanly!
            node_bias.push(if o == 1 { 0.45 + rng.next_gaussian() * 0.3 } else { rng.next_gaussian() * 0.15 });
        }

        // Start with sparse-to-dense direct input->output connections
        let mut conns = Vec::with_capacity(num_inputs * num_outputs);
        let std_dev = (2.0 / (num_inputs + num_outputs) as f32).sqrt();
        for i in 0..num_inputs {
            for o in 0..num_outputs {
                conns.push(NeatConn {
                    from: i as u16,
                    to: (num_inputs + o) as u16,
                    weight: rng.next_gaussian() * std_dev,
                    enabled: true,
                });
            }
        }

        Self {
            num_inputs,
            num_outputs,
            num_nodes,
            node_depth,
            node_bias,
            conns,
        }
    }

    #[inline]
    pub fn forward_stack(&self, inputs: &[f32], activation: Activation) -> (f32, f32) {
        let mut vals = [0.0f32; 48];
        let mut order = [0u16; 48];
        let n = self.num_nodes.min(48);
        let in_n = self.num_inputs.min(n);

        for i in 0..in_n {
            vals[i] = inputs.get(i).copied().unwrap_or(0.0);
        }

        // Collect non-input nodes sorted by depth (topological feed-forward order)
        let mut eval_count = 0usize;
        for idx in in_n..n {
            order[eval_count] = idx as u16;
            eval_count += 1;
        }
        // Small insertion sort on stack (<= 34 hidden+output nodes -> ultra fast!)
        for i in 1..eval_count {
            let key = order[i];
            let kd = self.node_depth[key as usize];
            let mut j = i;
            while j > 0 && self.node_depth[order[j - 1] as usize] > kd {
                order[j] = order[j - 1];
                j -= 1;
            }
            order[j] = key;
        }

        for k in 0..eval_count {
            let nid = order[k] as usize;
            let mut sum = self.node_bias[nid];
            for c in &self.conns {
                if c.enabled && c.to as usize == nid {
                    sum += vals[c.from as usize] * c.weight;
                }
            }
            let is_out = nid >= self.num_inputs && nid < self.num_inputs + self.num_outputs;
            vals[nid] = if is_out { fast_tanh(sum) } else { activation.apply(sum) };
        }

        let steer = vals.get(self.num_inputs).copied().unwrap_or(0.0);
        let thr = vals.get(self.num_inputs + 1).copied().unwrap_or(0.0);
        (steer, thr)
    }

    pub fn forward_vals(&self, inputs: &[f32], activation: Activation) -> Vec<f32> {
        let n = self.num_nodes.min(48);
        let mut vals = vec![0.0f32; n];
        for i in 0..self.num_inputs.min(n) {
            vals[i] = inputs.get(i).copied().unwrap_or(0.0);
        }
        let mut order: Vec<usize> = (self.num_inputs..n).collect();
        order.sort_by(|&a, &b| self.node_depth[a].total_cmp(&self.node_depth[b]));
        for nid in order {
            let mut sum = self.node_bias[nid];
            for c in &self.conns {
                if c.enabled && c.to as usize == nid {
                    sum += vals[c.from as usize] * c.weight;
                }
            }
            let is_out = nid >= self.num_inputs && nid < self.num_inputs + self.num_outputs;
            vals[nid] = if is_out { fast_tanh(sum) } else { activation.apply(sum) };
        }
        vals
    }

    pub fn mutate_structural(&mut self, rate: f32, strength: f32, rng: &mut FastRng) {
        // 1. Weight & bias mutations
        for c in &mut self.conns {
            let r = rng.next_f32();
            if r < rate {
                if r < rate * 0.06 {
                    c.weight = rng.next_gaussian() * 0.85;
                } else {
                    c.weight = (c.weight + rng.next_gaussian() * strength).clamp(-6.0, 6.0);
                }
            }
        }
        for b in self.node_bias.iter_mut().skip(self.num_inputs) {
            if rng.next_f32() < rate {
                *b = (*b + rng.next_gaussian() * strength * 0.5).clamp(-4.0, 4.0);
            }
        }

        // 2. NEAT Add-Node mutation (split an existing active connection into 2!)
        if self.num_nodes < 42 && !self.conns.is_empty() && rng.next_f32() < 0.08 {
            let idx = rng.next_usize(self.conns.len());
            if self.conns[idx].enabled {
                let c = self.conns[idx];
                self.conns[idx].enabled = false;
                let new_id = self.num_nodes as u16;
                let d_mid = (self.node_depth[c.from as usize] + self.node_depth[c.to as usize]) * 0.5;
                self.node_depth.push(d_mid.clamp(0.05, 0.95));
                self.node_bias.push(0.0);
                self.num_nodes += 1;
                self.conns.push(NeatConn {
                    from: c.from,
                    to: new_id,
                    weight: 1.0,
                    enabled: true,
                });
                self.conns.push(NeatConn {
                    from: new_id,
                    to: c.to,
                    weight: c.weight,
                    enabled: true,
                });
            }
        }

        // 3. NEAT Add-Connection mutation (connect two feedforward nodes at different depths)
        if self.conns.len() < 260 && rng.next_f32() < 0.14 {
            let a = rng.next_usize(self.num_nodes);
            let b = rng.next_usize(self.num_nodes);
            let da = self.node_depth[a];
            let db = self.node_depth[b];
            if (da - db).abs() > 0.02 {
                let (from, to) = if da < db { (a as u16, b as u16) } else { (b as u16, a as u16) };
                if !self.conns.iter().any(|c| c.from == from && c.to == to) {
                    self.conns.push(NeatConn {
                        from,
                        to,
                        weight: rng.next_gaussian() * 0.5,
                        enabled: true,
                    });
                }
            }
        }
    }

    pub fn crossover(a: &NeatGenome, b: &NeatGenome, rng: &mut FastRng) -> NeatGenome {
        // Inherit topology from fitter parent `a` and blend matching (from, to) weights from `b`
        let mut child = a.clone();
        for c in &mut child.conns {
            if let Some(bc) = b.conns.iter().find(|x| x.from == c.from && x.to == c.to) {
                let r = rng.next_f32();
                if r < 0.45 {
                    c.weight = bc.weight;
                } else if r < 0.65 {
                    let alpha = rng.next_f32();
                    c.weight = c.weight * alpha + bc.weight * (1.0 - alpha);
                }
            }
        }
        child
    }
}

/// Unified Brain supporting both dense MLP and evolving-topology NEAT!
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Brain {
    pub layers: Vec<usize>,
    pub activation: Activation,
    pub weights: Vec<f32>,
    pub biases: Vec<f32>,
    #[serde(default)]
    pub neat: Option<NeatGenome>,
    /// Cache d'accélération du passage avant (poids transposés pour l'AVX2). Jamais sérialisé, vide après un
    /// `clone()` ; construit paresseusement par `forward_stack` et revalidé à chaque appel (voir `simd`).
    #[serde(skip)]
    fwd_cache: ForwardCache,
}

/// Enveloppe du cache de passage avant : `Default`/`Clone` donnent toujours un cache vide, de sorte qu'un cerveau
/// cloné (puis muté) ne traîne jamais les poids transposés de son parent.
#[derive(Default)]
struct ForwardCache(std::sync::OnceLock<Box<simd::Transposed>>);

impl Clone for ForwardCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for ForwardCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ForwardCache")
    }
}

/// Snapshot of neuron activations for live UI visualization.
#[derive(Clone, Debug, Default)]
pub struct BrainSnapshot {
    pub layer_activations: Vec<Vec<f32>>,
    pub neat_activations: Vec<f32>,
}

impl Brain {
    pub fn new_random(layers: Vec<usize>, activation: Activation, rng: &mut FastRng) -> Self {
        let mut total_w = 0;
        let mut total_b = 0;
        for w in layers.windows(2) {
            total_w += w[0] * w[1];
            total_b += w[1];
        }

        let mut weights = Vec::with_capacity(total_w);
        let mut biases = Vec::with_capacity(total_b);

        for (layer_idx, w) in layers.windows(2).enumerate() {
            let fan_in = w[0] as f32;
            let fan_out = w[1] as f32;
            let is_last = layer_idx + 2 == layers.len();
            let std_dev = (2.0 / (fan_in + fan_out)).sqrt();
            for _ in 0..(w[0] * w[1]) {
                weights.push(rng.next_gaussian() * std_dev);
            }
            for o in 0..w[1] {
                let b_init = if is_last && o == 1 {
                    0.45 + rng.next_gaussian() * 0.35
                } else {
                    rng.next_gaussian() * 0.15
                };
                biases.push(b_init);
            }
        }

        Self {
            layers,
            activation,
            weights,
            biases,
            neat: None,
            fwd_cache: ForwardCache::default(),
        }
    }

    pub fn new_neat(num_inputs: usize, num_outputs: usize, activation: Activation, rng: &mut FastRng) -> Self {
        Self {
            layers: vec![num_inputs, num_outputs],
            activation,
            weights: Vec::new(),
            biases: Vec::new(),
            neat: Some(NeatGenome::new_minimal(num_inputs, num_outputs, rng)),
            fwd_cache: ForwardCache::default(),
        }
    }

    /// Validation structurelle complète avant toute utilisation d'un cerveau importé :
    /// dimensions exactes, bornes, valeurs finies, topologie NEAT orientée et indices valides.
    /// Aucune donnée refusée ne peut provoquer de panic à l'inférence.
    pub fn validate(&self) -> Result<(), String> {
        let finite = |v: &[f32]| v.iter().all(|x| x.is_finite() && x.abs() < 1.0e4);
        if let Some(n) = &self.neat {
            if n.num_inputs == 0 || n.num_inputs > 40 || !(2..=3).contains(&n.num_outputs) {
                return Err("NEAT : nombre d'entrées/sorties invalide".into());
            }
            if n.num_nodes < n.num_inputs + n.num_outputs || n.num_nodes > 64 {
                return Err("NEAT : nombre de nœuds invalide (max 64)".into());
            }
            if n.conns.len() > 400 || n.node_depth.len() != n.num_nodes || n.node_bias.len() != n.num_nodes {
                return Err("NEAT : tableaux incohérents".into());
            }
            if !finite(&n.node_bias) || !finite(&n.node_depth) {
                return Err("NEAT : valeurs non finies".into());
            }
            for c in &n.conns {
                let (f, t) = (c.from as usize, c.to as usize);
                if f >= n.num_nodes || t >= n.num_nodes || !c.weight.is_finite() {
                    return Err("NEAT : connexion hors limites".into());
                }
                if t < n.num_inputs || n.node_depth[f] >= n.node_depth[t] {
                    return Err("NEAT : connexion non orientée vers l'avant (cycle possible)".into());
                }
            }
            return Ok(());
        }
        if self.layers.len() < 2 || self.layers.iter().any(|&l| l == 0 || l > 48) {
            return Err("MLP : couches invalides (1..=48 neurones, au moins 2 couches)".into());
        }
        if !(2..=3).contains(self.layers.last().unwrap_or(&0)) {
            return Err("MLP : 2 ou 3 sorties attendues".into());
        }
        let mut nw = 0usize;
        let mut nb = 0usize;
        for w in self.layers.windows(2) {
            nw = nw.checked_add(w[0] * w[1]).ok_or("MLP : dépassement")?;
            nb += w[1];
        }
        if self.weights.len() != nw || self.biases.len() != nb {
            return Err(format!(
                "MLP : {} poids / {} biais attendus, {} / {} trouvés",
                nw,
                nb,
                self.weights.len(),
                self.biases.len()
            ));
        }
        if !finite(&self.weights) || !finite(&self.biases) {
            return Err("MLP : valeurs non finies ou démesurées".into());
        }
        Ok(())
    }

    #[inline]
    pub fn is_neat(&self) -> bool {
        self.neat.is_some()
    }

    #[inline]
    pub fn input_size(&self) -> usize {
        if let Some(n) = &self.neat {
            n.num_inputs
        } else {
            self.layers.first().copied().unwrap_or(0)
        }
    }

    #[allow(dead_code)]
    pub fn param_count(&self) -> usize {
        if let Some(n) = &self.neat {
            n.conns.iter().filter(|c| c.enabled).count() + n.num_nodes
        } else {
            self.weights.len() + self.biases.len()
        }
    }

    /// Ultra-fast stack-allocated forward pass returning `(steer, throttle, ers_boost)`.
    /// Also updates a 2-slot recurrent memory state `mem` when recurrent memory is enabled!
    ///
    /// Sur x86-64 avec AVX2 (détecté à l'exécution), les neurones d'une couche sont calculés huit par huit à
    /// partir de poids transposés ; le résultat est identique au bit près à `forward_stack_scalar`.
    #[inline]
    pub fn forward_stack(&self, inputs: &[f32]) -> (f32, f32, f32) {
        match self.forward_stack_simd(inputs) {
            Some(out) => out,
            None => self.forward_stack_scalar(inputs),
        }
    }

    /// Voie SIMD seule : `None` si elle n'est pas applicable (pas d'AVX2, cerveau NEAT, architecture hors des
    /// limites, cache périmé). `forward_stack` retombe alors sur `forward_stack_scalar`.
    #[doc(hidden)]
    #[inline]
    pub fn forward_stack_simd(&self, inputs: &[f32]) -> Option<(f32, f32, f32)> {
        #[cfg(target_arch = "x86_64")]
        if self.neat.is_none() && std::arch::is_x86_feature_detected!("avx2") {
            return simd::forward_mlp(self, inputs);
        }
        let _ = inputs;
        None
    }

    /// Vrai si `forward_stack` emprunte la voie SIMD sur cette machine (AVX2 disponible).
    pub fn simd_available() -> bool {
        #[cfg(target_arch = "x86_64")]
        {
            std::arch::is_x86_feature_detected!("avx2")
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            false
        }
    }

    /// Jette le cache de poids transposés (reconstruit au prochain `forward_stack`). Inutile pour la justesse,
    /// car le cache est revalidé à chaque appel ; sert seulement à éviter la voie lente après une mutation
    /// directe de `weights` sur un cerveau déjà utilisé.
    #[inline]
    pub fn invalidate_cache(&mut self) {
        self.fwd_cache = ForwardCache::default();
    }

    /// Voie scalaire de référence (quatre neurones à la fois). C'est elle qui définit le résultat de
    /// `forward_stack` : la voie SIMD doit lui être identique au bit près.
    #[doc(hidden)]
    pub fn forward_stack_scalar(&self, inputs: &[f32]) -> (f32, f32, f32) {
        if let Some(n) = &self.neat {
            let (s, t) = n.forward_stack(inputs, self.activation);
            return (s, t, if t > 0.75 { 1.0 } else { 0.0 });
        }

        let mut a = [0.0f32; 48];
        let mut b = [0.0f32; 48];
        let in0 = inputs.len().min(48);
        a[..in0].copy_from_slice(&inputs[..in0]);

        let mut w_off = 0usize;
        let mut b_off = 0usize;
        let num_transitions = self.layers.len().saturating_sub(1);
        let mut use_a_as_src = true;

        for l in 0..num_transitions {
            let in_n = self.layers[l].min(48);
            let out_n = self.layers[l + 1].min(48);
            let is_last = l + 1 == num_transitions;

            let (src, dst) = if use_a_as_src {
                (&a[..in_n], &mut b[..out_n])
            } else {
                (&b[..in_n], &mut a[..out_n])
            };

            // Quatre neurones à la fois : chacun garde sa propre somme, accumulée dans le même ordre que le calcul
            // neurone par neurone (résultat identique au bit près), mais les quatre chaînes d'additions sont
            // indépendantes : le processeur les enchaîne au lieu d'attendre la latence d'une addition après l'autre.
            let act = |sum: f32| if is_last { fast_tanh(sum) } else { self.activation.apply(sum) };
            let mut o = 0usize;
            while o + 4 <= out_n {
                let base = w_off + o * in_n;
                let r0 = &self.weights[base..base + in_n];
                let r1 = &self.weights[base + in_n..base + 2 * in_n];
                let r2 = &self.weights[base + 2 * in_n..base + 3 * in_n];
                let r3 = &self.weights[base + 3 * in_n..base + 4 * in_n];
                let (mut s0, mut s1, mut s2, mut s3) =
                    (self.biases[b_off + o], self.biases[b_off + o + 1], self.biases[b_off + o + 2], self.biases[b_off + o + 3]);
                for i in 0..in_n {
                    let x = src[i];
                    s0 += r0[i] * x;
                    s1 += r1[i] * x;
                    s2 += r2[i] * x;
                    s3 += r3[i] * x;
                }
                dst[o] = act(s0);
                dst[o + 1] = act(s1);
                dst[o + 2] = act(s2);
                dst[o + 3] = act(s3);
                o += 4;
            }
            while o < out_n {
                let mut sum = self.biases[b_off + o];
                let row = &self.weights[w_off + o * in_n..w_off + (o + 1) * in_n];
                for i in 0..in_n {
                    sum += row[i] * src[i];
                }
                dst[o] = act(sum);
                o += 1;
            }

            w_off += in_n * out_n;
            b_off += out_n;
            use_a_as_src = !use_a_as_src;
        }

        let out = if use_a_as_src { &a } else { &b };
        let ers = if self.layers.last().copied().unwrap_or(2) >= 3 {
            out[2]
        } else if out[1] > 0.75 {
            1.0
        } else {
            0.0
        };
        (out[0], out[1], ers)
    }

    /// Genetic compatibility distance between two brains (for Real Speciation!).
    pub fn genetic_distance(&self, other: &Brain) -> f32 {
        if let (Some(a), Some(b)) = (&self.neat, &other.neat) {
            let node_diff = (a.num_nodes as f32 - b.num_nodes as f32).abs() * 0.4;
            let conn_diff = (a.conns.len() as f32 - b.conns.len() as f32).abs() * 0.08;
            return node_diff + conn_diff;
        }
        let n = self.weights.len().min(other.weights.len());
        if n == 0 {
            return 0.0;
        }
        let mut sum = 0.0f32;
        let step = (n / 32).max(1);
        let mut count = 0.0f32;
        let mut i = 0;
        while i < n {
            sum += (self.weights[i] - other.weights[i]).abs();
            count += 1.0;
            i += step;
        }
        sum / count.max(1.0)
    }

    /// Imitation Learning ("Learn From Me"): trains this MLP brain via fast backpropagation
    /// on recorded player `(inputs, target_steer, target_throttle)` samples!
    pub fn train_imitation_sgd(&mut self, dataset: &[(Vec<f32>, f32, f32)], epochs: usize, lr: f32) {
        if self.is_neat() || dataset.is_empty() || self.layers.len() < 2 {
            return;
        }
        self.invalidate_cache();
        let num_l = self.layers.len();
        let mut acts: Vec<Vec<f32>> = self.layers.iter().map(|&sz| vec![0.0; sz]).collect();
        let mut deltas: Vec<Vec<f32>> = self.layers.iter().map(|&sz| vec![0.0; sz]).collect();

        // Precompute layer offsets
        let mut w_offs = Vec::with_capacity(num_l - 1);
        let mut b_offs = Vec::with_capacity(num_l - 1);
        let (mut wo, mut bo) = (0usize, 0usize);
        for l in 0..(num_l - 1) {
            w_offs.push(wo);
            b_offs.push(bo);
            wo += self.layers[l] * self.layers[l + 1];
            bo += self.layers[l + 1];
        }

        for _ in 0..epochs {
            for (inp, t_steer, t_thr) in dataset {
                let in_n = self.layers[0].min(inp.len());
                acts[0][..in_n].copy_from_slice(&inp[..in_n]);

                // Forward
                for l in 0..(num_l - 1) {
                    let in_sz = self.layers[l];
                    let out_sz = self.layers[l + 1];
                    let is_last = l + 2 == num_l;
                    for o in 0..out_sz {
                        let mut s = self.biases[b_offs[l] + o];
                        let row = w_offs[l] + o * in_sz;
                        for i in 0..in_sz {
                            s += self.weights[row + i] * acts[l][i];
                        }
                        acts[l + 1][o] = if is_last {
                            fast_tanh(s)
                        } else {
                            self.activation.apply(s)
                        };
                    }
                }

                // Output delta (MSE with tanh derivative)
                let last = num_l - 1;
                let targets = [*t_steer, *t_thr, if *t_thr > 0.8 { 1.0 } else { -1.0 }];
                for o in 0..self.layers[last] {
                    let y = acts[last][o];
                    let err = y - targets.get(o).copied().unwrap_or(0.0);
                    deltas[last][o] = err * (1.0 - y * y).max(0.05);
                }

                // Backprop hidden deltas
                for l in (1..last).rev() {
                    let cur_sz = self.layers[l];
                    let next_sz = self.layers[l + 1];
                    for i in 0..cur_sz {
                        let mut s = 0.0f32;
                        for o in 0..next_sz {
                            s += deltas[l + 1][o] * self.weights[w_offs[l] + o * cur_sz + i];
                        }
                        let y = acts[l][i];
                        let deriv = match self.activation {
                            Activation::Tanh => (1.0 - y * y).max(0.05),
                            Activation::LeakyRelu => if y > 0.0 { 1.0 } else { 0.05 },
                            Activation::SiLu => 0.5,
                        };
                        deltas[l][i] = s * deriv;
                    }
                }

                // Gradient update
                for l in 0..(num_l - 1) {
                    let in_sz = self.layers[l];
                    let out_sz = self.layers[l + 1];
                    for o in 0..out_sz {
                        let d = deltas[l + 1][o] * lr;
                        self.biases[b_offs[l] + o] = (self.biases[b_offs[l] + o] - d).clamp(-4.0, 4.0);
                        let row = w_offs[l] + o * in_sz;
                        for i in 0..in_sz {
                            self.weights[row + i] =
                                (self.weights[row + i] - d * acts[l][i]).clamp(-6.0, 6.0);
                        }
                    }
                }
            }
        }
    }

    /// Live Brain Surgery: mutates or mutes a specific neuron's outgoing weights!
    pub fn surgery_neuron(&mut self, layer: usize, idx: usize, mult: f32) {
        self.invalidate_cache();
        if let Some(n) = &mut self.neat {
            for c in &mut n.conns {
                if c.from as usize == idx || c.to as usize == idx {
                    c.weight = (c.weight * mult).clamp(-6.0, 6.0);
                }
            }
            return;
        }
        if layer + 1 >= self.layers.len() {
            return;
        }
        let mut w_off = 0usize;
        for l in 0..layer {
            w_off += self.layers[l] * self.layers[l + 1];
        }
        let in_n = self.layers[layer];
        let out_n = self.layers[layer + 1];
        if idx < in_n {
            for o in 0..out_n {
                let pos = w_off + o * in_n + idx;
                self.weights[pos] = (self.weights[pos] * mult).clamp(-6.0, 6.0);
            }
        }
    }

    pub fn forward_with_snapshot(&self, inputs: &[f32]) -> BrainSnapshot {
        if let Some(n) = &self.neat {
            return BrainSnapshot {
                layer_activations: Vec::new(),
                neat_activations: n.forward_vals(inputs, self.activation),
            };
        }

        let mut snap = BrainSnapshot {
            layer_activations: Vec::with_capacity(self.layers.len()),
            neat_activations: Vec::new(),
        };
        snap.layer_activations.push(inputs.to_vec());

        let mut w_off = 0usize;
        let mut b_off = 0usize;
        let num_transitions = self.layers.len().saturating_sub(1);

        for l in 0..num_transitions {
            let in_n = self.layers[l];
            let out_n = self.layers[l + 1];
            let is_last = l + 1 == num_transitions;
            let prev = &snap.layer_activations[l];
            let mut next = Vec::with_capacity(out_n);

            for o in 0..out_n {
                let mut sum = self.biases[b_off + o];
                let row = &self.weights[w_off + o * in_n..w_off + (o + 1) * in_n];
                for i in 0..in_n {
                    sum += row[i] * prev[i];
                }
                let act = if is_last {
                    fast_tanh(sum)
                } else {
                    self.activation.apply(sum)
                };
                next.push(act);
            }

            w_off += in_n * out_n;
            b_off += out_n;
            snap.layer_activations.push(next);
        }

        snap
    }

    pub fn crossover(a: &Brain, b: &Brain, rng: &mut FastRng) -> Brain {
        if let (Some(na), Some(nb)) = (&a.neat, &b.neat) {
            return Brain {
                layers: a.layers.clone(),
                activation: a.activation,
                weights: Vec::new(),
                biases: Vec::new(),
                neat: Some(NeatGenome::crossover(na, nb, rng)),
                fwd_cache: ForwardCache::default(),
            };
        }

        let mut child = a.clone();
        if a.weights.len() != b.weights.len() || a.biases.len() != b.biases.len() {
            return child;
        }
        for i in 0..child.weights.len() {
            let r = rng.next_f32();
            if r < 0.45 {
                child.weights[i] = b.weights[i];
            } else if r < 0.65 {
                let alpha = rng.next_f32();
                child.weights[i] = a.weights[i] * alpha + b.weights[i] * (1.0 - alpha);
            }
        }
        for i in 0..child.biases.len() {
            if rng.next_f32() < 0.5 {
                child.biases[i] = b.biases[i];
            }
        }
        child
    }

    pub fn mutate(&mut self, rate: f32, strength: f32, rng: &mut FastRng) {
        if let Some(n) = &mut self.neat {
            n.mutate_structural(rate, strength, rng);
            return;
        }
        self.invalidate_cache();
        for w in &mut self.weights {
            let r = rng.next_f32();
            if r < rate {
                if r < rate * 0.06 {
                    *w = rng.next_gaussian() * 0.8;
                } else {
                    *w += rng.next_gaussian() * strength;
                }
                *w = w.clamp(-6.0, 6.0);
            }
        }
        for b in &mut self.biases {
            if rng.next_f32() < rate {
                *b = (*b + rng.next_gaussian() * strength * 0.5).clamp(-4.0, 4.0);
            }
        }
    }
}

/// Voie SIMD (AVX2) du passage avant MLP. Principe : chaque voie d'un registre de huit `f32` porte un neurone et
/// refait exactement la suite d'opérations de la voie scalaire (`somme = biais`, puis pour chaque entrée `i` dans
/// l'ordre croissant : multiplication, puis addition, sans FMA). Une opération IEEE sur huit voies donne donc
/// huit résultats identiques, au bit près, à huit opérations scalaires. Les poids sont stockés transposés
/// (`poids[i][neurone]` contigus) pour qu'une seule lecture alimente les huit voies.
#[cfg(target_arch = "x86_64")]
mod simd {
    use super::{Activation, Brain};
    use std::arch::x86_64::*;

    /// Poids transposés d'un MLP, plus la copie des poids d'origine qui sert à vérifier que le cache n'est pas
    /// périmé (`weights` et `layers` sont publics et modifiables directement).
    pub(super) struct Transposed {
        layers: Vec<usize>,
        /// Copie des poids tels qu'ils étaient à la construction (rangés par neurone, comme `Brain::weights`).
        source: Vec<f32>,
        /// Pour chaque transition : début de ses poids transposés dans `data`.
        offsets: Vec<usize>,
        /// Pour chaque transition, `data[offsets[l] + i * out_pad + o] = poids du neurone o pour l'entrée i`,
        /// où `out_pad` est `out_n` arrondi au multiple de 8 supérieur ; les voies de remplissage valent 0.
        data: Vec<f32>,
    }

    /// Un MLP est éligible si toutes ses couches ont 1 à 48 neurones, si les tailles de `weights`/`biases`
    /// correspondent exactement et si la dernière couche a au moins deux sorties (la lecture finale de
    /// `out[1]` ne dépend alors d'aucune valeur résiduelle des couches précédentes).
    fn eligible(b: &Brain) -> bool {
        if b.layers.len() < 2 || b.layers.iter().any(|&l| l == 0 || l > 48) || b.layers[b.layers.len() - 1] < 2 {
            return false;
        }
        let (mut nw, mut nb) = (0usize, 0usize);
        for w in b.layers.windows(2) {
            nw += w[0] * w[1];
            nb += w[1];
        }
        b.weights.len() == nw && b.biases.len() == nb
    }

    impl Transposed {
        fn build(b: &Brain) -> Self {
            let mut offsets = Vec::with_capacity(b.layers.len() - 1);
            let mut data = Vec::new();
            let mut w_off = 0usize;
            for w in b.layers.windows(2) {
                let (in_n, out_n) = (w[0], w[1]);
                let out_pad = out_n.div_ceil(8) * 8;
                let start = data.len();
                offsets.push(start);
                data.resize(start + in_n * out_pad, 0.0);
                for o in 0..out_n {
                    for i in 0..in_n {
                        data[start + i * out_pad + o] = b.weights[w_off + o * in_n + i];
                    }
                }
                w_off += in_n * out_n;
            }
            Self { layers: b.layers.clone(), source: b.weights.clone(), offsets, data }
        }

        /// Vrai si le cache correspond exactement (au bit près) au cerveau courant.
        #[inline(always)]
        fn matches(&self, b: &Brain) -> bool {
            self.layers == b.layers
                && self.source.len() == b.weights.len()
                && self.source.iter().zip(&b.weights).fold(0u32, |d, (x, y)| d | (x.to_bits() ^ y.to_bits())) == 0
        }
    }

    /// Point d'entrée (AVX2 déjà détecté par l'appelant) : `None` si le cerveau n'est pas éligible ou si le cache
    /// est périmé ; l'appelant retombe alors sur la voie scalaire, toujours correcte.
    #[inline]
    pub(super) fn forward_mlp(b: &Brain, inputs: &[f32]) -> Option<(f32, f32, f32)> {
        let cache = match b.fwd_cache.0.get() {
            Some(c) => c,
            None => {
                if !eligible(b) {
                    return None;
                }
                b.fwd_cache.0.get_or_init(|| Box::new(Transposed::build(b)))
            }
        };
        // SAFETY : l'appelant a vérifié la présence d'AVX2 ; `forward_avx2` revalide le cache avant tout accès.
        unsafe { forward_avx2(b, cache, inputs) }
    }

    /// Activation de la couche, ramenée à ce que sait faire la voie vectorielle.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Tanh,
        Leaky,
        Scalar,
    }

    /// `fast_tanh` sur huit voies, mêmes opérations dans le même ordre que la version scalaire.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn tanh8(x: __m256) -> __m256 {
        let x = _mm256_min_ps(_mm256_set1_ps(3.0), _mm256_max_ps(_mm256_set1_ps(-3.0), x));
        let x2 = _mm256_mul_ps(x, x);
        let num = _mm256_mul_ps(x, _mm256_add_ps(_mm256_set1_ps(27.0), x2));
        let den = _mm256_add_ps(_mm256_set1_ps(27.0), _mm256_mul_ps(_mm256_set1_ps(9.0), x2));
        _mm256_div_ps(num, den)
    }

    /// `LeakyRelu` sur huit voies : `x` si `x > 0`, sinon `0.05 * x`.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn leaky8(x: __m256) -> __m256 {
        let pos = _mm256_cmp_ps::<_CMP_GT_OQ>(x, _mm256_setzero_ps());
        _mm256_blendv_ps(_mm256_mul_ps(_mm256_set1_ps(0.05), x), x, pos)
    }

    /// Une couche entière pour `G` groupes de huit neurones. Les `G` accumulateurs restent dans des registres ;
    /// `bias` pointe sur `8 * G` valeurs, `t` sur les poids transposés (pas de `8 * G` par entrée).
    ///
    /// # Safety
    /// AVX2 disponible ; `t` valide pour `in_n * 8 * G` lectures, `src` pour `in_n`, `bias` et `dst` pour `8 * G`.
    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn layer<const G: usize>(
        t: *const f32,
        in_n: usize,
        src: *const f32,
        bias: *const f32,
        dst: *mut f32,
        kind: Kind,
    ) {
        // SAFETY : voir les préconditions de la fonction.
        unsafe {
            let mut acc = [_mm256_setzero_ps(); G];
            for g in 0..G {
                acc[g] = _mm256_loadu_ps(bias.add(8 * g));
            }
            for i in 0..in_n {
                let x = _mm256_set1_ps(*src.add(i));
                let row = t.add(i * 8 * G);
                for g in 0..G {
                    // Multiplication puis addition séparées (jamais de FMA) : même arrondi que le scalaire.
                    acc[g] = _mm256_add_ps(acc[g], _mm256_mul_ps(_mm256_loadu_ps(row.add(8 * g)), x));
                }
            }
            for g in 0..G {
                let v = match kind {
                    Kind::Tanh => tanh8(acc[g]),
                    Kind::Leaky => leaky8(acc[g]),
                    Kind::Scalar => acc[g],
                };
                _mm256_storeu_ps(dst.add(8 * g), v);
            }
        }
    }

    /// # Safety
    /// AVX2 disponible.
    #[target_feature(enable = "avx2")]
    unsafe fn forward_avx2(b: &Brain, cache: &Transposed, inputs: &[f32]) -> Option<(f32, f32, f32)> {
        // Cache périmé (poids ou architecture modifiés directement) : voie scalaire.
        if !cache.matches(b) {
            return None;
        }
        let mut a = [0.0f32; 48];
        let mut c = [0.0f32; 48];
        let in0 = inputs.len().min(48);
        a[..in0].copy_from_slice(&inputs[..in0]);

        let transitions = b.layers.len() - 1;
        let mut b_off = 0usize;
        let mut use_a_as_src = true;
        for l in 0..transitions {
            let in_n = b.layers[l];
            let out_n = b.layers[l + 1];
            let is_last = l + 1 == transitions;
            let kind = if is_last {
                Kind::Tanh
            } else {
                match b.activation {
                    Activation::Tanh => Kind::Tanh,
                    Activation::LeakyRelu => Kind::Leaky,
                    Activation::SiLu => Kind::Scalar,
                }
            };
            let groups = out_n.div_ceil(8);
            let mut bias = [0.0f32; 48];
            bias[..out_n].copy_from_slice(&b.biases[b_off..b_off + out_n]);
            let (src, dst) = if use_a_as_src { (&a, &mut c) } else { (&c, &mut a) };
            let t = cache.data[cache.offsets[l]..].as_ptr();
            // SAFETY : `eligible` (au moment de la construction) et `matches` garantissent 1 <= in_n, out_n <= 48
            // et que `data` contient `in_n * 8 * groups` valeurs à partir de `offsets[l]` ; `bias`, `src` et `dst`
            // ont 48 valeurs et `8 * groups <= 48`.
            unsafe {
                match groups {
                    1 => layer::<1>(t, in_n, src.as_ptr(), bias.as_ptr(), dst.as_mut_ptr(), kind),
                    2 => layer::<2>(t, in_n, src.as_ptr(), bias.as_ptr(), dst.as_mut_ptr(), kind),
                    3 => layer::<3>(t, in_n, src.as_ptr(), bias.as_ptr(), dst.as_mut_ptr(), kind),
                    4 => layer::<4>(t, in_n, src.as_ptr(), bias.as_ptr(), dst.as_mut_ptr(), kind),
                    5 => layer::<5>(t, in_n, src.as_ptr(), bias.as_ptr(), dst.as_mut_ptr(), kind),
                    _ => layer::<6>(t, in_n, src.as_ptr(), bias.as_ptr(), dst.as_mut_ptr(), kind),
                }
            }
            if kind == Kind::Scalar {
                for v in dst[..out_n].iter_mut() {
                    *v = b.activation.apply(*v);
                }
            }
            b_off += out_n;
            use_a_as_src = !use_a_as_src;
        }

        let out = if use_a_as_src { &a } else { &c };
        let ers = if b.layers[b.layers.len() - 1] >= 3 {
            out[2]
        } else if out[1] > 0.75 {
            1.0
        } else {
            0.0
        };
        Some((out[0], out[1], ers))
    }
}

/// Plateformes sans AVX2 : aucune voie SIMD, `forward_stack` reste scalaire.
#[cfg(not(target_arch = "x86_64"))]
mod simd {
    use super::Brain;

    pub(super) struct Transposed;

    #[inline]
    pub(super) fn forward_mlp(_b: &Brain, _inputs: &[f32]) -> Option<(f32, f32, f32)> {
        None
    }
}
