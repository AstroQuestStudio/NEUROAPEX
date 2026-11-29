//! Rend la musique procédurale en fichiers WAV stéréo 16 bits, hors-ligne, sans carte son, pour pouvoir l'écouter et
//! l'analyser (voir `tools/analyze_music.py`).
//!
//! ```text
//! cargo run --release --example render_music -- [--song N|all] [--secs 120] [--mode race|auto]
//!                                               [--sr 44100] [--out local/music_render] [--sfx] [--no-events]
//! ```
//!
//! - `--mode auto`  : arc fixe du mode menu (intro, couplets, montée, refrains, pont, fin).
//! - `--mode race`  : course scénarisée : feux de départ, accélération, tours, record, élimination massive (breakdown),
//!   fin de génération puis nouvelle génération.
//! - `--no-events`  : sans les stingers du scénario (pour mesurer leur effet par différence).
//! - `--sfx`        : écrit aussi `sfx_preview.wav` (tous les effets sonores, dans la tonalité de chaque morceau).
//!
//! Pour chaque morceau : `<nom>_<mode>.wav` et `<nom>_<mode>.sections.csv` (instant, section, mesure, intensité),
//! et le temps de calcul (rapport au temps réel, en pourcentage d'un cœur).
use neuroapex::music::{MusicEngine, MusicEvent};
use neuroapex::music_songs::{song, SONG_COUNT};
use neuroapex::sfx::{Sfx, SfxKind};
use std::io::Write;
use std::time::Instant;

fn write_wav(path: &str, sr: u32, pcm: &[i16]) {
    let data_len = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, out).expect("écriture du WAV");
}

/// Scénario de course : (course en cours, vitesse du meilleur, part en vie) à l'instant t.
fn race_state(t: f32) -> (bool, f32, f32) {
    let lerp = |a: f32, b: f32, k: f32| a + (b - a) * k.clamp(0.0, 1.0);
    if t < 6.0 {
        (false, 0.0, 1.0) // feux de départ
    } else if t < 78.0 {
        // course : accélération, puis allure de croisière ; les voitures s'éliminent lentement
        (true, lerp(0.1, 0.95, (t - 6.0) / 14.0), lerp(1.0, 0.7, (t - 6.0) / 72.0))
    } else if t < 80.0 {
        (true, 0.95, lerp(0.7, 0.12, (t - 78.0) / 2.0)) // élimination massive
    } else if t < 96.0 {
        (true, lerp(0.95, 0.75, (t - 80.0) / 16.0), 0.12)
    } else if t < 102.0 {
        (true, 0.0, 0.0) // fin de génération
    } else if t < 112.0 {
        (true, lerp(0.1, 1.0, (t - 102.0) / 10.0), 1.0) // nouvelle génération
    } else {
        (true, 1.0, lerp(1.0, 0.8, (t - 112.0) / 40.0))
    }
}

