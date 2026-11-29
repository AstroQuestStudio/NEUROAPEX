//! Théorie musicale et composition procédurale : gammes, accords, structure en sections, et génération déterministe
//! d'une mesure à la fois (`plan_bar`) : batterie, basse, arpège, mélodie, accords plaqués.
//!
//! Tout est une fonction pure de (morceau, contexte de mesure) : une même graine redonne exactement la même musique,
//! sans allocation, et le lecteur (`music.rs`) peut demander n'importe quelle mesure au vol.
//!
//! Principe des mélodies : un motif de deux mesures est tiré d'une graine (rythme choisi dans une liste propre au
//! morceau, hauteurs en degrés de gamme par marche aléatoire à petits pas), puis réutilisé en phrases de quatre
//! mesures (question ouverte, réponse fermée sur la tonique), transposé en séquence, et varié en fin de phrase. Sur
//! les temps forts, la hauteur est ramenée à la note d'accord la plus proche : la mélodie reste consonante quelle que
//! soit la mesure.

use crate::music_synth::{Kit, Patch};

// ------------------------------------------------------------------------------------------------------------------
// Couches, sections
// ------------------------------------------------------------------------------------------------------------------

pub const NL: usize = 10;
pub const L_KICK: usize = 0;
pub const L_SNARE: usize = 1;
pub const L_HAT: usize = 2;
pub const L_PERC: usize = 3;
pub const L_BASS: usize = 4;
pub const L_PAD: usize = 5;
pub const L_ARP: usize = 6;
pub const L_LEAD: usize = 7;
pub const L_STAB: usize = 8;
pub const L_FX: usize = 9;

