//! Sortie audio du jeu : flux cpal, mélange de la musique procédurale (`music`), des fichiers WAV déposés dans
//! `music/`, de la voix moteur/pneus (`audio_dsp`) et des effets sonores dans la tonalité (`sfx`).
//!
//! Le générateur (`Synth`) est séparé du périphérique : il ne touche à la carte son que par le callback construit dans
//! `AudioEngine::init_stream`, ce qui permet de le tester sans périphérique audio. Rien de ce module ne lit ni
//! n'écrit l'état de la simulation : les seules entrées sont des atomiques alimentés par l'application.
//!
//! Sélection des pistes (`track_index`) : 0 = Auto (menus : « Paddock Dawn » ; course : rotation des quatre morceaux
//! de course, un par course), 1..=5 = un morceau précis, au-delà = fichiers WAV du dossier `music/`.

use crate::audio_dsp::EngineVoice;
use crate::music::{MusicEngine, MusicEvent};
use crate::music_dsp::soft_limit;
use crate::music_songs::{song, MENU_SONG, SONG_COUNT};
use crate::sfx::{Sfx, SfxKind};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    Arc, Mutex,
};

/// Morceaux joués en course en mode Auto, dans l'ordre (le morceau de menu n'y figure pas).
const RACE_ROTATION: [usize; 4] = [0, 1, 2, 3];
/// Durée du fondu enchaîné entre deux morceaux (s).
const CROSSFADE_S: f32 = 1.6;

struct CustomTrack {
    name: String,
    samples: Vec<f32>, // mono f32 normalized [-1, 1]
    sample_rate: f32,
}

struct SharedAudioState {
    muted: AtomicBool,
    music_enabled: AtomicBool,
    volume: AtomicU32,
    music_volume: AtomicU32,
    speed_norm: AtomicU32,
    throttle: AtomicU32,
    drift: AtomicU32,
    engine_active: AtomicBool,
    // humeur de la course, pour la musique adaptative
    in_race_screen: AtomicBool,
    race_active: AtomicBool,
    race_speed: AtomicU32,
    race_alive: AtomicU32,
    sfx_click: AtomicBool,
    sfx_lap: AtomicBool,
    sfx_record: AtomicBool,
    sfx_crash: AtomicBool,
    sfx_beep_red: AtomicBool,
    sfx_beep_go: AtomicBool,
    sfx_elim: AtomicBool,
    track_index: AtomicUsize,
    /// Morceau génératif actuellement audible (`usize::MAX` = fichier WAV ou rien).
    active_song: AtomicUsize,
    custom_tracks: Mutex<Vec<CustomTrack>>,
}

impl SharedAudioState {
    fn new() -> Self {
        Self::with_custom(scan_custom_wav_folder())
    }

    fn with_custom(custom: Vec<CustomTrack>) -> Self {
        // Des fichiers déposés par le joueur dans `music/` passent avant la musique procédurale.
        let first = if custom.is_empty() { 0 } else { 1 + SONG_COUNT };
        Self {
            muted: AtomicBool::new(false),
            music_enabled: AtomicBool::new(true),
            volume: AtomicU32::new(0.8f32.to_bits()),
            music_volume: AtomicU32::new(0.5f32.to_bits()),
            speed_norm: AtomicU32::new(0.0f32.to_bits()),
            throttle: AtomicU32::new(0.0f32.to_bits()),
            drift: AtomicU32::new(0.0f32.to_bits()),
            engine_active: AtomicBool::new(false),
            in_race_screen: AtomicBool::new(false),
            race_active: AtomicBool::new(false),
            race_speed: AtomicU32::new(0.0f32.to_bits()),
            race_alive: AtomicU32::new(1.0f32.to_bits()),
            sfx_click: AtomicBool::new(false),
            sfx_lap: AtomicBool::new(false),
            sfx_record: AtomicBool::new(false),
            sfx_crash: AtomicBool::new(false),
            sfx_beep_red: AtomicBool::new(false),
            sfx_beep_go: AtomicBool::new(false),
            sfx_elim: AtomicBool::new(false),
            track_index: AtomicUsize::new(first),
            active_song: AtomicUsize::new(usize::MAX),
            custom_tracks: Mutex::new(custom),
        }
    }

