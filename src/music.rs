//! Moteur musical adaptatif : séquenceur à la double-croche, directeur de structure, synthèse, mélange et effets.
//!
//! Un `MusicEngine` joue un morceau (`music_songs`) à l'infini, un échantillon stéréo à la fois, sans allocation ni
//! verrou : il est donc appelable tel quel depuis le callback audio, et rendable hors-ligne en fichier WAV.
//!
//! **Structure** : le morceau avance par sections (intro, couplet, montée, refrain, pont, fin) dont les enchaînements
//! sont décidés à chaque frontière de mesure par le directeur, à partir de l'**intensité** (0 à 1).
//!
//! **Adaptatif** :
//! - intensité = f(vitesse du meilleur, voitures en vie, tours/records récents), lissée sur plusieurs secondes ;
//! - verticalement, chaque couche (grosse caisse, charleston, arpège, mélodie…) entre à son seuil d'intensité ;
//! - horizontalement, le directeur choisit la section suivante (couplet → montée → refrain tant que ça va vite, pont
//!   quand l'intensité retombe) ;
//! - une élimination massive déclenche un *breakdown* à la mesure suivante (coupure de la batterie, réverbération
//!   amplifiée, impact) ;
//! - un tour bouclé, un record ou le feu vert jouent un *stinger* musical calé sur la double-croche suivante, dans
//!   la tonalité du morceau ;
//! - sans course (menus), le morceau déroule un arc fixe (mode automatique).

use crate::music_dsp::{soft_limit, BusComp, DcBlock, Limiter, PingPong, Reverb, Svf};
use crate::music_score::*;
use crate::music_songs::song;
use crate::music_synth::{DrumHit, Drums, Pool};
use std::f32::consts::TAU;

/// Période du calcul de contrôle (automations, lissages), en échantillons.
const CTRL: u32 = 32;
const STING_Q: usize = 16;
/// Les notes de stinger doivent dépasser un refrain à pleine densité : gain propre, hors du bus des effets d'ambiance.
const STING_GAIN: f32 = 2.6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MusicEvent {
    Lap,
    Record,
    Go,
    Elim,
}

#[derive(Clone, Copy, Debug, Default)]
struct StingNote {
    at_step: u64,
    midi: u8,
    vel: f32,
    len: u32,
}

/// Instantané de l'état musical (pour les tests, l'interface et les outils de rendu).
#[derive(Clone, Copy, Debug)]
pub struct MusicState {
    pub kind: SectionKind,
    pub section_bar: u32,
    pub section_bars: u32,
    pub abs_bar: u64,
    pub intensity: f32,
    pub layers: [f32; NL],
}

const ARC: [SectionKind; 10] = [
    SectionKind::Intro,
    SectionKind::Verse,
    SectionKind::Verse,
    SectionKind::Build,
    SectionKind::Drop,
    SectionKind::Drop,
    SectionKind::Break,
    SectionKind::Build,
    SectionKind::Drop,
    SectionKind::Outro,
];

pub struct MusicEngine {
    sr: f32,
    inv_sr: f32,
    song: &'static SongDef,
    seed: u64,

    // séquenceur
    t: f64,
    step_len: f64,
    step_count: u64,
    next_step_t: f64,
    plan: BarPlan,
    started: bool,

    // directeur de structure
    kind: SectionKind,
    variant: u32,
    sec_bar: u32,
    sec_bars: u32,
    abs_bar: u64,
    counts: [u32; 6],
    sections_done: u32,
    verse_run: u32,
    drop_run: u32,
    arc_idx: usize,

    // adaptatif
    auto: bool,
    racing: bool,
    speed: f32,
    alive: f32,
    intensity: f32,
    boost: f32,
    pending_break: bool,
    break_cooldown: f32,
    alive_hist: [f32; 8],
    alive_clock: f32,
    pending_ev: u8,
    sq: [StingNote; STING_Q],

    // couches
    layer: [f32; NL],

