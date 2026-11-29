//! Voix de synthèse de la musique : synthé soustractif polyphonique (oscillateurs à unisson détuné, sous-octave, FM
//! simple, filtre résonant à enveloppe, saturation, vibrato, glissando) et batterie synthétique (grosse caisse, caisse
//! claire, clap, charleston fermé/ouvert, toms, cymbale, impact, montée de bruit). Tout est préalloué : `note_on` et
//! `tick` ne produisent aucune allocation.

use crate::music_dsp::{midi_hz, smooth_coef, tanh_fast, Noise, Svf};
use std::f32::consts::TAU;

const MAX_UNI: usize = 5;

#[derive(Clone, Copy, Debug)]
pub enum Wave {
    Saw,
    /// Créneau de rapport cyclique donné.
    Square(f32),
    Tri,
    Sine,
    /// Modulation de fréquence à deux opérateurs : (rapport modulant/porteuse, indice).
    Fm(f32, f32),
}

/// Réglage complet d'un instrument. Les durées sont en secondes, les fréquences en Hz.
#[derive(Clone, Copy, Debug)]
pub struct Patch {
    pub wave: Wave,
    /// Nombre d'oscillateurs en unisson (1 à 5).
    pub unison: u8,
    /// Écart total de désaccord de l'unisson, en centièmes de ton.
    pub detune: f32,
    /// Ouverture stéréo de l'unisson (0 = centre, 1 = pleine largeur).
    pub width: f32,
    /// Niveau de la sinusoïde à l'octave inférieure.
    pub sub: f32,
    pub a: f32,
    pub d: f32,
    pub s: f32,
    pub r: f32,
    pub cutoff: f32,
    pub res: f32,
    /// Ouverture du filtre par l'enveloppe, en octaves (décroît vers 0).
    pub env_amt: f32,
    pub f_decay: f32,
    /// Suivi du clavier : 0 = cutoff fixe, 1 = suit la hauteur.
    pub key_track: f32,
    /// Saturation avant le filtre (1 = aucune).
    pub drive: f32,
    /// Saturation après le filtre (1 = aucune).
    pub post_drive: f32,
    pub glide: f32,
    pub vib_rate: f32,
    pub vib_depth: f32,
    pub vib_delay: f32,
    pub gain: f32,
}

impl Patch {
    pub const BASE: Patch = Patch {
        wave: Wave::Saw,
        unison: 1,
        detune: 0.0,
        width: 0.0,
        sub: 0.0,
        a: 0.004,
        d: 0.3,
        s: 0.6,
        r: 0.2,
        cutoff: 2000.0,
        res: 0.15,
        env_amt: 0.0,
        f_decay: 0.2,
        key_track: 0.0,
        drive: 1.0,
        post_drive: 1.0,
        glide: 0.0,
        vib_rate: 5.5,
        vib_depth: 0.0,
        vib_delay: 0.2,
        gain: 1.0,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Attack,
    Decay,
    Sustain,
    Release,
}

/// Une voix de synthé. Sans allocation ; `active == false` la rend gratuite.
#[derive(Clone, Debug)]
pub struct Voice {
    pub active: bool,
    stage: Stage,
    env: f32,
    a_inc: f32,
    d_coef: f32,
    r_coef: f32,
    fenv: f32,
    fenv_coef: f32,
    gate_left: i64,
    phase: [f32; MAX_UNI],
    ratio: [f32; MAX_UNI],
    gl: [f32; MAX_UNI],
    gr: [f32; MAX_UNI],
    n: usize,
    norm: f32,
    sub_phase: f32,
    sub_mul: f32,
    fm_phase: f32,
    freq: f32,
    target: f32,
    glide_coef: f32,
    vel: f32,
    svf_l: Svf,
    svf_r: Svf,
    ctr: u32,
    age: f32,
    vib_phase: f32,
    p: Patch,
}

impl Voice {
    pub fn new() -> Self {
        Self {
            active: false,
            stage: Stage::Release,
            env: 0.0,
            a_inc: 0.01,
            d_coef: 0.001,
            r_coef: 0.999,
            fenv: 0.0,
            fenv_coef: 0.999,
            gate_left: 0,
            phase: [0.0; MAX_UNI],
            ratio: [1.0; MAX_UNI],
            gl: [0.7; MAX_UNI],
            gr: [0.7; MAX_UNI],
            n: 1,
            norm: 1.0,
            sub_phase: 0.0,
            sub_mul: 0.5,
            fm_phase: 0.0,
            freq: 440.0,
            target: 440.0,
            glide_coef: 0.0,
            vel: 1.0,
            svf_l: Svf::new(),
            svf_r: Svf::new(),
            ctr: 0,
            age: 0.0,
            vib_phase: 0.0,
            p: Patch::BASE,
        }
    }

