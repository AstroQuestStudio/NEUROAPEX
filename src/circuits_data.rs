use crate::track::{ControlPoint, MedalTargets, SurfaceType, TrackCategory, TrackDef};
use glam::Vec2;

/// Builds an authentic closed F1/Motorsport circuit scaled proportionally to its real-world
/// length (`real_length_m`), with calibrated Bronze/Silver/Gold/Platinum medal targets.
#[allow(clippy::too_many_arguments)] // table de données : chaque circuit est une ligne de constantes positionnelles
fn build_f1(
    name: &str,
    country: &str,
    description: &str,
    difficulty: u8,
    real_length_m: f32,
    real_record_s: f32,
    base_hw: f32,
    raw_pts: &[(f32, f32)],
) -> TrackDef {
    // 1. Measure raw polygon perimeter
    let n = raw_pts.len();
    let mut raw_len = 0.0f32;
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    for i in 0..n {
        let a = Vec2::new(raw_pts[i].0, raw_pts[i].1);
        let b = Vec2::new(raw_pts[(i + 1) % n].0, raw_pts[(i + 1) % n].1);
        raw_len += a.distance(b);
        cx += a.x;
        cy += a.y;
    }
    cx /= n.max(1) as f32;
    cy /= n.max(1) as f32;

    // 2. Scale proportionally to real-world length (0.44 world units per real meter, clamped nicely)
    // Monaco (3337m) -> ~1680u, Monza (5793m) -> ~2550u, Spa (7004m) -> ~3080u, Le Mans (13626m) -> ~4350u
    let target_len = (real_length_m * 0.44).clamp(1650.0, 4400.0);
    let scale = if raw_len > 1.0 { target_len / raw_len } else { 1.0 };

    let mut control_points = Vec::with_capacity(n);
    for (i, &(rx, ry)) in raw_pts.iter().enumerate() {
        let x = (rx - cx) * scale;
        let y = (ry - cy) * scale;
        let elev = ((x * 0.0085 + i as f32 * 0.35).sin() * 9.5 + (y * 0.007).cos() * 6.5).max(0.0);
        // Slightly widen hairpins/straights cleanly
        let hw = (base_hw * (0.94 + 0.12 * ((i as f32 * 0.7).sin() * 0.5 + 0.5))).clamp(19.0, 34.0);
        control_points.push(ControlPoint {
            pos: Vec2::new(x, y),
            half_width: hw,
            surface: SurfaceType::Asphalt,
            elevation: elev,
            level: 0,
        });
    }

    // 3. Mathematically calibrated medal targets based on calibrated game length & difficulty
    let avg_pace = match difficulty {
        1 => 112.0,
        2 => 104.0,
        3 => 96.0,
        4 => 88.0,
        _ => 80.0,
    };
    let platinum = (target_len / avg_pace).max(11.0);
    let gold = platinum * 1.15;
    let silver = platinum * 1.38;
    let bronze = platinum * 1.78;

    TrackDef {
        name: name.to_string(),
        country: country.to_string(),
        category: TrackCategory::Game,
        description: description.to_string(),
        difficulty,
        real_length_m,
        real_record_s,
        medals: MedalTargets {
            bronze: (bronze * 10.0).round() / 10.0,
            silver: (silver * 10.0).round() / 10.0,
            gold: (gold * 10.0).round() / 10.0,
            platinum: (platinum * 10.0).round() / 10.0,
        },
        control_points,
        obstacles: Vec::new(),
    }
}

