//! Rend un fichier WAV de 12 secondes avec la même voix moteur/pneus que le jeu, pour pouvoir l'écouter sans lancer
//! le jeu : `cargo run --release --example audio_preview` écrit `docs/media/engine_preview.wav`.
//!
//! Scénario (vitesse relative, charge, glisse) : accélération complète avec changements de rapport (0-3,5 s), levée de
//! pied (claquements, 3,5-4,5 s), virage en glisse (4,5-7,5 s), pleine vitesse au limiteur (7,5-9,5 s), décélération.
use neuroapex::audio_dsp::EngineVoice;

fn main() {
    let sr = 44_100u32;
    let mut v = EngineVoice::new(sr as f32);
    let mut pcm: Vec<i16> = Vec::new();
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t.clamp(0.0, 1.0);
    for i in 0..(12 * sr) {
        let t = i as f32 / sr as f32;
        let (speed, thr, drift) = if t < 3.5 {
            (lerp(0.05, 1.0, t / 3.5), 1.0, 0.0)
        } else if t < 4.5 {
            (lerp(1.0, 0.85, t - 3.5), 0.0, 0.0)
        } else if t < 7.5 {
            let k = (t - 4.5) / 3.0;
            (0.62, 0.55, (k * std::f32::consts::PI).sin())
        } else if t < 9.5 {
            (1.28, 1.0, 0.0)
        } else {
            (lerp(1.28, 0.2, (t - 9.5) / 2.5), 0.0, 0.0)
        };
        let s = v.process(true, speed, thr, drift);
        pcm.push((s * 0.9 * i16::MAX as f32) as i16);
    }
    let data_len = (pcm.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in &pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write("docs/media/engine_preview.wav", &out).expect("écriture");
    let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f32 / i16::MAX as f32;
    println!("docs/media/engine_preview.wav : {:.1} s, {:.0} Ko, crête {:.2}", pcm.len() as f32 / sr as f32, out.len() as f32 / 1024.0, peak);
}
