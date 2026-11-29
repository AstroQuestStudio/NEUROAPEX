//! Affiche en texte la partition générée d'une section : accord, batterie, basse, arpège, mélodie, une ligne de 16
//! doubles-croches par mesure. Permet de relire la composition sans l'écouter.
//!
//! `cargo run --release --example print_score -- <morceau 0-4> <intro|verse|build|drop|break|outro> [variante]`
use neuroapex::music::midi_name;
use neuroapex::music_score::*;
use neuroapex::music_songs::song;

fn row(notes: &[Note; 16]) -> String {
    let mut s = String::new();
    for n in notes {
        if n.midi == 0 {
            s.push_str(" .  ");
        } else if n.midi == 1 {
            s.push_str(" #  ");
        } else {
            s.push_str(&format!("{:<4}", midi_name(n.midi)));
        }
    }
    s
}

fn lane(l: &[u8; 16], ch: char) -> String {
    l.iter().map(|&v| if v == 0 { ' ' } else if v > 110 { ch.to_ascii_uppercase() } else { ch }).map(|c| format!("{c}   ")).collect()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let id: usize = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
    let kind = match a.get(2).map(String::as_str).unwrap_or("drop") {
        "intro" => SectionKind::Intro,
        "verse" => SectionKind::Verse,
        "build" => SectionKind::Build,
        "break" => SectionKind::Break,
        "outro" => SectionKind::Outro,
        _ => SectionKind::Drop,
    };
    let variant: u32 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
    let s = song(id);
    let bars = s.section(kind).bars as u32;
    println!("{} ({}, {:.0} BPM, {}) : {} {} mesures, variante {variant}", s.name, s.style, s.bpm, s.key_name, kind.name(), bars);
    for bar in 0..bars {
        let p = plan_bar(s, &BarCtx { kind, variant, bar, bars, cycle: 0, abs_bar: bar as u64 });
        println!("\nmesure {bar}  accord {:?}+{}", p.chord_kind, p.chord_root);
        println!("  pas    {}", (0..16).map(|i| format!("{i:<4}")).collect::<String>());
        println!("  kick   {}", lane(&p.kick, 'k'));
        println!("  snare  {}", lane(&p.snare, 's'));
        println!("  hat    {}", lane(&p.hat, 'h'));
        println!("  tom    {}", lane(&p.tom, 't'));
        println!("  basse  {}", row(&p.bass));
        println!("  arpège {}", row(&p.arp));
        println!("  lead   {}", row(&p.lead));
    }
}
