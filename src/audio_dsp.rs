//! Traitement du signal du moteur et des pneus, sans aucune dépendance à la carte son : une structure qui produit un
//! échantillon à la fois. Séparé de `audio.rs` pour pouvoir être testé (spectre, niveau, déterminisme) et rendu en
//! fichier WAV (`examples/audio_preview.rs`).
//!
//! Modèle, du plus grave au plus aigu :
//! - **Moteur** : fondamentale liée au régime et au rapport engagé, huit harmoniques dont l'amplitude suit une
//!   résonance d'échappement fixe (~520 Hz), sous-harmonique pour le corps, saturation douce croissante avec la charge.
//! - **Limiteur de régime** : modulation carrée à 22 Hz quand le régime dépasse la zone rouge.
//! - **Claquements** : à la levée de pied à haut régime, une rafale d'impulsions courtes.
//! - **Pneus** : crissement à bande étroite (résonateur autour de 1,4 à 2,3 kHz, plus aigu quand la glisse augmente),
//!   avec un léger vibrato, plus un frottement grave.
//! - **Vent** : bruit passe-bas dont le niveau suit la vitesse au carré.

use std::f32::consts::TAU;

/// Un moteur et ses pneus. Toutes les entrées de `process` sont bornées en interne.
pub struct EngineVoice {
    dt: f32,
    phase: f32,
    phase_sub: f32,
    prev_gear: i32,
    upshift_t: f32,
    smooth_rpm: f32,
    smooth_thr: f32,
    smooth_drift: f32,
    prev_thr_target: f32,
    noise: u32,
    lp: f32,
    hp: f32,
    wind_lp: f32,
    squeal_y1: f32,
    squeal_y2: f32,
    squeal_phase: f32,
    limiter_phase: f32,
    pop_t: f32,
    dc_x1: f32,
    dc_y1: f32,
}