/// Les 36 tracés dessinés à la main à l'origine du jeu. Ils portaient le nom de circuits célèbres alors que
/// leur forme n'a rien de réel : ils sont désormais des circuits FICTIFS (voir `game_circuits`).
fn sketched_circuits() -> Vec<TrackDef> {
    vec![
        // 1. MONZA — Italy (5.793 km)
        build_f1(
            "Autodromo Nazionale Monza",
            "Italy",
            "Temple of Speed: Rettifilo chicane, Curva Grande, Roggia, Lesmos, Ascari & Parabolica.",
            1, 5793.0, 79.3, 29.0,
            &[
                (-90.0, 260.0), (45.0, 260.0), (180.0, 260.0), (285.0, 225.0),
                (335.0, 125.0), (350.0, 5.0), (285.0, -85.0), (275.0, -160.0),
                (260.0, -250.0), (160.0, -285.0), (70.0, -225.0), (-45.0, -185.0),
                (-155.0, -255.0), (-270.0, -225.0), (-345.0, -110.0), (-345.0, 55.0),
                (-305.0, 200.0), (-215.0, 260.0),
            ],
        ),
        // 2. RED BULL RING — Austria (4.318 km)
        build_f1(
            "Red Bull Ring",
            "Austria",
            "Styrian alpine circuit: heavy braking Turn 1 & Remus hairpin, flowing infield & Rindt.",
            2, 4318.0, 65.6, 28.5,
            &[
                (-110.0, 245.0), (10.0, 245.0), (130.0, 245.0), (225.0, 225.0),
                (255.0, 100.0), (300.0, -60.0), (320.0, -210.0), (225.0, -265.0),
                (110.0, -185.0), (35.0, -125.0), (15.0, -20.0), (-85.0, 35.0),
                (-180.0, -20.0), (-235.0, -120.0), (-325.0, -105.0), (-345.0, 30.0),
                (-315.0, 175.0), (-225.0, 245.0),
            ],
        ),
        // 3. SPA-FRANCORCHAMPS — Belgium (7.004 km)
        build_f1(
            "Circuit de Spa-Francorchamps",
            "Belgium",
            "Ardennes roller coaster: La Source, Eau Rouge/Raidillon, Kemmel, Pouhon & Blanchimont.",
            3, 7004.0, 104.7, 27.5,
            &[
                (-150.0, 265.0), (-60.0, 265.0), (25.0, 265.0), (140.0, 225.0),
                (135.0, 125.0), (20.0, 95.0), (-10.0, 0.0), (95.0, -45.0),
                (230.0, 25.0), (335.0, -25.0), (325.0, -125.0), (345.0, -210.0),
                (275.0, -290.0), (165.0, -245.0), (75.0, -150.0), (-25.0, -215.0),
                (-125.0, -270.0), (-240.0, -225.0), (-330.0, -150.0), (-345.0, -10.0),
                (-340.0, 115.0), (-330.0, 215.0), (-270.0, 240.0), (-210.0, 265.0),
            ],
        ),
        // 4. SILVERSTONE — United Kingdom (5.891 km)
        build_f1(
            "Silverstone Grand Prix",
            "United Kingdom",
            "High-speed aero benchmark: Abbey, Copse, Maggotts-Becketts, Hangar Straight & Stowe.",
            3, 5891.0, 87.1, 28.0,
            &[
                (-180.0, 260.0), (-95.0, 260.0), (-10.0, 260.0), (75.0, 230.0),
                (95.0, 140.0), (45.0, 45.0), (135.0, -35.0), (225.0, 45.0),
                (215.0, 185.0), (275.0, 265.0), (360.0, 210.0), (350.0, 95.0),
                (340.0, 15.0), (295.0, -75.0), (330.0, -175.0), (240.0, -255.0),
                (95.0, -260.0), (-85.0, -260.0), (-235.0, -250.0), (-320.0, -170.0),
                (-280.0, -65.0), (-345.0, 40.0), (-330.0, 175.0), (-265.0, 260.0),
            ],
        ),
        // 5. SUZUKA — Japan (5.807 km)
        build_f1(
            "Suzuka International",
            "Japan",
            "Rhythmic technical icon: Esses, Degner, Hairpin, Spoon Curve, 130R & Casio Triangle.",
            4, 5807.0, 90.9, 26.5,
            &[
                (-75.0, 265.0), (30.0, 265.0), (135.0, 265.0), (245.0, 240.0),
                (320.0, 165.0), (335.0, 55.0), (280.0, -25.0), (330.0, -110.0),
                (305.0, -210.0), (215.0, -280.0), (110.0, -210.0), (55.0, -85.0),
                (-65.0, -65.0), (-115.0, -170.0), (-205.0, -265.0), (-310.0, -230.0),
                (-345.0, -115.0), (-335.0, 15.0), (-335.0, 145.0), (-320.0, 255.0),
                (-245.0, 275.0), (-190.0, 250.0), (-125.0, 265.0),
            ],
        ),
        // 6. MONACO — Monaco (3.337 km)
        build_f1(
            "Circuit de Monaco",
            "Monaco",
            "Tight Principality street circuit: Sainte Dévote, Casino, Hairpin, Tunnel & Swimming Pool.",
            5, 3337.0, 72.9, 21.5,
            &[
                (-175.0, 255.0), (-95.0, 255.0), (-15.0, 255.0), (65.0, 230.0),
                (90.0, 145.0), (145.0, 75.0), (240.0, 85.0), (335.0, 50.0),
                (335.0, -45.0), (215.0, -50.0), (145.0, -90.0), (145.0, -180.0),
                (235.0, -195.0), (330.0, -195.0), (345.0, -315.0), (235.0, -330.0),
                (115.0, -305.0), (10.0, -280.0), (-95.0, -295.0), (-165.0, -230.0),
                (-260.0, -265.0), (-340.0, -200.0), (-320.0, -95.0), (-270.0, -20.0),
                (-335.0, 60.0), (-320.0, 160.0), (-265.0, 225.0), (-240.0, 255.0),
            ],
        ),
        // 7. BAHRAIN INTERNATIONAL — Bahrain (5.412 km)
        build_f1(
            "Bahrain International Circuit",
            "Bahrain",
            "Desert night GP with heavy Turn 1 braking, technical Turn 10 off-camber left & 3 DRS zones.",
            2, 5412.0, 91.4, 29.0,
            &[
                (-140.0, 260.0), (20.0, 260.0), (185.0, 260.0), (270.0, 220.0),
                (235.0, 130.0), (140.0, 110.0), (155.0, 10.0), (280.0, -35.0),
                (335.0, -135.0), (255.0, -245.0), (135.0, -225.0), (50.0, -135.0),
                (-45.0, -165.0), (-145.0, -255.0), (-275.0, -235.0), (-330.0, -120.0),
                (-245.0, -15.0), (-285.0, 115.0), (-245.0, 235.0),
            ],
        ),
        // 8. JEDDAH CORNICHE — Saudi Arabia (6.174 km)
        build_f1(
            "Jeddah Corniche Circuit",
            "Saudi Arabia",
            "World's fastest street circuit: blind sweeping high-speed esses along the Red Sea.",
            4, 6174.0, 90.7, 24.0,
            &[
                (-260.0, 150.0), (-110.0, 150.0), (45.0, 150.0), (185.0, 135.0),
                (295.0, 165.0), (390.0, 120.0), (420.0, 25.0), (355.0, -55.0),
                (245.0, -40.0), (145.0, -95.0), (30.0, -65.0), (-80.0, -110.0),
                (-215.0, -95.0), (-335.0, -135.0), (-415.0, -55.0), (-395.0, 65.0),
                (-345.0, 140.0),
            ],
        ),
        // 9. ALBERT PARK MELBOURNE — Australia (5.278 km)
        build_f1(
            "Albert Park Melbourne",
            "Australia",
            "Fast lakeside parkland GP: rapid Turn 9-10 chicane, flowing sweepers & technical final sector.",
            2, 5278.0, 79.8, 27.5,
            &[
                (-150.0, 245.0), (10.0, 245.0), (175.0, 245.0), (285.0, 200.0),
                (340.0, 85.0), (295.0, -30.0), (335.0, -145.0), (250.0, -245.0),
                (110.0, -245.0), (-15.0, -195.0), (-145.0, -245.0), (-280.0, -210.0),
                (-340.0, -95.0), (-295.0, 35.0), (-325.0, 155.0), (-245.0, 235.0),
            ],
        ),
        // 10. SHANGHAI INTERNATIONAL — China (5.451 km)
        build_f1(
            "Shanghai International",
            "China",
            "Signature snail-shell Turns 1-3, flowing mid-sector & huge 1.2 km back straight into hairpin.",
            3, 5451.0, 92.2, 28.5,
            &[
                (-150.0, 260.0), (25.0, 260.0), (210.0, 260.0), (315.0, 210.0),
                (315.0, 95.0), (210.0, 60.0), (155.0, -25.0), (235.0, -125.0),
                (185.0, -245.0), (35.0, -270.0), (-145.0, -270.0), (-305.0, -250.0),
                (-345.0, -145.0), (-260.0, -65.0), (-175.0, 35.0), (-285.0, 125.0),
                (-255.0, 240.0),
            ],
        ),
        // 11. MIAMI INTERNATIONAL — USA (5.412 km)
        build_f1(
            "Miami International Autodrome",
            "USA",
            "Stadium perimeter street circuit with fast flowing S-curves, tight chicane & long back straight.",
            3, 5412.0, 89.7, 26.5,
            &[
                (-190.0, 235.0), (-25.0, 235.0), (155.0, 235.0), (295.0, 210.0),
                (360.0, 110.0), (290.0, 15.0), (195.0, -35.0), (290.0, -135.0),
                (235.0, -235.0), (75.0, -235.0), (-115.0, -235.0), (-295.0, -215.0),
                (-360.0, -105.0), (-280.0, -15.0), (-340.0, 105.0), (-290.0, 215.0),
            ],
        ),
        // 12. IMOLA — Italy (4.909 km)
        build_f1(
            "Autodromo Enzo e Dino Ferrari",
            "Italy",
            "Old-school Imola: Tamburello, Villeneuve, Tosa hairpin, Piratella, Acque Minerali & Rivazza.",
            3, 4909.0, 75.5, 25.5,
            &[
                (-170.0, 230.0), (-10.0, 230.0), (145.0, 230.0), (265.0, 195.0),
                (350.0, 120.0), (345.0, -10.0), (255.0, -90.0), (295.0, -195.0),
                (195.0, -260.0), (65.0, -215.0), (-45.0, -145.0), (-175.0, -200.0),
                (-310.0, -165.0), (-350.0, -45.0), (-295.0, 75.0), (-315.0, 185.0),
                (-245.0, 230.0),
            ],
        ),
        // 13. CIRCUIT GILLES VILLENEUVE — Canada (4.361 km)
        build_f1(
            "Circuit Gilles Villeneuve",
            "Canada",
            "Montreal stop-and-go island blast: Senna curves, L'Épingle hairpin & the Wall of Champions.",
            2, 4361.0, 73.1, 25.5,
            &[
                (-215.0, 185.0), (-50.0, 185.0), (125.0, 185.0), (285.0, 175.0),
                (385.0, 115.0), (395.0, -15.0), (315.0, -105.0), (175.0, -95.0),
                (55.0, -165.0), (-95.0, -145.0), (-245.0, -175.0), (-375.0, -110.0),
                (-385.0, 25.0), (-320.0, 145.0),
            ],
        ),
        // 14. BARCELONA-CATALUNYA — Spain (4.657 km)
        build_f1(
            "Circuit de Barcelona-Catalunya",
            "Spain",
            "Ultimate aero test track: long main straight, Turn 3 high-G right-hander, Campsa & fast final corners.",
            2, 4657.0, 76.3, 28.0,
            &[
                (-165.0, 245.0), (10.0, 245.0), (195.0, 245.0), (310.0, 200.0),
                (335.0, 85.0), (255.0, -15.0), (165.0, -55.0), (235.0, -165.0),
                (165.0, -255.0), (15.0, -235.0), (-115.0, -165.0), (-245.0, -225.0),
                (-335.0, -140.0), (-335.0, 25.0), (-315.0, 170.0), (-245.0, 245.0),
            ],
        ),
        // 15. HUNGARORING — Hungary (4.381 km)
        build_f1(
            "Hungaroring",
            "Hungary",
            "Relentless twisty bowl near Budapest: constant cornering, chicane & zero time to rest.",
            4, 4381.0, 76.6, 25.0,
            &[
                (-155.0, 255.0), (5.0, 255.0), (175.0, 255.0), (275.0, 205.0),
                (255.0, 105.0), (165.0, 65.0), (245.0, -25.0), (320.0, -125.0),
                (255.0, -245.0), (125.0, -250.0), (25.0, -165.0), (-85.0, -235.0),
                (-225.0, -230.0), (-325.0, -135.0), (-260.0, -25.0), (-310.0, 105.0),
                (-255.0, 225.0),
            ],
        ),
        // 16. ZANDVOORT — Netherlands (4.259 km)
        build_f1(
            "Circuit Zandvoort",
            "Netherlands",
            "Flowing coastal dunes circuit: Tarzan hairpin, banked Hugenholtz, Scheivlak & banked Arie Luyendyk.",
            3, 4259.0, 71.1, 24.5,
            &[
                (-145.0, 245.0), (25.0, 245.0), (195.0, 245.0), (295.0, 185.0),
                (260.0, 80.0), (155.0, 45.0), (235.0, -55.0), (310.0, -165.0),
                (210.0, -255.0), (65.0, -225.0), (-55.0, -155.0), (-185.0, -230.0),
                (-315.0, -175.0), (-330.0, -35.0), (-295.0, 125.0), (-235.0, 230.0),
            ],
        ),
        // 17. BAKU CITY CIRCUIT — Azerbaijan (6.003 km)
        build_f1(
            "Baku City Circuit",
            "Azerbaijan",
            "90-degree street corners, razor-narrow Old Town castle section & a 2.2 km flat-out main straight.",
            4, 6003.0, 103.0, 24.0,
            &[
                (-235.0, 235.0), (-45.0, 235.0), (145.0, 235.0), (325.0, 235.0),
                (355.0, 125.0), (245.0, 95.0), (245.0, -20.0), (345.0, -55.0),
                (345.0, -195.0), (195.0, -235.0), (45.0, -210.0), (-65.0, -125.0),
                (-195.0, -195.0), (-335.0, -175.0), (-355.0, -25.0), (-335.0, 155.0),
            ],
        ),
        // 18. MARINA BAY SINGAPORE — Singapore (4.940 km)
        build_f1(
            "Marina Bay Street Circuit",
            "Singapore",
            "Tropical floodlit street classic: relentless 90-degree urban corners & late braking zones.",
            5, 4940.0, 95.8, 23.0,
            &[
                (-175.0, 245.0), (0.0, 245.0), (185.0, 245.0), (305.0, 205.0),
                (325.0, 95.0), (225.0, 45.0), (285.0, -55.0), (335.0, -165.0),
                (235.0, -255.0), (95.0, -235.0), (5.0, -155.0), (-115.0, -245.0),
                (-265.0, -235.0), (-340.0, -125.0), (-265.0, -20.0), (-335.0, 95.0),
                (-285.0, 215.0),
            ],
        ),
        // 19. COTA AUSTIN — USA (5.513 km)
        build_f1(
            "Circuit of the Americas",
            "USA",
            "Texas F1 spectacle: steep Turn 1 climb, Silverstone-inspired Esses, long straight & stadium section.",
            3, 5513.0, 96.1, 28.0,
            &[
                (-165.0, 255.0), (15.0, 255.0), (195.0, 255.0), (295.0, 200.0),
                (235.0, 110.0), (310.0, 25.0), (250.0, -65.0), (335.0, -165.0),
                (245.0, -260.0), (85.0, -245.0), (-75.0, -245.0), (-235.0, -255.0),
                (-340.0, -175.0), (-275.0, -65.0), (-320.0, 65.0), (-285.0, 195.0),
            ],
        ),
        // 20. AUTODROMO HERMANOS RODRIGUEZ — Mexico (4.304 km)
        build_f1(
            "Autódromo Hermanos Rodríguez",
            "Mexico",
            "High-altitude speedway: massive main straight, flowing high-speed esses & Foro Sol stadium.",
            2, 4304.0, 77.7, 27.5,
            &[
                (-195.0, 230.0), (0.0, 230.0), (205.0, 230.0), (335.0, 195.0),
                (345.0, 75.0), (245.0, 15.0), (305.0, -95.0), (255.0, -215.0),
                (115.0, -235.0), (-35.0, -185.0), (-165.0, -230.0), (-315.0, -195.0),
                (-345.0, -65.0), (-275.0, 35.0), (-325.0, 150.0), (-265.0, 225.0),
            ],
        ),
        // 21. INTERLAGOS — Brazil (4.309 km)
        build_f1(
            "Autódromo de Interlagos",
            "Brazil",
            "São Paulo icon: Senna S, Curva do Sol, Descida do Lago, Ferradura & flat-out Junção climb.",
            2, 4309.0, 70.5, 27.0,
            &[
                (-155.0, 245.0), (20.0, 245.0), (195.0, 245.0), (305.0, 190.0),
                (330.0, 65.0), (235.0, -35.0), (125.0, -10.0), (145.0, -135.0),
                (265.0, -185.0), (185.0, -265.0), (35.0, -250.0), (-125.0, -245.0),
                (-275.0, -205.0), (-340.0, -80.0), (-325.0, 85.0), (-260.0, 215.0),
            ],
        ),
        // 22. LAS VEGAS STRIP — USA (6.201 km)
        build_f1(
            "Las Vegas Strip Circuit",
            "USA",
            "Neon night speedway: 1.9 km Las Vegas Boulevard blast, Sphere chicane & heavy braking hairpins.",
            2, 6201.0, 95.5, 27.0,
            &[
                (-215.0, 215.0), (-20.0, 215.0), (185.0, 215.0), (355.0, 195.0),
                (385.0, 75.0), (315.0, -35.0), (365.0, -145.0), (255.0, -225.0),
                (65.0, -225.0), (-135.0, -225.0), (-325.0, -205.0), (-385.0, -85.0),
                (-315.0, 25.0), (-365.0, 135.0), (-295.0, 215.0),
            ],
        ),
        // 23. LUSAIL QATAR — Qatar (5.419 km)
        build_f1(
            "Lusail International Circuit",
            "Qatar",
            "Flowing high-G desert speedway: relentless medium-to-high-speed corners punishing front tires.",
            3, 5419.0, 84.3, 28.5,
            &[
                (-165.0, 250.0), (15.0, 250.0), (205.0, 250.0), (325.0, 195.0),
                (340.0, 65.0), (255.0, -30.0), (315.0, -145.0), (225.0, -255.0),
                (75.0, -250.0), (-35.0, -175.0), (-155.0, -245.0), (-295.0, -205.0),
                (-345.0, -75.0), (-295.0, 65.0), (-320.0, 185.0), (-245.0, 250.0),
            ],
        ),
        // 24. YAS MARINA ABU DHABI — UAE (5.281 km)
        build_f1(
            "Yas Marina Circuit",
            "UAE",
            "Season finale under the lights: North Hairpin, twin massive back straights & Marina hotel sector.",
            2, 5281.0, 86.1, 28.0,
            &[
                (-165.0, 255.0), (15.0, 255.0), (205.0, 255.0), (335.0, 215.0),
                (355.0, 95.0), (245.0, 35.0), (155.0, -35.0), (295.0, -105.0),
                (335.0, -225.0), (175.0, -265.0), (-15.0, -245.0), (-185.0, -255.0),
                (-325.0, -195.0), (-340.0, -55.0), (-275.0, 65.0), (-310.0, 195.0),
            ],
        ),
        // 25. MUGELLO — Italy (5.245 km)
        build_f1(
            "Autodromo del Mugello",
            "Italy",
            "Tuscan hills rollercoaster: Casanova-Savelli, flat-out Arrabbiata 1 & 2 & sweeping Bucine.",
            3, 5245.0, 78.8, 27.5,
            &[
                (-165.0, 240.0), (15.0, 240.0), (205.0, 240.0), (330.0, 180.0),
                (345.0, 45.0), (245.0, -45.0), (295.0, -165.0), (195.0, -255.0),
                (45.0, -225.0), (-85.0, -255.0), (-235.0, -225.0), (-340.0, -120.0),
                (-315.0, 25.0), (-330.0, 155.0), (-255.0, 235.0),
            ],
        ),
        // 26. PORTIMÃO — Portugal (4.653 km)
        build_f1(
            "Autódromo do Algarve (Portimão)",
            "Portugal",
            "Blind crests and dramatic elevation drops across the Algarve hills.",
            3, 4653.0, 78.7, 27.5,
            &[
                (-160.0, 250.0), (20.0, 250.0), (200.0, 250.0), (315.0, 195.0),
                (320.0, 70.0), (205.0, 10.0), (265.0, -105.0), (235.0, -235.0),
                (85.0, -260.0), (-45.0, -185.0), (-175.0, -245.0), (-315.0, -185.0),
                (-335.0, -40.0), (-275.0, 85.0), (-310.0, 200.0), (-235.0, 250.0),
            ],
        ),
        // 27. HOCKENHEIMRING — Germany (4.574 km)
        build_f1(
            "Hockenheimring",
            "Germany",
            "Sweeping Parabolika into tight hairpin, Mercedes Arena & iconic Motodrom stadium.",
            2, 4574.0, 73.7, 28.0,
            &[
                (-155.0, 245.0), (25.0, 245.0), (205.0, 245.0), (325.0, 185.0),
                (355.0, 35.0), (305.0, -135.0), (195.0, -255.0), (55.0, -215.0),
                (-45.0, -135.0), (-155.0, -215.0), (-295.0, -205.0), (-345.0, -75.0),
                (-285.0, 55.0), (-320.0, 180.0), (-240.0, 245.0),
            ],
        ),
        // 28. NÜRBURGRING GP — Germany (5.148 km)
        build_f1(
            "Nürburgring Grand Prix",
            "Germany",
            "Eifel mountains classic: Mercedes Arena, Dunlop hairpin, Schumacher S & NGK chicane.",
            3, 5148.0, 88.1, 27.5,
            &[
                (-160.0, 250.0), (15.0, 250.0), (195.0, 250.0), (300.0, 200.0),
                (265.0, 95.0), (185.0, 50.0), (275.0, -45.0), (335.0, -165.0),
                (225.0, -265.0), (75.0, -240.0), (-75.0, -245.0), (-225.0, -235.0),
                (-335.0, -135.0), (-315.0, 15.0), (-325.0, 155.0), (-245.0, 245.0),
            ],
        ),
        // 29. SEPANG — Malaysia (5.543 km)
        build_f1(
            "Sepang International Circuit",
            "Malaysia",
            "Wide sweeping Tilke masterpiece with twin parallel straights & blistering Turn 5-6 ess.",
            3, 5543.0, 94.0, 30.0,
            &[
                (-185.0, 245.0), (5.0, 245.0), (205.0, 245.0), (325.0, 195.0),
                (275.0, 85.0), (155.0, 45.0), (265.0, -35.0), (345.0, -145.0),
                (245.0, -255.0), (75.0, -245.0), (-115.0, -245.0), (-295.0, -225.0),
                (-345.0, -110.0), (-265.0, 0.0), (-325.0, 130.0), (-265.0, 235.0),
            ],
        ),
        // 30. ISTANBUL PARK — Turkey (5.338 km)
        build_f1(
            "Istanbul Park",
            "Turkey",
            "Home of the legendary quad-apex Turn 8 high-speed left-hander & rolling elevation.",
            3, 5338.0, 84.7, 29.0,
            &[
                (-165.0, 250.0), (15.0, 250.0), (195.0, 250.0), (325.0, 195.0),
                (350.0, 55.0), (295.0, -95.0), (205.0, -215.0), (65.0, -265.0),
                (-85.0, -255.0), (-235.0, -225.0), (-340.0, -125.0), (-315.0, 20.0),
                (-235.0, 105.0), (-310.0, 205.0), (-240.0, 250.0),
            ],
        ),
        // 31. PAUL RICARD — France (5.842 km)
        build_f1(
            "Circuit Paul Ricard",
            "France",
            "Le Castellet Mistral straight, high-speed Signes right-hander & technical Beausset.",
            2, 5842.0, 92.7, 29.5,
            &[
                (-195.0, 235.0), (-5.0, 235.0), (195.0, 235.0), (345.0, 195.0),
                (365.0, 55.0), (265.0, -35.0), (325.0, -155.0), (225.0, -245.0),
                (35.0, -245.0), (-155.0, -245.0), (-325.0, -205.0), (-365.0, -65.0),
                (-285.0, 55.0), (-335.0, 175.0), (-265.0, 235.0),
            ],
        ),
        // 32. KYALAMI — South Africa (4.522 km)
        build_f1(
            "Kyalami Grand Prix Circuit",
            "South Africa",
            "High-altitude Johannesburg classic: fast flowing sweepers, Sunset bend & Mineshaft.",
            2, 4522.0, 74.5, 27.0,
            &[
                (-165.0, 240.0), (15.0, 240.0), (195.0, 240.0), (315.0, 180.0),
                (335.0, 45.0), (255.0, -75.0), (145.0, -165.0), (25.0, -245.0),
                (-125.0, -235.0), (-265.0, -195.0), (-340.0, -75.0), (-305.0, 85.0),
                (-255.0, 215.0),
            ],
        ),
        // 33. FUJI SPEEDWAY — Japan (4.563 km)
        build_f1(
            "Fuji Speedway",
            "Japan",
            "1.5 km main straight beneath Mount Fuji leading into a super-technical uphill final sector.",
            3, 4563.0, 78.4, 28.5,
            &[
                (-215.0, 235.0), (-10.0, 235.0), (215.0, 235.0), (355.0, 195.0),
                (345.0, 65.0), (235.0, -15.0), (275.0, -135.0), (185.0, -235.0),
                (35.0, -215.0), (-95.0, -145.0), (-225.0, -215.0), (-345.0, -155.0),
                (-355.0, 5.0), (-320.0, 165.0),
            ],
        ),
        // 34. LAGUNA SECA — USA (3.602 km)
        build_f1(
            "WeatherTech Raceway Laguna Seca",
            "USA",
            "California classic featuring the Andretti Hairpin, Rainey Curve & iconic Corkscrew plunge.",
            3, 3602.0, 67.7, 25.0,
            &[
                (-145.0, 235.0), (20.0, 235.0), (185.0, 235.0), (295.0, 170.0),
                (315.0, 35.0), (215.0, -55.0), (145.0, -155.0), (35.0, -245.0),
                (-115.0, -225.0), (-215.0, -125.0), (-320.0, -145.0), (-345.0, -15.0),
                (-295.0, 135.0), (-235.0, 225.0),
            ],
        ),
        // 35. WATKINS GLEN — USA (5.552 km)
        build_f1(
            "Watkins Glen International",
            "USA",
            "Fast New York heritage GP: uphill Esses, Bus Stop chicane, Outer Loop & The Boot.",
            2, 5552.0, 88.5, 28.0,
            &[
                (-175.0, 245.0), (10.0, 245.0), (195.0, 245.0), (325.0, 195.0),
                (355.0, 55.0), (285.0, -75.0), (325.0, -195.0), (205.0, -265.0),
                (55.0, -225.0), (-75.0, -245.0), (-225.0, -225.0), (-340.0, -125.0),
                (-335.0, 45.0), (-285.0, 195.0),
            ],
        ),
        // 36. LE MANS CIRCUIT DE LA SARTHE — France (13.626 km)
        build_f1(
            "Circuit de la Sarthe (Le Mans)",
            "France",
            "Legendary 24-Hour endurance cathedral: Dunlop, Tertre Rouge, Mulsanne, Indianapolis & Porsche Curves.",
            3, 13626.0, 195.0, 30.0,
            &[
                (-225.0, 245.0), (-15.0, 245.0), (205.0, 245.0), (375.0, 215.0),
                (405.0, 75.0), (395.0, -85.0), (365.0, -225.0), (215.0, -265.0),
                (45.0, -245.0), (-125.0, -255.0), (-295.0, -225.0), (-395.0, -115.0),
                (-365.0, 25.0), (-395.0, 155.0), (-315.0, 240.0),
            ],
        ),
    ]
}

