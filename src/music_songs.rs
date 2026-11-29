//! Les cinq morceaux de NEUROAPEX, entièrement décrits par des données : tempo, tonalité, structure, progressions,
//! motifs de batterie/basse/arpège, instruments et mélange. La composition elle-même (mélodies, variations, relances)
//! est produite par `music_score::plan_bar`.
//!
//! Les motifs sont des chaînes de 16 caractères (une mesure en doubles-croches) :
//! - batterie : `x` coup normal, `X` accent, `o` doux, `g` fantôme, `.` silence ;
//! - basse : `0` fondamentale, `5` quinte, `8` octave, `3` tierce, `7` septième mineure, `u` octave en dessous,
//!   `-` prolonge la note, `.` silence ;
//! - arpège : un chiffre hexadécimal = rang dans l'échelle des notes de l'accord, `-` prolonge, `.` silence ;
//! - accords plaqués : `x` coup (`X` plus fort), `-` prolonge.
//!
//! Les rythmes de mélodie font 32 caractères (deux mesures) : `x` attaque, `-` prolonge, `.` silence.

use crate::music_score::*;
use crate::music_synth::{Kit, Patch, Wave};

pub const SONG_COUNT: usize = 5;

/// Indice du morceau de menu (ambiance orchestrale).
pub const MENU_SONG: usize = 4;

pub fn song(id: usize) -> &'static SongDef {
    &SONGS[id % SONG_COUNT]
}

const fn m(l: &[usize]) -> u16 {
    let mut i = 0;
    let mut r = 0u16;
    while i < l.len() {
        r |= 1 << l[i];
        i += 1;
    }
    r
}

const fn dp(kick: &'static str, snare: &'static str, clap: &'static str, hat: &'static str, ohat: &'static str, tom: &'static str) -> DrumPat {
    DrumPat { kick, snare, clap, hat, ohat, tom }
}

const NO: &str = "................";

// Rythmes de mélodie partagés (32 pas = 2 mesures).
const R1: &str = "x-----.-x--x--x-x-----.-x-x-x---";
const R2: &str = "x---x---x-x-x---x---x-x-x---x---";
const R3: &str = "x--x--x---x--x--x--x--x-x-----x-";
const R4: &str = "x-------x-----x-x-------x---x---";
const R5: &str = "x--x----x--x----x--x----x-x-x---";
const R6: &str = "x-------x---x---x-------x-----x-";

const NONE: Pats = &[];

// ==================================================================================================================
// 0. NEON APEX : synthwave / outrun, 118 BPM, la mineur
// ==================================================================================================================

const NA_VERSE: DrumSet = DrumSet {
    a: dp("x...x...x...x...", "....x.......x...", "....x.......x...", "x.o.x.o.x.o.x.o.", NO, NO),
    b: dp("x...x...x...x.x.", "....x.......x..g", "....x.......x...", "x.o.x.o.x.o.x.o.", NO, NO),
};
const NA_BUILD: DrumSet = DrumSet {
    a: dp("x...x...x...x...", NO, NO, "x.x.x.x.x.x.x.x.", NO, NO),
    b: dp("x...x...x...x...", NO, NO, "x.x.x.x.x.x.x.x.", NO, NO),
};
const NA_DROP: DrumSet = DrumSet {
    a: dp("x...x...x...x...", "....x.......x...", "....x.......x...", "xoxoxoxoxoxoxoxo", "..x...x...x...x.", NO),
    b: dp("x...x...x...x.x.", "....x.......x..x", "....x.......x...", "xoxoxoxoxoxoxoxo", "..x...x...x...x.", NO),
};
const NA_BREAK: DrumSet = DrumSet {
    a: dp(NO, NO, NO, "o...o...o...o...", NO, "l..............."),
    b: dp(NO, NO, NO, "o...o...o...o...", NO, "l.......l......."),
};

