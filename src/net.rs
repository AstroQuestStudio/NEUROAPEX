use crate::brain::Brain;
use crate::track::TrackDef;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

// ============================================================================
// 1. DISCORD 1-CLICK SHARE CODES (Zero-dependency Base64 + JSON)
// ============================================================================

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { B64[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn b64_decode(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err("Invalid share code length".to_string());
    }
    let val = |c: u8| -> Result<u32, String> {
        match c {
            b'A'..=b'Z' => Ok((c - b'A') as u32),
            b'a'..=b'z' => Ok((c - b'a' + 26) as u32),
            b'0'..=b'9' => Ok((c - b'0' + 52) as u32),
            b'+' => Ok(62),
            b'/' => Ok(63),
            b'=' => Ok(0),
            _ => Err("Invalid character in share code".to_string()),
        }
    };
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks(4) {
        let n = (val(chunk[0])? << 18)
            | (val(chunk[1])? << 12)
            | (val(chunk[2])? << 6)
            | val(chunk[3])?;
        out.push(((n >> 16) & 0xFF) as u8);
        if chunk[2] != b'=' {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if chunk[3] != b'=' {
            out.push((n & 0xFF) as u8);
        }
    }
    Ok(out)
}

pub fn encode_brain_code(brain: &Brain) -> Result<String, String> {
    let json = serde_json::to_vec(brain).map_err(|e| format!("Serialize error: {e}"))?;
    Ok(format!("NEUROAPEX-AI:{}", b64_encode(&json)))
}

/// Taille maximale d'un code de partage collé (un cerveau fait ~10 Ko, un circuit ~50 Ko en Base64).
const MAX_SHARE_CODE: usize = 600_000;

pub fn decode_brain_code(code: &str) -> Result<Brain, String> {
    if code.len() > MAX_SHARE_CODE {
        return Err("Share code too large".to_string());
    }
    let trimmed = code.trim();
    let payload = trimmed
        .strip_prefix("NEUROAPEX-AI:")
        .ok_or_else(|| "Code must start with NEUROAPEX-AI:".to_string())?;
    let bytes = b64_decode(payload)?;
    let brain: Brain = serde_json::from_slice(&bytes).map_err(|e| format!("Invalid AI payload: {e}"))?;
    brain.validate().map_err(|e| format!("Refused AI: {e}"))?;
    Ok(brain)
}

pub fn encode_track_code(def: &TrackDef) -> Result<String, String> {
    let json = serde_json::to_vec(def).map_err(|e| format!("Serialize error: {e}"))?;
    Ok(format!("NEUROAPEX-TRK:{}", b64_encode(&json)))
}

pub fn decode_track_code(code: &str) -> Result<TrackDef, String> {
    if code.len() > MAX_SHARE_CODE {
        return Err("Share code too large".to_string());
    }
    let trimmed = code.trim();
    let payload = trimmed
        .strip_prefix("NEUROAPEX-TRK:")
        .ok_or_else(|| "Code must start with NEUROAPEX-TRK:".to_string())?;
    let bytes = b64_decode(payload)?;
    let def: TrackDef = serde_json::from_slice(&bytes).map_err(|e| format!("Invalid Track payload: {e}"))?;
    def.validate().map_err(|e| format!("Refused track: {e}"))?;
    Ok(def)
}

// ============================================================================
// 2. DIRECT ONLINE MULTIPLAYER LOBBY (Native Rust TCP Host / Join)
// ============================================================================
//
// Modèle de menace : le pair en face n'est jamais de confiance. Toute ligne reçue est bornée en taille, toute donnée
// décodée est validée (cerveau, circuit, noms) avant d'entrer dans l'état partagé, les connexions sont limitées en
// nombre et en durée d'inactivité, et le protocole est versionné. Rien de ce qui arrive du réseau ne peut faire
// paniquer le jeu ni grossir la mémoire sans limite.

/// Version du protocole : un pair d'une autre version est refusé proprement.
pub const PROTOCOL_VERSION: u32 = 2; // 2 : StartRace porte les règles et la graine de la course
/// Taille maximale d'une ligne (un paquet JSON). Un lobby plein tient largement dessous.
pub const MAX_LINE_BYTES: usize = 2_000_000;
pub const MAX_CLIENTS: usize = 16;
pub const MAX_ENTRIES: usize = 20;
pub const MAX_TEAM_CHARS: usize = 24;
pub const MAX_CHAT_CHARS: usize = 200;
pub const MAX_CHAT_LINES: usize = 100;
/// Délai pour envoyer le premier paquet (Join) après connexion.
const HELLO_TIMEOUT_SECS: u64 = 15;
/// Inactivité tolérée ensuite avant de couper la connexion.
const IDLE_TIMEOUT_SECS: u64 = 900;
/// Délai maximal d'une écriture vers un pair (au-delà, il est déconnecté).
const WRITE_TIMEOUT_SECS: u64 = 2;
/// Intervalle minimal entre deux messages de chat d'un même pair.
const CHAT_MIN_GAP_MS: u128 = 250;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnlineEntry {
    pub team_name: String,
    pub brain: Brain,
}

/// Règles d'une course en ligne : tout ce qui doit être identique sur chaque machine pour que la simulation
/// déterministe donne la même course partout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaceRules {
    pub vehicle_class: String,
    pub tire: String,
    pub control_hz: u32,
    pub seed: u64,
}

impl RaceRules {
    /// Refuse des règles inconnues : un pair ne choisit pas librement ce que la simulation exécute.
    pub fn validate(&self) -> Result<(), String> {
        if crate::sim::VehicleClass::from_slug(&self.vehicle_class).is_none() {
            return Err("unknown vehicle class".into());
        }
        if crate::sim::TireCompound::from_slug(&self.tire).is_none() {
            return Err("unknown tyre".into());
        }
        if ![20, 30, 60].contains(&self.control_hz) {
            return Err("unsupported decision rate".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum NetPacket {
    Join {
        #[serde(default)]
        proto: u32,
        team_name: String,
        brain: Brain,
    },
    Chat { sender: String, text: String },
    LobbySync { entries: Vec<OnlineEntry>, chat: Vec<String> },
    StartRace { track: TrackDef, entries: Vec<OnlineEntry>, rules: RaceRules },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyRole {
    Offline,
    Host,
    Client,
}

pub struct LobbyShared {
    pub role: LobbyRole,
    pub status: String,
    pub entries: Vec<OnlineEntry>,
    pub chat: Vec<String>,
    pub pending_race_start: Option<(TrackDef, Vec<OnlineEntry>, RaceRules)>,
    clients: Vec<TcpStream>,
    client_tx: Option<TcpStream>,
}

impl Default for LobbyShared {
    fn default() -> Self {
        Self {
            role: LobbyRole::Offline,
            status: "Offline".to_string(),
            entries: Vec::new(),
            chat: Vec::new(),
            pending_race_start: None,
            clients: Vec::new(),
            client_tx: None,
        }
    }
}

/// Verrou tolérant à l'empoisonnement : un thread réseau qui a paniqué ne doit pas faire tomber tout le jeu.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Nettoie un texte venu du réseau : caractères de contrôle retirés, longueur bornée en caractères.
pub fn sanitize(text: &str, max_chars: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max_chars).collect::<String>().trim().to_string()
}

/// Lit une ligne d'au plus `max` octets. `Ok(None)` = fin de flux. Une ligne plus longue est une erreur : on ne
/// laisse jamais un pair faire grossir un tampon sans limite en n'envoyant jamais de saut de ligne.
pub fn read_bounded_line<R: BufRead>(reader: &mut R, max: usize) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    let n = reader.by_ref().take(max as u64 + 1).read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > max && buf.last() != Some(&b'\n') {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "line too long"));
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "not utf-8"))
}

/// Valide une entrée de lobby venue du réseau. Retourne l'entrée assainie.
fn vet_entry(e: &OnlineEntry) -> Result<OnlineEntry, String> {
    let name = sanitize(&e.team_name, MAX_TEAM_CHARS);
    if name.is_empty() {
        return Err("empty team name".into());
    }
    e.brain.validate().map_err(|m| format!("invalid brain: {m}"))?;
    Ok(OnlineEntry { team_name: name, brain: e.brain.clone() })
}

fn vet_entries(list: &[OnlineEntry]) -> Result<Vec<OnlineEntry>, String> {
    if list.len() > MAX_ENTRIES {
        return Err("too many entries".into());
    }
    list.iter().map(vet_entry).collect()
}

fn push_chat(st: &mut LobbyShared, line: String) {
    st.chat.push(line);
    if st.chat.len() > MAX_CHAT_LINES {
        let drop = st.chat.len() - MAX_CHAT_LINES;
        st.chat.drain(..drop);
    }
}

pub struct OnlineLobby {
    pub shared: Arc<Mutex<LobbyShared>>,
}

impl Default for OnlineLobby {
    fn default() -> Self {
        Self::new()
    }
}

impl OnlineLobby {
    pub fn new() -> Self {
        Self { shared: Arc::new(Mutex::new(LobbyShared::default())) }
    }

    pub fn start_host(&self, port: u16, host_team: String, host_brain: Brain) -> Result<(), String> {
        host_brain.validate().map_err(|e| format!("Your AI is not valid: {e}"))?;
        let host_team = sanitize(&host_team, MAX_TEAM_CHARS);
        if host_team.is_empty() {
            return Err("Team name is empty".into());
        }
        let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("Cannot bind port {port}: {e}"))?;

        {
            let mut st = lock(&self.shared);
            st.role = LobbyRole::Host;
            st.status = format!("Hosting on port {port} — share your IP:{port}");
            st.entries = vec![OnlineEntry { team_name: host_team.clone(), brain: host_brain }];
            st.chat = vec![format!("[HOST] Lobby opened by {host_team} on port {port}")];
            st.clients.clear();
            st.pending_race_start = None;
        }

        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // Pair qui ne lit jamais : sans délai d'écriture, il bloquerait l'hôte pendant qu'il tient le verrou.
                let _ = stream.set_write_timeout(Some(Duration::from_secs(WRITE_TIMEOUT_SECS)));
                let Ok(stream_clone) = stream.try_clone() else {
                    continue;
                };
                {
                    let mut st = lock(&shared);
                    if st.role != LobbyRole::Host {
                        break;
                    }
                    st.clients.retain(|c| c.peer_addr().is_ok());
                    if st.clients.len() >= MAX_CLIENTS {
                        let _ = stream.shutdown(Shutdown::Both);
                        continue;
                    }
                    st.clients.push(stream_clone);
                }
                let sh_client = Arc::clone(&shared);
                thread::spawn(move || host_client_loop(stream, sh_client));
            }
        });
        Ok(())
    }

    pub fn join_host(&self, addr: &str, team_name: String, brain: Brain) -> Result<(), String> {
        brain.validate().map_err(|e| format!("Your AI is not valid: {e}"))?;
        let team_name = sanitize(&team_name, MAX_TEAM_CHARS);
        if team_name.is_empty() {
            return Err("Team name is empty".into());
        }
        let mut stream = TcpStream::connect(addr.trim()).map_err(|e| format!("Failed to connect to {addr}: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(WRITE_TIMEOUT_SECS)));
        let tx_clone = stream.try_clone().map_err(|e| format!("Socket clone error: {e}"))?;

        send_packet(&mut stream, &NetPacket::Join { proto: PROTOCOL_VERSION, team_name: team_name.clone(), brain })?;

        {
            let mut st = lock(&self.shared);
            st.role = LobbyRole::Client;
            st.status = format!("Connected to {addr} as {team_name}");
            st.client_tx = Some(tx_clone);
            st.pending_race_start = None;
        }

        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            let mut reader = BufReader::new(stream);
            while let Ok(Some(line)) = read_bounded_line(&mut reader, MAX_LINE_BYTES) {
                let Ok(pkt) = serde_json::from_str::<NetPacket>(&line) else {
                    continue;
                };
                let mut st = lock(&shared);
                match pkt {
                    NetPacket::LobbySync { entries, chat } => {
                        if let Ok(entries) = vet_entries(&entries) {
                            st.entries = entries;
                            st.chat = chat
                                .iter()
                                .rev()
                                .take(MAX_CHAT_LINES)
                                .rev()
                                .map(|l| sanitize(l, MAX_CHAT_CHARS + MAX_TEAM_CHARS + 4))
                                .collect();
                        }
                    }
                    NetPacket::StartRace { track, entries, rules } => {
                        if track.validate().is_ok() && rules.validate().is_ok()
                            && let Ok(entries) = vet_entries(&entries) {
                                st.entries = entries.clone();
                                st.pending_race_start = Some((track, entries, rules));
                            }
                    }
                    _ => {}
                }
            }
            let mut st = lock(&shared);
            if st.role == LobbyRole::Client {
                st.status = "Disconnected from host".to_string();
                st.role = LobbyRole::Offline;
                st.client_tx = None;
            }
        });

        Ok(())
    }

    pub fn send_chat(&self, sender: String, text: String) {
        let text = sanitize(&text, MAX_CHAT_CHARS);
        if text.is_empty() {
            return;
        }
        let sender = sanitize(&sender, MAX_TEAM_CHARS);
        let mut st = lock(&self.shared);
        match st.role {
            LobbyRole::Host => {
                push_chat(&mut st, format!("{sender}: {text}"));
                let sync = NetPacket::LobbySync { entries: st.entries.clone(), chat: st.chat.clone() };
                broadcast_locked(&mut st, &sync);
            }
            LobbyRole::Client => {
                if let Some(tx) = &mut st.client_tx {
                    let _ = send_packet(tx, &NetPacket::Chat { sender, text });
                }
            }
            LobbyRole::Offline => {}
        }
    }

    /// Host broadcasts StartRace to all connected clients and triggers local start!
    pub fn host_launch_race(&self, track: TrackDef, rules: RaceRules) -> Option<Vec<OnlineEntry>> {
        track.validate().ok()?;
        rules.validate().ok()?;
        let mut st = lock(&self.shared);
        if st.role != LobbyRole::Host {
            return None;
        }
        let entries = st.entries.clone();
        let pkt = NetPacket::StartRace { track: track.clone(), entries: entries.clone(), rules };
        broadcast_locked(&mut st, &pkt);
        Some(entries)
    }

    pub fn disconnect(&self) {
        let mut st = lock(&self.shared);
        st.role = LobbyRole::Offline;
        st.status = "Offline".to_string();
        for c in st.clients.drain(..) {
            let _ = c.shutdown(Shutdown::Both);
        }
        if let Some(tx) = st.client_tx.take() {
            let _ = tx.shutdown(Shutdown::Both);
        }
        st.entries.clear();
        st.pending_race_start = None;
    }
}