/// Préfixe du nom des circuits fictifs.
pub const GAME_PREFIX: &str = "Circuit du jeu ";

/// Les 36 circuits **fictifs** du jeu : « Circuit du jeu 1 » à « Circuit du jeu 36 ». Ce sont des tracés
/// originaux (forme, longueur et virages inventés), jamais présentés comme des circuits réels. Ils servent de
/// banc d'évaluation gelé : leur géométrie est identique à celle des anciennes versions, seul le nom change.
pub fn game_circuits() -> Vec<TrackDef> {
    let mut v = sketched_circuits();
    for (i, d) in v.iter_mut().enumerate() {
        let len_km = d.control_points.windows(2).map(|w| w[0].pos.distance(w[1].pos)).sum::<f32>() / 1000.0;
        d.name = format!("{GAME_PREFIX}{}", i + 1);
        d.country = "Jeu".to_string();
        d.description = format!(
            "Tracé fictif du jeu, dessiné pour l'entraînement : ce n'est pas le plan d'un circuit réel (environ {len_km:.1} km à l'échelle du jeu)."
        );
        d.real_length_m = 0.0;
        d.real_record_s = 0.0;
    }
    v
}

/// Ancien nom d'un circuit fictif (« Circuit du jeu 1 » → « Autodromo Nazionale Monza »). Il ne sert qu'à garder
/// stable la partition train / validation / test du banc gelé (hash du nom d'origine) après le renommage.
pub fn bank_key(name: &str) -> String {
    use std::sync::OnceLock;
    static LEGACY: OnceLock<Vec<String>> = OnceLock::new();
    let legacy = LEGACY.get_or_init(|| sketched_circuits().into_iter().map(|d| d.name).collect());
    name.strip_prefix(GAME_PREFIX)
        .and_then(|n| n.parse::<usize>().ok())
        .and_then(|n| legacy.get(n.wrapping_sub(1)))
        .cloned()
        .unwrap_or_else(|| name.to_string())
}

