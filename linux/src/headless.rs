//! `--headless`: corre el director sin pantalla ni Wayland, con tiempo virtual a 60 fotogramas por
//! segundo. Sirve para comprobar que ningún efecto se cae y para volcar la rejilla.

use crate::director::Director;
use ssfx_core::desk::CellScreen;
use ssfx_core::{Config, WallTime};

pub struct Report {
    pub frames: u64,
    pub cells: usize,
    /// Máximo de celdas con algo dibujado en un fotograma de la carrera.
    pub non_space: usize,
    pub effect: String,
    pub source: &'static str,
    pub dump: String,
}

/// Corre `frames` fotogramas en una salida de `cols` x `rows` celdas.
#[allow(clippy::too_many_arguments)]
pub fn run(cfg: Config, own: u32, names: Vec<String>, tint: u32, fixed: Option<&str>, cols: i32, rows: i32, frames: u64) -> Report {
    let screen = CellScreen { x: 0.0, y: 0.0, w: f64::from(cols) * 8.0, h: f64::from(rows) * 16.0, cols, rows };
    let mut d = Director::new(cfg, own, names, tint, &[screen]);
    if let Some(name) = fixed {
        d.fix_omarchy(name);
    }
    let mut non_space = 0;
    // Fuente y nombre del último fotograma con efecto en marcha (entre dos efectos propios no hay).
    let (mut effect, mut source) = (d.effect_name(), d.source());
    for f in 1..=frames {
        d.tick(f as f64 / 60.0, WallTime::default());
        let n = d.frame(0).cells.iter().filter(|c| c.ch != ' ').count();
        non_space = non_space.max(n);
        if !d.effect_name().is_empty() {
            (effect, source) = (d.effect_name(), d.source());
        }
    }
    let frame = d.frame(0);
    let mut dump = String::new();
    for row in frame.cells.chunks(cols.max(1) as usize).take(rows.max(0) as usize) {
        dump.extend(row.iter().map(|c| c.ch));
        dump.push('\n');
    }
    Report { frames, cells: (cols.max(0) * rows.max(0)) as usize, non_space, effect, source, dump }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssfx_core::color::Rgb;

    #[test]
    fn own_run_draws_something_and_reports() {
        let cfg = Config::parse("", Rgb(0, 0, 0), 5, true);
        let r = run(cfg, 100, Vec::new(), 0, None, 60, 20, 300);
        assert_eq!((r.frames, r.cells, r.source), (300, 1200, "own"));
        assert!(r.non_space > 0 && !r.effect.is_empty());
        assert_eq!(r.dump.lines().count(), 20);
    }
}
