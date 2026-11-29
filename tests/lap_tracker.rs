use glam::Vec2;
use neuroapex::lab::LapTracker;
use neuroapex::presets::default_presets;
use neuroapex::track::Track;

fn track() -> Track {
    Track::from_def(default_presets().remove(0), 0)
}

/// Avancer pas à pas le long de la ligne centrale : un tour par passage de ligne, instant de
/// franchissement interpolé sous le tick.
#[test]
fn lap_counted_once_per_crossing_with_subtick_time() {
    let t = track();
    let m = t.samples.len();
    let start = m / 100;
    let mut lt = LapTracker::new(&t, t.samples[start].pos);
    // 1 échantillon par tick : un tour = m ticks ; le franchissement tombe pile entre deux.
    let mut tick = 0u64;
    for k in 1..=(2 * m) {
        tick += 1;
        let pos = t.samples[(start + k) % m].pos;
        lt.update(&t, pos, tick);
    }
    assert_eq!(lt.laps, 2);
    let c = &lt.crossings;
    // Le premier franchissement a lieu après (m - start) échantillons.
    assert!((c[0] - (m - start) as f64).abs() < 1.01, "{:?}", c);
    // Tour lancé = m ticks exactement (à l'interpolation près).
    assert!(((c[1] - c[0]) - m as f64).abs() < 0.5, "{:?}", c);
}

/// Marche arrière autour de la ligne et va-et-vient : aucun tour fabriqué.
#[test]
fn lap_tracker_rejects_reverse_wrap() {
    let t = track();
    let m = t.samples.len();
    let start = 5usize;
    let mut lt = LapTracker::new(&t, t.samples[start].pos);
    let mut tick = 0;
    // Recule de 20 échantillons (passe la ligne à l'envers), puis revient, 10 fois.
    for _ in 0..10 {
        for k in 0..20 {
            tick += 1;
            lt.update(&t, t.samples[(start + m - k) % m].pos, tick);
        }
        for k in (0..20).rev() {
            tick += 1;
            lt.update(&t, t.samples[(start + m - k) % m].pos, tick);
        }
    }
    assert_eq!(lt.laps, 0);
    let _ = Vec2::ZERO;
}