/// Nom actuel (« Circuit du jeu N ») d'un ancien nom de circuit fictif (« Autodromo Nazionale Monza »), s'il en est un.
/// Sert à migrer les sauvegardes de campagne : un meilleur tour mesuré sur l'ancien tracé inventé ne doit pas être
/// attribué au vrai circuit qui porte désormais le même nom.
pub fn game_name_of_legacy(old: &str) -> Option<String> {
    sketched_circuits().iter().position(|d| d.name == old).map(|i| format!("{GAME_PREFIX}{}", i + 1))
}

#[derive(serde::Deserialize)]
struct RealFile {
    circuits: Vec<RealCircuit>,
}

#[derive(serde::Deserialize)]
struct RealCircuit {
    name: String,
    country: String,
    description: String,
    difficulty: u8,
    real_length_m: f32,
    real_record_s: f32,
    extent_m: [f32; 2],
    points_m: Vec<[f32; 2]>,
    /// Tour lancé du pilote de référence (oracle, classe F1), mesuré par `real_check` ; sert à étalonner les médailles.
    #[serde(default)]
    oracle_s: f32,
    /// Niveau de chaque point (0 sol, 1 pont), même longueur que `points_m` ; absent = tout au sol. Seul un circuit qui
    /// se croise lui-même (Suzuka) en porte : voir `tools/import_real_circuits.py`.
    #[serde(default)]
    levels: Vec<u8>,
    /// Altitude lissée de chaque point (mètres au-dessus du niveau de la mer, Copernicus DEM via Open-Meteo, voir
    /// `tools/add_elevation.py`). Absente : circuit plat.
    #[serde(default)]
    elev_m: Vec<f32>,
}

