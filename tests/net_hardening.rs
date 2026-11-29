//! Durcissement réseau (P0-10) : un pair hostile ne doit jamais faire paniquer l'hôte, grossir sa mémoire sans limite
//! ni polluer l'état partagé avec des données invalides. Vrais sockets TCP sur localhost, un port par test.
use neuroapex::brain::Brain;
use neuroapex::net::{
    decode_brain_code, decode_track_code, encode_brain_code, encode_track_code, lock, read_bounded_line, sanitize,
    OnlineLobby, MAX_CHAT_CHARS, MAX_CLIENTS, MAX_ENTRIES, MAX_LINE_BYTES, PROTOCOL_VERSION,
};
use neuroapex::presets::default_presets;
use neuroapex::sim::{SimConfig, Simulation};
use neuroapex::track::Track;
use serde_json::json;
use std::io::{BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

fn valid_brain() -> Brain {
    let track = Track::from_def(default_presets().remove(0), 0);
    Simulation::new(SimConfig { population: 10, ..SimConfig::default() }, &track).cars[0].brain.clone()
}

fn join_line(proto: u32, name: &str, brain: &serde_json::Value) -> String {
    format!("{}\n", json!({"Join": {"proto": proto, "team_name": name, "brain": brain}}))
}

fn wait_until(mut f: impl FnMut() -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(5) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    f()
}

fn host(port: u16) -> OnlineLobby {
    let lobby = OnlineLobby::new();
    lobby.start_host(port, "Host".into(), valid_brain()).expect("bind");
    lobby
}

fn entries(l: &OnlineLobby) -> usize {
    lock(&l.shared).entries.len()
}

#[test]
fn oversized_line_is_cut_and_host_stays_usable() {
    let lobby = host(47411);
    let mut evil = TcpStream::connect("127.0.0.1:47411").unwrap();
    evil.set_write_timeout(Some(Duration::from_secs(5))).ok();
    // 6 Mo sans jamais de saut de ligne : l'hôte doit couper bien avant, pas tout garder en mémoire.
    let chunk = vec![b'a'; 64 * 1024];
    let mut sent = 0usize;
    let mut cut = false;
    for _ in 0..96 {
        match evil.write_all(&chunk) {
            Ok(()) => sent += chunk.len(),
            Err(_) => {
                cut = true;
                break;
            }
        }
    }
    if !cut {
        // La coupure peut n'être visible qu'à la lecture : le pair doit voir la fin du flux.
        evil.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut b = [0u8; 8];
        cut = matches!(evil.read(&mut b), Ok(0) | Err(_));
    }
    assert!(cut, "l'hôte n'a pas coupé une ligne de {sent} octets sans fin");
    // Un pair honnête peut encore rejoindre.
    let good = OnlineLobby::new();
    good.join_host("127.0.0.1:47411", "Alice".into(), valid_brain()).unwrap();
    assert!(wait_until(|| entries(&lobby) == 2), "le pair honnête n'a pas pu rejoindre après l'attaque");
}

#[test]
fn bounded_line_reader_rejects_long_lines_and_bad_utf8() {
    let mut ok = BufReader::new(&b"hello\nworld"[..]);
    assert_eq!(read_bounded_line(&mut ok, 16).unwrap().as_deref(), Some("hello\n"));
    let long = [b'x'; 100];
    assert!(read_bounded_line(&mut BufReader::new(&long[..]), 16).is_err());
    assert!(read_bounded_line(&mut BufReader::new(&[0xff, 0xfe, b'\n'][..]), 16).is_err());
    assert_eq!(read_bounded_line(&mut BufReader::new(&b""[..]), 16).unwrap(), None);
}

#[test]
fn invalid_brain_or_wrong_protocol_never_enters_the_lobby() {
    let lobby = host(47412);
    let brain = serde_json::to_value(valid_brain()).unwrap();

    let mut truncated = brain.clone();
    truncated["weights"].as_array_mut().unwrap().truncate(5);
    let mut huge = brain.clone();
    huge["layers"] = json!([24, 100000, 3]);
    let mut nan = brain.clone();
    nan["weights"][0] = json!(1.0e30);

    for (proto, name, b) in [
        (PROTOCOL_VERSION, "Trunc", &truncated),
        (PROTOCOL_VERSION, "Huge", &huge),
        (PROTOCOL_VERSION, "Big", &nan),
        (PROTOCOL_VERSION + 1, "Future", &brain),
        (0, "Legacy", &brain),
    ] {
        let mut s = TcpStream::connect("127.0.0.1:47412").unwrap();
        s.write_all(join_line(proto, name, b).as_bytes()).unwrap();
    }
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(entries(&lobby), 1, "une entrée invalide est entrée dans le lobby");

    // Contrôle : un Join correct, lui, passe.
    let mut s = TcpStream::connect("127.0.0.1:47412").unwrap();
    s.write_all(join_line(PROTOCOL_VERSION, "Valid", &brain).as_bytes()).unwrap();
    assert!(wait_until(|| entries(&lobby) == 2));
}

// Le plafond de connexions (+ l'hôte) tient dans le plafond d'entrées : sinon la borne ci-dessous serait trompeuse.
const _: () = assert!(MAX_CLIENTS < MAX_ENTRIES);

#[test]
fn connection_and_entry_counts_are_bounded() {
    let lobby = host(47413);
    let brain = serde_json::to_value(valid_brain()).unwrap();
    let mut socks = Vec::new();
    for i in 0..(MAX_CLIENTS + 8) {
        if let Ok(mut s) = TcpStream::connect("127.0.0.1:47413") {
            let _ = s.write_all(join_line(PROTOCOL_VERSION, &format!("Team{i}"), &brain).as_bytes());
            socks.push(s);
        }
    }
    std::thread::sleep(Duration::from_millis(800));
    let n = entries(&lobby);
    assert!(n <= MAX_CLIENTS + 1, "{n} entrées pour {} connexions", socks.len());
    assert!(n >= 2, "aucun pair accepté");
}

#[test]
fn garbage_second_join_and_silence_do_not_break_the_host() {
    let lobby = host(47414);
    let brain = serde_json::to_value(valid_brain()).unwrap();
    let mut s = TcpStream::connect("127.0.0.1:47414").unwrap();
    // Déchets JSON, JSON valide mais d'un autre type, puis un vrai Join, puis un second Join (refusé).
    s.write_all(b"not json at all\n{\"Nope\":1}\n[]\n\n").unwrap();
    s.write_all(join_line(PROTOCOL_VERSION, "Bob", &brain).as_bytes()).unwrap();
    assert!(wait_until(|| entries(&lobby) == 2));
    s.write_all(join_line(PROTOCOL_VERSION, "Mallory", &brain).as_bytes()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(entries(&lobby), 2, "un second Join sur la même connexion a été accepté");
    // Pair muet : ne bloque rien.
    let _silent = TcpStream::connect("127.0.0.1:47414").unwrap();
    assert_eq!(entries(&lobby), 2);
}

#[test]
fn chat_is_capped_sanitised_and_cannot_impersonate() {
    let lobby = host(47415);
    let brain = serde_json::to_value(valid_brain()).unwrap();
    let mut s = TcpStream::connect("127.0.0.1:47415").unwrap();
    s.write_all(join_line(PROTOCOL_VERSION, "Eve", &brain).as_bytes()).unwrap();
    assert!(wait_until(|| entries(&lobby) == 2));
    let long = "x".repeat(10_000);
    let msg = json!({"Chat": {"sender": "Host", "text": format!("\u{7}hello{long}")}});
    s.write_all(format!("{msg}\n").as_bytes()).unwrap();
    assert!(wait_until(|| lock(&lobby.shared).chat.iter().any(|l| l.starts_with("Eve: "))));
    let st = lock(&lobby.shared);
    let line = st.chat.iter().find(|l| l.starts_with("Eve: ")).unwrap();
    assert!(line.chars().count() <= "Eve: ".len() + MAX_CHAT_CHARS, "chat non borné : {} caractères", line.chars().count());
    assert!(!line.contains('\u{7}'), "caractère de contrôle conservé");
    assert!(!st.chat.iter().any(|l| l.starts_with("Host: ")), "usurpation du nom de l'hôte");
}

#[test]
fn hostile_share_codes_and_tracks_are_refused() {
    // Cerveau valide : aller-retour correct.
    let brain = valid_brain();
    assert!(decode_brain_code(&encode_brain_code(&brain).unwrap()).is_ok());
    // Cerveau dont les dimensions mentent.
    let mut bad = brain.clone();
    bad.weights.truncate(3);
    assert!(decode_brain_code(&encode_brain_code(&bad).unwrap()).is_err());
    // Code énorme : refusé avant tout décodage.
    assert!(decode_brain_code(&format!("NEUROAPEX-AI:{}", "A".repeat(700_000))).is_err());

    let def = default_presets().remove(0);
    assert!(decode_track_code(&encode_track_code(&def).unwrap()).is_ok());
    let mut far = def.clone();
    far.control_points[0].pos.x = 1.0e9;
    assert!(decode_track_code(&encode_track_code(&far).unwrap()).is_err(), "point hors du monde accepté");
    let mut thin = def.clone();
    thin.control_points[2].half_width = -4.0;
    assert!(decode_track_code(&encode_track_code(&thin).unwrap()).is_err(), "largeur négative acceptée");
    let mut few = def.clone();
    few.control_points.truncate(2);
    assert!(decode_track_code(&encode_track_code(&few).unwrap()).is_err(), "2 points acceptés");
    let mut many = def.clone();
    let p = many.control_points[0].clone();
    many.control_points = vec![p; 5000];
    assert!(decode_track_code(&encode_track_code(&many).unwrap()).is_err(), "5000 points acceptés");
}

#[test]
fn every_builtin_circuit_passes_validation() {
    for d in default_presets() {
        d.validate().unwrap_or_else(|e| panic!("{} refusé : {e}", d.name));
    }
}

#[test]
fn sanitize_strips_controls_and_truncates_by_chars() {
    assert_eq!(sanitize("a\u{0}b\u{7}c\n", 10), "abc");
    assert_eq!(sanitize("éééééé", 3), "ééé");
    assert_eq!(sanitize("   ", 10), "");
    let _ = MAX_LINE_BYTES;
}

/// Le départ d'une course arrive chez le client avec les règles de l'hôte (graine comprise) : c'est ce qui rend les
/// courses identiques d'une machine à l'autre.
#[test]
fn host_start_reaches_the_client_with_its_rules() {
    use neuroapex::net::RaceRules;
    let host_lobby = host(47421);
    let client = OnlineLobby::new();
    client.join_host("127.0.0.1:47421", "Alice".into(), valid_brain()).unwrap();
    assert!(wait_until(|| entries(&host_lobby) == 2));
    let rules = RaceRules { vehicle_class: "gt3".into(), tire: "hard".into(), control_hz: 60, seed: 0xDEADBEEF };
    let def = default_presets().remove(0);
    assert!(host_lobby.host_launch_race(def.clone(), rules.clone()).is_some());
    assert!(wait_until(|| lock(&client.shared).pending_race_start.is_some()), "le client n'a pas reçu le départ");
    let got = lock(&client.shared).pending_race_start.clone().unwrap();
    assert_eq!(got.2, rules, "règles altérées en route");
    assert_eq!(got.0.name, def.name);
    assert_eq!(got.1.len(), 2);
}

/// Un hôte hostile qui envoie des règles inconnues ne fait rien démarrer chez le client.
#[test]
fn client_ignores_a_start_with_invalid_rules() {
    use std::io::BufRead;
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:47422").unwrap();
    let client = OnlineLobby::new();
    let handle = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(s.try_clone().unwrap()).read_line(&mut line).unwrap(); // le Join du client
        let brain = serde_json::to_value(valid_brain()).unwrap();
        let track = serde_json::to_value(default_presets().remove(0)).unwrap();
        let entries = json!([{"team_name": "Evil", "brain": brain}]);
        for rules in [
            json!({"vehicle_class": "tank", "tire": "soft", "control_hz": 30, "seed": 1}),
            json!({"vehicle_class": "f1", "tire": "soft", "control_hz": 9999, "seed": 1}),
        ] {
            let msg = json!({"StartRace": {"track": track, "entries": entries, "rules": rules}});
            s.write_all(format!("{msg}\n").as_bytes()).unwrap();
        }
        std::thread::sleep(Duration::from_millis(600));
    });
    client.join_host("127.0.0.1:47422", "Alice".into(), valid_brain()).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(lock(&client.shared).pending_race_start.is_none(), "le client a démarré une course avec des règles invalides");
    handle.join().unwrap();
}