    #[inline]
    fn load_f32(a: &AtomicU32) -> f32 {
        f32::from_bits(a.load(Ordering::Relaxed))
    }

    #[inline]
    fn store_f32(a: &AtomicU32, v: f32) {
        a.store(v.to_bits(), Ordering::Relaxed);
    }
}

/// Scans `music/*.wav` so users can drop Google Flow or custom WAV music right into the folder!
fn scan_custom_wav_folder() -> Vec<CustomTrack> {
    let mut tracks = Vec::new();
    let dir = PathBuf::from("music");
    let _ = std::fs::create_dir_all(&dir);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return tracks;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
            && let Some(t) = load_pcm_wav(&p) {
                tracks.push(t);
            }
    }
    tracks.sort_by(|a, b| a.name.cmp(&b.name));
    tracks
}

/// Lightweight zero-dependency PCM WAV decoder (16-bit & 32-bit float, mono/stereo).
fn load_pcm_wav(path: &std::path::Path) -> Option<CustomTrack> {
    let data = std::fs::read(path).ok()?;
    if data.len() < 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut channels = 1u16;
    let mut sample_rate = 44100u32;
    let mut bits = 16u16;
    let mut audio_fmt = 1u16;
    let mut pcm: Option<&[u8]> = None;

    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let sz = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?) as usize;
        let body_start = pos + 8;
        let body_end = (body_start + sz).min(data.len());
        if id == b"fmt " && sz >= 16 {
            audio_fmt = u16::from_le_bytes(data[body_start..body_start + 2].try_into().ok()?);
            channels = u16::from_le_bytes(data[body_start + 2..body_start + 4].try_into().ok()?);
            sample_rate = u32::from_le_bytes(data[body_start + 4..body_start + 8].try_into().ok()?);
            bits = u16::from_le_bytes(data[body_start + 14..body_start + 16].try_into().ok()?);
        } else if id == b"data" {
            pcm = Some(&data[body_start..body_end]);
        }
        pos = body_end + (sz & 1);
    }

    let raw = pcm?;
    let ch = channels.max(1) as usize;
    let mut samples = Vec::new();
    if audio_fmt == 1 && bits == 16 {
        let frames = raw.len() / (2 * ch);
        samples.reserve(frames);
        for f in 0..frames {
            let mut sum = 0.0f32;
            for c in 0..ch {
                let off = (f * ch + c) * 2;
                let s = i16::from_le_bytes([raw[off], raw[off + 1]]) as f32 / 32768.0;
                sum += s;
            }
            samples.push(sum / ch as f32);
        }
    } else if audio_fmt == 3 && bits == 32 {
        let frames = raw.len() / (4 * ch);
        samples.reserve(frames);
        for f in 0..frames {
            let mut sum = 0.0f32;
            for c in 0..ch {
                let off = (f * ch + c) * 4;
                let s = f32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
                sum += s;
            }
            samples.push((sum / ch as f32).clamp(-1.0, 1.0));
        }
    } else {
        return None;
    }

    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Custom Track")
        .to_string();
    Some(CustomTrack {
        name,
        samples,
        sample_rate: sample_rate as f32,
    })
}

/// Générateur complet (musique + WAV + moteur + effets), indépendant du périphérique : un échantillon stéréo à la
/// fois, aucune allocation après la construction. `refresh` se rappelle une fois par tampon audio.
struct Synth {
    state: Arc<SharedAudioState>,
    sample_rate: f32,
    engines: Vec<MusicEngine>,
    /// Moteur musical audible (`None` = fichier WAV déposé par le joueur).
    active: Option<usize>,
    /// Moteur sortant pendant un fondu enchaîné.
    outgoing: Option<usize>,
    fade_pos: f32,
    last_race_ctx: bool,
    race_counter: usize,
    voice: EngineVoice,
    sfx: Sfx,
    custom_pos: f32,
    xfade_step: f32,
}

