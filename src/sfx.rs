//! Effets sonores de l'interface et de la course (clic, tour, record, crash, feux de départ, élimination), synthétisés
//! dans la **tonalité du morceau en cours** : les notes des signaux viennent de la gamme du morceau, si bien qu'un
//! tour bouclé ou un record sonne comme un accent de la musique plutôt que comme un bip posé dessus.
//!
//! Pur et sans allocation : un échantillon stéréo à la fois, testable hors carte son.

use crate::music_dsp::{midi_hz, Noise};
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SfxKind {
    Click = 0,
    Lap = 1,
    Record = 2,
    Crash = 3,
    BeepRed = 4,
    BeepGo = 5,
    Elim = 6,
}

impl SfxKind {
    pub const ALL: [SfxKind; 7] = [
        SfxKind::Click,
        SfxKind::Lap,
        SfxKind::Record,
        SfxKind::Crash,
        SfxKind::BeepRed,
        SfxKind::BeepGo,
        SfxKind::Elim,
    ];

    fn duration(self) -> f32 {
        match self {
            SfxKind::Click => 0.07,
            SfxKind::Lap => 1.3,
            SfxKind::Record => 2.0,
            SfxKind::Crash => 0.30,
            SfxKind::BeepRed => 0.28,
            SfxKind::BeepGo => 0.75,
            SfxKind::Elim => 0.6,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Slot {
    t: f32,
    on: bool,
}

pub struct Sfx {
    isr: f32,
    key: u8,
    minor: bool,
    slots: [Slot; 7],
    noise: Noise,
    lp: f32,
}

/// Gain commun des effets : ils doivent rester audibles par-dessus une musique à pleine densité (RMS ≈ −13 dBFS avant
/// réglage de volume) et par-dessus le moteur.
const SFX_GAIN: f32 = 1.8;

/// Cloche douce : sinusoïde + harmonique 2 qui meurt plus vite, attaque de 1,5 ms (pas de clic).
#[inline]
fn bell(t: f32, hz: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let att = 1.0 - (-t * 700.0).exp();
    let p = TAU * hz * t;
    (p.sin() + 0.32 * (2.0 * p).sin() * (-t * decay * 0.8).exp() + 0.12 * (3.0 * p).sin() * (-t * decay * 1.6).exp())
        * att
        * (-t * decay).exp()
}

#[inline]
fn pan(l: &mut f32, r: &mut f32, s: f32, p: f32) {
    let a = (p.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    *l += s * a.cos();
    *r += s * a.sin();
}

impl Sfx {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            isr: 1.0 / sample_rate.max(8000.0),
            key: 45,
            minor: true,
            slots: [Slot::default(); 7],
            noise: Noise::new(0xC0FF_EE11),
            lp: 0.0,
        }
    }

    /// Tonalité courante (tonique MIDI, tierce mineure ?).
    pub fn set_key(&mut self, key_midi: u8, minor: bool) {
        self.key = key_midi;
        self.minor = minor;
    }

    pub fn trigger(&mut self, kind: SfxKind) {
        self.slots[kind as usize] = Slot { t: 0.0, on: true };
    }

    /// Hauteur (Hz) d'un degré d'accord de la tonalité : 0 tonique, 1 tierce, 2 quinte, 3 octave, 4 tierce haute…
    fn tone(&self, deg: i32, octave: i32) -> f32 {
        let third = if self.minor { 3 } else { 4 };
        let offs = [0, third, 7, 12, 12 + third, 19, 24];
        let o = offs[(deg.max(0) as usize).min(6)];
        midi_hz(self.key as f32 + 24.0 + 12.0 * octave as f32 + o as f32)
    }

    pub fn next_frame(&mut self) -> (f32, f32) {
        let mut l = 0.0f32;
        let mut r = 0.0f32;
        let isr = self.isr;
        for kind in SfxKind::ALL {
            let i = kind as usize;
            if !self.slots[i].on {
                continue;
            }
            let t = self.slots[i].t;
            match kind {
                SfxKind::Click => {
                    let f = self.tone(2, 1);
                    let env = (1.0 - (-t * 1500.0).exp()) * (-t * 100.0).exp();
                    let s = (TAU * f * t).sin() * env * 0.13;
                    pan(&mut l, &mut r, s, 0.0);
                }
                SfxKind::Lap => {
                    // arpège de l'accord de tonique, monté dans l'espace stéréo
                    for (k, deg) in [0, 1, 2, 3].into_iter().enumerate() {
                        let s = bell(t - k as f32 * 0.055, self.tone(deg, 0), 4.5) * 0.15;
                        pan(&mut l, &mut r, s, -0.5 + 0.33 * k as f32);
                    }
                }
                SfxKind::Record => {
                    // fanfare : cinq notes montantes, puis l'accord de tonique tenu avec un halo aigu
                    for (k, deg) in [0, 1, 2, 3, 4].into_iter().enumerate() {
                        let s = bell(t - k as f32 * 0.075, self.tone(deg, 0), 3.2) * 0.14;
                        pan(&mut l, &mut r, s, -0.6 + 0.3 * k as f32);
                    }
                    let tc = t - 0.40;
                    for deg in [0, 2, 3] {
                        pan(&mut l, &mut r, bell(tc, self.tone(deg, 0) * 0.5, 1.8) * 0.12, 0.0);
                    }
                    let shimmer = bell(tc, self.tone(3, 1), 2.2) * 0.07 * (1.0 + 0.4 * (TAU * 6.0 * t).sin());
                    pan(&mut l, &mut r, shimmer, 0.0);
                }
                SfxKind::Crash => {
                    // choc sourd dans le grave de la tonalité + souffle bref
                    let root = midi_hz(self.key as f32 - 12.0);
                    let f = root * (1.0 + 2.2 * (-t * 22.0).exp());
                    let body = (TAU * f * t).sin() * (1.0 - (-t * 900.0).exp()) * (-t * 20.0).exp() * 0.22;
                    let n = self.noise.tick();
                    self.lp += (n - self.lp) * 0.18;
                    let burst = self.lp * (-t * 40.0).exp() * 0.2;
                    pan(&mut l, &mut r, body + burst, 0.0);
                }
                SfxKind::BeepRed => {
                    let f = self.tone(0, 0);
                    let env = (1.0 - (-t * 800.0).exp()) * (-t * 11.0).exp();
                    let s = ((TAU * f * t).sin() + 0.25 * (TAU * 2.0 * f * t).sin()) * env * 0.22;
                    pan(&mut l, &mut r, s, 0.0);
                }
                SfxKind::BeepGo => {
                    let env = (1.0 - (-t * 800.0).exp()) * (-t * 5.0).exp();
                    let f0 = self.tone(0, 1);
                    let f1 = self.tone(2, 1);
                    let s = ((TAU * f0 * t).sin() * 0.6 + (TAU * f1 * t).sin() * 0.4 + 0.2 * (TAU * 2.0 * f0 * t).sin()) * env * 0.27;
                    pan(&mut l, &mut r, s, 0.0);
                }
                SfxKind::Elim => {
                    // glissando descendant de la quinte vers le grave, avec un souffle qui retombe
                    let f_hi = self.tone(2, 0);
                    let f_lo = midi_hz(self.key as f32 - 12.0);
                    let f = f_lo + (f_hi - f_lo) * (-t * 6.5).exp();
                    let env = (1.0 - (-t * 600.0).exp()) * (-t * 7.5).exp();
                    let n = self.noise.tick();
                    self.lp += (n - self.lp) * 0.25;
                    let s = (TAU * f * t).sin() * env * 0.26 + self.lp * (-t * 18.0).exp() * 0.1;
                    pan(&mut l, &mut r, s, 0.0);
                }
            }
            let slot = &mut self.slots[i];
            slot.t += isr;
            if slot.t > kind.duration() {
                slot.on = false;
            }
        }
        (l * SFX_GAIN, r * SFX_GAIN)
    }
}