/// Échelle de référence : unités de jeu par mètre réel. Assez grande pour que les épingles réelles gardent un
/// écart utilisable (la piste de jeu ne peut pas être plus étroite que 2 × 10 u + un mur de 7 u).
pub const REAL_SCALE: f32 = 0.7;
/// Écart minimal centre à centre entre deux portions distinctes de la piste (2 × demi-largeur mini + mur + marge).
const MIN_CENTER_GAP_U: f32 = 33.0;
/// Côté maximal du circuit en unités de jeu : au-delà, la grille de distance (512²) serait trop grossière
/// pour décrire la piste, donc le circuit est réduit (et le dit dans sa description).
const MAX_SIDE_U: f32 = 1700.0;
/// Exagération du relief : altitude de jeu = altitude réelle × échelle horizontale du circuit × ce facteur. À 1,0 les
/// pentes de jeu sont les pentes réelles (la piste de jeu et son dénivelé sont réduits dans la même proportion).
pub const ELEVATION_EXAGGERATION: f32 = 1.0;
/// Pente maximale (hauteur / distance horizontale, entre deux points consécutifs de 21 u) tolérée sur un circuit réel.
/// La physique du jeu retranche `42 × pente` u/s² à l'accélération (`slope_accel`, contre 112 u/s² de poussée d'une F1) et
/// coupe la pente à ±0,35 (`track.rs`) : au-delà de 15 %, un virage en côte devient un mur pour l'oracle. Si un circuit
/// dépasse ce plafond, tout son relief est réduit d'autant (la forme du profil est conservée).  Voir docs/CIRCUITS.md.
pub const MAX_ELEVATION_GRADE: f32 = 0.15;
/// Demi-largeur de jeu (piste de 32 u). Une vraie piste mesure ~14 m, soit ~10 u à cette échelle : trop étroit pour des
/// voitures de 5 u d'empattement, la largeur est donc élargie (la ligne centrale, elle, reste fidèle).
const REAL_HALF_WIDTH: f32 = 16.0;

