//! NEUROAPEX — bibliothèque du moteur (simulation, pistes, cerveaux, évolution, rendu).
//! `main.rs` ne fait que lancer la fenêtre ; les outils headless (`src/bin/`) utilisent
//! directement cette bibliothèque sans ouvrir egui ni l'audio.

pub mod app;
pub mod audio;
pub mod audio_dsp;
pub mod brain;
pub mod circuits_data;
pub mod dynamics;
pub mod lab;
pub mod sfx;
pub mod music;
pub mod music_dsp;
pub mod music_score;
pub mod music_songs;
pub mod music_synth;
pub mod observe;
pub mod oracle;
pub mod net;
pub mod presets;
pub mod renderer;
pub mod rng;
pub mod sim;
pub mod track;
pub mod ui;