const NEON_APEX: SongDef = SongDef {
    name: "Neon Apex",
    style: "Synthwave / Outrun",
    bpm: 118.0,
    swing: 0.0,
    key_midi: 45,
    key_name: "A minor",
    scale: &[0, 2, 3, 5, 7, 8, 10],
    seed: 0x4E45_4F4E_4150_4558,
    sections: [
        SectionDef { bars: 4, prog: 0, mask: m(&[L_PAD, L_ARP, L_HAT, L_FX]) },
        SectionDef { bars: 8, prog: 1, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_LEAD, L_FX]) },
        SectionDef { bars: 4, prog: 2, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_FX]) },
        SectionDef { bars: 8, prog: 3, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_LEAD, L_STAB, L_FX]) },
        SectionDef { bars: 4, prog: 4, mask: m(&[L_PAD, L_ARP, L_LEAD, L_HAT, L_PERC, L_FX]) },
        SectionDef { bars: 4, prog: 0, mask: m(&[L_PAD, L_ARP, L_BASS, L_HAT, L_FX]) },
    ],
    progs: &[
        &[(0, ChordKind::Min, 2), (8, ChordKind::Maj, 2)],
        &[(0, ChordKind::Min, 2), (8, ChordKind::Maj, 2), (3, ChordKind::Maj, 2), (10, ChordKind::Maj, 2)],
        &[(0, ChordKind::Min, 1), (8, ChordKind::Maj, 1), (5, ChordKind::Min, 1), (10, ChordKind::Maj, 1)],
        &[
            (0, ChordKind::Min, 1),
            (8, ChordKind::Maj, 1),
            (3, ChordKind::Maj, 1),
            (10, ChordKind::Maj, 1),
            (0, ChordKind::Min, 1),
            (8, ChordKind::Maj, 1),
            (5, ChordKind::Min, 1),
            (10, ChordKind::Maj, 1),
        ],
        &[(8, ChordKind::Maj7, 2), (10, ChordKind::Maj, 1), (0, ChordKind::Min7, 1)],
    ],
    gates: [0.0, 0.0, 0.12, 0.4, 0.0, 0.0, 0.22, 0.58, 0.7, 0.0],
    drums: [NA_VERSE, NA_VERSE, NA_BUILD, NA_DROP, NA_BREAK, NA_VERSE],
    fill: Fill::Snare,
    bass: [
        NONE,
        &["0-0-0-0-0-0-0-0-", "0-0-0-0-0-0-8-0-", "0-0-0-8-0-0-5-7-"],
        &["0-0-0-0-0-0-0-0-", "0000000000000000"],
        &["0000000000000000", "0000000800000008", "0008000800085005"],
        &["0---------------", "0-------5-------"],
        &["0---------------"],
    ],
    bass_lo: 33,
    bass_gate: 0.8,
    arp: [
        &["0.2.4.2.0.2.4.2.", "0.2.4.5.4.2.0.2."],
        &["0123432101234321", "0213243502132435", "0123432101234567"],
        &["0123432101234321", "0246024602460246"],
        &["0123432101234321", "0213243502132435", "0246642002466420"],
        &["0...2...4...2...", "0.2.4.2.0.2.4.5."],
        &["0.2.4.2.0.2.4.2."],
    ],
    arp_lo: 57,
    stab: [NONE, NONE, NONE, &["..x...x...x...x."], NONE, NONE],
    stab_lo: 57,
    stab_power: false,
    lead_rhythm: [NONE, &[R4, R2], &[R2], &[R1, R3, R2], &[R4], NONE],
    lead_base: 69,
    lead_lo: -2,
    lead_hi: 6,
    pad_lo: 55,
    autos: [
        Auto { by_int: 0.5, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto { by_int: 0.6, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto { by_int: 1.0, lfo_bars: 8.0, lfo_oct: 0.3 },
        Auto { by_int: 0.3, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto::NONE,
    ],
    patches: Patches {
        bass: Patch { unison: 2, detune: 8.0, sub: 0.6, a: 0.003, d: 0.25, s: 0.55, r: 0.08, cutoff: 420.0, res: 0.3, env_amt: 2.2, f_decay: 0.18, key_track: 0.3, post_drive: 1.6, gain: 0.55, ..Patch::BASE },
        pad: Patch { unison: 4, detune: 24.0, width: 1.0, a: 0.6, d: 1.0, s: 0.85, r: 1.4, cutoff: 1500.0, res: 0.1, env_amt: 0.6, f_decay: 2.0, gain: 0.22, ..Patch::BASE },
        arp: Patch { unison: 2, detune: 10.0, width: 0.5, a: 0.003, d: 0.22, s: 0.0, r: 0.12, cutoff: 1800.0, res: 0.25, env_amt: 2.4, f_decay: 0.16, key_track: 0.5, gain: 0.32, ..Patch::BASE },
        lead: Patch { unison: 3, detune: 16.0, width: 0.7, a: 0.012, d: 0.4, s: 0.7, r: 0.35, cutoff: 3200.0, res: 0.2, env_amt: 1.2, f_decay: 0.5, key_track: 0.4, drive: 1.3, glide: 0.04, vib_depth: 14.0, vib_delay: 0.25, gain: 0.34, ..Patch::BASE },
        stab: Patch { wave: Wave::Square(0.4), unison: 2, detune: 14.0, width: 0.6, a: 0.002, d: 0.16, s: 0.0, r: 0.1, cutoff: 1500.0, res: 0.2, env_amt: 2.0, f_decay: 0.12, gain: 0.26, ..Patch::BASE },
        sting: Patch { unison: 3, detune: 14.0, width: 0.8, a: 0.004, d: 0.5, s: 0.35, r: 0.5, cutoff: 4200.0, res: 0.15, env_amt: 1.0, f_decay: 0.4, key_track: 0.4, gain: 0.34, ..Patch::BASE },
    },
    kit: Kit { kick_f0: 165.0, kick_f1: 48.0, kick_tau: 0.24, kick_click: 0.35, kick_drive: 1.7, snare_f: 195.0, snare_noise: 0.8, snare_tau: 0.17, snare_hp: 1600.0, clap_tau: 0.14, ..Kit::BASE },
    mix: Mix {
        gain: [0.49, 0.62, 0.49, 0.53, 0.69, 0.94, 1.41, 0.85, 0.85, 0.24],
        rev: [0.0, 0.40, 0.12, 0.35, 0.0, 0.30, 0.28, 0.30, 0.25, 0.4],
        del: [0.0, 0.0, 0.0, 0.0, 0.0, 0.05, 0.35, 0.40, 0.20, 0.2],
        duck: [0.0, 0.0, 0.0, 0.0, 0.45, 0.5, 0.3, 0.2, 0.35, 0.0],
        rev_rt60: 2.0,
        rev_size: 1.1,
        rev_damp: 0.4,
        rev_ret: 0.8,
        del_beats: 0.75,
        del_fb: 0.38,
        del_ret: 0.7,
        master: 1.0,
    },
};

// ==================================================================================================================
// 1. REDLINE PROTOCOL : drum'n'bass, 172 BPM, mi mineur
// ==================================================================================================================

const RP_VERSE: DrumSet = DrumSet {
    a: dp("x.........x.....", "....x.......x...", NO, "x.x.x.x.x.x.x.x.", ".............o..", NO),
    b: dp("x.........x..x..", "....x.......x..g", NO, "x.x.x.x.x.x.x.x.", ".............o..", NO),
};
const RP_BUILD: DrumSet = DrumSet {
    a: dp("x.........x.....", NO, NO, "x.x.x.x.x.x.x.x.", NO, NO),
    b: dp("x.........x.....", NO, NO, "x.x.x.x.x.x.x.x.", NO, NO),
};
const RP_DROP: DrumSet = DrumSet {
    a: dp("x.........x.....", "....x..g.g..x..g", NO, "xoxoxoxoxoxoxoxo", "......x.......x.", NO),
    b: dp("x.........x...x.", "....x.......x.x.", NO, "xoxoxoxoxoxoxoxo", "......x.......x.", NO),
};
const RP_BREAK: DrumSet = DrumSet {
    a: dp(NO, NO, NO, "o...o...o...o...", NO, "l..............."),
    b: dp(NO, NO, NO, "o...o...o...o...", NO, "l.......l......."),
};

const REDLINE_PROTOCOL: SongDef = SongDef {
    name: "Redline Protocol",
    style: "Drum'n'Bass",
    bpm: 172.0,
    swing: 0.04,
    key_midi: 40,
    key_name: "E minor",
    scale: &[0, 2, 3, 5, 7, 8, 10],
    seed: 0x5245_444C_494E_4550,
    sections: [
        SectionDef { bars: 4, prog: 0, mask: m(&[L_PAD, L_ARP, L_HAT, L_FX]) },
        SectionDef { bars: 8, prog: 1, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_LEAD, L_FX]) },
        SectionDef { bars: 4, prog: 2, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_FX]) },
        SectionDef { bars: 16, prog: 3, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_LEAD, L_STAB, L_FX]) },
        SectionDef { bars: 8, prog: 4, mask: m(&[L_PAD, L_ARP, L_LEAD, L_HAT, L_PERC, L_FX]) },
        SectionDef { bars: 4, prog: 0, mask: m(&[L_PAD, L_ARP, L_BASS, L_HAT, L_FX]) },
    ],
    progs: &[
        &[(0, ChordKind::Min, 2), (8, ChordKind::Maj, 2)],
        &[(0, ChordKind::Min, 4), (8, ChordKind::Maj, 4)],
        &[(0, ChordKind::Min, 1), (8, ChordKind::Maj, 1), (10, ChordKind::Maj, 2)],
        &[(0, ChordKind::Min, 2), (8, ChordKind::Maj, 2), (10, ChordKind::Maj, 2), (7, ChordKind::Min, 2)],
        &[(8, ChordKind::Maj7, 4), (0, ChordKind::Min7, 4)],
    ],
    gates: [0.0, 0.0, 0.1, 0.5, 0.0, 0.0, 0.2, 0.55, 0.7, 0.0],
    drums: [RP_VERSE, RP_VERSE, RP_BUILD, RP_DROP, RP_BREAK, RP_VERSE],
    fill: Fill::Snare,
    bass: [
        NONE,
        &["0---------0-5---", "0-----0---7---5-", "0-0-0-0-8-8-5-7-"],
        &["0-------0-------", "0-0-0-0-0-0-0-0-"],
        &["0---------0-5---", "0-----0---7---5-", "0---0---0---5-7-"],
        &["0---------------", "0-------5-------"],
        &["0---------------"],
    ],
    bass_lo: 35,
    bass_gate: 0.9,
    arp: [
        &["0...2...4...2..."],
        &["0.1.2.1.0.1.2.4.", "0.2.1.3.2.4.3.5."],
        &["0.2.4.2.0.2.4.2.", "0123456701234567"],
        &["0.1.2.1.0.1.2.4.", "0.2.4.2.1.3.5.3.", "0.1.2.3.4.5.6.7."],
        &["0...2...4...5...", "0.2.4.5.4.2.0.2."],
        &["0.1.2.1.0.1.2.4."],
    ],
    arp_lo: 64,
    stab: [NONE, NONE, NONE, &["x.....x.....x...", "x..x..x.x.x.x..."], NONE, NONE],
    stab_lo: 64,
    stab_power: false,
    lead_rhythm: [NONE, &[R4, R5], &[R2], &[R5, R1, R3], &[R4], NONE],
    lead_base: 64,
    lead_lo: 0,
    lead_hi: 9,
    pad_lo: 52,
    autos: [
        Auto { by_int: 0.3, lfo_bars: 0.5, lfo_oct: 0.9 },
        Auto { by_int: 0.5, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto { by_int: 0.8, lfo_bars: 4.0, lfo_oct: 0.3 },
        Auto { by_int: 0.3, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto::NONE,
    ],
    patches: Patches {
        bass: Patch { unison: 3, detune: 22.0, width: 0.3, sub: 0.5, a: 0.004, d: 0.3, s: 0.8, r: 0.1, cutoff: 520.0, res: 0.35, env_amt: 0.8, f_decay: 0.4, key_track: 0.2, post_drive: 2.2, gain: 0.5, ..Patch::BASE },
        pad: Patch { unison: 3, detune: 18.0, width: 1.0, a: 0.8, d: 1.0, s: 0.85, r: 1.2, cutoff: 1100.0, res: 0.1, env_amt: 0.5, f_decay: 2.0, gain: 0.2, ..Patch::BASE },
        arp: Patch { unison: 2, detune: 8.0, width: 0.5, a: 0.002, d: 0.13, s: 0.0, r: 0.08, cutoff: 2200.0, res: 0.3, env_amt: 2.5, f_decay: 0.1, key_track: 0.6, gain: 0.3, ..Patch::BASE },
        lead: Patch { unison: 3, detune: 14.0, width: 0.6, a: 0.01, d: 0.3, s: 0.6, r: 0.25, cutoff: 2600.0, res: 0.35, env_amt: 1.4, f_decay: 0.3, key_track: 0.4, drive: 1.5, vib_depth: 10.0, vib_delay: 0.2, gain: 0.3, ..Patch::BASE },
        stab: Patch { unison: 3, detune: 12.0, width: 0.8, a: 0.002, d: 0.2, s: 0.1, r: 0.15, cutoff: 1800.0, res: 0.2, env_amt: 1.5, f_decay: 0.15, gain: 0.28, ..Patch::BASE },
        sting: Patch { unison: 3, detune: 14.0, width: 0.8, a: 0.003, d: 0.4, s: 0.3, r: 0.4, cutoff: 4500.0, res: 0.2, env_amt: 1.0, f_decay: 0.3, key_track: 0.4, gain: 0.32, ..Patch::BASE },
    },
    kit: Kit { kick_f0: 190.0, kick_f1: 55.0, kick_pitch_tau: 0.025, kick_tau: 0.14, kick_click: 0.4, kick_drive: 2.0, snare_f: 215.0, snare_noise: 0.85, snare_tau: 0.12, snare_hp: 2300.0, hat_hp: 8800.0, hat_tau: 0.02, ohat_tau: 0.12, tom_f: 130.0, ..Kit::BASE },
    mix: Mix {
        gain: [0.58, 0.67, 0.63, 0.55, 0.54, 1.01, 1.90, 0.88, 1.35, 0.23],
        rev: [0.0, 0.3, 0.1, 0.3, 0.0, 0.3, 0.25, 0.28, 0.25, 0.4],
        del: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.3, 0.3, 0.2],
        duck: [0.0, 0.0, 0.0, 0.0, 0.3, 0.6, 0.3, 0.25, 0.45, 0.0],
        rev_rt60: 1.2,
        rev_size: 0.8,
        rev_damp: 0.45,
        rev_ret: 0.8,
        del_beats: 0.75,
        del_fb: 0.35,
        del_ret: 0.65,
        master: 1.0,
    },
};