    // voix
    drums: Drums,
    bass: Pool,
    /// Nappe : rendue à demi-fréquence d'échantillonnage (son déjà filtré en dessous de ~3 kHz), puis interpolée.
    pad: Pool,
    pad_prev: (f32, f32),
    pad_cur: (f32, f32),
    pad_odd: bool,
    arp: Pool,
    lead: Pool,
    stab: Pool,
    sting: Pool,

    // effets
    reverb: Reverb,
    delay: PingPong,
    comp: BusComp,
    limiter: Limiter,
    dc: [DcBlock; 2],
    hp: [Svf; 2],
    /// Étagère de présence (+4 dB au-dessus de ~3 kHz) : un passe-bas du premier ordre dont on rajoute le complément.
    pres_lp: [f32; 2],
    pres_k: f32,
    mf: [[Svf; 2]; 4],
    mf_cut: f32,
    cut_mul: [f32; 5],
    sc: f32,
    sc_coef: f32,
    /// Creux de mélange à chaque stinger : la musique s'efface un instant pour laisser passer l'accent.
    sting_duck: f32,
    sting_duck_coef: f32,
    rev_mul: f32,
    fade: f32,
    ctr: u32,
    /// Masque des buses audibles (réglage de mélange et diagnostic : `1 << couche`). Tout est audible par défaut.
    pub solo_mask: u16,
}

impl MusicEngine {
    pub fn new(song_id: usize, sample_rate: f32, seed: u64) -> Self {
        let song = song(song_id);
        let sr = sample_rate.clamp(8000.0, 192_000.0);
        let mix = &song.mix;
        let step_len = sr as f64 * 60.0 / (song.bpm as f64 * 4.0);
        let beat_s = 60.0 / song.bpm;
        let p = &song.patches;
        let blank = BarPlan {
            chord_root: 0,
            chord_kind: ChordKind::Min,
            chord_start: false,
            chord_steps_left: 16,
            kick: [0; 16],
            snare: [0; 16],
            clap: [0; 16],
            hat: [0; 16],
            ohat: [0; 16],
            tom: [0; 16],
            tom_idx: [0; 16],
            crash: false,
            impact: false,
            bass: [Note::default(); 16],
            arp: [Note::default(); 16],
            lead: [Note::default(); 16],
            stab: [Note::default(); 16],
        };
        let mut e = Self {
            sr,
            inv_sr: 1.0 / sr,
            song,
            seed,
            t: 0.0,
            step_len,
            step_count: 0,
            next_step_t: 0.0,
            plan: blank,
            started: false,
            kind: SectionKind::Intro,
            variant: 0,
            sec_bar: 0,
            sec_bars: 1,
            abs_bar: 0,
            counts: [0; 6],
            sections_done: 0,
            verse_run: 0,
            drop_run: 0,
            arc_idx: 0,
            auto: true,
            racing: false,
            speed: 0.0,
            alive: 1.0,
            intensity: 0.25,
            boost: 0.0,
            pending_break: false,
            break_cooldown: 0.0,
            alive_hist: [1.0; 8],
            alive_clock: 0.0,
            pending_ev: 0,
            sq: [StingNote::default(); STING_Q],
            layer: [0.0; NL],
            drums: Drums::new(sr, song.kit, 0x5EED_0001 ^ seed as u32),
            bass: Pool::new(3, p.bass),
            pad: Pool::new(8, p.pad),
            pad_prev: (0.0, 0.0),
            pad_cur: (0.0, 0.0),
            pad_odd: false,
            arp: Pool::new(8, p.arp),
            lead: Pool::new(3, p.lead),
            stab: Pool::new(8, p.stab),
            sting: Pool::new(8, p.sting),
            reverb: Reverb::new(sr, mix.rev_rt60, mix.rev_size, mix.rev_damp, 0.018),
            delay: PingPong::new(sr, beat_s * mix.del_beats, mix.del_fb, 3800.0),
            comp: BusComp::new(sr, 0.5, 3.0, 0.004, 0.15, 1.0),
            limiter: Limiter::new(sr, 0.93, 0.08),
            dc: [DcBlock::default(); 2],
            hp: {
                let mut f = Svf::new();
                f.set(34.0, 0.3, sr);
                [f, f]
            },
            pres_lp: [0.0; 2],
            pres_k: 1.0 - (-TAU * 2500.0 / sr).exp(),
            mf: [[Svf::new(); 2]; 4],
            mf_cut: 1500.0,
            cut_mul: [1.0; 5],
            sc: 0.0,
            sc_coef: (-1.0 / (0.11 * sr)).exp(),
            sting_duck: 0.0,
            sting_duck_coef: (-1.0 / (0.45 * sr)).exp(),
            rev_mul: 1.0,
            fade: 0.0,
            ctr: 0,
            solo_mask: 0xFFFF,
        };
        e.reset();
        e
    }

