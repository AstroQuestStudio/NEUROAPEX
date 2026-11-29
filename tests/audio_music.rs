//! La musique se juge à l'oreille, mais ses propriétés objectives se testent : données cohérentes, composition pure
//! et déterministe, mélodies consonantes sur les temps forts, signal fini et borné, absence de saut aux frontières de
//! mesure et de section, structure conforme à la définition, adaptation à la course, effets sonores dans la tonalité,
//! aucune allocation dans le chemin audio, coût de calcul. Aucun appel à un périphérique audio.
use neuroapex::music::{MusicEngine, MusicEvent};
use neuroapex::music_dsp::{soft_limit, Reverb};
use neuroapex::music_score::*;
use neuroapex::music_songs::{song, SONGS, SONG_COUNT};
use neuroapex::sfx::{Sfx, SfxKind};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;

// ---------------------------------------------------------------------------------------------------------------
// Allocateur comptant les allocations du seul thread qui l'a armé (les tests tournent en parallèle).
// ---------------------------------------------------------------------------------------------------------------

struct Counting;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ARMED.with(|a| {
            if a.get() {
                COUNT.with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ARMED.with(|a| {
            if a.get() {
                COUNT.with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

const SR: f32 = 44_100.0;

fn render(id: usize, secs: f32, auto: bool) -> Vec<f32> {
    let mut e = MusicEngine::new(id, SR, 1);
    e.set_auto(auto);
    let mut out = vec![0.0f32; (secs * SR) as usize * 2];
    e.render_interleaved(&mut out);
    out
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn dbfs(v: f32) -> f32 {
    20.0 * v.max(1e-9).log10()
}

// ---------------------------------------------------------------------------------------------------------------
// Données et composition
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn song_tables_are_consistent() {
    for s in SONGS.iter() {
        let errs = validate(s);
        assert!(errs.is_empty(), "{errs:?}");
        assert!(s.bpm > 60.0 && s.bpm < 200.0);
        assert!(s.sections.iter().all(|d| d.bars >= 4 && d.mask != 0));
        assert!(!s.name.is_empty() && !s.style.is_empty());
    }
    let mut names: Vec<_> = SONGS.iter().map(|s| s.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), SONG_COUNT, "noms de morceaux distincts");
}

fn ctx(kind: SectionKind, song: &SongDef, bar: u32, variant: u32) -> BarCtx {
    BarCtx { kind, variant, bar, bars: song.section(kind).bars as u32, cycle: 0, abs_bar: bar as u64 + 100 * variant as u64 }
}

#[test]
fn composition_is_pure_and_in_range() {
    for s in SONGS.iter() {
        for kind in SectionKind::ALL {
            for variant in 0..3 {
                for bar in 0..s.section(kind).bars as u32 {
                    let c = ctx(kind, s, bar, variant);
                    let a = plan_bar(s, &c);
                    let b = plan_bar(s, &c);
                    assert_eq!(format!("{a:?}"), format!("{b:?}"), "{} {kind:?} mesure {bar} non déterministe", s.name);
                    for n in a.bass.iter().chain(&a.arp).chain(&a.lead).filter(|n| n.midi > 0 && n.midi != 1) {
                        assert!((18..=108).contains(&n.midi), "{} hors tessiture : {n:?}", s.name);
                        assert!(n.len >= 1 && n.vel > 0);
                    }
                }
            }
        }
    }
}

/// Sur les temps forts, la mélodie ne joue que des notes de l'accord en cours : elle reste consonante.
#[test]
fn melody_is_consonant_on_strong_beats() {
    let mut checked = 0;
    for s in SONGS.iter() {
        for kind in [SectionKind::Verse, SectionKind::Drop, SectionKind::Break] {
            for bar in 0..s.section(kind).bars as u32 {
                let p = plan_bar(s, &ctx(kind, s, bar, 0));
                let chord = chord_at(s, kind, bar);
                let pcs: Vec<i32> = chord.kind.intervals().iter().map(|iv| (s.key_midi as i32 + chord.root as i32 + *iv as i32).rem_euclid(12)).collect();
                for (step, n) in p.lead.iter().enumerate() {
                    if n.midi > 0 && step % 8 == 0 {
                        checked += 1;
                        assert!(pcs.contains(&(n.midi as i32).rem_euclid(12)), "{} {kind:?} mesure {bar} pas {step} : note {} hors accord", s.name, n.midi);
                    }
                }
            }
        }
    }
    assert!(checked > 40, "trop peu de notes vérifiées : {checked}");
}

#[test]
fn melodies_repeat_with_variation() {
    // Un motif est réutilisé (les deux premières mesures d'une phrase partagent leur rythme), mais les phrases ne
    // sont pas toutes identiques : la fin de phrase change.
    for s in SONGS.iter() {
        let kind = SectionKind::Drop;
        let rows: Vec<Vec<u8>> = (0..8)
            .map(|bar| plan_bar(s, &ctx(kind, s, bar, 0)).lead.iter().map(|n| n.midi).collect())
            .collect();
        let distinct = {
            let mut r = rows.clone();
            r.sort();
            r.dedup();
            r.len()
        };
        assert!(distinct >= 3, "{} : mélodie monotone ({distinct} mesures distinctes sur 8)", s.name);
        // la seconde variante (B) diffère de la première
        let a: Vec<_> = (0..8).map(|b| plan_bar(s, &ctx(kind, s, b, 0)).lead.map(|n| n.midi)).collect();
        let b: Vec<_> = (0..8).map(|b| plan_bar(s, &ctx(kind, s, b, 1)).lead.map(|n| n.midi)).collect();
        assert_ne!(a, b, "{} : variantes A et B identiques", s.name);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Signal
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn render_is_deterministic() {
    for id in 0..SONG_COUNT {
        let a = render(id, 12.0, true);
        let b = render(id, 12.0, true);
        assert!(a == b, "morceau {id} : deux rendus de même graine diffèrent");
    }
    let mut e1 = MusicEngine::new(0, SR, 1);
    let mut e2 = MusicEngine::new(0, SR, 2);
    let (mut a, mut b) = (vec![0.0f32; 44_100 * 24], vec![0.0f32; 44_100 * 24]);
    e1.render_interleaved(&mut a);
    e2.render_interleaved(&mut b);
    assert!(a != b, "des graines différentes devraient donner des variations");
}

#[test]
fn output_is_finite_bounded_and_audible() {
    for id in 0..SONG_COUNT {
        // 100 s : traverse l'intro, les couplets, la montée et au moins un refrain de chaque morceau
        let x = render(id, 100.0, true);
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(x.iter().all(|v| v.is_finite()), "{} : NaN ou infini", song(id).name);
        assert!(peak < 0.99, "{} : crête {peak}", song(id).name);
        assert!(peak > 0.3, "{} : trop faible (crête {peak})", song(id).name);
        let level = dbfs(rms(&x));
        assert!((-20.0..=-9.0).contains(&level), "{} : niveau RMS {level:.1} dBFS hors plage", song(id).name);
        let dc = x.iter().sum::<f32>() / x.len() as f32;
        assert!(dc.abs() < 0.002, "{} : continu {dc}", song(id).name);
        // jamais de silence : chaque seconde au-dessus de -50 dBFS (hors fondu d'entrée)
        for (i, sec) in x.chunks(44_100 * 2).enumerate().skip(1) {
            assert!(dbfs(rms(sec)) > -50.0, "{} : silence à {i} s", song(id).name);
        }
    }
}

/// Plus grand saut d'échantillon (canal le plus défavorable) entre les indices [a, b[ d'un rendu stéréo entrelacé.
fn max_jump(x: &[f32], a: usize, b: usize) -> f32 {
    let mut m = 0.0f32;
    for i in a.max(1)..b.min(x.len() / 2) {
        m = m.max((x[2 * i] - x[2 * i - 2]).abs()).max((x[2 * i + 1] - x[2 * i - 1]).abs());
    }
    m
}

/// Aucun clic aux transitions. Une coupure ou un lancement brutal d'une couche, un saut de filtre ou un vol de voix
/// ajouteraient, à l'instant de la frontière, un saut d'échantillon de l'ordre de l'amplitude de la couche. On compare
/// donc, pour le mélange complet puis pour les seules couches tonales (basse, nappe, arpège, mélodie, accords), le plus
/// grand saut dans les ±2 ms des départs de section avec celui des départs de mesure ordinaires, qui portent déjà les
/// mêmes attaques de notes (arêtes de dents de scie, grosse caisse).
#[test]
fn no_clicks_at_bar_and_section_boundaries() {
    for id in 0..SONG_COUNT {
        let name = song(id).name;
        for (label, mask, ratio) in [("mélange complet", 0xFFFFu16, 2.0f32), ("couches tonales", bit(L_BASS) | bit(L_PAD) | bit(L_ARP) | bit(L_LEAD) | bit(L_STAB), 1.35)] {
            let mut e = MusicEngine::new(id, SR, 1);
            e.set_auto(true);
            e.solo_mask = mask;
            let n = (110.0 * SR) as usize;
            let mut x = vec![0.0f32; n * 2];
            let mut starts: Vec<(usize, bool)> = Vec::new(); // (échantillon, début de section ?)
            let mut last_bar = u64::MAX;
            for i in 0..n {
                let (l, r) = e.next_frame();
                x[2 * i] = l;
                x[2 * i + 1] = r;
                let st = e.state();
                if st.abs_bar != last_bar {
                    last_bar = st.abs_bar;
                    starts.push((i, st.section_bar == 0));
                }
            }
            let win = |i: usize| max_jump(&x, i.saturating_sub(90), i + 90);
            let bars: Vec<f32> = starts.iter().skip(1).filter(|s| !s.1).map(|s| win(s.0)).collect();
            let sections: Vec<f32> = starts.iter().skip(1).filter(|s| s.1).map(|s| win(s.0)).collect();
            assert!(sections.len() >= 5, "{name} : seulement {} sections en 110 s", sections.len());
            let bar_max = bars.iter().fold(0.0f32, |m, v| m.max(*v));
            let worst = sections.iter().fold(0.0f32, |m, v| m.max(*v));
            assert!(worst <= ratio * bar_max, "{name} ({label}) : saut {worst:.3} à un départ de section, contre {bar_max:.3} au pire sur les départs de mesure ordinaires");
        }
    }
}

/// La réverbération a la durée de queue demandée (à l'amortissement des aigus près) et une queue dense, sans trous.
#[test]
fn reverb_tail_matches_requested_decay() {
    for (rt, size, damp) in [(1.2f32, 0.8f32, 0.45f32), (2.0, 1.1, 0.4), (3.8, 1.7, 0.5)] {
        let mut r = Reverb::new(SR, rt, size, damp, 0.018);
        let n = (6.0 * SR) as usize;
        let ir: Vec<f32> = (0..n).map(|i| r.process(if i == 0 { 1.0 } else { 0.0 }, if i == 0 { 1.0 } else { 0.0 }).0).collect();
        assert!(ir.iter().all(|v| v.is_finite()));
        // intégrale de Schroeder
        let mut e = vec![0.0f64; n];
        let mut acc = 0.0f64;
        for i in (0..n).rev() {
            acc += (ir[i] as f64).powi(2);
            e[i] = acc;
        }
        let at = |db: f64| (0..n).find(|&i| 10.0 * (e[i] / e[0]).log10() < db).unwrap_or(n - 1) as f32 / SR;
        let t60 = (at(-35.0) - at(-5.0)) * 2.0;
        assert!(t60 > 0.6 * rt && t60 < 1.1 * rt, "rt60 demandé {rt} s, mesuré {t60:.2} s");
        let dense = ir[(0.3 * SR) as usize..(0.8 * SR) as usize].iter().filter(|v| v.abs() > 1e-6).count() as f32 / (0.5 * SR);
        assert!(dense > 0.9, "queue trouée (densité {dense:.2})");
    }
}

#[test]
fn soft_limiter_never_reaches_full_scale() {
    let mut x = -50.0f32;
    let mut prev = soft_limit(x);
    while x < 50.0 {
        x += 0.01;
        let y = soft_limit(x);
        assert!(y.abs() < 1.0 && y >= prev - 1e-6, "monotone et borné à {x}");
        prev = y;
    }
    assert_eq!(soft_limit(0.3), 0.3);
}

// ---------------------------------------------------------------------------------------------------------------
// Structure et adaptation
// ---------------------------------------------------------------------------------------------------------------

/// Parcourt le morceau et renvoie la liste (section, nombre de mesures) dans l'ordre.
fn structure(e: &mut MusicEngine, secs: f32, mood: impl Fn(f32) -> (bool, f32, f32)) -> Vec<(SectionKind, u32)> {
    let mut v: Vec<(SectionKind, u32)> = Vec::new();
    let mut last_bar = u64::MAX;
    let n = (secs * SR) as usize;
    for i in 0..n {
        if i % 256 == 0 {
            let (r, s, a) = mood(i as f32 / SR);
            e.set_mood(r, s, a);
        }
        e.next_frame();
        let st = e.state();
        if st.abs_bar != last_bar {
            last_bar = st.abs_bar;
            if st.section_bar == 0 || v.is_empty() {
                v.push((st.kind, 1));
            } else if let Some(l) = v.last_mut() {
                l.1 += 1;
            }
        }
    }
    v
}

#[test]
fn auto_arc_follows_song_structure() {
    for id in 0..SONG_COUNT {
        let s = song(id);
        let mut e = MusicEngine::new(id, SR, 1);
        e.set_auto(true);
        let v = structure(&mut e, 200.0, |_| (false, 0.0, 1.0));
        let expected = [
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
        for (k, (kind, bars)) in v.iter().take(expected.len() - 1).enumerate() {
            assert_eq!(*kind, expected[k], "{} : section {k}", s.name);
            assert_eq!(*bars, s.section(*kind).bars as u32, "{} : durée de {kind:?}", s.name);
        }
    }
}

#[test]
fn intensity_selects_sections() {
    // Course rapide, voitures en vie : on atteint le refrain.
    let mut e = MusicEngine::new(0, SR, 1);
    e.set_auto(false);
    let hot = structure(&mut e, 120.0, |_| (true, 1.0, 1.0));
    assert!(hot.iter().any(|(k, _)| *k == SectionKind::Drop), "pas de refrain en course rapide : {hot:?}");
    // Course lente, presque tout le monde éliminé : jamais de montée ni de refrain.
    let mut e = MusicEngine::new(0, SR, 1);
    e.set_auto(false);
    let cold = structure(&mut e, 150.0, |_| (true, 0.1, 0.3));
    assert!(cold.iter().all(|(k, _)| !matches!(k, SectionKind::Drop | SectionKind::Build)), "refrain à faible intensité : {cold:?}");
}

#[test]
fn mass_elimination_triggers_breakdown() {
    for id in 0..SONG_COUNT {
        let mut e = MusicEngine::new(id, SR, 1);
        e.set_auto(false);
        let mut reached_drop_at = None;
        let mut break_at = None;
        let n = (240.0 * SR) as usize;
        for i in 0..n {
            let t = i as f32 / SR;
            if i % 256 == 0 {
                // les voitures s'éliminent d'un coup 8 s après le début du premier refrain
                let alive = match reached_drop_at {
                    Some(t0) if t > t0 + 8.0 => 0.1,
                    _ => 1.0,
                };
                e.set_mood(true, 1.0, alive);
            }
            e.next_frame();
            let st = e.state();
            if reached_drop_at.is_none() && st.kind == SectionKind::Drop && st.section_bar >= 1 {
                reached_drop_at = Some(t);
            }
            if let Some(t0) = reached_drop_at
                && break_at.is_none()
                && t > t0 + 8.0
                && st.kind == SectionKind::Break
            {
                break_at = Some(t - (t0 + 8.0));
            }
        }
        let d = break_at.unwrap_or_else(|| panic!("{} : pas de breakdown après l'élimination massive", song(id).name));
        let bar_s = song(id).bar_seconds();
        // détection (≤ 2 s) puis attente de la frontière de mesure
        assert!(d < 2.5 + 2.0 * bar_s, "{} : breakdown tardif ({d:.1} s)", song(id).name);
    }
}

#[test]
fn breakdown_thins_out_the_mix() {
    let mut e = MusicEngine::new(1, SR, 1);
    e.set_auto(false);
    let (mut drop_rms, mut break_rms) = (Vec::new(), Vec::new());
    let mut buf = vec![0.0f32; 2 * 2048];
    for chunk in 0..(120.0 * SR / 2048.0) as usize {
        let t = chunk as f32 * 2048.0 / SR;
        let alive = if t > 70.0 { 0.1 } else { 1.0 };
        e.set_mood(true, 1.0, alive);
        e.render_interleaved(&mut buf);
        let st = e.state();
        if st.kind == SectionKind::Drop && st.section_bar >= 2 {
            drop_rms.push(rms(&buf));
        } else if st.kind == SectionKind::Break && st.section_bar >= 1 {
            break_rms.push(rms(&buf));
        }
    }
    assert!(!drop_rms.is_empty() && !break_rms.is_empty());
    let d = drop_rms.iter().sum::<f32>() / drop_rms.len() as f32;
    let b = break_rms.iter().sum::<f32>() / break_rms.len() as f32;
    assert!(dbfs(d) - dbfs(b) > 3.0, "le breakdown devrait être nettement plus léger : refrain {:.1} dB, pont {:.1} dB", dbfs(d), dbfs(b));
}

#[test]
fn stingers_change_the_music_and_stay_bounded() {
    for ev in [MusicEvent::Lap, MusicEvent::Record, MusicEvent::Go, MusicEvent::Elim] {
        let mut a = MusicEngine::new(2, SR, 1);
        let mut b = MusicEngine::new(2, SR, 1);
        for e in [&mut a, &mut b] {
            e.set_auto(false);
            e.set_mood(true, 0.9, 0.9);
        }
        let mut diff = 0.0f32;
        let mut peak = 0.0f32;
        for i in 0..(30.0 * SR) as usize {
            if i == (20.0 * SR) as usize {
                b.trigger(ev);
            }
            let (la, _) = a.next_frame();
            let (lb, rb) = b.next_frame();
            if i > (20.0 * SR) as usize {
                diff += (la - lb).abs();
            }
            peak = peak.max(lb.abs()).max(rb.abs());
        }
        assert!(diff > 5.0, "{ev:?} sans effet audible (somme des écarts {diff})");
        assert!(peak < 0.99, "{ev:?} : crête {peak}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Effets sonores
// ---------------------------------------------------------------------------------------------------------------

fn goertzel(x: &[f32], f: f32) -> f32 {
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

#[test]
fn sfx_are_bounded_and_decay() {
    for kind in SfxKind::ALL {
        let mut s = Sfx::new(SR);
        s.set_key(45, true);
        s.trigger(kind);
        let mut out = Vec::new();
        for _ in 0..(2.6 * SR) as usize {
            let (l, r) = s.next_frame();
            assert!(l.is_finite() && r.is_finite());
            out.push(l);
        }
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.05 && peak < 0.8, "{kind:?} : crête {peak}");
        let tail = &out[out.len() - 4410..];
        assert!(rms(tail) < 1e-4, "{kind:?} : ne s'éteint pas");
    }
}

#[test]
fn sfx_follow_the_music_key() {
    // Les feux (rouge) sonnent sur la tonique du morceau : A2 -> A4 (440 Hz), D2 -> D4 (293,7 Hz).
    for (key, hz) in [(45u8, 440.0f32), (38, 293.66), (47, 493.88)] {
        let mut s = Sfx::new(SR);
        s.set_key(key, true);
        s.trigger(SfxKind::BeepRed);
        let x: Vec<f32> = (0..(0.2 * SR) as usize).map(|_| s.next_frame().0).collect();
        let on_key = goertzel(&x, hz);
        let off_key = goertzel(&x, hz * 1.0595); // un demi-ton plus haut
        assert!(on_key > 20.0 * off_key, "clé {key} : la tonique {hz} Hz devrait dominer ({on_key} contre {off_key})");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Temps réel
// ---------------------------------------------------------------------------------------------------------------

/// Après la construction, le chemin audio n'alloue jamais (callback temps réel), même à travers les changements de
/// section, les stingers et le breakdown.
#[test]
fn audio_path_does_not_allocate() {
    let mut e = MusicEngine::new(3, SR, 1);
    e.set_auto(false);
    let mut buf = vec![0.0f32; 2 * 512];
    // échauffement : première mesure, premières notes
    e.set_mood(true, 1.0, 1.0);
    e.render_interleaved(&mut buf);
    ARMED.with(|a| a.set(true));
    COUNT.with(|c| c.set(0));
    for chunk in 0..(70.0 * SR / 512.0) as usize {
        let t = chunk as f32 * 512.0 / SR;
        e.set_mood(true, 1.0, if (35.0..36.0).contains(&t) { 0.1 } else { 1.0 });
        if chunk % 700 == 3 {
            e.trigger(MusicEvent::Lap);
        }
        if chunk % 1500 == 9 {
            e.trigger(MusicEvent::Record);
        }
        e.render_interleaved(&mut buf);
    }
    ARMED.with(|a| a.set(false));
    let n = COUNT.with(|c| c.get());
    assert_eq!(n, 0, "{n} allocations dans le chemin audio");
}

/// Garde-fou grossier (le chiffre précis est mesuré par `render_music`) : le rendu doit rester très nettement plus
/// rapide que le temps réel.
#[test]
fn render_cost_is_small() {
    if cfg!(debug_assertions) {
        return; // le coût n'a de sens qu'optimisé
    }
    for id in 0..SONG_COUNT {
        let mut e = MusicEngine::new(id, SR, 1);
        e.set_auto(true);
        let mut buf = vec![0.0f32; 2 * 4096];
        let t0 = Instant::now();
        let secs = 20.0;
        for _ in 0..(secs * SR / 4096.0) as usize {
            e.render_interleaved(&mut buf);
        }
        let ratio = t0.elapsed().as_secs_f32() / secs;
        assert!(ratio < 0.25, "{} : {:.1} % d'un coeur", song(id).name, 100.0 * ratio);
    }
}