// ==================================================================================================================
// 2. RUBBER AND FIRE : electro-rock, 138 BPM, ré mineur (blues)
// ==================================================================================================================

const RF_VERSE: DrumSet = DrumSet {
    a: dp("x.....x.x.......", "....x.......x...", NO, "x.x.x.x.x.x.x.x.", NO, NO),
    b: dp("x.....x.x.....x.", "....x.......x.g.", NO, "x.x.x.x.x.x.x.x.", NO, NO),
};
const RF_BUILD: DrumSet = DrumSet {
    a: dp("x...x...x...x...", NO, NO, "x.x.x.x.x.x.x.x.", NO, NO),
    b: dp("x...x...x...x...", NO, NO, "x.x.x.x.x.x.x.x.", NO, NO),
};
const RF_DROP: DrumSet = DrumSet {
    a: dp("x...x...x...x...", "....x.......x...", NO, "x.x.x.x.x.x.x.x.", "..o...o...o...o.", NO),
    b: dp("x..x..x.x..x..x.", "....x.......x...", NO, "x.x.x.x.x.x.x.x.", "..o...o...o...o.", NO),
};
const RF_BREAK: DrumSet = DrumSet {
    a: dp(NO, NO, NO, NO, NO, "L..............."),
    b: dp(NO, NO, NO, NO, NO, "L.......L......."),
};