pub const fn bit(l: usize) -> u16 {
    1 << l
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SectionKind {
    Intro = 0,
    Verse = 1,
    Build = 2,
    Drop = 3,
    Break = 4,
    Outro = 5,
}

impl SectionKind {
    pub const ALL: [SectionKind; 6] = [
        SectionKind::Intro,
        SectionKind::Verse,
        SectionKind::Build,
        SectionKind::Drop,
        SectionKind::Break,
        SectionKind::Outro,
    ];
    pub fn name(self) -> &'static str {
        match self {
            SectionKind::Intro => "Intro",
            SectionKind::Verse => "Verse",
            SectionKind::Build => "Build-up",
            SectionKind::Drop => "Drop",
            SectionKind::Break => "Breakdown",
            SectionKind::Outro => "Outro",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SectionDef {
    /// Durée en mesures.
    pub bars: u8,
    /// Indice de la progression d'accords dans `SongDef::progs`.
    pub prog: u8,
    /// Couches présentes dans la section (bits `bit(L_*)`).
    pub mask: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChordKind {
    Min,
    Maj,
    Min7,
    Maj7,
    Dom7,
    Sus2,
    Min9,
    Add9,
}

impl ChordKind {
    pub fn intervals(self) -> &'static [i8] {
        match self {
            ChordKind::Min => &[0, 3, 7],
            ChordKind::Maj => &[0, 4, 7],
            ChordKind::Min7 => &[0, 3, 7, 10],
            ChordKind::Maj7 => &[0, 4, 7, 11],
            ChordKind::Dom7 => &[0, 4, 7, 10],
            ChordKind::Sus2 => &[0, 2, 7],
            ChordKind::Min9 => &[0, 3, 7, 10, 14],
            ChordKind::Add9 => &[0, 4, 7, 14],
        }
    }
}

/// (décalage de la fondamentale en demi-tons depuis la tonique, nature, durée en mesures)
pub type Prog = &'static [(i8, ChordKind, u8)];
pub type Pats = &'static [&'static str];

#[derive(Clone, Copy, Debug)]
pub struct DrumPat {
    pub kick: &'static str,
    pub snare: &'static str,
    pub clap: &'static str,
    pub hat: &'static str,
    pub ohat: &'static str,
    /// `l`/`m`/`h` = tom grave/médium/aigu (majuscule = fort).
    pub tom: &'static str,
}

impl DrumPat {
    pub const EMPTY: DrumPat = DrumPat {
        kick: "................",
        snare: "................",
        clap: "................",
        hat: "................",
        ohat: "................",
        tom: "................",
    };
}

/// Deux variantes par type de section : A pour les mesures ordinaires, B pour la dernière mesure de chaque groupe
/// de quatre.
#[derive(Clone, Copy, Debug)]
pub struct DrumSet {
    pub a: DrumPat,
    pub b: DrumPat,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fill {
    Snare,
    Toms,
    Mixed,
}

/// Automation de la fréquence de coupure d'un instrument : suit l'intensité de la course et oscille lentement.
#[derive(Clone, Copy, Debug)]
pub struct Auto {
    /// Octaves de décalage pour une variation d'intensité de 1.
    pub by_int: f32,
    /// Période de l'oscillation lente, en mesures (0 = aucune).
    pub lfo_bars: f32,
    /// Amplitude de l'oscillation, en octaves.
    pub lfo_oct: f32,
}

impl Auto {
    pub const NONE: Auto = Auto { by_int: 0.0, lfo_bars: 0.0, lfo_oct: 0.0 };
}

#[derive(Clone, Copy, Debug)]
pub struct Patches {
    pub bass: Patch,
    pub pad: Patch,
    pub arp: Patch,
    pub lead: Patch,
    pub stab: Patch,
    pub sting: Patch,
}

/// Mélange : gains de bus, départs de réverbération et de delay, profondeur de sidechain (indices = couches).
#[derive(Clone, Copy, Debug)]
pub struct Mix {
    pub gain: [f32; NL],
    pub rev: [f32; NL],
    pub del: [f32; NL],
    pub duck: [f32; NL],
    pub rev_rt60: f32,
    pub rev_size: f32,
    pub rev_damp: f32,
    pub rev_ret: f32,
    /// Durée du delay en temps (0,75 = croche pointée).
    pub del_beats: f32,
    pub del_fb: f32,
    pub del_ret: f32,
    /// Gain avant le compresseur de bus.
    pub master: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct SongDef {
    pub name: &'static str,
    pub style: &'static str,
    pub bpm: f32,
    pub swing: f32,
    /// Tonique, note MIDI.
    pub key_midi: u8,
    pub key_name: &'static str,
    pub scale: &'static [u8],
    pub seed: u64,
    pub sections: [SectionDef; 6],
    pub progs: &'static [Prog],
    pub gates: [f32; NL],
    pub drums: [DrumSet; 6],
    pub fill: Fill,
    pub bass: [Pats; 6],
    pub bass_lo: u8,
    pub bass_gate: f32,
    pub arp: [Pats; 6],
    pub arp_lo: u8,
    pub stab: [Pats; 6],
    pub stab_lo: u8,
    /// Accords plaqués en « power chords » (fondamentale, quinte, octave) au lieu de l'accord complet.
    pub stab_power: bool,
    pub lead_rhythm: [Pats; 6],
    pub lead_base: u8,
    pub lead_lo: i8,
    pub lead_hi: i8,
    pub pad_lo: u8,
    /// Automations : basse, nappe, arpège, mélodie, accords plaqués.
    pub autos: [Auto; 5],
    pub patches: Patches,
    pub kit: Kit,
    pub mix: Mix,
}

impl SongDef {
    pub fn section(&self, k: SectionKind) -> &SectionDef {
        &self.sections[k as usize]
    }

    /// Durée d'une mesure en secondes.
    pub fn bar_seconds(&self) -> f32 {
        4.0 * 60.0 / self.bpm
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Notes et plan de mesure
// ------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Note {
    /// 0 = silence.
    pub midi: u8,
    pub vel: u8,
    /// Durée en doubles-croches.
    pub len: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct BarPlan {
    pub chord_root: i8,
    pub chord_kind: ChordKind,
    pub chord_start: bool,
    /// Durée restante de l'accord, en doubles-croches (à partir du début de cette mesure).
    pub chord_steps_left: u32,
    pub kick: [u8; 16],
    pub snare: [u8; 16],
    pub clap: [u8; 16],
    pub hat: [u8; 16],
    pub ohat: [u8; 16],
    pub tom: [u8; 16],
    pub tom_idx: [u8; 16],
    pub crash: bool,
    pub impact: bool,
    pub bass: [Note; 16],
    pub arp: [Note; 16],
    pub lead: [Note; 16],
    /// `midi != 0` marque un accord plaqué (les hauteurs viennent de `stab_notes`).
    pub stab: [Note; 16],
}

#[derive(Clone, Copy, Debug)]
pub struct BarCtx {
    pub kind: SectionKind,
    /// Numéro d'occurrence de ce type de section depuis le début (0, 1, 2…).
    pub variant: u32,
    pub bar: u32,
    pub bars: u32,
    pub cycle: u32,
    pub abs_bar: u64,
}

pub fn hash64(a: u64, b: u64, c: u64) -> u64 {
    let mut x = a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ c.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Petit générateur local, indépendant de la simulation.
pub struct SeqRng(u64);

impl SeqRng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
    }
    pub fn next_u32(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as u32
    }
    pub fn f(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n <= 1 { 0 } else { self.next_u32() as usize % n }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ChordPos {
    pub root: i8,
    pub kind: ChordKind,
    pub start: bool,
    pub bars_left: u32,
}

/// Accord de la mesure `bar` d'une section (la progression est répétée si la section est plus longue).
pub fn chord_at(song: &SongDef, kind: SectionKind, bar: u32) -> ChordPos {
    let prog = song.progs[song.section(kind).prog as usize];
    let total: u32 = prog.iter().map(|c| c.2 as u32).sum::<u32>().max(1);
    let mut b = bar % total;
    for &(root, ck, len) in prog {
        let len = len as u32;
        if b < len {
            return ChordPos { root, kind: ck, start: b == 0, bars_left: len - b };
        }
        b -= len;
    }
    ChordPos { root: 0, kind: ChordKind::Min, start: true, bars_left: 1 }
}

fn lane(s: &str) -> [u8; 16] {
    let mut v = [0u8; 16];
    for (i, c) in s.bytes().take(16).enumerate() {
        v[i] = match c {
            b'X' => 127,
            b'x' => 100,
            b'o' => 62,
            b'g' => 34,
            _ => 0,
        };
    }
    v
}

fn tom_lane(s: &str) -> ([u8; 16], [u8; 16]) {
    let mut v = [0u8; 16];
    let mut idx = [0u8; 16];
    for (i, c) in s.bytes().take(16).enumerate() {
        let (vel, k) = match c {
            b'l' => (96, 0),
            b'm' => (96, 1),
            b'h' => (96, 2),
            b'L' => (127, 0),
            b'M' => (127, 1),
            b'H' => (127, 2),
            _ => (0, 0),
        };
        v[i] = vel;
        idx[i] = k;
    }
    (v, idx)
}

/// Note MIDI la plus proche de `p` parmi les notes de l'accord (toutes octaves).
fn snap_to_chord(p: i32, key: i32, root: i8, kind: ChordKind) -> i32 {
    let mut best = p;
    let mut best_d = i32::MAX;
    for &iv in kind.intervals() {
        let pc = (key + root as i32 + iv as i32).rem_euclid(12);
        for oct in -1..=1 {
            let base = p - p.rem_euclid(12) + pc + oct * 12;
            let d = (base - p).abs();
            if d < best_d || (d == best_d && base < best) {
                best_d = d;
                best = base;
            }
        }
    }
    best
}

fn fold_into(note: i32, lo: i32) -> i32 {
    let mut n = note;
    while n < lo {
        n += 12;
    }
    while n >= lo + 12 {
        n -= 12;
    }
    n
}

/// Hauteurs de l'accord (au plus 5) repliées dans la fenêtre [lo, lo + 12[.
pub fn chord_notes(song: &SongDef, root: i8, kind: ChordKind, lo: u8, power: bool) -> ([u8; 5], usize) {
    let mut out = [0u8; 5];
    let key = song.key_midi as i32;
    if power {
        let r = fold_into(key + root as i32, lo as i32);
        out[0] = r as u8;
        out[1] = (r + 7) as u8;
        out[2] = (r + 12) as u8;
        return (out, 3);
    }
    let ints = kind.intervals();
    let n = ints.len().min(5);
    for (i, &iv) in ints.iter().take(n).enumerate() {
        out[i] = fold_into(key + root as i32 + iv as i32, lo as i32) as u8;
    }
    out[..n].sort_unstable();
    (out, n)
}

// ------------------------------------------------------------------------------------------------------------------
// Mélodie
// ------------------------------------------------------------------------------------------------------------------

struct Motif {
    n: usize,
    step: [u8; 20],
    deg: [i8; 20],
    len: [u8; 20],
}

fn parse_rhythm(r: &str) -> Motif {
    let b = r.as_bytes();
    let mut m = Motif { n: 0, step: [0; 20], deg: [0; 20], len: [0; 20] };
    let mut i = 0;
    while i < b.len().min(32) && m.n < 20 {
        if b[i] == b'x' {
            let mut j = i + 1;
            while j < b.len().min(32) && b[j] == b'-' {
                j += 1;
            }
            m.step[m.n] = i as u8;
            m.len[m.n] = (j - i) as u8;
            m.n += 1;
            i = j;
        } else {
            i += 1;
        }
    }
    m
}

fn gen_motif(song: &SongDef, rhythm: &str, seed: u64) -> Motif {
    let mut rng = SeqRng::new(seed);
    let mut m = parse_rhythm(rhythm);
    let (lo, hi) = (song.lead_lo as i32, song.lead_hi as i32);
    let starts = [0i32, 2, 4, 0, 4];
    let mut d = starts[rng.below(starts.len())].clamp(lo, hi);
    let mut dir: i32 = if rng.f() < 0.6 { 1 } else { -1 };
    for k in 0..m.n {
        if k > 0 {
            let r = rng.f();
            let step = if r < 0.14 {
                0
            } else if r < 0.52 {
                dir
            } else if r < 0.74 {
                2 * dir
            } else if r < 0.84 {
                -dir
            } else if r < 0.93 {
                3 * dir
            } else {
                -2 * dir
            };
            d = (d + step).clamp(lo, hi);
            if d <= lo + 1 {
                dir = 1;
            } else if d >= hi - 1 {
                dir = -1;
            } else if rng.f() < 0.22 {
                dir = -dir;
            }
        }
        m.deg[k] = d as i8;
    }
    m
}

fn degree_pitch(song: &SongDef, deg: i32) -> i32 {
    let n = song.scale.len() as i32;
    let oct = deg.div_euclid(n);
    let idx = deg.rem_euclid(n) as usize;
    song.lead_base as i32 + song.scale[idx] as i32 + 12 * oct
}

fn lead_bar(song: &SongDef, ctx: &BarCtx, chord: &ChordPos, out: &mut [Note; 16]) {
    let rhythms = song.lead_rhythm[ctx.kind as usize];
    if rhythms.is_empty() {
        return;
    }
    let class: u64 = match ctx.kind {
        SectionKind::Drop => 1,
        SectionKind::Build => 2,
        SectionKind::Break => 3,
        _ => 0,
    };
    let ab = ((ctx.variant + ctx.cycle) & 1) as u64;
    let mseed = hash64(song.seed, class * 2 + ab, 0xA11);
    let mut pick = SeqRng::new(mseed);
    let rhythm = rhythms[pick.below(rhythms.len())];
    let mut motif = gen_motif(song, rhythm, mseed);
    if motif.n == 0 {
        return;
    }
    let pair = (ctx.bar / 2) as usize;
    let within = (ctx.bar % 2) as usize;
    let last = motif.n - 1;
    let mut vr = SeqRng::new(hash64(song.seed, class * 2 + ab, 0xBEE + pair as u64));
    // Les lignes de phrase : 0 = question (fin ouverte), 1 = réponse (retour à la tonique), 2 = séquence transposée,
    // 3 = variation du second tiers puis cadence.
    match pair % 4 {
        0 => {
            let open = [1i8, 2, 4, 1];
            motif.deg[last] = open[vr.below(open.len())];
        }
        1 => {
            motif.deg[last] = 0;
        }
        2 => {
            for k in 0..motif.n {
                motif.deg[k] = (motif.deg[k] as i32 + 2).clamp(song.lead_lo as i32, song.lead_hi as i32 + 2) as i8;
            }
            motif.deg[last] = 4;
        }
        _ => {
            for k in (motif.n / 2)..motif.n {
                let delta = [-2i32, -1, 1, 2][vr.below(4)];
                motif.deg[k] = (motif.deg[k] as i32 + delta).clamp(song.lead_lo as i32, song.lead_hi as i32) as i8;
            }
            motif.deg[last] = 0;
        }
    }
    let key = song.key_midi as i32;
    for k in 0..motif.n {
        let st = motif.step[k] as usize;
        if (st >= 16) != (within == 1) {
            continue;
        }
        let local = st % 16;
        let strong = local.is_multiple_of(8) || motif.len[k] >= 4;
        let mut p = degree_pitch(song, motif.deg[k] as i32);
        if strong {
            p = snap_to_chord(p, key, chord.root, chord.kind);
        }
        let mut len = motif.len[k] as usize;
        // une note ne dépasse pas la fin de la mesure ; les notes de cadence se prolongent dans la suivante
        if local + len > 16 && k != last {
            len = 16 - local;
        }
        let vel = if strong { 108 } else { 88 };
        out[local] = Note { midi: p.clamp(24, 108) as u8, vel, len: len.min(32) as u8 };
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Basse, arpège, accords plaqués
// ------------------------------------------------------------------------------------------------------------------

fn pick_variant(pats: Pats, bar: u32, abs_bar: u64) -> Option<&'static str> {
    if pats.is_empty() {
        return None;
    }
    if pats.len() == 1 {
        return Some(pats[0]);
    }
    // La dernière variante sert aux mesures de relance (4e mesure de chaque groupe de quatre) ; les autres alternent
    // de façon régulière (A, B, A, relance) plutôt que par tirage au hasard.
    let n = pats.len() - 1;
    if bar % 4 == 3 {
        Some(pats[n])
    } else if bar.is_multiple_of(2) || n < 2 {
        Some(pats[0])
    } else {
        Some(pats[1 + (abs_bar as usize / 4) % (n - 1)])
    }
}

fn bass_bar(song: &SongDef, ctx: &BarCtx, chord: &ChordPos, out: &mut [Note; 16]) {
    let Some(pat) = pick_variant(song.bass[ctx.kind as usize], ctx.bar, ctx.abs_bar) else { return };
    let key = song.key_midi as i32;
    let root = fold_into(key + chord.root as i32, song.bass_lo as i32);
    let ints = chord.kind.intervals();
    let third = ints[1] as i32;
    let b = pat.as_bytes();
    let mut i = 0;
    while i < 16.min(b.len()) {
        let off = match b[i] {
            b'0' => Some(0),
            b'5' => Some(7),
            b'8' => Some(12),
            b'3' => Some(third),
            b'7' => Some(10),
            b'u' => Some(-12),
            _ => None,
        };
        if let Some(off) = off {
            let mut j = i + 1;
            while j < 16.min(b.len()) && b[j] == b'-' {
                j += 1;
            }
            let len = ((j - i) as f32 * song.bass_gate).round().max(1.0) as u8;
            let vel = if i % 4 == 0 { 112 } else if i % 2 == 0 { 96 } else { 80 };
            out[i] = Note { midi: (root + off).clamp(18, 90) as u8, vel, len };
            i = j;
        } else {
            i += 1;
        }
    }
}

/// Échelle d'arpège : hauteurs de l'accord en montant, à partir de `lo`.
fn arp_ladder(song: &SongDef, chord: &ChordPos) -> ([i32; 14], usize) {
    let key = song.key_midi as i32;
    let ints = chord.kind.intervals();
    let mut cands = [0i32; 20];
    let mut n = 0;
    for oct in -2..5 {
        for &iv in ints {
            let p = key + chord.root as i32 + iv as i32 + 12 * oct;
            if p >= song.arp_lo as i32 && n < cands.len() {
                cands[n] = p;
                n += 1;
            }
        }
    }
    cands[..n].sort_unstable();
    let mut out = [0i32; 14];
    let m = n.min(14);
    out[..m].copy_from_slice(&cands[..m]);
    (out, m)
}

fn arp_bar(song: &SongDef, ctx: &BarCtx, chord: &ChordPos, out: &mut [Note; 16]) {
    let Some(pat) = pick_variant(song.arp[ctx.kind as usize], ctx.bar, ctx.abs_bar) else { return };
    let (ladder, n) = arp_ladder(song, chord);
    if n == 0 {
        return;
    }
    let b = pat.as_bytes();
    let mut i = 0;
    while i < 16.min(b.len()) {
        if let Some(d) = (b[i] as char).to_digit(16) {
            let mut j = i + 1;
            while j < 16.min(b.len()) && b[j] == b'-' {
                j += 1;
            }
            let idx = (d as usize).min(n - 1);
            let vel = if i % 4 == 0 { 100 } else if i % 2 == 0 { 84 } else { 70 };
            out[i] = Note { midi: ladder[idx].clamp(24, 108) as u8, vel, len: (j - i) as u8 };
            i = j;
        } else {
            i += 1;
        }
    }
}

fn stab_bar(song: &SongDef, ctx: &BarCtx, out: &mut [Note; 16]) {
    let Some(pat) = pick_variant(song.stab[ctx.kind as usize], ctx.bar, ctx.abs_bar) else { return };
    let b = pat.as_bytes();
    let mut i = 0;
    while i < 16.min(b.len()) {
        if b[i] == b'x' || b[i] == b'X' {
            let mut j = i + 1;
            while j < 16.min(b.len()) && b[j] == b'-' {
                j += 1;
            }
            out[i] = Note { midi: 1, vel: if b[i] == b'X' { 118 } else { 100 }, len: (j - i) as u8 };
            i = j;
        } else {
            i += 1;
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Batterie, relances
// ------------------------------------------------------------------------------------------------------------------

fn drum_bar(song: &SongDef, ctx: &BarCtx, p: &mut BarPlan) {
    let set = &song.drums[ctx.kind as usize];
    let pat = if ctx.bar % 4 == 3 { &set.b } else { &set.a };
    p.kick = lane(pat.kick);
    p.snare = lane(pat.snare);
    p.clap = lane(pat.clap);
    p.hat = lane(pat.hat);
    p.ohat = lane(pat.ohat);
    let (t, ti) = tom_lane(pat.tom);
    p.tom = t;
    p.tom_idx = ti;

    let last = ctx.bar + 1 == ctx.bars;
    let first = ctx.bar == 0;
    let mut rng = SeqRng::new(hash64(song.seed, ctx.abs_bar, 0xF111));

    if ctx.kind == SectionKind::Build {
        // Roulement de caisse claire qui s'accélère et grossit sur toute la montée ; la grosse caisse se tait sur le
        // dernier temps de la dernière mesure pour laisser un « trou » avant le refrain.
        let progress = (ctx.bar as f32 + 0.0) / ctx.bars.max(1) as f32;
        let every = if progress < 0.25 {
            4
        } else if progress < 0.5 {
            2
        } else {
            1
        };
        for s in 0..16 {
            if s % every == 0 {
                let t = (ctx.bar as f32 * 16.0 + s as f32) / (ctx.bars.max(1) as f32 * 16.0);
                p.snare[s] = (40.0 + 87.0 * t) as u8;
            }
        }
        p.clap = [0; 16];
        if last {
            for s in 12..16 {
                p.kick[s] = 0;
            }
        }
        return;
    }

    if last && ctx.kind != SectionKind::Outro && ctx.kind != SectionKind::Break {
        let style = match song.fill {
            Fill::Mixed => {
                if rng.f() < 0.5 { Fill::Snare } else { Fill::Toms }
            }
            f => f,
        };
        match style {
            Fill::Snare => {
                for s in 8..16 {
                    p.snare[s] = (70 + (s - 8) * 8) as u8;
                    p.clap[s] = 0;
                }
                for s in 8..16 {
                    p.kick[s] = 0;
                }
            }
            _ => {
                let seq = [(8usize, 2u8), (10, 2), (12, 1), (13, 1), (14, 0), (15, 0)];
                for (s, ti) in seq {
                    p.tom[s] = 112;
                    p.tom_idx[s] = ti;
                    p.snare[s] = 0;
                    p.clap[s] = 0;
                    p.kick[s] = 0;
                }
                p.kick[14] = 100;
            }
        }
    }
    // Cymbale et impact à l'entrée d'un refrain.
    if first && ctx.kind == SectionKind::Drop {
        p.crash = true;
        p.impact = true;
    }
    if first && ctx.kind == SectionKind::Break {
        p.impact = true;
    }
    if first && ctx.kind == SectionKind::Verse && ctx.variant == 0 {
        p.crash = true;
    }
}

/// Plan complet d'une mesure : une fonction pure de (morceau, contexte).
pub fn plan_bar(song: &SongDef, ctx: &BarCtx) -> BarPlan {
    let chord = chord_at(song, ctx.kind, ctx.bar);
    let mut p = BarPlan {
        chord_root: chord.root,
        chord_kind: chord.kind,
        chord_start: chord.start,
        chord_steps_left: chord.bars_left * 16,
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
    drum_bar(song, ctx, &mut p);
    bass_bar(song, ctx, &chord, &mut p.bass);
    arp_bar(song, ctx, &chord, &mut p.arp);
    lead_bar(song, ctx, &chord, &mut p.lead);
    stab_bar(song, ctx, &mut p.stab);
    p
}

/// Vérifie la cohérence des données d'un morceau (longueurs des motifs, progressions…). Renvoie les erreurs.
pub fn validate(song: &SongDef) -> Vec<String> {
    let mut errs = Vec::new();
    for k in 0..6 {
        if song.section(SectionKind::ALL[k]).prog as usize >= song.progs.len() {
            errs.push(format!("{}: progression {k} hors limites", song.name));
        }
    }
    let mut bad: Vec<String> = Vec::new();
    let mut chk = |what: &str, s: &str, n: usize| {
        if s.len() != n {
            bad.push(format!("{}: {what} \"{s}\" fait {} caractères au lieu de {n}", song.name, s.len()));
        }
    };
    for (ki, set) in song.drums.iter().enumerate() {
        for pat in [&set.a, &set.b] {
            for (w, s) in [("kick", pat.kick), ("snare", pat.snare), ("clap", pat.clap), ("hat", pat.hat), ("ohat", pat.ohat), ("tom", pat.tom)] {
                chk(&format!("batterie[{ki}].{w}"), s, 16);
            }
        }
    }
    for k in 0..6 {
        for s in song.bass[k] {
            chk(&format!("basse[{k}]"), s, 16);
        }
        for s in song.arp[k] {
            chk(&format!("arpège[{k}]"), s, 16);
        }
        for s in song.stab[k] {
            chk(&format!("accords[{k}]"), s, 16);
        }
        for s in song.lead_rhythm[k] {
            chk(&format!("mélodie[{k}]"), s, 32);
        }
    }
    errs.extend(bad);
    errs
}
