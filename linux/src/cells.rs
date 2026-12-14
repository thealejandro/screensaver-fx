//! Celda de una rejilla de texto con color de frente y de fondo. Es el idioma común del overlay:
//! la rejilla del núcleo y los fotogramas de ttfx acaban aquí antes de pasar al rasterizador.

use ssfx_core::grid::Grid;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cell {
    pub ch: char,
    pub fg: [u8; 3],
    pub bg: [u8; 3],
}

impl Default for Cell {
    fn default() -> Self {
        Cell { ch: ' ', fg: [220; 3], bg: [0; 3] }
    }
}

/// Pasa la rejilla del núcleo (carácter + color 0xRRGGBB sobre negro) a celdas. `out` queda con
/// exactamente `cols * rows` celdas de `g`.
pub fn from_grid(g: &Grid, out: &mut Vec<Cell>) {
    out.clear();
    out.extend(g.cells.iter().map(|c| {
        if c.ch == ' ' {
            Cell::default()
        } else {
            Cell { ch: c.ch, fg: [(c.fg >> 16) as u8, (c.fg >> 8) as u8, c.fg as u8], bg: [0; 3] }
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssfx_core::color::Rgb;

    #[test]
    fn converts_chars_and_colors() {
        let mut g = Grid::new(3, 1);
        g.put(1, 0, 'Q', Rgb(1, 2, 3));
        let mut v = Vec::new();
        from_grid(&g, &mut v);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0], Cell::default());
        assert_eq!(v[1], Cell { ch: 'Q', fg: [1, 2, 3], bg: [0; 3] });
        from_grid(&Grid::new(0, 0), &mut v);
        assert!(v.is_empty());
    }
}