const RUBBER_AND_FIRE: SongDef = SongDef {
    name: "Rubber and Fire",
    style: "Electro-Rock",
    bpm: 138.0,
    swing: 0.0,
    key_midi: 38,
    key_name: "D minor",
    scale: &[0, 3, 5, 6, 7, 10],
    seed: 0x5255_4242_4552_4649,
    sections: [
        SectionDef { bars: 4, prog: 0, mask: m(&[L_KICK, L_HAT, L_STAB, L_PAD, L_FX]) },
        SectionDef { bars: 8, prog: 1, mask: m(&[L_KICK, L_SNARE, L_HAT, L_BASS, L_STAB, L_PAD, L_LEAD, L_FX]) },
        SectionDef { bars: 4, prog: 2, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_STAB, L_PAD, L_ARP, L_FX]) },
        SectionDef { bars: 8, prog: 3, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_STAB, L_PAD, L_ARP, L_LEAD, L_FX]) },
        SectionDef { bars: 4, prog: 4, mask: m(&[L_PAD, L_ARP, L_LEAD, L_PERC, L_FX]) },
        SectionDef { bars: 4, prog: 0, mask: m(&[L_KICK, L_SNARE, L_HAT, L_BASS, L_STAB, L_FX]) },
    ],
    progs: &[
        &[(0, ChordKind::Min, 4)],
        &[(0, ChordKind::Min, 2), (8, ChordKind::Maj, 1), (10, ChordKind::Maj, 1)],
        &[(0, ChordKind::Min, 1), (8, ChordKind::Maj, 1), (10, ChordKind::Maj, 2)],
        &[
            (0, ChordKind::Min, 1),
            (8, ChordKind::Maj, 1),
            (3, ChordKind::Maj, 1),
            (10, ChordKind::Maj, 1),
            (0, ChordKind::Min, 1),
            (8, ChordKind::Maj, 1),
            (5, ChordKind::Min, 1),
            (10, ChordKind::Maj, 1),
        ],
        &[(8, ChordKind::Maj, 2), (10, ChordKind::Maj, 2)],
    ],
    gates: [0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.3, 0.5, 0.1, 0.0],
    drums: [RF_VERSE, RF_VERSE, RF_BUILD, RF_DROP, RF_BREAK, RF_VERSE],
    fill: Fill::Mixed,
    bass: [
        NONE,
        &["0-0-0-0-0-0-0-0-", "0-0-0-0-0-0-8-0-", "0-0-0-0-5-5-7-8-"],
        &["0-0-0-0-0-0-0-0-", "0000000000000000"],
        &["0-0-0-0-0-0-0-0-", "0--0--0-0--0--0-", "0-0-0-0-0-0-5-7-"],
        &["0---------------"],
        &["0-0-0-0-0-0-0-0-"],
    ],
    bass_lo: 36,
    bass_gate: 0.85,
    arp: [
        NONE,
        NONE,
        &["0.2.0.2.0.2.0.2.", "0.2.4.2.0.2.4.2."],
        &["0.1.2.1.0.1.2.1.", "0.2.4.2.0.2.4.2.", "0.1.2.3.4.3.2.1."],
        &["0...2...4...2...", "0.2.4.2.0.2.4.2."],
        NONE,
    ],
    arp_lo: 57,
    stab: [
        &["x.x.x.x.x.x.x.x."],
        &["x.x.x.x.x.x.x.x.", "x.x.x.x.x.x.xxx."],
        &["x.x.x.x.x.x.x.x.", "x.x.x.x.x.x.xxx."],
        &["x-x-x-x-x-x-x-x-", "x-x-x-x-x-x-xxx."],
        NONE,
        &["x.x.x.x.x.x.x.x."],
    ],
    stab_lo: 50,
    stab_power: true,
    lead_rhythm: [NONE, &[R4, R2], &[R2], &[R3, R1, R5], &[R4], NONE],
    lead_base: 62,
    lead_lo: -1,
    lead_hi: 7,
    pad_lo: 55,
    autos: [
        Auto { by_int: 0.4, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto { by_int: 0.5, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto { by_int: 0.6, lfo_bars: 4.0, lfo_oct: 0.3 },
        Auto { by_int: 0.3, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto { by_int: 0.5, lfo_bars: 0.0, lfo_oct: 0.0 },
    ],
    patches: Patches {
        bass: Patch { unison: 2, detune: 6.0, sub: 0.5, a: 0.002, d: 0.2, s: 0.7, r: 0.06, cutoff: 650.0, res: 0.2, env_amt: 1.2, f_decay: 0.15, drive: 1.8, post_drive: 2.0, gain: 0.5, ..Patch::BASE },
        pad: Patch { unison: 3, detune: 16.0, width: 1.0, a: 0.4, d: 1.0, s: 0.85, r: 0.9, cutoff: 1300.0, res: 0.1, env_amt: 0.5, f_decay: 1.5, gain: 0.18, ..Patch::BASE },
        arp: Patch { wave: Wave::Square(0.5), unison: 2, detune: 9.0, width: 0.5, a: 0.002, d: 0.14, s: 0.0, r: 0.1, cutoff: 2200.0, res: 0.3, env_amt: 2.0, f_decay: 0.12, gain: 0.26, ..Patch::BASE },
        lead: Patch { unison: 2, detune: 12.0, width: 0.4, a: 0.008, d: 0.3, s: 0.65, r: 0.2, cutoff: 3400.0, res: 0.2, env_amt: 1.0, f_decay: 0.3, key_track: 0.3, drive: 5.0, post_drive: 1.3, vib_depth: 18.0, vib_rate: 5.8, vib_delay: 0.2, gain: 0.26, ..Patch::BASE },
        stab: Patch { unison: 3, detune: 10.0, width: 0.5, a: 0.002, d: 0.12, s: 0.45, r: 0.07, cutoff: 2600.0, res: 0.12, env_amt: 0.8, f_decay: 0.1, drive: 7.0, post_drive: 1.5, gain: 0.3, ..Patch::BASE },
        sting: Patch { unison: 2, detune: 12.0, width: 0.4, a: 0.004, d: 0.4, s: 0.5, r: 0.3, cutoff: 3800.0, res: 0.2, env_amt: 1.0, f_decay: 0.3, key_track: 0.3, drive: 4.0, post_drive: 1.2, gain: 0.3, ..Patch::BASE },
    },
    kit: Kit { kick_f0: 140.0, kick_f1: 50.0, kick_pitch_tau: 0.04, kick_tau: 0.2, kick_click: 0.55, kick_drive: 2.2, snare_f: 185.0, snare_body: 0.6, snare_noise: 0.9, snare_tau: 0.16, snare_hp: 1500.0, hat_hp: 6500.0, hat_tau: 0.04, ohat_tau: 0.3, tom_f: 95.0, tom_tau: 0.28, crash_tau: 2.2, ..Kit::BASE },
    mix: Mix {
        gain: [0.48, 0.60, 0.45, 0.33, 0.55, 1.20, 1.29, 0.82, 0.37, 0.23],
        rev: [0.0, 0.25, 0.08, 0.2, 0.0, 0.25, 0.2, 0.25, 0.12, 0.35],
        del: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.25, 0.3, 0.05, 0.15],
        duck: [0.0, 0.0, 0.0, 0.0, 0.2, 0.4, 0.2, 0.1, 0.15, 0.0],
        rev_rt60: 1.1,
        rev_size: 0.8,
        rev_damp: 0.5,
        rev_ret: 0.75,
        del_beats: 0.5,
        del_fb: 0.3,
        del_ret: 0.6,
        master: 1.0,
    },
};

// ==================================================================================================================
// 3. NIGHT SHIFT : techno tendue, 130 BPM, do phrygien
// ==================================================================================================================

const NS_VERSE: DrumSet = DrumSet {
    a: dp("x...x...x...x...", NO, "....x.......x...", "g.gxg.gxg.gxg.gx", "..x...x...x...x.", ".......h.....h.."),
    b: dp("x...x...x...x...", NO, "....x.......x...", "g.gxg.gxg.gxg.gx", "..x...x...x...x.", "..h..h.h..h..h.h"),
};
const NS_BUILD: DrumSet = DrumSet {
    a: dp("x...x...x...x...", NO, NO, "g.gxg.gxg.gxg.gx", NO, NO),
    b: dp("x...x...x...x...", NO, NO, "g.gxg.gxg.gxg.gx", NO, NO),
};
const NS_BREAK: DrumSet = DrumSet {
    a: dp(NO, NO, NO, "g.g.g.g.g.g.g.g.", NO, "m..............."),
    b: dp(NO, NO, NO, "g.g.g.g.g.g.g.g.", NO, "m.......m......."),
};

const NIGHT_SHIFT: SongDef = SongDef {
    name: "Night Shift",
    style: "Tense Techno",
    bpm: 130.0,
    swing: 0.03,
    key_midi: 36,
    key_name: "C phrygian",
    scale: &[0, 1, 3, 5, 7, 8, 10],
    seed: 0x4E49_4748_5453_4846,
    sections: [
        SectionDef { bars: 4, prog: 0, mask: m(&[L_KICK, L_HAT, L_PAD, L_FX]) },
        SectionDef { bars: 8, prog: 1, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_STAB, L_FX]) },
        SectionDef { bars: 4, prog: 2, mask: m(&[L_KICK, L_SNARE, L_HAT, L_BASS, L_PAD, L_ARP, L_STAB, L_FX]) },
        SectionDef { bars: 8, prog: 3, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_LEAD, L_STAB, L_FX]) },
        SectionDef { bars: 4, prog: 4, mask: m(&[L_PAD, L_ARP, L_STAB, L_HAT, L_PERC, L_LEAD, L_FX]) },
        SectionDef { bars: 4, prog: 0, mask: m(&[L_KICK, L_HAT, L_BASS, L_PAD, L_FX]) },
    ],
    progs: &[
        &[(0, ChordKind::Min, 4)],
        &[(0, ChordKind::Min7, 4), (1, ChordKind::Maj7, 2), (0, ChordKind::Min7, 2)],
        &[(0, ChordKind::Min, 2), (1, ChordKind::Maj, 2)],
        &[
            (0, ChordKind::Min7, 2),
            (1, ChordKind::Maj7, 1),
            (0, ChordKind::Min7, 1),
            (0, ChordKind::Min7, 2),
            (10, ChordKind::Maj, 1),
            (1, ChordKind::Maj7, 1),
        ],
        &[(8, ChordKind::Maj7, 2), (1, ChordKind::Maj7, 2)],
    ],
    gates: [0.0, 0.0, 0.0, 0.45, 0.0, 0.0, 0.3, 0.6, 0.45, 0.0],
    drums: [NS_VERSE, NS_VERSE, NS_BUILD, NS_VERSE, NS_BREAK, NS_VERSE],
    fill: Fill::Snare,
    bass: [
        NONE,
        &[".000.000.000.000", ".008.000.008.000", ".000.000.0005870"],
        &[".000.000.000.000", "0000000000000000"],
        &[".000.000.000.000", ".008.000.008.000", ".000.000.0005870"],
        &["0---------------"],
        &[".000.000.000.000"],
    ],
    bass_lo: 33,
    bass_gate: 0.6,
    arp: [
        NONE,
        &["0.0.2.0.0.3.0.5.", "0.00.20.0.30.0.5", "0.0.0.2.0.3.5.7."],
        &["0.0.2.0.0.3.0.5.", "0.0.0.0.0.0.0.0."],
        &["0.0.2.0.0.3.0.5.", "0.00.20.0.30.0.5", "0.0.0.2.0.3.5.7."],
        &["0...2...3...2..."],
        NONE,
    ],
    arp_lo: 48,
    stab: [
        NONE,
        &["...x......x....."],
        &["...x......x....."],
        &["...x......x.....", "...x....x..x...."],
        &["x---------------"],
        NONE,
    ],
    stab_lo: 55,
    stab_power: false,
    lead_rhythm: [NONE, NONE, NONE, &[R4, R6], &[R6], NONE],
    lead_base: 60,
    lead_lo: 0,
    lead_hi: 7,
    pad_lo: 53,
    autos: [
        Auto { by_int: 0.5, lfo_bars: 4.0, lfo_oct: 0.6 },
        Auto { by_int: 0.4, lfo_bars: 16.0, lfo_oct: 0.5 },
        Auto { by_int: 1.2, lfo_bars: 8.0, lfo_oct: 1.0 },
        Auto { by_int: 0.4, lfo_bars: 8.0, lfo_oct: 0.4 },
        Auto { by_int: 0.5, lfo_bars: 0.0, lfo_oct: 0.0 },
    ],
    patches: Patches {
        bass: Patch { sub: 0.6, a: 0.002, d: 0.12, s: 0.4, r: 0.05, cutoff: 300.0, res: 0.4, env_amt: 2.6, f_decay: 0.1, key_track: 0.2, post_drive: 2.0, gain: 0.5, ..Patch::BASE },
        pad: Patch { unison: 3, detune: 14.0, width: 1.0, a: 1.0, d: 1.0, s: 0.8, r: 1.4, cutoff: 700.0, res: 0.15, env_amt: 0.4, f_decay: 2.0, gain: 0.2, ..Patch::BASE },
        arp: Patch { a: 0.002, d: 0.18, s: 0.25, r: 0.06, cutoff: 500.0, res: 0.78, env_amt: 3.0, f_decay: 0.14, key_track: 0.5, glide: 0.045, post_drive: 2.4, gain: 0.26, ..Patch::BASE },
        lead: Patch { wave: Wave::Square(0.35), unison: 2, detune: 10.0, width: 0.5, a: 0.004, d: 0.25, s: 0.4, r: 0.2, cutoff: 1800.0, res: 0.45, env_amt: 2.0, f_decay: 0.3, vib_depth: 8.0, gain: 0.22, ..Patch::BASE },
        stab: Patch { unison: 3, detune: 14.0, width: 0.8, a: 0.004, d: 0.22, s: 0.0, r: 0.12, cutoff: 1400.0, res: 0.25, env_amt: 1.8, f_decay: 0.18, gain: 0.26, ..Patch::BASE },
        sting: Patch { wave: Wave::Square(0.35), unison: 2, detune: 10.0, width: 0.5, a: 0.003, d: 0.3, s: 0.4, r: 0.3, cutoff: 3000.0, res: 0.35, env_amt: 1.5, f_decay: 0.3, gain: 0.26, ..Patch::BASE },
    },
    kit: Kit { kick_f0: 130.0, kick_f1: 40.0, kick_pitch_tau: 0.05, kick_tau: 0.30, kick_click: 0.22, kick_drive: 1.9, clap_f: 1050.0, clap_tau: 0.15, hat_hp: 8200.0, ohat_tau: 0.16, tom_f: 210.0, tom_tau: 0.09, ..Kit::BASE },
    mix: Mix {
        gain: [0.44, 0.76, 0.49, 0.32, 1.46, 1.21, 1.06, 1.34, 1.57, 0.24],
        rev: [0.0, 0.3, 0.1, 0.25, 0.0, 0.45, 0.22, 0.3, 0.5, 0.4],
        del: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.3, 0.5, 0.2],
        duck: [0.0, 0.0, 0.0, 0.0, 0.4, 0.65, 0.4, 0.3, 0.5, 0.0],
        rev_rt60: 2.4,
        rev_size: 1.2,
        rev_damp: 0.5,
        rev_ret: 0.8,
        del_beats: 0.75,
        del_fb: 0.45,
        del_ret: 0.7,
        master: 1.0,
    },
};

