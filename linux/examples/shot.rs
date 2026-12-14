//! PNG de un instante de un efecto, con el mismo rasterizador y director que el overlay.
//!
//!   cargo run -p ssfx-term --example shot -- <efecto | omarchy:id> <segundos> <salida.png> [cols filas]
//!
//! Sirve para comparar un efecto de Omarchy con su docs/effects/<id>.gif de ttfx.

// Los módulos se comparten con el binario y aquí no se usa todo lo que traen.
#![allow(dead_code)]

#[cfg(target_os = "linux")]
#[path = "../src/cells.rs"]
mod cells;
#[cfg(target_os = "linux")]
#[path = "../src/director.rs"]
mod director;
#[cfg(target_os = "linux")]
#[path = "../src/glyph.rs"]
mod glyph;
#[cfg(target_os = "linux")]
#[path = "../../core/examples/png.rs"]
mod png;
#[cfg(target_os = "linux")]
#[path = "../src/tte.rs"]
mod tte;
#[cfg(all(target_os = "linux", feature = "ttfx"))]
#[path = "../src/vt.rs"]
mod vt;

#[cfg(target_os = "linux")]
fn main() {
    use ssfx_core::color::Rgb;
    use ssfx_core::desk::CellScreen;
    use ssfx_core::fx::fx_index;
    use ssfx_core::{Config, WallTime};

    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 3 {
        eprintln!("uso: shot <efecto | omarchy:id> <segundos> <salida.png> [cols filas]");
        std::process::exit(2);
    }
    let secs: f64 = a[1].parse().unwrap_or(5.0);
    let cols: i32 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(137);
    let rows: i32 = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(33);
    let mut cfg = Config::parse("", Rgb(0, 0, 0), 1, true);
    let (own, fixed) = match a[0].strip_prefix("omarchy:") {
        Some(id) => (0, Some(id.to_owned())),
        None => {
            cfg.effects = vec![fx_index(&a[0]).expect("efecto propio desconocido")];
            (100, None)
        }
    };
    let screen = CellScreen { x: 0.0, y: 0.0, w: f64::from(cols) * 8.0, h: f64::from(rows) * 16.0, cols, rows };
    let mut d = director::Director::new(cfg, own, tte::names(), 0, &[screen]);
    if let Some(id) = &fixed {
        d.fix_omarchy(id);
    }
    let steps = (secs * 60.0) as u64;
    for f in 1..=steps {
        d.tick(f as f64 / 60.0, WallTime::default());
    }
    let mut r = glyph::Rasterizer::load().unwrap_or_else(glyph::Rasterizer::builtin);
    let (cw, ch) = r.cell_size();
    let (w, h) = (cols * cw, rows * ch);
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    let frame = d.frame(0);
    r.render(&mut bgra, w, h, frame.cells, frame.cols, frame.rows, 1).expect("render");
    let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
    std::fs::write(&a[2], png::encode(w as usize, h as usize, 3, &rgb)).expect("escribir el PNG");
    println!("{} {}x{} px, efecto={} fuente={}", a[2], w, h, d.effect_name(), d.source());
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("shot solo existe para Linux");
}
