//! Le son est jugé à l'oreille, mais ses propriétés mesurables se testent : borné, sans continu, déterministe, plus
//! aigu quand le régime monte dans un rapport, plus fort sous charge, crissement dans la bonne bande, silence en pause.
use neuroapex::audio_dsp::EngineVoice;

const SR: f32 = 44_100.0;

fn render(v: &mut EngineVoice, n: usize, active: bool, speed: f32, thr: f32, drift: f32) -> Vec<f32> {
    (0..n).map(|_| v.process(active, speed, thr, drift)).collect()
}

/// Voix « chaude » : 0,6 s de stabilisation (les lissages) puis `secs` secondes mesurées.
fn settled(speed: f32, thr: f32, drift: f32, secs: f32) -> Vec<f32> {
    let mut v = EngineVoice::new(SR);
    render(&mut v, (0.6 * SR) as usize, true, speed, thr, drift);
    render(&mut v, (secs * SR) as usize, true, speed, thr, drift)
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// Puissance à la fréquence f (algorithme de Goertzel).
fn power_at(x: &[f32], f: f32) -> f32 {
    let w = std::f32::consts::TAU * f / SR;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for &v in x {
        let s0 = v + c * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    (s1 * s1 + s2 * s2 - c * s1 * s2) / (x.len() as f32).powi(2)
}

fn band_energy(x: &[f32], lo: f32, hi: f32) -> f32 {
    let mut e = 0.0;
    let mut f = lo;
    while f <= hi {
        e += power_at(x, f);
        f += 25.0;
    }
    e
}

fn centroid(x: &[f32]) -> f32 {
    let (mut num, mut den) = (0.0f32, 0.0f32);
    let mut f = 60.0;
    while f < 4000.0 {
        let p = power_at(x, f);
        num += f * p;
        den += p;
        f += 20.0;
    }
    num / den.max(1e-12)
}

#[test]
fn output_is_always_finite_and_bounded_even_with_hostile_inputs() {
    let mut v = EngineVoice::new(SR);
    let hostile = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 9.0, 0.0, 1.0, 1.3, 1e30];
    for (i, &a) in hostile.iter().enumerate() {
        for &b in &hostile {
            for &c in &hostile {
                for s in render(&mut v, 300, i % 2 == 0, a, b, c) {
                    assert!(s.is_finite() && s.abs() <= 1.0, "échantillon invalide : {s}");
                }
            }
        }
    }
}

#[test]
fn no_dc_offset_and_deterministic() {
    let a = settled(0.5, 0.8, 0.3, 1.0);
    let mean = a.iter().sum::<f32>() / a.len() as f32;
    assert!(mean.abs() < 0.02, "continu : {mean}");
    assert_eq!(a, settled(0.5, 0.8, 0.3, 1.0), "le son n'est pas déterministe");
}

#[test]
fn pitch_rises_with_speed_inside_a_gear() {
    // 0,20 et 0,30 sont dans le même rapport ; la fondamentale monte de ~180 à ~255 Hz.
    let low = centroid(&settled(0.20, 0.7, 0.0, 0.5));
    let high = centroid(&settled(0.30, 0.7, 0.0, 0.5));
    assert!(high > low * 1.08, "le timbre ne monte pas avec le régime : {low:.0} Hz -> {high:.0} Hz");
}

#[test]
fn throttle_makes_it_louder() {
    let off = rms(&settled(0.5, 0.05, 0.0, 0.4));
    let full = rms(&settled(0.5, 1.0, 0.0, 0.4));
    assert!(full > off * 1.3, "la charge ne change pas le niveau : {off:.4} -> {full:.4}");
}

#[test]
fn tyre_squeal_lives_in_the_high_band() {
    let calm = settled(0.5, 0.5, 0.0, 0.5);
    let slide = settled(0.5, 0.5, 1.0, 0.5);
    let ratio = band_energy(&slide, 1200.0, 2800.0) / band_energy(&calm, 1200.0, 2800.0).max(1e-14);
    assert!(ratio > 20.0, "le crissement n'ajoute pas assez d'énergie en 1,2-2,8 kHz : x{ratio:.1}");
}

#[test]
fn silent_when_inactive() {
    let mut v = EngineVoice::new(SR);
    render(&mut v, SR as usize, true, 0.8, 1.0, 0.5);
    render(&mut v, SR as usize, false, 0.8, 1.0, 0.5); // 1 s pour que les lissages retombent
    let tail = render(&mut v, 4000, false, 0.8, 1.0, 0.5);
    assert!(rms(&tail) < 1e-3, "bruit résiduel en pause : {}", rms(&tail));
}

#[test]
fn rev_limiter_chops_the_signal_in_the_red_zone() {
    let x = settled(1.3, 1.0, 0.0, 0.5);
    let win = (0.004 * SR) as usize;
    let levels: Vec<f32> = x.chunks(win).map(rms).collect();
    let max = levels.iter().cloned().fold(0.0f32, f32::max);
    let min = levels.iter().cloned().fold(f32::MAX, f32::min);
    assert!(max > min * 1.2, "pas de modulation du limiteur : {min:.3}..{max:.3}");
}
