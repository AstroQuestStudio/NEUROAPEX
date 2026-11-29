//! Briques de traitement du signal de la musique procédurale : bruit, filtre à variables d'état, oscillateurs sans
//! repliement (polyBLEP), réverbération à réseau de lignes à retard (FDN), delay en ping-pong, compresseur de bus et
//! limiteur doux. Aucune dépendance à la carte son, aucune allocation après la construction : tout est utilisable
//! tel quel dans un callback audio, et testable hors-ligne.

use std::f32::consts::{PI, TAU};

/// Fréquence (Hz) d'une note MIDI (69 = La 440 Hz), éventuellement fractionnaire.
#[inline]
pub fn midi_hz(m: f32) -> f32 {
    440.0 * ((m - 69.0) * (1.0 / 12.0)).exp2()
}

/// Coefficient de lissage « un pôle » pour une constante de temps `tau` (s) à la fréquence d'échantillonnage `sr`.
#[inline]
pub fn smooth_coef(tau: f32, sr: f32) -> f32 {
    1.0 - (-1.0 / (tau.max(1e-4) * sr)).exp()
}

/// Neutralise les nombres dénormaux (très lents sur certains processeurs) dans les boucles de rétroaction.
#[inline]
pub fn flush(x: f32) -> f32 {
    if x.abs() < 1e-18 { 0.0 } else { x }
}

/// Bruit blanc déterministe (xorshift32), sortie dans [-1, 1).
#[derive(Clone, Debug)]
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Self(seed | 1)
    }
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32) * (2.0 / 4_294_967_296.0) - 1.0
    }
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.tick();
        self.0
    }
}

/// Filtre à variables d'état « TPT » (Zavalishin) : stable jusqu'à presque Nyquist, modulable à chaque échantillon.
#[derive(Clone, Copy, Debug, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl Svf {
    pub fn new() -> Self {
        let mut s = Self::default();
        s.set(1000.0, 0.1, 44_100.0);
        s
    }

    /// `res` ∈ [0, 1] : 0 = amorti (Q ≈ 0,5), 1 = au bord de l'auto-oscillation.
    #[inline]
    pub fn set(&mut self, cutoff: f32, res: f32, sr: f32) {
        let fc = cutoff.clamp(18.0, sr * 0.45);
        let g = (PI * fc / sr).tan();
        self.k = 2.0 - 1.96 * res.clamp(0.0, 1.0);
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    /// Renvoie (passe-bas, passe-bande, passe-haut).
    #[inline]
    pub fn process(&mut self, v0: f32) -> (f32, f32, f32) {
        let v3 = v0 - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = flush(2.0 * v1 - self.ic1);
        self.ic2 = flush(2.0 * v2 - self.ic2);
        (v2, v1, v0 - self.k * v1 - v2)
    }

    #[inline]
    pub fn lp(&mut self, v0: f32) -> f32 {
        self.process(v0).0
    }

    #[inline]
    pub fn hp(&mut self, v0: f32) -> f32 {
        self.process(v0).2
    }

    #[inline]
    pub fn bp(&mut self, v0: f32) -> f32 {
        self.process(v0).1
    }

    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// Reprend les coefficients d'un autre filtre (pour filtrer deux canaux sans recalculer la tangente).
    #[inline]
    pub fn copy_coefs(&mut self, o: &Svf) {
        self.a1 = o.a1;
        self.a2 = o.a2;
        self.a3 = o.a3;
        self.k = o.k;
    }
}

/// tanh rationnel (Padé), exact en ±3 et borné : assez fidèle pour la saturation, bien moins cher que `tanh`.
#[inline]
pub fn tanh_fast(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

/// Résidu polyBLEP : corrige la discontinuité d'une dent de scie ou d'un créneau pour supprimer le repliement.
#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// Dent de scie sans repliement ; `phase` ∈ [0, 1), `dt` = fréquence / échantillonnage.
#[inline]
pub fn saw_blep(phase: f32, dt: f32) -> f32 {
    2.0 * phase - 1.0 - poly_blep(phase, dt)
}

/// Créneau sans repliement de rapport cyclique `pw`.
#[inline]
pub fn square_blep(phase: f32, dt: f32, pw: f32) -> f32 {
    let mut v = if phase < pw { 1.0 } else { -1.0 };
    v += poly_blep(phase, dt);
    let mut p2 = phase + 1.0 - pw;
    if p2 >= 1.0 {
        p2 -= 1.0;
    }
    v -= poly_blep(p2, dt);
    v
}

/// Triangle (naïf : ses harmoniques décroissent assez vite pour ne pas se replier de façon audible).
#[inline]
pub fn tri_wave(phase: f32) -> f32 {
    1.0 - 4.0 * (phase - 0.5).abs()
}

#[inline]
pub fn sine(phase: f32) -> f32 {
    (phase * TAU).sin()
}

/// Ligne à retard simple (tampon circulaire) à lecture entière.
#[derive(Clone, Debug)]
struct Line {
    buf: Vec<f32>,
    pos: usize,
}

impl Line {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(2)], pos: 0 }
    }
    #[inline]
    fn read(&self) -> f32 {
        self.buf[self.pos]
    }
    #[inline]
    fn write_advance(&mut self, v: f32) {
        self.buf[self.pos] = v;
        self.pos += 1;
        if self.pos >= self.buf.len() {
            self.pos = 0;
        }
    }
    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|x| *x = 0.0);
        self.pos = 0;
    }
}