const RACE_EVENTS: [(f32, MusicEvent); 7] = [
    (6.0, MusicEvent::Go),
    (34.0, MusicEvent::Lap),
    (56.0, MusicEvent::Lap),
    (67.0, MusicEvent::Record),
    (84.0, MusicEvent::Elim),
    (102.0, MusicEvent::Go),
    (130.0, MusicEvent::Lap),
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let get = |k: &str, d: &str| -> String {
        args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| d.to_string())
    };
    let sr: u32 = get("--sr", "44100").parse().unwrap_or(44100);
    let secs: f32 = get("--secs", "120").parse().unwrap_or(120.0);
    let mode = get("--mode", "race");
    let out_dir = get("--out", "local/music_render");
    let which = get("--song", "all");
    let seed: u64 = get("--seed", "1").parse().unwrap_or(1);
    std::fs::create_dir_all(&out_dir).expect("création du dossier de sortie");

    let ids: Vec<usize> = if which == "all" {
        (0..SONG_COUNT).collect()
    } else {
        vec![which.parse::<usize>().unwrap_or(0).min(SONG_COUNT - 1)]
    };

    for id in ids {
        let def = song(id);
        let slug: String = def.name.to_lowercase().replace(' ', "_");
        let mut eng = MusicEngine::new(id, sr as f32, seed);
        eng.set_auto(mode == "auto");
        eng.solo_mask = u16::from_str_radix(get("--mask", "ffff").trim_start_matches("0x"), 16).unwrap_or(0xFFFF);
        let tag = get("--tag", "");
        let n_frames = (secs * sr as f32) as usize;
        let mut pcm: Vec<i16> = Vec::with_capacity(n_frames * 2);
        let mut csv = String::from("t_s,section,section_bar,abs_bar,intensity\n");
        let mut last_bar = u64::MAX;
        let mut ev_idx = 0;
        let t0 = Instant::now();
        let block = 256usize;
        let mut done = 0usize;
        let mut buf = vec![0.0f32; block * 2];
        while done < n_frames {
            let t = done as f32 / sr as f32;
            if mode == "race" {
                let (racing, speed, alive) = race_state(t);
                eng.set_mood(racing, speed, alive);
                while ev_idx < RACE_EVENTS.len() && RACE_EVENTS[ev_idx].0 <= t {
                    if !args.iter().any(|a| a == "--no-events") {
                        eng.trigger(RACE_EVENTS[ev_idx].1);
                    }
                    ev_idx += 1;
                }
            }
            let n = block.min(n_frames - done);
            eng.render_interleaved(&mut buf[..n * 2]);
            for s in &buf[..n * 2] {
                pcm.push((s.clamp(-1.0, 1.0) * 32767.0).round() as i16);
            }
            done += n;
            let st = eng.state();
            if st.abs_bar != last_bar {
                last_bar = st.abs_bar;
                csv.push_str(&format!("{:.3},{},{},{},{:.3}\n", t, st.kind.name(), st.section_bar, st.abs_bar, st.intensity));
            }
        }
        let elapsed = t0.elapsed().as_secs_f32();
        let wav = format!("{out_dir}/{slug}_{mode}{tag}.wav");
        write_wav(&wav, sr, &pcm);
        std::fs::write(format!("{out_dir}/{slug}_{mode}{tag}.sections.csv"), csv).expect("écriture du CSV");
        let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f32 / 32768.0;
        let rms = (pcm.iter().map(|&s| (s as f32 / 32768.0).powi(2)).sum::<f32>() / pcm.len().max(1) as f32).sqrt();
        println!(
            "{:<18} {:<22} {:>5.1} BPM {:<10} | {} : {:.0} s rendues en {:.2} s -> {:.2} % d'un coeur | crête {:.3} rms {:.1} dBFS",
            def.name,
            def.style,
            def.bpm,
            def.key_name,
            wav,
            secs,
            elapsed,
            100.0 * elapsed / secs,
            peak,
            20.0 * rms.max(1e-9).log10()
        );
        let _ = std::io::stdout().flush();
    }

    if args.iter().any(|a| a == "--sfx") {
        // Chaque effet, deux fois, dans la tonalité de chaque morceau.
        let mut sfx = Sfx::new(sr as f32);
        let mut pcm: Vec<i16> = Vec::new();
        for id in 0..SONG_COUNT {
            let def = song(id);
            let minor = def.scale.get(2).copied().unwrap_or(4) == 3;
            sfx.set_key(def.key_midi, minor);
            for kind in SfxKind::ALL {
                sfx.trigger(kind);
                for _ in 0..(1.1 * sr as f32) as usize {
                    let (l, r) = sfx.next_frame();
                    pcm.push((l.clamp(-1.0, 1.0) * 32767.0) as i16);
                    pcm.push((r.clamp(-1.0, 1.0) * 32767.0) as i16);
                }
            }
        }
        let path = format!("{out_dir}/sfx_preview.wav");
        write_wav(&path, sr, &pcm);
        println!("{path} : effets sonores, {} s", pcm.len() / 2 / sr as usize);
    }
}