    /// Repart de l'intro (sans allocation) : voix coupées, effets vidés, compteurs remis à zéro.
    pub fn reset(&mut self) {
        self.t = 0.0;
        self.step_count = 0;
        self.next_step_t = 0.0;
        self.started = false;
        self.kind = SectionKind::Intro;
        self.variant = 0;
        self.sec_bar = 0;
        self.sec_bars = 1;
        self.abs_bar = 0;
        self.counts = [0; 6];
        self.sections_done = 0;
        self.verse_run = 0;
        self.drop_run = 0;
        self.arc_idx = 0;
        self.intensity = 0.25;
        self.boost = 0.0;
        self.pending_break = false;
        self.break_cooldown = 0.0;
        self.alive_hist = [1.0; 8];
        self.alive_clock = 0.0;
        self.pending_ev = 0;
        self.sq = [StingNote::default(); STING_Q];
        self.layer = [0.0; NL];
        self.pad_prev = (0.0, 0.0);
        self.pad_cur = (0.0, 0.0);
        self.drums.silence();
        for p in [&mut self.bass, &mut self.pad, &mut self.arp, &mut self.lead, &mut self.stab, &mut self.sting] {
            p.silence();
        }
        self.reverb.clear();
        self.delay.clear();
        self.pres_lp = [0.0; 2];
        self.sc = 0.0;
        self.sting_duck = 0.0;
        self.rev_mul = 1.0;
        self.mf_cut = 1500.0;
        self.fade = 0.0;
        self.ctr = 0;
    }