impl Synth {
    fn new(state: Arc<SharedAudioState>, sample_rate: f32) -> Self {
        let engines = (0..SONG_COUNT).map(|i| MusicEngine::new(i, sample_rate, 1)).collect();
        Self {
            state,
            sample_rate,
            engines,
            active: None,
            outgoing: None,
            fade_pos: 1.0,
            last_race_ctx: false,
            race_counter: 0,
            voice: EngineVoice::new(sample_rate),
            sfx: Sfx::new(sample_rate),
            custom_pos: 0.0,
            xfade_step: 1.0 / (CROSSFADE_S * sample_rate),
        }
    }

    /// Morceau génératif voulu d'après la sélection et le contexte (menu ou course).
    fn wanted_engine(&mut self) -> Option<usize> {
        let sel = self.state.track_index.load(Ordering::Relaxed);
        let race_ctx = self.state.in_race_screen.load(Ordering::Relaxed);
        if race_ctx && !self.last_race_ctx {
            self.race_counter = self.race_counter.wrapping_add(1);
        }
        self.last_race_ctx = race_ctx;
        let n_custom = self.state.custom_tracks.try_lock().map(|g| g.len()).unwrap_or(0);
        let total = 1 + SONG_COUNT + n_custom;
        let sel = sel % total;
        match sel {
            0 => Some(if race_ctx { RACE_ROTATION[(self.race_counter.max(1) - 1) % RACE_ROTATION.len()] } else { MENU_SONG }),
            s if s <= SONG_COUNT => Some(s - 1),
            _ => None,
        }
    }

    fn refresh(&mut self) {
        let want = self.wanted_engine();
        if want != self.active {
            let fade_out = self.active.filter(|_| self.state.music_enabled.load(Ordering::Relaxed));
            self.outgoing = fade_out.filter(|&o| Some(o) != want);
            self.fade_pos = if self.outgoing.is_some() { 0.0 } else { 1.0 };
            if let Some(new) = want {
                self.engines[new].reset();
                let (k, minor) = self.engines[new].key();
                self.sfx.set_key(k, minor);
            } else {
                self.sfx.set_key(45, true);
            }
            self.active = want;
            self.state.active_song.store(want.unwrap_or(usize::MAX), Ordering::Relaxed);
        }
        let race_ctx = self.state.in_race_screen.load(Ordering::Relaxed);
        let racing = self.state.race_active.load(Ordering::Relaxed);
        let speed = SharedAudioState::load_f32(&self.state.race_speed);
        let alive = SharedAudioState::load_f32(&self.state.race_alive);
        if let Some(a) = self.active {
            let e = &mut self.engines[a];
            e.set_auto(!race_ctx);
            e.set_mood(racing && race_ctx, speed, alive);
        }
    }

    fn trigger_music(&mut self, ev: MusicEvent) {
        if let Some(a) = self.active {
            self.engines[a].trigger(ev);
        }
    }