    /// Démarre une note. `gate_samples` : durée de maintien avant le relâchement ; `from_midi` : hauteur de départ
    /// d'un glissando (ignorée si le patch n'a pas de glide).
    #[allow(clippy::too_many_arguments)]
    pub fn note_on(&mut self, p: &Patch, midi: f32, vel: f32, gate_samples: i64, from_midi: Option<f32>, sr: f32, seed: u32) {
        let was_active = self.active;
        self.p = *p;
        self.n = (p.unison as usize).clamp(1, MAX_UNI);
        self.norm = 1.0 / (self.n as f32).sqrt();
        let mut h = seed.wrapping_mul(2_654_435_761).wrapping_add(0x9E37_79B9);
        for i in 0..self.n {
            let spread = if self.n == 1 { 0.0 } else { i as f32 / (self.n - 1) as f32 * 2.0 - 1.0 };
            self.ratio[i] = (spread * p.detune / 1200.0).exp2();
            let pos = (spread * p.width).clamp(-1.0, 1.0);
            let ang = (pos + 1.0) * std::f32::consts::FRAC_PI_4;
            self.gl[i] = ang.cos();
            self.gr[i] = ang.sin();
            h ^= h << 13;
            h ^= h >> 17;
            h ^= h << 5;
            self.phase[i] = if self.n > 1 { (h >> 8) as f32 / (1u32 << 24) as f32 } else { 0.0 };
        }
        self.sub_phase = 0.0;
        self.fm_phase = 0.0;
        self.target = midi_hz(midi);
        // la sous-octave n'a de sens que si elle reste audible (au-dessus de ~40 Hz) ; sinon on renforce le fondamental
        self.sub_mul = if self.target * 0.5 >= 40.0 { 0.5 } else { 1.0 };
        self.freq = match from_midi {
            Some(m) if p.glide > 0.0 => midi_hz(m),
            _ => self.target,
        };
        self.glide_coef = if p.glide > 0.0 { smooth_coef(p.glide / 3.0, sr) } else { 0.0 };
        self.vel = vel;
        self.a_inc = 1.0 / (p.a.max(0.002) * sr);
        self.d_coef = smooth_coef((p.d / 3.0).max(0.002), sr);
        self.r_coef = (-1.0 / ((p.r / 4.0).max(0.002) * sr)).exp();
        self.fenv = 1.0;
        self.fenv_coef = (-1.0 / (p.f_decay.max(0.005) * sr)).exp();
        self.gate_left = gate_samples.max(1);
        self.stage = Stage::Attack;
        if !was_active {
            self.env = 0.0;
            self.svf_l.reset();
            self.svf_r.reset();
        }
        self.ctr = 0;
        self.age = 0.0;
        self.vib_phase = 0.0;
        self.active = true;
    }

    /// Relâche immédiatement la note (la queue de relâchement du patch s'applique).
    pub fn release(&mut self) {
        if self.active {
            self.stage = Stage::Release;
        }
    }

    pub fn level(&self) -> f32 {
        if self.active { self.env } else { 0.0 }
    }