    pub fn song_def(&self) -> &'static SongDef {
        self.song
    }

    /// Tonalité : (tonique MIDI, tierce mineure ?). Sert aux effets sonores pour rester dans le ton.
    pub fn key(&self) -> (u8, bool) {
        let minor = self.song.scale.get(2).copied().unwrap_or(4) == 3;
        (self.song.key_midi, minor)
    }

    /// Mode automatique : le morceau déroule son arc fixe, sans tenir compte de la course (menus).
    pub fn set_auto(&mut self, auto: bool) {
        self.auto = auto;
    }

    /// Humeur de la course : `speed` = vitesse du meilleur (1 = référence), `alive` = part de voitures en vie.
    pub fn set_mood(&mut self, racing: bool, speed: f32, alive: f32) {
        self.racing = racing;
        self.speed = if speed.is_finite() { speed.clamp(0.0, 1.3) } else { 0.0 };
        self.alive = if alive.is_finite() { alive.clamp(0.0, 1.0) } else { 1.0 };
    }

    /// Demande un breakdown à la prochaine frontière de mesure.
    pub fn request_breakdown(&mut self) {
        self.pending_break = true;
    }

    pub fn trigger(&mut self, ev: MusicEvent) {
        self.pending_ev |= 1 << (ev as u8);
        match ev {
            MusicEvent::Lap => self.boost = (self.boost + 0.12).min(0.3),
            MusicEvent::Record => self.boost = (self.boost + 0.22).min(0.3),
            MusicEvent::Go => self.boost = (self.boost + 0.2).min(0.3),
            MusicEvent::Elim => {}
        }
    }

    pub fn state(&self) -> MusicState {
        MusicState {
            kind: self.kind,
            section_bar: self.sec_bar,
            section_bars: self.sec_bars,
            abs_bar: self.abs_bar,
            intensity: self.intensity,
            layers: self.layer,
        }
    }

    /// Fréquence d'échantillonnage utilisée.
    pub fn sample_rate(&self) -> f32 {
        self.sr
    }

    /// Nombre d'échantillons d'une mesure.
    pub fn bar_samples(&self) -> f64 {
        self.step_len * 16.0
    }

    // ------------------------------------------------------------------------------------------------------------
    // Structure
    // ------------------------------------------------------------------------------------------------------------

    fn enter(&mut self, kind: SectionKind) {
        self.kind = kind;
        self.variant = self.counts[kind as usize];
        self.counts[kind as usize] += 1;
        self.sec_bar = 0;
        self.sec_bars = self.song.section(kind).bars as u32;
        self.sections_done += 1;
        self.verse_run = if kind == SectionKind::Verse { self.verse_run + 1 } else { 0 };
        self.drop_run = if kind == SectionKind::Drop { self.drop_run + 1 } else { 0 };
        // Les couches qui entrent à la frontière de section sont audibles dès le premier temps (la nappe, elle,
        // reste lissée : une note tenue qui apparaîtrait brutalement ferait un clic).
        let eff = self.effective_intensity();
        let mask = self.song.section(kind).mask;
        for l in 0..NL {
            let t = self.layer_target(l, mask, eff);
            if l != L_PAD && t > self.layer[l] {
                self.layer[l] = t;
            }
        }
    }

    fn choose_next(&mut self) -> SectionKind {
        if self.auto {
            self.arc_idx = (self.arc_idx + 1) % ARC.len();
            return ARC[self.arc_idx];
        }
        let i = self.intensity;
        match self.kind {
            SectionKind::Intro => SectionKind::Verse,
            SectionKind::Verse => {
                if i >= 0.55 {
                    SectionKind::Build
                } else if self.verse_run >= 2 && i < 0.4 {
                    SectionKind::Break
                } else {
                    SectionKind::Verse
                }
            }
            SectionKind::Build => SectionKind::Drop,
            SectionKind::Drop => {
                if i >= 0.42 && self.drop_run < 2 {
                    SectionKind::Drop
                } else {
                    SectionKind::Break
                }
            }
            SectionKind::Break => {
                if i >= 0.5 {
                    SectionKind::Build
                } else {
                    SectionKind::Verse
                }
            }
            SectionKind::Outro => SectionKind::Intro,
        }
    }

    fn begin_bar(&mut self) {
        if !self.started {
            self.started = true;
            self.enter(SectionKind::Intro);
        } else {
            self.sec_bar += 1;
            self.abs_bar += 1;
            let live = matches!(self.kind, SectionKind::Verse | SectionKind::Build | SectionKind::Drop);
            if self.pending_break {
                self.pending_break = false;
                if live && self.sec_bar >= 2 && !self.auto {
                    self.enter(SectionKind::Break);
                }
            } else if self.sec_bar >= self.sec_bars {
                let nk = self.choose_next();
                self.enter(nk);
            } else if !self.auto && self.sec_bar >= 2 && self.sec_bar.is_multiple_of(2) {
                // sorties anticipées, sur une frontière de deux mesures : emballement ou retombée franche
                if self.kind == SectionKind::Verse && self.intensity >= 0.8 {
                    self.enter(SectionKind::Build);
                } else if self.kind == SectionKind::Drop && self.sec_bar >= 4 && self.intensity < 0.25 {
                    self.enter(SectionKind::Break);
                }
            }
        }
        let ctx = BarCtx {
            kind: self.kind,
            variant: self.variant,
            bar: self.sec_bar,
            bars: self.sec_bars,
            cycle: self.sections_done / 6,
            abs_bar: self.abs_bar ^ (self.seed & 0xFF),
        };
        self.plan = plan_bar(self.song, &ctx);
        let p = self.plan;
        if p.chord_start {
            let (notes, n) = chord_notes(self.song, p.chord_root, p.chord_kind, self.song.pad_lo, false);
            // la nappe tourne à sr/2 : durée de maintien et coefficients en conséquence
            let gate = (p.chord_steps_left as f64 * self.step_len * 0.985 * 0.5) as i64;
            for &nt in notes.iter().take(n) {
                self.pad.note_on(nt as f32, 0.85, gate, self.sr * 0.5);
            }
        }
        if p.impact && self.layer[L_FX] > 0.05 {
            self.drums.hit(DrumHit::Impact, 0.9);
        }
        if p.crash && self.layer[L_PERC] > 0.05 {
            self.drums.hit(DrumHit::Crash, 0.85);
        }
        if p.crash && self.kind == SectionKind::Verse {
            // couplet inaugural : cymbale légère même si la couche percussions est basse
            self.drums.hit(DrumHit::Crash, 0.5);
        }
    }

    fn on_step(&mut self, step: usize) {
        let sl = self.step_len;
        let p = self.plan;
        if self.layer[L_KICK] > 0.03 && p.kick[step] > 0 {
            self.drums.hit(DrumHit::Kick, p.kick[step] as f32 / 127.0);
            self.sc = 1.0;
        }
        if self.layer[L_SNARE] > 0.03 {
            if p.snare[step] > 0 {
                self.drums.hit(DrumHit::Snare, p.snare[step] as f32 / 127.0);
            }
            if p.clap[step] > 0 {
                self.drums.hit(DrumHit::Clap, p.clap[step] as f32 / 127.0);
            }
        }
        if self.layer[L_HAT] > 0.03 {
            if p.hat[step] > 0 {
                self.drums.hit(DrumHit::Hat, p.hat[step] as f32 / 127.0);
            }
            if p.ohat[step] > 0 {
                self.drums.hit(DrumHit::OpenHat, p.ohat[step] as f32 / 127.0);
            }
        }
        if self.layer[L_PERC] > 0.03 && p.tom[step] > 0 {
            self.drums.hit(DrumHit::Tom(p.tom_idx[step]), p.tom[step] as f32 / 127.0);
        }
        let gate = |len: u8| (len as f64 * sl) as i64;
        if self.layer[L_BASS] > 0.03 {
            let n = p.bass[step];
            if n.midi > 0 {
                self.bass.note_on(n.midi as f32, n.vel as f32 / 127.0, gate(n.len), self.sr);
            }
        }
        if self.layer[L_ARP] > 0.03 {
            let n = p.arp[step];
            if n.midi > 0 {
                self.arp.note_on(n.midi as f32, n.vel as f32 / 127.0, gate(n.len), self.sr);
            }
        }
        if self.layer[L_LEAD] > 0.03 {
            let n = p.lead[step];
            if n.midi > 0 {
                self.lead.note_on(n.midi as f32, n.vel as f32 / 127.0, gate(n.len), self.sr);
            }
        }
        if self.layer[L_STAB] > 0.03 {
            let n = p.stab[step];
            if n.midi > 0 {
                let (notes, cnt) = chord_notes(self.song, p.chord_root, p.chord_kind, self.song.stab_lo, self.song.stab_power);
                for &nt in notes.iter().take(cnt) {
                    self.stab.note_on(nt as f32, n.vel as f32 / 127.0 * 0.9, gate(n.len), self.sr);
                }
            }
        }
        // stingers : les évènements demandés sont mis en file sur cette double-croche
        if self.pending_ev != 0 {
            let ev = self.pending_ev;
            self.pending_ev = 0;
            self.schedule_stingers(ev);
        }
        for q in self.sq.iter_mut() {
            if q.midi > 0 && q.at_step <= self.step_count {
                self.sting.note_on(q.midi as f32, q.vel, (q.len as f64 * sl) as i64, self.sr);
                q.midi = 0;
            }
        }
    }

    fn push_sting(&mut self, delay: u64, midi: i32, vel: f32, len: u32) {
        if let Some(slot) = self.sq.iter_mut().find(|q| q.midi == 0) {
            *slot = StingNote { at_step: self.step_count + delay, midi: midi.clamp(24, 108) as u8, vel, len };
        }
    }

    fn schedule_stingers(&mut self, ev: u8) {
        let song = self.song;
        let p = self.plan;
        if ev & ((1 << MusicEvent::Lap as u8) | (1 << MusicEvent::Record as u8) | (1 << MusicEvent::Go as u8)) != 0 {
            self.sting_duck = 1.0;
        }
        let (tones, n) = chord_notes(song, p.chord_root, p.chord_kind, song.lead_base, false);
        let n = n.max(3);
        let key = song.key_midi as i32;
        let scale = song.scale;
        let degree = |d: usize| -> i32 {
            let len = scale.len();
            key + 24 + scale[d % len] as i32 + 12 * (d / len) as i32
        };
        if ev & (1 << MusicEvent::Record as u8) != 0 {
            self.drums.hit(DrumHit::Crash, 0.9);
            self.drums.hit(DrumHit::Impact, 0.55);
            let run = [0usize, 2, 4, 7, 9, 11];
            for (i, &d) in run.iter().enumerate() {
                let len = if i + 1 == run.len() { 14 } else { 2 };
                self.push_sting(i as u64, degree(d), 0.95, len);
            }
            // accord de tonique tenu sous la dernière note
            for k in 0..3usize {
                self.push_sting(run.len() as u64 - 1, degree([0usize, 2, 4][k]) - 12, 0.8, 14);
            }
        } else if ev & (1 << MusicEvent::Lap as u8) != 0 {
            self.drums.hit(DrumHit::Crash, 0.35);
            let t = [tones[0] as i32, tones[1.min(n - 1)] as i32, tones[2.min(n - 1)] as i32, tones[0] as i32 + 12];
            for (i, &m) in t.iter().enumerate() {
                let len = if i == 3 { 6 } else { 1 };
                self.push_sting(i as u64, m, 0.85, len);
            }
        }
        if ev & (1 << MusicEvent::Go as u8) != 0 {
            self.drums.hit(DrumHit::Impact, 0.85);
            self.drums.hit(DrumHit::Crash, 0.9);
            let r = key + 12;
            for m in [r, r + 7, r + 12, r + 19] {
                self.push_sting(0, m, 0.9, 10);
            }
        }
        if ev & (1 << MusicEvent::Elim as u8) != 0 {
            self.drums.hit(DrumHit::Tom(0), 1.0);
            self.drums.hit(DrumHit::Impact, 0.3);
        }
    }

    // ------------------------------------------------------------------------------------------------------------
    // Contrôle (toutes les CTRL échantillons)
    // ------------------------------------------------------------------------------------------------------------

    fn effective_intensity(&self) -> f32 {
        let floor = match self.kind {
            SectionKind::Build => 0.6,
            SectionKind::Drop => 0.85,
            _ => 0.0,
        };
        self.intensity.max(floor)
    }

    fn layer_target(&self, l: usize, mask: u16, eff: f32) -> f32 {
        if mask & bit(l) == 0 {
            return 0.0;
        }
        let x = ((eff - self.song.gates[l]) / 0.08 + 0.5).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    fn control(&mut self) {
        let dt = CTRL as f32 * self.inv_sr;
        let song = self.song;

        // --- intensité ---
        let target = if self.auto {
            match self.kind {
                SectionKind::Intro => 0.2,
                SectionKind::Verse => 0.5,
                SectionKind::Build => 0.7,
                SectionKind::Drop => 0.95,
                SectionKind::Break => 0.3,
                SectionKind::Outro => 0.2,
            }
        } else if self.racing {
            (0.12 + 0.5 * self.speed.min(1.0) + 0.28 * self.alive.powf(0.6) + self.boost).clamp(0.0, 1.0)
        } else {
            0.28
        };
        let tau = if target > self.intensity { 1.8 } else { 3.0 };
        self.intensity += (target - self.intensity) * (1.0 - (-dt / tau).exp());
        self.boost *= (-dt / 7.0).exp();
        self.break_cooldown = (self.break_cooldown - dt).max(0.0);

        // --- élimination massive : la part de voitures en vie chute de plus de 40 % en moins de 2 s ---
        self.alive_clock += dt;
        if self.alive_clock >= 0.25 {
            self.alive_clock = 0.0;
            let oldest = self.alive_hist[0];
            self.alive_hist.rotate_left(1);
            self.alive_hist[7] = self.alive;
            if self.racing && !self.auto && self.break_cooldown <= 0.0 && oldest > 0.5 && oldest - self.alive > 0.4 {
                self.pending_break = true;
                self.break_cooldown = 30.0;
            }
        }

        // --- couches ---
        let eff = self.effective_intensity();
        let mask = song.section(self.kind).mask;
        let k_up = 1.0 - (-dt / 0.08).exp();
        let k_dn = 1.0 - (-dt / 0.05).exp();
        for l in 0..NL {
            let t = self.layer_target(l, mask, eff);
            let k = if t > self.layer[l] { k_up } else { k_dn };
            self.layer[l] += (t - self.layer[l]) * k;
        }

        // --- progression dans la section et automations ---
        let bars_f = (self.t / (self.step_len * 16.0)) as f32;
        let in_bar = (bars_f.fract()).clamp(0.0, 1.0);
        let progress = ((self.sec_bar as f32 + in_bar) / self.sec_bars.max(1) as f32).clamp(0.0, 1.0);

        let cut_target = match self.kind {
            SectionKind::Intro => 900.0 * 8f32.powf(progress),
            SectionKind::Verse => 4000.0 + 9000.0 * self.intensity,
            SectionKind::Build => 1200.0 * 16f32.powf(progress),
            SectionKind::Drop => 20000.0,
            SectionKind::Break => 2200.0 + 2500.0 * progress,
            SectionKind::Outro => 9000.0 * 0.15f32.powf(progress),
        };
        let k_cut = 1.0 - (-dt / 0.12).exp();
        self.mf_cut = (self.mf_cut.ln() + (cut_target.ln() - self.mf_cut.ln()) * k_cut).exp();
        self.mf[0][0].set(self.mf_cut, 0.12, self.sr);
        let c = self.mf[0][0];
        for (i, f) in self.mf.iter_mut().enumerate() {
            if i > 0 {
                f[0].copy_coefs(&c);
            }
            f[1].copy_coefs(&c);
        }

        for (i, a) in song.autos.iter().enumerate() {
            let lfo = if a.lfo_bars > 0.0 { a.lfo_oct * (TAU * bars_f / a.lfo_bars).sin() } else { 0.0 };
            self.cut_mul[i] = (a.by_int * (self.intensity - 0.5) + lfo).exp2();
        }

        let rev_target = if self.kind == SectionKind::Break { 1.7 } else { 1.0 };
        self.rev_mul += (rev_target - self.rev_mul) * (1.0 - (-dt / 0.4).exp());

        let riser = if self.kind == SectionKind::Build { 0.55 * self.layer[L_FX] } else { 0.0 };
        self.drums.set_riser(progress, riser);

        if self.fade < 1.0 {
            self.fade = (self.fade + dt / 0.04).min(1.0);
        }
    }

    // ------------------------------------------------------------------------------------------------------------
    // Échantillon
    // ------------------------------------------------------------------------------------------------------------

    /// Prochain échantillon stéréo, normalisé : crête strictement inférieure à 1.
    pub fn next_frame(&mut self) -> (f32, f32) {
        if self.ctr == 0 {
            self.control();
        }
        self.ctr = (self.ctr + 1) & (CTRL - 1);
        while self.t >= self.next_step_t {
            let step = (self.step_count % 16) as usize;
            if step == 0 {
                self.begin_bar();
            }
            self.on_step(step);
            self.step_count += 1;
            let n = self.step_count as f64;
            let swing = if self.step_count % 2 == 1 { self.song.swing as f64 * self.step_len } else { 0.0 };
            self.next_step_t = n * self.step_len + swing;
        }
        self.t += 1.0;

        let (sr, isr) = (self.sr, self.inv_sr);
        let mix = &self.song.mix;
        self.sc *= self.sc_coef;
        let sc = self.sc;

        let d = self.drums.tick();
        let (bl, br) = self.bass.tick(isr, sr, self.cut_mul[0]);
        let (pl, pr) = {
            if !self.pad_odd {
                self.pad_prev = self.pad_cur;
                self.pad_cur = self.pad.tick(isr * 2.0, sr * 0.5, self.cut_mul[1]);
                self.pad_prev
            } else {
                ((self.pad_prev.0 + self.pad_cur.0) * 0.5, (self.pad_prev.1 + self.pad_cur.1) * 0.5)
            }
        };
        self.pad_odd = !self.pad_odd;
        let (al, ar) = self.arp.tick(isr, sr, self.cut_mul[2]);
        let (ll, lr) = self.lead.tick(isr, sr, self.cut_mul[3]);
        let (tl, tr) = self.stab.tick(isr, sr, self.cut_mul[4]);
        let (xl, xr) = self.sting.tick(isr, sr, 1.0);
        self.sting_duck *= self.sting_duck_coef;
        let sd = 1.0 - 0.3 * self.sting_duck;

        // buses : (gauche, droite) avant gain
        let mut bus = [(0.0f32, 0.0f32); NL];
        bus[L_KICK] = (d.kick, d.kick);
        bus[L_SNARE] = (d.snare, d.snare);
        bus[L_HAT] = (d.hat * 0.8, d.hat);
        bus[L_PERC] = (d.toms + d.crash, d.toms + d.crash * 0.85);
        bus[L_BASS] = (bl, br);
        // nappe, arpège, mélodie, accords : filtre de bus automatisé
        let melodic = [(L_PAD, pl, pr), (L_ARP, al, ar), (L_LEAD, ll, lr), (L_STAB, tl, tr)];
        for (i, &(l, a, b)) in melodic.iter().enumerate() {
            bus[l] = (self.mf[i][0].lp(a), self.mf[i][1].lp(b));
        }
        bus[L_FX] = (d.impact + d.riser + xl * STING_GAIN, d.impact + d.riser * 0.9 + xr * STING_GAIN);

        let mut dry_l = 0.0;
        let mut dry_r = 0.0;
        let mut rv_l = 0.0;
        let mut rv_r = 0.0;
        let mut dl_l = 0.0;
        let mut dl_r = 0.0;
        for (b, &(l, r)) in bus.iter().enumerate() {
            let duck = (1.0 - mix.duck[b] * sc) * if b == L_FX { 1.0 } else { sd };
            let g = if self.solo_mask & (1 << b) != 0 { mix.gain[b] * self.layer[b] * duck } else { 0.0 };
            let (l, r) = (l * g, r * g);
            dry_l += l;
            dry_r += r;
            rv_l += l * mix.rev[b];
            rv_r += r * mix.rev[b];
            dl_l += l * mix.del[b];
            dl_r += r * mix.del[b];
        }
        let (wl, wr) = self.reverb.process(rv_l, rv_r);
        let (el, er) = self.delay.process(dl_l, dl_r);
        let l = dry_l + wl * mix.rev_ret * self.rev_mul + el * mix.del_ret;
        let r = dry_r + wr * mix.rev_ret * self.rev_mul + er * mix.del_ret;

        // coupe-bas à ~34 Hz : le contenu plus grave est inaudible sur presque tout matériel et mange la marge
        let l = self.hp[0].hp(l) * mix.master;
        let r = self.hp[1].hp(r) * mix.master;
        self.pres_lp[0] += (l - self.pres_lp[0]) * self.pres_k;
        self.pres_lp[1] += (r - self.pres_lp[1]) * self.pres_k;
        let l = l + 0.6 * (l - self.pres_lp[0]);
        let r = r + 0.6 * (r - self.pres_lp[1]);
        let (l, r) = self.comp.process(l, r);
        let (l, r) = self.limiter.process(l, r);
        let l = soft_limit(self.dc[0].process(l)) * self.fade;
        let r = soft_limit(self.dc[1].process(r)) * self.fade;
        (if l.is_finite() { l } else { 0.0 }, if r.is_finite() { r } else { 0.0 })
    }

    /// Remplit `out` (stéréo entrelacé) d'échantillons.
    pub fn render_interleaved(&mut self, out: &mut [f32]) {
        let (frames, _) = out.as_chunks_mut::<2>();
        for frame in frames {
            let (l, r) = self.next_frame();
            frame[0] = l;
            frame[1] = r;
        }
    }
}

/// Nom d'une note MIDI pour l'affichage (« A2 »…).
pub fn midi_name(m: u8) -> String {
    const N: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", N[(m % 12) as usize], m as i32 / 12 - 1)
}