    /// Un échantillon stéréo de l'ensemble.
    fn next_frame(&mut self) -> (f32, f32) {
        let vol = SharedAudioState::load_f32(&self.state.volume).clamp(0.0, 1.0);
        if self.state.muted.load(Ordering::Relaxed) || vol <= 0.001 {
            return (0.0, 0.0);
        }

        // --- effets sonores demandés (et accents musicaux calés sur le tempo) ---
        if self.state.sfx_click.swap(false, Ordering::Relaxed) {
            self.sfx.trigger(SfxKind::Click);
        }
        if self.state.sfx_lap.swap(false, Ordering::Relaxed) {
            self.sfx.trigger(SfxKind::Lap);
            self.trigger_music(MusicEvent::Lap);
        }
        if self.state.sfx_record.swap(false, Ordering::Relaxed) {
            self.sfx.trigger(SfxKind::Record);
            self.trigger_music(MusicEvent::Record);
        }
        if self.state.sfx_crash.swap(false, Ordering::Relaxed) {
            self.sfx.trigger(SfxKind::Crash);
        }
        if self.state.sfx_beep_red.swap(false, Ordering::Relaxed) {
            self.sfx.trigger(SfxKind::BeepRed);
        }
        if self.state.sfx_beep_go.swap(false, Ordering::Relaxed) {
            self.sfx.trigger(SfxKind::BeepGo);
            self.trigger_music(MusicEvent::Go);
        }
        if self.state.sfx_elim.swap(false, Ordering::Relaxed) {
            self.sfx.trigger(SfxKind::Elim);
            self.trigger_music(MusicEvent::Elim);
        }

        let (mut ml, mut mr) = (0.0f32, 0.0f32);
        if self.state.music_enabled.load(Ordering::Relaxed) {
            let mvol = SharedAudioState::load_f32(&self.state.music_volume).clamp(0.0, 1.0);
            match self.active {
                Some(a) => {
                    let (l, r) = self.engines[a].next_frame();
                    let mut gin = 1.0;
                    if let Some(o) = self.outgoing {
                        // fondu enchaîné à puissance constante
                        self.fade_pos += self.xfade_step;
                        let ang = self.fade_pos.min(1.0) * std::f32::consts::FRAC_PI_2;
                        gin = ang.sin();
                        let (ol, or) = self.engines[o].next_frame();
                        let go = ang.cos();
                        ml += ol * go * mvol;
                        mr += or * go * mvol;
                        if self.fade_pos >= 1.0 {
                            self.outgoing = None;
                        }
                    }
                    ml += l * gin * mvol;
                    mr += r * gin * mvol;
                }
                None => {
                    if let Ok(tracks) = self.state.custom_tracks.try_lock()
                        && !tracks.is_empty()
                    {
                        let sel = self.state.track_index.load(Ordering::Relaxed);
                        let ti = sel.saturating_sub(1 + SONG_COUNT) % tracks.len();
                        let tr = &tracks[ti];
                        if !tr.samples.is_empty() {
                            let idx = (self.custom_pos as usize) % tr.samples.len();
                            let s = tr.samples[idx] * mvol * 0.9;
                            ml += s;
                            mr += s;
                            self.custom_pos += tr.sample_rate / self.sample_rate;
                            if self.custom_pos >= tr.samples.len() as f32 {
                                self.custom_pos -= tr.samples.len() as f32;
                            }
                        }
                    }
                }
            }
        }

        // --- moteur, pneus et vent : voix testable (voir `audio_dsp`) ---
        let active = self.state.engine_active.load(Ordering::Relaxed);
        let speed_in = SharedAudioState::load_f32(&self.state.speed_norm);
        let throttle_in = SharedAudioState::load_f32(&self.state.throttle);
        let drift_in = SharedAudioState::load_f32(&self.state.drift);
        let eng = self.voice.process(active, speed_in, throttle_in, drift_in);
        let (sl, sr) = self.sfx.next_frame();

        let l = soft_limit((ml + eng + sl) * vol);
        let r = soft_limit((mr + eng + sr) * vol);
        (if l.is_finite() { l } else { 0.0 }, if r.is_finite() { r } else { 0.0 })
    }
}

pub struct AudioEngine {
    state: Arc<SharedAudioState>,
    _stream: Option<cpal::Stream>,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    pub fn new() -> Self {
        let state = Arc::new(SharedAudioState::new());
        let stream = Self::init_stream(Arc::clone(&state));
        Self {
            state,
            _stream: stream,
        }
    }

    fn init_stream(state: Arc<SharedAudioState>) -> Option<cpal::Stream> {
        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let config = device.default_output_config().ok()?;
        let sample_rate = config.sample_rate().0 as f32;
        let channels = config.channels() as usize;
        let mut synth = Synth::new(state, sample_rate);

        let err_fn = |_err| {};
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device
                .build_output_stream(
                    &config.into(),
                    move |data: &mut [f32], _| {
                        synth.refresh();
                        for frame in data.chunks_mut(channels) {
                            let (l, r) = synth.next_frame();
                            write_frame(frame, l, r, |v| v);
                        }
                    },
                    err_fn,
                    None,
                )
                .ok()?,
            cpal::SampleFormat::I16 => device
                .build_output_stream(
                    &config.into(),
                    move |data: &mut [i16], _| {
                        synth.refresh();
                        for frame in data.chunks_mut(channels) {
                            let (l, r) = synth.next_frame();
                            write_frame(frame, l, r, |v| (v * i16::MAX as f32) as i16);
                        }
                    },
                    err_fn,
                    None,
                )
                .ok()?,
            cpal::SampleFormat::U16 => device
                .build_output_stream(
                    &config.into(),
                    move |data: &mut [u16], _| {
                        synth.refresh();
                        for frame in data.chunks_mut(channels) {
                            let (l, r) = synth.next_frame();
                            write_frame(frame, l, r, |v| ((v * 0.5 + 0.5) * u16::MAX as f32) as u16);
                        }
                    },
                    err_fn,
                    None,
                )
                .ok()?,
            _ => return None,
        };