/// Passe-tout de Schroeder (diffusion).
#[derive(Clone, Debug)]
struct Allpass {
    line: Line,
    g: f32,
}

impl Allpass {
    fn new(len: usize, g: f32) -> Self {
        Self { line: Line::new(len), g }
    }
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let d = self.line.read();
        let y = d - self.g * x;
        self.line.write_advance(flush(x + self.g * y));
        y
    }
}

/// Réverbération stéréo à réseau de huit lignes à retard (matrice de Hadamard), amortissement des aigus par ligne,
/// pré-retard et diffusion d'entrée. Donne une queue dense et lisse, sans le « tintement » des peignes de Schroeder.
#[derive(Clone, Debug)]
pub struct Reverb {
    lines: Vec<Line>,
    damp_state: [f32; 8],
    damp_k: f32,
    gain: [f32; 8],
    pre: Line,
    ap_in: [Allpass; 2],
    ap_in_r: [Allpass; 2],
    hp_l: f32,
    hp_r: f32,
    hp_k: f32,
}

const FDN_LEN: [f32; 8] = [1327.0, 1693.0, 1951.0, 2203.0, 2467.0, 2713.0, 3001.0, 3299.0];
const FDN_IN: [f32; 8] = [1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0];

impl Reverb {
    /// `rt60` : durée de queue (s) ; `size` : échelle des retards (1 = salle moyenne) ; `damping` ∈ [0, 1] : perte
    /// des aigus dans la queue ; `predelay` en secondes.
    pub fn new(sr: f32, rt60: f32, size: f32, damping: f32, predelay: f32) -> Self {
        let scale = sr / 44_100.0 * size.max(0.3);
        let mut lines = Vec::with_capacity(8);
        let mut gain = [0.0f32; 8];
        for i in 0..8 {
            let len = (FDN_LEN[i] * scale).round() as usize;
            lines.push(Line::new(len));
            gain[i] = 10f32.powf(-3.0 * (len as f32 / sr) / rt60.max(0.2));
        }
        let ap = |n: f32, g: f32| Allpass::new((n * sr / 44_100.0) as usize, g);
        Self {
            lines,
            damp_state: [0.0; 8],
            damp_k: (1.0 - damping.clamp(0.0, 0.98)).max(0.02),
            gain,
            pre: Line::new((predelay * sr) as usize + 2),
            ap_in: [ap(142.0, 0.6), ap(107.0, 0.6)],
            ap_in_r: [ap(167.0, 0.6), ap(121.0, 0.6)],
            hp_l: 0.0,
            hp_r: 0.0,
            hp_k: 1.0 - (-TAU * 150.0 / sr).exp(),
        }
    }

    pub fn clear(&mut self) {
        self.lines.iter_mut().for_each(Line::clear);
        self.damp_state = [0.0; 8];
        self.pre.clear();
    }

    /// Entrée stéréo → sortie stéréo 100 % humide (le mélange sec/humide est fait par l'appelant).
    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let pre_out = self.pre.read();
        self.pre.write_advance((l + r) * 0.5);
        let mut x = pre_out;
        for a in self.ap_in.iter_mut() {
            x = a.process(x);
        }
        let mut xr = pre_out;
        for a in self.ap_in_r.iter_mut() {
            xr = a.process(xr);
        }
        let mut v = [0.0f32; 8];
        for (i, vi) in v.iter_mut().enumerate() {
            let raw = self.lines[i].read();
            self.damp_state[i] = flush(self.damp_state[i] + (raw - self.damp_state[i]) * self.damp_k);
            *vi = self.damp_state[i] * self.gain[i];
        }
        let out_l = (v[0] - v[2] + v[4] - v[6]) * 0.42;
        let out_r = (v[1] - v[3] + v[5] - v[7]) * 0.42;
        // Hadamard 8×8 (orthogonale une fois normalisée : aucune énergie ajoutée par le mélange).
        let mut m = v;
        for s in [1usize, 2, 4] {
            let mut i = 0;
            while i < 8 {
                for j in i..i + s {
                    let a = m[j];
                    let b = m[j + s];
                    m[j] = a + b;
                    m[j + s] = a - b;
                }
                i += 2 * s;
            }
        }
        const N: f32 = 0.353_553_4;
        for i in 0..8 {
            let inp = if i % 2 == 0 { x } else { xr };
            self.lines[i].write_advance(flush(m[i] * N + inp * FDN_IN[i] * 0.5));
        }
        // Coupe-bas de la queue : garde les basses nettes.
        self.hp_l += (out_l - self.hp_l) * self.hp_k;
        self.hp_r += (out_r - self.hp_r) * self.hp_k;
        (out_l - self.hp_l, out_r - self.hp_r)
    }
}

