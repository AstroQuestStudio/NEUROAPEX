use neuroapex::presets::default_presets;
use neuroapex::track::Track;
use std::time::Instant;
fn main() {
    let defs = default_presets();
    let _ = Track::from_def(defs[0].clone(), 0); // échauffe le pool rayon
    for k in [0usize, 5, 35] {
        let t = Instant::now();
        let tr = Track::from_def(defs[k].clone(), 0);
        let total = t.elapsed().as_secs_f64() * 1e3;
        let mut tr2 = Track::from_def(defs[k].clone(), 0);
        let t = Instant::now();
        tr2.rebuild_spline_only();
        let spline = t.elapsed().as_secs_f64() * 1e3;
        println!("{:<28} bake complet {:>6.1} ms | spline+dégagement seuls {:>6.1} ms | {} échantillons", defs[k].name, total, spline, tr.samples.len());
    }
}
