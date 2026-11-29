#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use neuroapex::app::NeuroApexApp;
use eframe::egui;
use eframe::egui_wgpu;
use eframe::wgpu;
use std::sync::Arc;

const ICON_BYTES: &[u8] = include_bytes!("../assets/icon.png");

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_BYTES).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    // Documentation : `NEUROAPEX_WINDOW=<largeur>x<hauteur>` (points logiques) fixe la taille de la fenêtre, pour des captures
    // d'une taille exacte (1536x864 donne 1920x1080 pixels à l'échelle d'affichage 125 %). Sans variable : 1560x920.
    let inner = std::env::var("NEUROAPEX_WINDOW")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some([w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?])
        })
        .unwrap_or([1560.0, 920.0]);
    let mut vp = egui::ViewportBuilder::default()
        .with_title("NEUROAPEX — Neuroevolution Motorsport")
        .with_inner_size(inner)
        .with_min_inner_size([1024.0, 640.0]);

    if let Some(icon) = load_window_icon() {
        vp = vp.with_icon(Arc::new(icon));
    }

    // Force dedicated HighPerformance GPU (e.g. NVIDIA RTX 3080 instead of integrated iGPU!)
    // `NEUROAPEX_UNCAPPED=1` : sans synchronisation verticale, pour mesurer le vrai coût d'une image (banc de rendu).
    let present_mode = if std::env::var("NEUROAPEX_UNCAPPED").is_ok() {
        wgpu::PresentMode::AutoNoVsync
    } else {
        wgpu::PresentMode::AutoVsync
    };
    let wgpu_options = egui_wgpu::WgpuConfiguration {
        present_mode,
        wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(egui_wgpu::WgpuSetupCreateNew {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }),
        ..Default::default()
    };

    let options = eframe::NativeOptions {
        viewport: vp,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        ..Default::default()
    };

    eframe::run_native(
        "NEUROAPEX",
        options,
        Box::new(|cc| Ok(Box::new(NeuroApexApp::new(cc)))),
    )
}