/// Delay stéréo en ping-pong, synchronisé sur le tempo, avec filtre passe-bas dans la boucle de rétroaction.
#[derive(Clone, Debug)]
pub struct PingPong {
    l: Line,
    r: Line,
    fb: f32,
    lp_l: f32,
    lp_r: f32,
    lp_k: f32,
}

impl PingPong {
    pub fn new(sr: f32, delay_s: f32, feedback: f32, damp_hz: f32) -> Self {
        let n = (delay_s * sr).round().max(8.0) as usize;
        Self {
            l: Line::new(n),
            r: Line::new(n),
            fb: feedback.clamp(0.0, 0.9),
            lp_l: 0.0,
            lp_r: 0.0,
            lp_k: 1.0 - (-TAU * damp_hz / sr).exp(),
        }
    }

    pub fn clear(&mut self) {
        self.l.clear();
        self.r.clear();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }

    #[inline]
    pub fn process(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let dl = self.l.read();
        let dr = self.r.read();
        self.lp_l += (dl - self.lp_l) * self.lp_k;
        self.lp_r += (dr - self.lp_r) * self.lp_k;
        self.l.write_advance(flush((in_l + in_r) * 0.5 + self.lp_r * self.fb));
        self.r.write_advance(flush(self.lp_l * self.fb));
        (dl, dr)
    }
}

/// Compresseur de bus stéréo lié, à détection de crête.
#[derive(Clone, Debug)]
pub struct BusComp {
    env: f32,
    atk: f32,
    rel: f32,
    thr: f32,
    slope: f32,
    pub makeup: f32,
}

impl BusComp {
    pub fn new(sr: f32, threshold: f32, ratio: f32, attack_s: f32, release_s: f32, makeup: f32) -> Self {
        Self {
            env: 0.0,
            atk: (-1.0 / (attack_s * sr)).exp(),
            rel: (-1.0 / (release_s * sr)).exp(),
            thr: threshold,
            slope: 1.0 / ratio.max(1.0) - 1.0,
            makeup,
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let pk = l.abs().max(r.abs());
        let c = if pk > self.env { self.atk } else { self.rel };
        self.env = flush(pk + (self.env - pk) * c);
        let g = if self.env > self.thr { (self.env / self.thr).powf(self.slope) } else { 1.0 };
        (l * g * self.makeup, r * g * self.makeup)
    }
}

/// Limiteur de crête : attaque instantanée, relâchement lent. Le dernier filet reste `soft_limit`.
#[derive(Clone, Debug)]
pub struct Limiter {
    gain: f32,
    rel: f32,
    ceiling: f32,
}

impl Limiter {
    pub fn new(sr: f32, ceiling: f32, release_s: f32) -> Self {
        Self { gain: 1.0, rel: (-1.0 / (release_s * sr)).exp(), ceiling }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let pk = l.abs().max(r.abs());
        let need = if pk > self.ceiling { self.ceiling / pk } else { 1.0 };
        if need < self.gain {
            self.gain = need;
        } else {
            self.gain = 1.0 + (self.gain - 1.0) * self.rel;
        }
        (l * self.gain, r * self.gain)
    }
}

/// Écrêtage doux : identité sous 0,6, puis compression asymptotique vers 0,985 (jamais d'écrêtage dur).
#[inline]
pub fn soft_limit(x: f32) -> f32 {
    const T: f32 = 0.6;
    let a = x.abs();
    if a <= T {
        x
    } else {
        let y = T + (0.985 - T) * ((a - T) / (0.985 - T)).tanh();
        y.copysign(x)
    }
}

/// Filtre anti-continu (passe-haut du premier ordre à ~10 Hz).
#[derive(Clone, Copy, Debug, Default)]
pub struct DcBlock {
    x1: f32,
    y1: f32,
}

impl DcBlock {
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = x - self.x1 + 0.9993 * self.y1;
        self.x1 = x;
        self.y1 = flush(y);
        y
    }
}