// ==================================================================================================================
// 4. PADDOCK DAWN : ambiance orchestrale-synthétique, 84 BPM, si mineur (morceau de menu)
// ==================================================================================================================

const PD_VERSE: DrumSet = DrumSet {
    a: dp(NO, NO, NO, "o.o.o.o.o.o.o.o.", NO, "l..............."),
    b: dp(NO, NO, NO, "o.o.o.o.o.o.o.o.", NO, "l.......l......."),
};
const PD_BUILD: DrumSet = DrumSet {
    a: dp(NO, NO, NO, "o.o.o.o.o.o.o.o.", NO, "l.......l......."),
    b: dp(NO, NO, NO, "o.o.o.o.o.o.o.o.", NO, "l.......l.l.l.l."),
};
const PD_DROP: DrumSet = DrumSet {
    a: dp("x.......x.......", "............x...", NO, "o.o.o.o.o.o.o.o.", "..............o.", "L.......L......."),
    b: dp("x.......x.....x.", "............x...", NO, "o.o.o.o.o.o.o.o.", "..............o.", "L.......L.M.L.H."),
};
const PD_BREAK: DrumSet = DrumSet {
    a: dp(NO, NO, NO, NO, NO, "l..............."),
    b: dp(NO, NO, NO, NO, NO, "l..............."),
};