impl EngineVoice {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            dt: 1.0 / sample_rate.max(8000.0),
            phase: 0.0,
            phase_sub: 0.0,
            prev_gear: 0,
            upshift_t: -1.0,
            smooth_rpm: 0.0,
            smooth_thr: 0.0,
            smooth_drift: 0.0,
            prev_thr_target: 0.0,
            noise: 0x1234_5678,
            lp: 0.0,
            hp: 0.0,
            wind_lp: 0.0,
            squeal_y1: 0.0,
            squeal_y2: 0.0,
            squeal_phase: 0.0,
            limiter_phase: 0.0,
            pop_t: -1.0,
            dc_x1: 0.0,
            dc_y1: 0.0,
        }
    }

    #[inline]
    fn white(&mut self) -> f32 {
        self.noise = self.noise.wrapping_mul(1664525).wrapping_add(1013904223);
        ((self.noise >> 9) as f32 / (1u32 << 23) as f32) * 2.0 - 1.0
    }

    /// Produit un échantillon. `speed` ∈ [0, 1.3] (1 = vitesse de référence), `throttle` et `drift` ∈ [0, 1].
    /// `active` = false coupe progressivement le moteur (pause, menu).
    pub fn process(&mut self, active: bool, speed: f32, throttle: f32, drift: f32) -> f32 {
        let dt = self.dt;
        let sane = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { lo };
        let t_spd = if active { sane(speed, 0.0, 1.3) } else { 0.0 };
        let t_thr = if active { sane(throttle, 0.0, 1.0) } else { 0.0 };
        let t_dr = if active { sane(drift, 0.0, 1.0) } else { 0.0 };

        let slew = (dt * 18.0).min(1.0);
        self.smooth_rpm += (t_spd - self.smooth_rpm) * slew;
        self.smooth_thr += (t_thr - self.smooth_thr) * slew;
        self.smooth_drift += (t_dr - self.smooth_drift) * (dt * 12.0).min(1.0);

        // Levée de pied brutale à haut régime : déclenche les claquements.
        if self.prev_thr_target - t_thr > 0.45 && self.smooth_rpm > 0.55 {
            self.pop_t = 0.0;
        }
        self.prev_thr_target = t_thr;

        let mut mix = 0.0f32;

        // ---- moteur ----------------------------------------------------------------------------------------------
        if self.smooth_rpm > 0.015 {
            let gear_pos = (self.smooth_rpm * 5.4).clamp(0.0, 5.99);
            let gear_frac = gear_pos.fract();
            let gear_idx = gear_pos.floor() as i32;
            if gear_idx > self.prev_gear && self.smooth_thr > 0.4 {
                self.upshift_t = 0.0;
            }
            self.prev_gear = gear_idx;

            let virtual_rpm = (0.36 + 0.64 * gear_frac + gear_idx as f32 * 0.065).clamp(0.25, 1.25);
            let base_hz = 74.0 + virtual_rpm * 220.0;
            self.phase = (self.phase + base_hz * dt).fract();
            self.phase_sub = (self.phase_sub + base_hz * 0.5 * dt).fract();
            let p = self.phase * TAU;

            // Huit harmoniques filtrés par la résonance de l'échappement : le timbre s'éclaircit avec le régime parce
            // que les harmoniques montent dans la zone de résonance, comme sur un vrai moteur.
            let mut raw = 0.0f32;
            let mut norm = 0.0f32;
            for h in 1..=8u32 {
                let f = h as f32 * base_hz;
                let x = (f - 520.0) / 260.0;
                let res = 0.18 + 1.0 / (1.0 + x * x);
                let a = res / (h as f32).powf(0.85);
                raw += a * (h as f32 * p).sin();
                norm += a;
            }
            raw /= norm.max(1e-6);
            raw += 0.25 * (self.phase_sub * TAU).sin();
            let drive = 1.0 + self.smooth_thr * 1.6;
            let mut eng = (raw * drive).tanh();

            // Limiteur de régime : coupure carrée rapide dans la zone rouge.
            if self.smooth_rpm > 1.12 {
                self.limiter_phase = (self.limiter_phase + 22.0 * dt).fract();
                if self.limiter_phase < 0.5 {
                    eng *= 0.62;
                }
            }

            // Souffle d'admission, proportionnel à la charge et au régime.
            let w = self.white();
            self.lp += (w - self.lp) * 0.22;
            self.hp += (self.lp - self.hp) * 0.05;
            let breath = (self.lp - self.hp) * 0.25 * self.smooth_thr * self.smooth_rpm;

            let level = (self.smooth_rpm * 2.5).min(1.0) * (0.08 + 0.09 * self.smooth_thr);
            mix += (eng + breath) * level;
        }

        // ---- changement de rapport : petit coup sourd ---------------------------------------------------------------
        if self.upshift_t >= 0.0 {
            let env = (-self.upshift_t * 48.0).exp();
            mix += (self.upshift_t * 140.0 * TAU).sin() * env * 0.11;
            self.upshift_t += dt;
            if self.upshift_t > 0.06 {
                self.upshift_t = -1.0;
            }
        }

        // ---- claquements à la décélération ---------------------------------------------------------------------------
        if self.pop_t >= 0.0 {
            let w = self.white();
            // Impulsions rares et brèves, de plus en plus espacées.
            if w > 0.9965 - 0.002 * (1.0 - (self.pop_t / 0.3).min(1.0)) {
                self.pop_t = self.pop_t.max(0.0) + 0.0; // une impulsion : la valeur de w en fait l'amplitude
                mix += (w - 0.9) * 2.4;
            }
            self.pop_t += dt;
            if self.pop_t > 0.3 {
                self.pop_t = -1.0;
            }
        }

        // ---- pneus : crissement à bande étroite + frottement grave ---------------------------------------------------
        if self.smooth_drift > 0.04 {
            let d = self.smooth_drift;
            // Fréquence du crissement : plus aiguë avec la glisse, avec un léger vibrato (7 Hz).
            self.squeal_phase = (self.squeal_phase + 7.0 * dt).fract();
            let vib = (self.squeal_phase * TAU).sin() * 0.04;
            let f0 = (1400.0 + 900.0 * d) * (1.0 + vib);
            let r = 0.9965;
            let w0 = TAU * f0 * dt;
            let w = self.white();
            let y = 2.0 * r * w0.cos() * self.squeal_y1 - r * r * self.squeal_y2 + w * (1.0 - r);
            self.squeal_y2 = self.squeal_y1;
            self.squeal_y1 = y;
            mix += y * d.powf(1.4) * 2.2;

            // Frottement grave de la gomme (ancien « bruit de glisse », conservé en plus discret).
            mix += (self.lp - self.hp) * d * 0.10;
        }

        // ---- vent : bruit passe-bas, niveau ∝ vitesse² --------------------------------------------------------------
        if self.smooth_rpm > 0.1 {
            let w = self.white();
            self.wind_lp += (w - self.wind_lp) * 0.03;
            mix += self.wind_lp * self.smooth_rpm * self.smooth_rpm * 0.28;
        }

        // Filtre anti-continu (passe-haut à ~12 Hz) puis saturation douce de sécurité.
        let y = mix - self.dc_x1 + 0.9987 * self.dc_y1;
        self.dc_x1 = mix;
        self.dc_y1 = y;
        y.tanh()
    }
}