    /// Un échantillon stéréo. `cut_mul` : multiplicateur de fréquence de coupure fourni par l'automation.
    #[inline]
    pub fn tick(&mut self, inv_sr: f32, sr: f32, cut_mul: f32) -> (f32, f32) {
        if !self.active {
            return (0.0, 0.0);
        }
        if self.stage != Stage::Release {
            self.gate_left -= 1;
            if self.gate_left <= 0 {
                self.stage = Stage::Release;
            }
        }
        match self.stage {
            Stage::Attack => {
                self.env += self.a_inc;
                if self.env >= 1.0 {
                    self.env = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.env += (self.p.s - self.env) * self.d_coef;
                if (self.env - self.p.s).abs() < 2e-4 {
                    self.env = self.p.s;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => {
                if self.p.s < 1e-3 {
                    self.active = false;
                    return (0.0, 0.0);
                }
            }
            Stage::Release => {
                self.env *= self.r_coef;
                if self.env < 1e-4 {
                    self.active = false;
                    self.env = 0.0;
                    return (0.0, 0.0);
                }
            }
        }
        self.fenv *= self.fenv_coef;
        if self.glide_coef > 0.0 {
            self.freq += (self.target - self.freq) * self.glide_coef;
        } else {
            self.freq = self.target;
        }
        self.age += inv_sr;
        let mut f = self.freq;
        if self.p.vib_depth > 0.0 {
            self.vib_phase += self.p.vib_rate * inv_sr;
            if self.vib_phase >= 1.0 {
                self.vib_phase -= 1.0;
            }
            let amt = ((self.age - self.p.vib_delay) * 3.0).clamp(0.0, 1.0);
            f *= 1.0 + self.p.vib_depth * amt * (self.vib_phase * TAU).sin() * 0.000_578;
        }

        let mut l = 0.0f32;
        let mut r = 0.0f32;
        for i in 0..self.n {
            let dt = f * self.ratio[i] * inv_sr;
            let mut ph = self.phase[i] + dt;
            if ph >= 1.0 {
                ph -= 1.0;
            }
            self.phase[i] = ph;
            let s = match self.p.wave {
                Wave::Saw => crate::music_dsp::saw_blep(ph, dt),
                Wave::Square(pw) => crate::music_dsp::square_blep(ph, dt, pw),
                Wave::Tri => crate::music_dsp::tri_wave(ph),
                Wave::Sine => (ph * TAU).sin(),
                Wave::Fm(ratio, index) => {
                    self.fm_phase += dt * ratio;
                    if self.fm_phase >= 1.0 {
                        self.fm_phase -= 1.0;
                    }
                    let idx = index * (0.25 + 0.75 * self.fenv);
                    ((ph + idx * (self.fm_phase * TAU).sin() * 0.159) * TAU).sin()
                }
            };
            l += s * self.gl[i];
            r += s * self.gr[i];
        }
        l *= self.norm;
        r *= self.norm;
        if self.p.sub > 0.0 {
            self.sub_phase += f * self.sub_mul * inv_sr;
            if self.sub_phase >= 1.0 {
                self.sub_phase -= 1.0;
            }
            let s = (self.sub_phase * TAU).sin() * self.p.sub;
            l += s;
            r += s;
        }
        if self.p.drive > 1.01 {
            l = tanh_fast(l * self.p.drive);
            r = tanh_fast(r * self.p.drive);
        }
        if self.ctr & 15 == 0 {
            let kt = if self.p.key_track > 0.0 { (f * (1.0 / 261.63)).powf(self.p.key_track) } else { 1.0 };
            let fc = self.p.cutoff * kt * (self.p.env_amt * self.fenv).exp2() * cut_mul;
            self.svf_l.set(fc, self.p.res, sr);
            let c = self.svf_l;
            self.svf_r.copy_coefs(&c);
        }
        self.ctr = self.ctr.wrapping_add(1);
        l = self.svf_l.lp(l);
        r = self.svf_r.lp(r);
        if self.p.post_drive > 1.01 {
            l = tanh_fast(l * self.p.post_drive);
            r = tanh_fast(r * self.p.post_drive);
        }
        let amp = self.env * self.vel * self.p.gain;
        (l * amp, r * amp)
    }
}

impl Default for Voice {
    fn default() -> Self {
        Self::new()
    }
}

/// Ensemble de voix partageant un patch ; allocation circulaire, vol de la voix la plus faible si tout est pris.
#[derive(Clone, Debug)]
pub struct Pool {
    voices: Vec<Voice>,
    pub patch: Patch,
    counter: u32,
    last_midi: f32,
}

impl Pool {
    pub fn new(n: usize, patch: Patch) -> Self {
        Self { voices: vec![Voice::new(); n.max(1)], patch, counter: 0, last_midi: 60.0 }
    }

    pub fn note_on(&mut self, midi: f32, vel: f32, gate_samples: i64, sr: f32) {
        self.counter = self.counter.wrapping_add(1);
        let idx = match self.voices.iter().position(|v| !v.active) {
            Some(i) => i,
            None => self
                .voices
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.level().total_cmp(&b.1.level()))
                .map(|(i, _)| i)
                .unwrap_or(0),
        };
        let from = Some(self.last_midi);
        let p = self.patch;
        self.voices[idx].note_on(&p, midi, vel, gate_samples, from, sr, self.counter);
        self.last_midi = midi;
    }

    #[inline]
    pub fn tick(&mut self, inv_sr: f32, sr: f32, cut_mul: f32) -> (f32, f32) {
        let mut l = 0.0;
        let mut r = 0.0;
        for v in self.voices.iter_mut() {
            if v.active {
                let (a, b) = v.tick(inv_sr, sr, cut_mul);
                l += a;
                r += b;
            }
        }
        (l, r)
    }

    pub fn release_all(&mut self) {
        self.voices.iter_mut().for_each(Voice::release);
    }

    pub fn silence(&mut self) {
        self.voices.iter_mut().for_each(|v| v.active = false);
    }

    pub fn active_count(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Batterie
// ------------------------------------------------------------------------------------------------------------------

/// Réglage de la batterie d'un morceau.
#[derive(Clone, Copy, Debug)]
pub struct Kit {
    pub kick_f0: f32,
    pub kick_f1: f32,
    pub kick_pitch_tau: f32,
    pub kick_tau: f32,
    pub kick_click: f32,
    pub kick_drive: f32,
    pub snare_f: f32,
    pub snare_body: f32,
    pub snare_noise: f32,
    pub snare_tau: f32,
    pub snare_hp: f32,
    pub clap_tau: f32,
    pub clap_f: f32,
    pub hat_hp: f32,
    pub hat_tau: f32,
    pub ohat_tau: f32,
    pub tom_f: f32,
    pub tom_tau: f32,
    pub crash_tau: f32,
}

impl Kit {
    pub const BASE: Kit = Kit {
        kick_f0: 150.0,
        kick_f1: 46.0,
        kick_pitch_tau: 0.035,
        kick_tau: 0.22,
        kick_click: 0.3,
        kick_drive: 1.6,
        snare_f: 190.0,
        snare_body: 0.55,
        snare_noise: 0.7,
        snare_tau: 0.13,
        snare_hp: 1800.0,
        clap_tau: 0.12,
        clap_f: 1250.0,
        hat_hp: 7500.0,
        hat_tau: 0.03,
        ohat_tau: 0.22,
        tom_f: 110.0,
        tom_tau: 0.2,
        crash_tau: 1.6,
    };
}

#[derive(Clone, Copy, Debug)]
pub enum DrumHit {
    Kick,
    Snare,
    Clap,
    Hat,
    OpenHat,
    Tom(u8),
    Crash,
    Impact,
}

/// Sorties de la batterie, séparées pour que le mélangeur puisse leur donner des départs d'effets différents.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrumOut {
    pub kick: f32,
    pub snare: f32,
    pub hat: f32,
    pub toms: f32,
    pub crash: f32,
    pub impact: f32,
    pub riser: f32,
}

/// Batterie complète : un seul exemplaire de chaque voix (une nouvelle frappe interrompt la précédente, comme une
/// boîte à rythmes), avec coupure du charleston ouvert par le fermé.
#[derive(Clone, Debug)]
pub struct Drums {
    sr: f32,
    inv_sr: f32,
    kit: Kit,
    noise: Noise,
    // grosse caisse
    k_on: bool,
    k_phase: f32,
    k_pe: f32,
    k_ae: f32,
    k_click: f32,
    k_vel: f32,
    // caisse claire
    s_on: bool,
    s_phase: f32,
    s_pe: f32,
    s_be: f32,
    s_ne: f32,
    s_vel: f32,
    s_hp: Svf,
    s_lp: Svf,
    // clap
    c_on: bool,
    c_age: f32,
    c_vel: f32,
    c_bp: Svf,
    // charlestons
    h_env: f32,
    h_vel: f32,
    o_env: f32,
    o_vel: f32,
    o_coef: f32,
    h_hp: Svf,
    h_lp: Svf,
    // toms
    t_on: [bool; 3],
    t_phase: [f32; 3],
    t_pe: [f32; 3],
    t_ae: [f32; 3],
    t_vel: [f32; 3],
    // cymbale
    cr_env: f32,
    cr_vel: f32,
    cr_hp: Svf,
    cr_lp: Svf,
    // impact
    im_on: bool,
    im_phase: f32,
    im_pe: f32,
    im_ae: f32,
    im_vel: f32,
    // montée de bruit
    ris_level: f32,
    ris_prog: f32,
    ris_bp: Svf,
    ris_lp: Svf,
    ctr: u32,
    // coefficients dérivés du kit
    k_pc: f32,
    k_ac: f32,
    s_bc: f32,
    s_nc: f32,
    h_c: f32,
    o_c: f32,
    t_ac: f32,
    cr_c: f32,
}

impl Drums {
    pub fn new(sr: f32, kit: Kit, seed: u32) -> Self {
        let dec = |tau: f32| (-1.0 / (tau.max(0.002) * sr)).exp();
        let mut h_hp = Svf::new();
        h_hp.set(kit.hat_hp, 0.25, sr);
        let mut s_hp = Svf::new();
        s_hp.set(kit.snare_hp, 0.2, sr);
        let mut s_lp = Svf::new();
        s_lp.set(9500.0, 0.1, sr);
        let mut h_lp = Svf::new();
        h_lp.set(15000.0, 0.1, sr);
        let mut cr_lp = Svf::new();
        cr_lp.set(13000.0, 0.1, sr);
        let mut c_bp = Svf::new();
        c_bp.set(kit.clap_f, 0.45, sr);
        let mut cr_hp = Svf::new();
        cr_hp.set(5200.0, 0.3, sr);
        Self {
            sr,
            inv_sr: 1.0 / sr,
            kit,
            noise: Noise::new(seed),
            k_on: false,
            k_phase: 0.0,
            k_pe: 0.0,
            k_ae: 0.0,
            k_click: 0.0,
            k_vel: 1.0,
            s_on: false,
            s_phase: 0.0,
            s_pe: 0.0,
            s_be: 0.0,
            s_ne: 0.0,
            s_vel: 1.0,
            s_hp,
            s_lp,
            c_on: false,
            c_age: 0.0,
            c_vel: 1.0,
            c_bp,
            h_env: 0.0,
            h_vel: 1.0,
            o_env: 0.0,
            o_vel: 1.0,
            o_coef: dec(kit.ohat_tau),
            h_hp,
            h_lp,
            t_on: [false; 3],
            t_phase: [0.0; 3],
            t_pe: [0.0; 3],
            t_ae: [0.0; 3],
            t_vel: [1.0; 3],
            cr_env: 0.0,
            cr_vel: 1.0,
            cr_hp,
            cr_lp,
            im_on: false,
            im_phase: 0.0,
            im_pe: 0.0,
            im_ae: 0.0,
            im_vel: 1.0,
            ris_level: 0.0,
            ris_prog: 0.0,
            ris_bp: Svf::new(),
            ris_lp: Svf::new(),
            ctr: 0,
            k_pc: dec(kit.kick_pitch_tau),
            k_ac: dec(kit.kick_tau),
            s_bc: dec(0.07),
            s_nc: dec(kit.snare_tau),
            h_c: dec(kit.hat_tau),
            o_c: dec(kit.ohat_tau),
            t_ac: dec(kit.tom_tau),
            cr_c: dec(kit.crash_tau),
        }
    }

    pub fn silence(&mut self) {
        self.k_on = false;
        self.s_on = false;
        self.c_on = false;
        self.h_env = 0.0;
        self.o_env = 0.0;
        self.t_on = [false; 3];
        self.cr_env = 0.0;
        self.im_on = false;
        self.ris_level = 0.0;
    }

    pub fn hit(&mut self, h: DrumHit, vel: f32) {
        match h {
            DrumHit::Kick => {
                self.k_on = true;
                self.k_phase = 0.0;
                self.k_pe = 1.0;
                self.k_ae = 1.0;
                self.k_click = 1.0;
                self.k_vel = vel;
            }
            DrumHit::Snare => {
                self.s_on = true;
                self.s_phase = 0.0;
                self.s_pe = 1.0;
                self.s_be = 1.0;
                self.s_ne = 1.0;
                self.s_vel = vel;
            }
            DrumHit::Clap => {
                self.c_on = true;
                self.c_age = 0.0;
                self.c_vel = vel;
            }
            DrumHit::Hat => {
                self.h_env = 1.0;
                self.h_vel = vel;
                // le fermé coupe l'ouvert, comme sur une vraie pédale
                self.o_coef = (-1.0 / (0.012 * self.sr)).exp();
            }
            DrumHit::OpenHat => {
                self.o_env = 1.0;
                self.o_vel = vel;
                self.o_coef = self.o_c;
            }
            DrumHit::Tom(i) => {
                let i = (i as usize).min(2);
                self.t_on[i] = true;
                self.t_phase[i] = 0.0;
                self.t_pe[i] = 1.0;
                self.t_ae[i] = 1.0;
                self.t_vel[i] = vel;
            }
            DrumHit::Crash => {
                self.cr_env = 1.0;
                self.cr_vel = vel;
            }
            DrumHit::Impact => {
                self.im_on = true;
                self.im_phase = 0.0;
                self.im_pe = 1.0;
                self.im_ae = 1.0;
                self.im_vel = vel;
            }
        }
    }

    /// Montée de bruit : `progress` ∈ [0, 1] (avancement de la section), `level` ∈ [0, 1].
    pub fn set_riser(&mut self, progress: f32, level: f32) {
        self.ris_prog = progress.clamp(0.0, 1.0);
        self.ris_level = level.clamp(0.0, 1.0);
    }

    #[inline]
    pub fn tick(&mut self) -> DrumOut {
        let mut o = DrumOut::default();
        let kit = self.kit;
        let n = self.noise.tick();

        if self.k_on {
            self.k_pe *= self.k_pc;
            self.k_ae *= self.k_ac;
            self.k_click *= 0.9;
            let f = kit.kick_f1 + (kit.kick_f0 - kit.kick_f1) * self.k_pe;
            self.k_phase += f * self.inv_sr;
            if self.k_phase >= 1.0 {
                self.k_phase -= 1.0;
            }
            let body = (self.k_phase * TAU).sin() * self.k_ae;
            let click = n * self.k_click * kit.kick_click;
            o.kick = tanh_fast((body + click) * kit.kick_drive) * self.k_vel * 0.95;
            if self.k_ae < 1e-4 {
                self.k_on = false;
            }
        }

        if self.s_on {
            self.s_pe *= 0.9985;
            self.s_be *= self.s_bc;
            self.s_ne *= self.s_nc;
            let f = kit.snare_f * (1.0 + 0.9 * self.s_pe * self.s_pe);
            self.s_phase += f * self.inv_sr;
            if self.s_phase >= 1.0 {
                self.s_phase -= 1.0;
            }
            let body = (self.s_phase * TAU).sin() * self.s_be * kit.snare_body;
            let noise = self.s_lp.lp(self.s_hp.hp(n)) * self.s_ne * kit.snare_noise;
            o.snare += tanh_fast((body + noise) * 1.4) * self.s_vel * 0.8;
            if self.s_ne < 1e-4 && self.s_be < 1e-4 {
                self.s_on = false;
            }
        }

        if self.c_on {
            let t = self.c_age;
            self.c_age += self.inv_sr;
            let env = if t < 0.033 {
                let ph = (t / 0.011).fract();
                (1.0 - ph).powi(2) * 0.8
            } else {
                0.55 * (-(t - 0.033) / kit.clap_tau).exp()
            };
            let (_, bp, _) = self.c_bp.process(n);
            o.snare += bp * env * 0.95 * self.c_vel;
            if t > 0.033 + kit.clap_tau * 8.0 {
                self.c_on = false;
            }
        }

        if self.h_env > 1e-4 || self.o_env > 1e-4 {
            let hp = self.h_lp.lp(self.h_hp.hp(n));
            if self.h_env > 1e-4 {
                self.h_env *= self.h_c;
                o.hat += hp * self.h_env * self.h_vel * 0.55;
            }
            if self.o_env > 1e-4 {
                self.o_env *= self.o_coef;
                o.hat += hp * self.o_env * self.o_vel * 0.5;
            }
        }

        for i in 0..3 {
            if self.t_on[i] {
                self.t_pe[i] *= 0.9993;
                self.t_ae[i] *= self.t_ac;
                let base = kit.tom_f * [0.72, 1.0, 1.42][i];
                let f = base * (1.0 + 0.6 * self.t_pe[i]);
                self.t_phase[i] += f * self.inv_sr;
                if self.t_phase[i] >= 1.0 {
                    self.t_phase[i] -= 1.0;
                }
                o.toms += ((self.t_phase[i] * TAU).sin() + n * 0.06 * self.t_ae[i]) * self.t_ae[i] * self.t_vel[i] * 0.85;
                if self.t_ae[i] < 1e-4 {
                    self.t_on[i] = false;
                }
            }
        }

        if self.cr_env > 1e-4 {
            self.cr_env *= self.cr_c;
            o.crash = self.cr_lp.lp(self.cr_hp.hp(n)) * self.cr_env * self.cr_vel * 0.5;
        }

        if self.im_on {
            self.im_pe *= 0.99993;
            self.im_ae *= 0.99997;
            let f = 26.0 + 55.0 * self.im_pe * self.im_pe;
            self.im_phase += f * self.inv_sr;
            if self.im_phase >= 1.0 {
                self.im_phase -= 1.0;
            }
            o.impact = tanh_fast((self.im_phase * TAU).sin() * 1.5) * self.im_ae * self.im_vel * 0.8;
            if self.im_ae < 1e-4 {
                self.im_on = false;
            }
        }

        if self.ris_level > 0.002 {
            if self.ctr & 15 == 0 {
                let fc = 250.0 * (self.ris_prog * 5.2).exp();
                self.ris_bp.set(fc, 0.55, self.sr);
                self.ris_lp.set(fc * 1.8, 0.1, self.sr);
            }
            let bp = self.ris_bp.bp(n);
            let bp = self.ris_lp.lp(bp);
            o.riser = bp * self.ris_level * (0.15 + 0.85 * self.ris_prog * self.ris_prog) * 2.0;
        }
        self.ctr = self.ctr.wrapping_add(1);
        o
    }
}