        stream.play().ok()?;
        Some(stream)
    }

    pub fn set_muted(&self, muted: bool) { self.state.muted.store(muted, Ordering::Relaxed); }
    pub fn is_muted(&self) -> bool { self.state.muted.load(Ordering::Relaxed) }
    pub fn set_music(&self, enabled: bool) { self.state.music_enabled.store(enabled, Ordering::Relaxed); }
    pub fn is_music_enabled(&self) -> bool { self.state.music_enabled.load(Ordering::Relaxed) }

    pub fn master_volume(&self) -> f32 { SharedAudioState::load_f32(&self.state.volume) }
    pub fn set_master_volume(&self, v: f32) { SharedAudioState::store_f32(&self.state.volume, v.clamp(0.0, 1.0)); }
    pub fn music_volume(&self) -> f32 { SharedAudioState::load_f32(&self.state.music_volume) }
    pub fn set_music_volume(&self, v: f32) { SharedAudioState::store_f32(&self.state.music_volume, v.clamp(0.0, 1.0)); }

    pub fn reload_custom_music(&self) -> usize {
        let tracks = scan_custom_wav_folder();
        let n = tracks.len();
        if let Ok(mut g) = self.state.custom_tracks.lock() {
            *g = tracks;
        }
        n
    }

    /// Passe à la piste suivante (Auto, les cinq morceaux, puis les WAV de `music/`) et renvoie son nom.
    pub fn next_music_track(&self) -> String {
        let n_custom = self.state.custom_tracks.lock().map(|g| g.len()).unwrap_or(0);
        let total = 1 + SONG_COUNT + n_custom;
        let next = (self.state.track_index.load(Ordering::Relaxed) + 1) % total;
        self.state.track_index.store(next, Ordering::Relaxed);
        self.track_label(next)
    }

    fn track_label(&self, sel: usize) -> String {
        match sel {
            0 => "Auto Mix (menus: Paddock Dawn, races: rotating tracks)".to_string(),
            s if s <= SONG_COUNT => {
                let d = song(s - 1);
                format!("{} - {} ({:.0} BPM, {})", d.name, d.style, d.bpm, d.key_name)
            }
            s => {
                if let Ok(g) = self.state.custom_tracks.try_lock()
                    && !g.is_empty()
                {
                    return g[(s - 1 - SONG_COUNT) % g.len()].name.clone();
                }
                "Custom WAV".to_string()
            }
        }
    }

    pub fn current_music_name(&self) -> String {
        let n_custom = self.state.custom_tracks.try_lock().map(|g| g.len()).unwrap_or(0);
        let total = 1 + SONG_COUNT + n_custom;
        let sel = self.state.track_index.load(Ordering::Relaxed) % total;
        let mut label = self.track_label(sel);
        if sel == 0 {
            let a = self.state.active_song.load(Ordering::Relaxed);
            if a < SONG_COUNT {
                label = format!("Auto Mix - now: {} ({})", song(a).name, song(a).style);
            }
        }
        label
    }

    pub fn update_telemetry(&self, active: bool, speed_norm: f32, throttle: f32, drift: f32) {
        self.state.engine_active.store(active, Ordering::Relaxed);
        SharedAudioState::store_f32(&self.state.speed_norm, speed_norm);
        SharedAudioState::store_f32(&self.state.throttle, throttle);
        SharedAudioState::store_f32(&self.state.drift, drift);
    }

    /// Contexte de l'écran : `true` pendant la course (la musique devient adaptative), `false` dans les menus.
    pub fn set_race_screen(&self, in_race: bool) {
        self.state.in_race_screen.store(in_race, Ordering::Relaxed);
    }

    /// Humeur de la course pour la musique : course en cours (ni en pause ni aux feux), vitesse du meilleur
    /// (1 = référence) et part de voitures encore en vie.
    pub fn update_race(&self, racing: bool, best_speed: f32, alive_frac: f32) {
        self.state.race_active.store(racing, Ordering::Relaxed);
        SharedAudioState::store_f32(&self.state.race_speed, best_speed);
        SharedAudioState::store_f32(&self.state.race_alive, alive_frac);
    }

    pub fn play_click(&self) { self.state.sfx_click.store(true, Ordering::Relaxed); }
    pub fn play_lap(&self) { self.state.sfx_lap.store(true, Ordering::Relaxed); }
    pub fn play_record(&self) { self.state.sfx_record.store(true, Ordering::Relaxed); }
    pub fn play_crash(&self) { self.state.sfx_crash.store(true, Ordering::Relaxed); }
    pub fn play_beep_red(&self) { self.state.sfx_beep_red.store(true, Ordering::Relaxed); }
    pub fn play_beep_go(&self) { self.state.sfx_beep_go.store(true, Ordering::Relaxed); }
    pub fn play_elim(&self) { self.state.sfx_elim.store(true, Ordering::Relaxed); }
}