/// Circuits réels : ligne centrale issue d'OpenStreetMap (© contributeurs OpenStreetMap, licence ODbL),
/// longueur reconstruite vérifiée à moins de 12 % de la longueur officielle. Voir `tools/import_real_circuits.py`.
pub fn real_circuits() -> Vec<TrackDef> {
    real_circuits_with_report().into_iter().map(|(d, _)| d).collect()
}

/// Comme `real_circuits`, avec pour chaque circuit l'écart maximal (en mètres réels) entre la ligne centrale du jeu
/// et celle d'OpenStreetMap, dû à l'écartement local des portions trop proches (épingles, chicanes).
pub fn real_circuits_with_report() -> Vec<(TrackDef, f32)> {
    let file: RealFile = match serde_json::from_str(include_str!("../data/real_circuits.json")) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    file.circuits
        .into_iter()
        .map(|c| {
            let side = c.extent_m[0].max(c.extent_m[1]).max(1.0);
            let scale = REAL_SCALE.min(MAX_SIDE_U / side);
            let raw: Vec<Vec2> = c.points_m.iter().map(|p| Vec2::new(p[0] * scale, p[1] * scale)).collect();
            let mut levels = if c.levels.len() == raw.len() { c.levels.clone() } else { vec![0; raw.len()] };
            let (mut relaxed, max_disp_u) = separate_close_portions(&raw, &levels);
            let shift = start_on_longest_straight(&mut relaxed, &mut levels);
            let heights = game_heights(&c.elev_m, &relaxed, shift, scale);
            let pts: Vec<ControlPoint> = relaxed
                .iter()
                .zip(&heights)
                .zip(&levels)
                .map(|((&pos, &elevation), &level)| ControlPoint { pos, half_width: REAL_HALF_WIDTH, surface: SurfaceType::Asphalt, elevation, level })
                .collect();
            let n = pts.len();
            let len_u: f32 = (0..n).map(|i| pts[i].pos.distance(pts[(i + 1) % n].pos)).sum();
            let avg_pace = match c.difficulty {
                1 => 112.0,
                2 => 104.0,
                3 => 96.0,
                4 => 88.0,
                _ => 80.0,
            };
            // Médailles étalonnées sur le pilote de référence quand son temps est connu : les meilleures IA entraînées
            // font environ 0,97 fois son temps (mesuré sur le banc gelé). Sinon, formule de longueur.
            let platinum = if c.oracle_s > 0.0 { c.oracle_s * 0.97 } else { (len_u / avg_pace).max(11.0) };
            let (gold_k, silver_k, bronze_k) = if c.oracle_s > 0.0 { (1.05 / 0.97, 1.15 / 0.97, 1.40 / 0.97) } else { (1.15, 1.38, 1.78) };
            let r = |x: f32| (x * 10.0).round() / 10.0;
            let mut description = c.description;
            if scale < REAL_SCALE - 1e-4 {
                description.push_str(&format!(" Tracé réduit à {:.0} % pour tenir dans la grille.", 100.0 * scale / REAL_SCALE));
            }
            let def = TrackDef {
                name: c.name,
                country: c.country,
                category: TrackCategory::Official,
                description,
                difficulty: c.difficulty,
                real_length_m: c.real_length_m,
                real_record_s: c.real_record_s,
                medals: MedalTargets { bronze: r(platinum * bronze_k), silver: r(platinum * silver_k), gold: r(platinum * gold_k), platinum: r(platinum) },
                control_points: pts,
                obstacles: Vec::new(),
            };
            (def, max_disp_u / scale)
        })
        .collect()
}