const PADDOCK_DAWN: SongDef = SongDef {
    name: "Paddock Dawn",
    style: "Cinematic Orchestral",
    bpm: 84.0,
    swing: 0.0,
    key_midi: 47,
    key_name: "B minor",
    scale: &[0, 2, 3, 5, 7, 8, 10],
    seed: 0x5041_4444_4F43_4B44,
    sections: [
        SectionDef { bars: 4, prog: 0, mask: m(&[L_PAD, L_ARP, L_FX]) },
        SectionDef { bars: 8, prog: 1, mask: m(&[L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_LEAD, L_FX]) },
        SectionDef { bars: 4, prog: 2, mask: m(&[L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_STAB, L_FX]) },
        SectionDef { bars: 8, prog: 3, mask: m(&[L_KICK, L_SNARE, L_HAT, L_PERC, L_BASS, L_PAD, L_ARP, L_LEAD, L_STAB, L_FX]) },
        SectionDef { bars: 4, prog: 4, mask: m(&[L_PAD, L_ARP, L_LEAD, L_PERC, L_FX]) },
        SectionDef { bars: 4, prog: 5, mask: m(&[L_PAD, L_ARP, L_BASS, L_FX]) },
    ],
    progs: &[
        &[(0, ChordKind::Min, 2), (8, ChordKind::Maj, 2)],
        &[(0, ChordKind::Min, 2), (8, ChordKind::Maj, 2), (3, ChordKind::Maj, 2), (10, ChordKind::Maj, 2)],
        &[(5, ChordKind::Min, 1), (8, ChordKind::Maj, 1), (10, ChordKind::Maj, 2)],
        &[
            (8, ChordKind::Maj, 1),
            (3, ChordKind::Maj, 1),
            (10, ChordKind::Maj, 1),
            (0, ChordKind::Min, 1),
            (8, ChordKind::Maj, 1),
            (3, ChordKind::Maj, 1),
            (5, ChordKind::Min, 1),
            (10, ChordKind::Maj, 1),
        ],
        &[(8, ChordKind::Maj7, 2), (7, ChordKind::Min7, 2)],
        &[(8, ChordKind::Maj, 2), (0, ChordKind::Min, 2)],
    ],
    gates: [0.0, 0.0, 0.2, 0.35, 0.0, 0.0, 0.1, 0.35, 0.5, 0.0],
    drums: [PD_VERSE, PD_VERSE, PD_BUILD, PD_DROP, PD_BREAK, PD_VERSE],
    fill: Fill::Toms,
    bass: [
        NONE,
        &["0---------------", "0-------5-------"],
        &["0-------0-------", "0-0-0-0-0-0-0-0-"],
        &["0-------0-------", "0-----0-0-----5-", "0-------0-5-7-8-"],
        &["0---------------"],
        &["0---------------"],
    ],
    bass_lo: 35,
    bass_gate: 0.95,
    arp: [
        &["0...2...4...2...", "0...2...4...5..."],
        &["0.1.2.3.2.1.0.1.", "0.2.4.2.3.1.4.2."],
        &["0.1.2.3.4.5.4.3.", "0123456701234567"],
        &["0.1.2.3.4.3.2.1.", "0.2.1.3.2.4.3.5.", "0123456543210123"],
        &["0...2...4...2...", "0.2.4.2.0.2.4.5."],
        &["0...2...4...2..."],
    ],
    arp_lo: 59,
    stab: [NONE, NONE, &["x---------------"], &["x---------------"], NONE, NONE],
    stab_lo: 50,
    stab_power: false,
    lead_rhythm: [NONE, &[R6, R4], &[R6], &[R2, R6, R1], &[R6], NONE],
    lead_base: 71,
    lead_lo: -2,
    lead_hi: 7,
    pad_lo: 54,
    autos: [
        Auto { by_int: 0.4, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto { by_int: 0.6, lfo_bars: 16.0, lfo_oct: 0.25 },
        Auto { by_int: 0.5, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto { by_int: 0.4, lfo_bars: 0.0, lfo_oct: 0.0 },
        Auto { by_int: 0.5, lfo_bars: 0.0, lfo_oct: 0.0 },
    ],
    patches: Patches {
        bass: Patch { unison: 2, detune: 9.0, sub: 0.3, a: 0.09, d: 0.4, s: 0.85, r: 0.3, cutoff: 650.0, res: 0.1, env_amt: 0.8, f_decay: 0.5, key_track: 0.4, vib_depth: 14.0, vib_delay: 0.3, gain: 0.5, ..Patch::BASE },
        pad: Patch { unison: 4, detune: 20.0, width: 1.0, a: 1.1, d: 1.0, s: 0.9, r: 1.8, cutoff: 2000.0, res: 0.08, env_amt: 0.5, f_decay: 3.0, key_track: 0.3, gain: 0.2, ..Patch::BASE },
        arp: Patch { wave: Wave::Fm(2.0, 1.1), a: 0.002, d: 0.9, s: 0.0, r: 0.4, cutoff: 6000.0, res: 0.1, f_decay: 0.5, gain: 0.38, ..Patch::BASE },
        lead: Patch { unison: 2, detune: 10.0, width: 0.5, a: 0.1, d: 0.5, s: 0.75, r: 0.5, cutoff: 3000.0, res: 0.1, env_amt: 1.0, f_decay: 0.6, key_track: 0.5, glide: 0.06, vib_rate: 5.2, vib_depth: 22.0, vib_delay: 0.3, gain: 0.28, ..Patch::BASE },
        stab: Patch { unison: 4, detune: 14.0, width: 0.9, a: 0.35, d: 0.6, s: 0.8, r: 0.8, cutoff: 1500.0, res: 0.1, env_amt: 0.8, f_decay: 0.8, gain: 0.2, ..Patch::BASE },
        sting: Patch { wave: Wave::Fm(3.5, 1.4), a: 0.002, d: 1.2, s: 0.0, r: 0.6, cutoff: 7000.0, res: 0.1, f_decay: 0.8, gain: 0.42, ..Patch::BASE },
    },
    kit: Kit { kick_f0: 110.0, kick_f1: 46.0, kick_pitch_tau: 0.05, kick_tau: 0.3, kick_click: 0.15, kick_drive: 1.3, snare_f: 200.0, snare_body: 0.35, snare_noise: 0.6, snare_tau: 0.22, snare_hp: 1400.0, hat_hp: 7000.0, hat_tau: 0.05, tom_f: 78.0, tom_tau: 0.55, crash_tau: 2.8, ..Kit::BASE },
    mix: Mix {
        gain: [0.66, 0.85, 0.83, 0.22, 0.77, 0.92, 0.50, 1.07, 0.75, 0.24],
        rev: [0.0, 0.5, 0.1, 0.55, 0.0, 0.4, 0.45, 0.45, 0.4, 0.5],
        del: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.35, 0.3, 0.0, 0.2],
        duck: [0.0, 0.0, 0.0, 0.0, 0.15, 0.1, 0.0, 0.0, 0.0, 0.0],
        rev_rt60: 3.8,
        rev_size: 1.7,
        rev_damp: 0.5,
        rev_ret: 1.0,
        del_beats: 0.75,
        del_fb: 0.32,
        del_ret: 0.6,
        master: 1.0,
    },
};

pub static SONGS: [SongDef; SONG_COUNT] = [NEON_APEX, REDLINE_PROTOCOL, RUBBER_AND_FIRE, NIGHT_SHIFT, PADDOCK_DAWN];