/// Écrit une trame stéréo dans une trame de `n` canaux (mono : moyenne ; au-delà de 2 : G/D puis silence).
fn write_frame<T: Copy>(frame: &mut [T], l: f32, r: f32, conv: impl Fn(f32) -> T) {
    match frame.len() {
        0 => {}
        1 => frame[0] = conv((l + r) * 0.5),
        _ => {
            frame[0] = conv(l);
            frame[1] = conv(r);
            for c in frame.iter_mut().skip(2) {
                *c = conv(0.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth() -> Synth {
        Synth::new(Arc::new(SharedAudioState::with_custom(Vec::new())), 44_100.0)
    }

    /// Le mélange complet (musique, moteur, effets) reste fini et borné, sans aucun périphérique audio.
    #[test]
    fn mix_is_finite_and_bounded() {
        let mut s = synth();
        s.state.engine_active.store(true, Ordering::Relaxed);
        SharedAudioState::store_f32(&s.state.speed_norm, 0.9);
        SharedAudioState::store_f32(&s.state.throttle, 1.0);
        s.state.in_race_screen.store(true, Ordering::Relaxed);
        s.state.race_active.store(true, Ordering::Relaxed);
        SharedAudioState::store_f32(&s.state.race_speed, 1.0);
        let mut peak = 0.0f32;
        for i in 0..(44_100 * 6) {
            if i % 4096 == 0 {
                s.refresh();
            }
            if i == 20_000 {
                s.state.sfx_lap.store(true, Ordering::Relaxed);
                s.state.sfx_crash.store(true, Ordering::Relaxed);
            }
            let (l, r) = s.next_frame();
            assert!(l.is_finite() && r.is_finite());
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak > 0.01 && peak < 1.0, "crête {peak}");
    }

    /// Changer de piste lance un fondu enchaîné sans trou ni saut brutal.
    #[test]
    fn track_switch_crossfades() {
        let mut s = synth();
        s.refresh();
        let mut prev = 0.0f32;
        let mut max_jump = 0.0f32;
        for i in 0..(44_100 * 5) {
            if i == 44_100 * 2 {
                s.state.track_index.store(2, Ordering::Relaxed);
            }
            if i % 512 == 0 {
                s.refresh();
            }
            let (l, _) = s.next_frame();
            max_jump = max_jump.max((l - prev).abs());
            prev = l;
        }
        assert!(max_jump < 0.5, "saut d'échantillon {max_jump}");
        assert_eq!(s.active, Some(1));
    }
}