/// Rayon de courbure minimal de la ligne centrale de jeu (unités) : en dessous, une voiture de 5 u d'empattement ne
/// passe pas (rayon de braquage ≈ 15 u à pleine vitesse de rotation, la largeur de piste donnant le reste).
const MIN_RADIUS_U: f32 = 13.0;

/// Adapte localement la ligne centrale OpenStreetMap aux limites du jeu, sans jamais en changer la forme d'ensemble :
/// - deux portions distinctes (jambes d'une épingle, chicane serrée) trop proches se repoussent : la piste de jeu ne
///   peut pas être plus étroite qu'une largeur minimale, deux lignes à 20 m l'une de l'autre fusionneraient ;
/// - un virage plus serré que `MIN_RADIUS_U` est adouci (lissage local) : une voiture ne peut pas le prendre.
///
/// C'est l'« exagération » de la cartographie : un déplacement local et borné. Renvoie les points et le
/// déplacement maximal par rapport au tracé OSM (unités de jeu).
///
/// Deux portions de niveaux différents (le pont de Suzuka et la route qu'il enjambe) ne se repoussent pas : elles ont le
/// droit de se croiser en plan.
fn separate_close_portions(pts: &[Vec2], levels: &[u8]) -> (Vec<Vec2>, f32) {
    let n = pts.len();
    if n < 8 {
        return (pts.to_vec(), 0.0);
    }
    let step = (0..n).map(|i| pts[i].distance(pts[(i + 1) % n])).sum::<f32>() / n as f32;
    let mut p = pts.to_vec();
    for _ in 0..400 {
        let mut push = vec![Vec2::ZERO; n];
        let mut moved = false;
        for i in 0..n {
            for j in (i + 1)..n {
                let d = p[i].distance(p[j]);
                if d >= MIN_CENTER_GAP_U || d < 1e-3 || levels[i] != levels[j] {
                    continue;
                }
                let ring = (j - i).min(n - (j - i)) as f32 * step;
                // Même critère que la compilation de la piste : un virage relie ses bords par un demi-cercle.
                if ring <= std::f32::consts::FRAC_PI_2 * d + crate::track::MIN_WALL_GAP + 2.0 * crate::track::ARC_SPACING {
                    continue;
                }
                let dir = (p[j] - p[i]) / d;
                let amount = 0.5 * (MIN_CENTER_GAP_U - d) * 0.5;
                push[i] -= dir * amount;
                push[j] += dir * amount;
                moved = true;
            }
        }
        // Courbure : tout point dont le cercle passant par ses voisins est trop serré est ramené vers leur milieu.
        for i in 0..n {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let (u, v) = (b - a, c - b);
            let cross = (u.x * v.y - u.y * v.x).abs();
            let denom = u.length() * v.length() * (c - a).length();
            if denom > 1e-6 && cross > 0.0 {
                let radius = denom / (2.0 * cross);
                if radius < MIN_RADIUS_U {
                    push[i] += ((a + c) * 0.5 - b) * 0.35;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
        for i in 0..n {
            p[i] += push[i];
        }
    }
    let max_disp = (0..n).map(|i| p[i].distance(pts[i])).fold(0.0f32, f32::max);
    (p, max_disp)
}

/// Altitudes de jeu des points d'un circuit réel : (altitude réelle − minimum du circuit) × échelle horizontale ×
/// `ELEVATION_EXAGGERATION`, plafonnée pour que la pente entre deux points consécutifs reste sous `MAX_ELEVATION_GRADE`
/// (le profil entier est alors réduit, sa forme est conservée). `elev_m` est dans l'ordre du fichier, que
/// `start_on_longest_straight` a tourné de `shift` points : on tourne les altitudes de la même façon. Sans altitude
/// (ou de longueur inattendue), le circuit est plat.
fn game_heights(elev_m: &[f32], pts: &[Vec2], shift: usize, scale: f32) -> Vec<f32> {
    let n = pts.len();
    if elev_m.len() != n || n < 3 {
        return vec![0.0; n];
    }
    let low = elev_m.iter().copied().fold(f32::INFINITY, f32::min);
    let mut h: Vec<f32> = (0..n).map(|i| (elev_m[(i + shift) % n] - low) * scale * ELEVATION_EXAGGERATION).collect();
    let grade = (0..n).map(|i| (h[(i + 1) % n] - h[i]).abs() / pts[i].distance(pts[(i + 1) % n]).max(1.0)).fold(0.0f32, f32::max);
    if grade > MAX_ELEVATION_GRADE {
        let k = MAX_ELEVATION_GRADE / grade;
        h.iter_mut().for_each(|v| *v *= k);
    }
    h
}

/// OpenStreetMap ne dit pas où est la ligne de départ : la boucle commence n'importe où, parfois en plein virage. La
/// grille est placée au quart de la plus longue ligne droite (de quoi accélérer avant le premier virage), comme sur
/// la plupart des circuits. Ce n'est pas la position de la vraie ligne, et la documentation le dit.
/// Renvoie le nombre de points dont la boucle a tourné (0 si elle n'a pas bougé), pour tourner de même les altitudes.
fn start_on_longest_straight(pts: &mut [Vec2], levels: &mut [u8]) -> usize {
    let n = pts.len();
    if n < 12 {
        return 0;
    }
    let straight = |i: usize| -> bool {
        let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let (u, v) = (b - a, c - b);
        let cross = (u.x * v.y - u.y * v.x).abs();
        let denom = u.length() * v.length() * (c - a).length();
        // Jamais la grille de départ sur un pont.
        levels[i] == 0 && (denom <= 1e-6 || cross <= 0.0 || denom / (2.0 * cross) > 140.0)
    };
    // Plus longue suite circulaire de points « droits ».
    let flags: Vec<bool> = (0..n).map(straight).collect();
    if flags.iter().all(|&f| f) || !flags.iter().any(|&f| f) {
        return 0;
    }
    let first_bend = flags.iter().position(|&f| !f).unwrap_or(0);
    let (mut best_len, mut best_start) = (0usize, 0usize);
    let (mut run, mut run_start) = (0usize, 0usize);
    for k in 1..=n {
        let i = (first_bend + k) % n;
        if flags[i] {
            if run == 0 {
                run_start = i;
            }
            run += 1;
            if run > best_len {
                best_len = run;
                best_start = run_start;
            }
        } else {
            run = 0;
        }
    }
    if best_len >= 3 {
        let shift = (best_start + best_len / 4) % n;
        pts.rotate_left(shift);
        levels.rotate_left(shift);
        return shift;
    }
    0
}

/// Version adoucie d'un circuit pour l'échauffement de l'apprentissage : lissage de Laplace de la ligne centrale (les
/// épingles s'ouvrent) et piste élargie. Mesuré (`examples/curriculum.rs`, 12 M voiture-ticks, 20 graines) : le nombre de graines
/// qui bouclent un tour sur le vrai tracé de Spa passe de 12 à 17 sur 20 quand la population apprend d'abord sur une version lissée (premier
/// essai, lissage de Laplace ; remplacé ensuite par un plancher de rayon).
pub fn easy_variant(def: &TrackDef, iterations: usize, widen: f32) -> TrackDef {
    // Plancher de rayon de courbure : tout point dont le cercle passant par ses voisins est plus serré que `SOFT_RADIUS_U` est ramené
    // vers le milieu de ses voisins (comme `separate_close_portions`, avec un plancher bien plus haut). Un lissage de Laplace ou de Taubin
    // simple ne convient pas : il rétrécit les épingles au lieu de les ouvrir, ou les lisse trop peu.
    const SOFT_RADIUS_U: f32 = 55.0;
    let mut d = def.clone();
    let n = d.control_points.len();
    for _ in 0..iterations {
        let p: Vec<Vec2> = d.control_points.iter().map(|c| c.pos).collect();
        let mut moved = false;
        for i in 0..n {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let (u, v) = (b - a, c - b);
            let cross = (u.x * v.y - u.y * v.x).abs();
            let denom = u.length() * v.length() * (c - a).length();
            if denom > 1e-6 && cross > 0.0 && denom / (2.0 * cross) < SOFT_RADIUS_U {
                d.control_points[i].pos = b + ((a + c) * 0.5 - b) * 0.35;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    for c in d.control_points.iter_mut() {
        c.half_width = (c.half_width * widen).min(80.0);
    }
    d
}