/// Boucle de lecture d'un pair côté hôte. Le premier paquet doit être un `Join` valide, envoyé dans les
/// `HELLO_TIMEOUT_SECS` ; un seul `Join` par connexion ; chat limité en cadence et en taille.
fn host_client_loop(stream: TcpStream, shared: Arc<Mutex<LobbyShared>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(HELLO_TIMEOUT_SECS)));
    let mut reader = BufReader::new(stream);
    let mut joined: Option<String> = None;
    let mut last_chat = Instant::now() - Duration::from_secs(10);
    while let Ok(Some(line)) = read_bounded_line(&mut reader, MAX_LINE_BYTES) {
        let Ok(pkt) = serde_json::from_str::<NetPacket>(&line) else {
            continue;
        };
        match pkt {
            NetPacket::Join { proto, team_name, brain } => {
                if joined.is_some() || proto != PROTOCOL_VERSION {
                    break;
                }
                let Ok(entry) = vet_entry(&OnlineEntry { team_name, brain }) else {
                    break;
                };
                let mut st = lock(&shared);
                if st.role != LobbyRole::Host {
                    break;
                }
                let replaces = st.entries.iter().any(|e| e.team_name == entry.team_name);
                if !replaces && st.entries.len() >= MAX_ENTRIES {
                    break;
                }
                joined = Some(entry.team_name.clone());
                push_chat(&mut st, format!("[JOIN] {} entered the grid!", entry.team_name));
                st.entries.retain(|e| e.team_name != entry.team_name);
                st.entries.push(entry);
                let sync = NetPacket::LobbySync { entries: st.entries.clone(), chat: st.chat.clone() };
                broadcast_locked(&mut st, &sync);
                drop(st);
                let _ = reader.get_ref().set_read_timeout(Some(Duration::from_secs(IDLE_TIMEOUT_SECS)));
            }
            NetPacket::Chat { text, .. } => {
                // Le nom affiché est celui du Join, jamais celui que le pair prétend avoir.
                let Some(name) = joined.as_ref() else {
                    break;
                };
                if last_chat.elapsed().as_millis() < CHAT_MIN_GAP_MS {
                    continue;
                }
                last_chat = Instant::now();
                let text = sanitize(&text, MAX_CHAT_CHARS);
                if text.is_empty() {
                    continue;
                }
                let mut st = lock(&shared);
                push_chat(&mut st, format!("{name}: {text}"));
                let sync = NetPacket::LobbySync { entries: st.entries.clone(), chat: st.chat.clone() };
                broadcast_locked(&mut st, &sync);
            }
            _ => {}
        }
    }
    let _ = reader.get_ref().shutdown(Shutdown::Both);
}

fn send_packet(stream: &mut TcpStream, pkt: &NetPacket) -> Result<(), String> {
    let mut line = serde_json::to_string(pkt).map_err(|e| format!("{e}"))?;
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(|e| format!("{e}"))?;
    let _ = stream.flush();
    Ok(())
}

fn broadcast_locked(st: &mut LobbyShared, pkt: &NetPacket) {
    st.clients.retain_mut(|c| send_packet(c, pkt).is_ok());
}
