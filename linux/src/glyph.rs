//! Rasterizador de celdas a píxeles ARGB (wl_shm Argb8888, premultiplicado).
//!
//! Adaptado de `src/raster.rs` de omarchy-screensaver (MIT, 37signals / omacom-io), versión 1.3.1:
//! fontdue con JetBrains Mono Nerd Font a 24 px y los bloques `▀▄█░▒▓` dibujados como fracciones
//! exactas de la celda. Sin fuente instalada usa las máscaras 8x16 del núcleo (`Rasterizer::builtin`).

use crate::cells::Cell;
use fontdue::{Font, FontSettings, Metrics};
use std::{collections::HashMap, env, fs, path::PathBuf, process::Command};

const FONT_PX: f32 = 24.0;
/// Celda de las máscaras del núcleo.
const BUILTIN_CELL: (i32, i32) = (ssfx_core::raster::CW as i32, ssfx_core::raster::CH as i32);

struct Glyph {
    metrics: Metrics,
    coverage: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Damage {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub struct Rasterizer {
    font: Option<Font>,
    glyphs: HashMap<(char, i32), Glyph>,
    cell_width: i32,
    cell_height: i32,
    ascent: i32,
}

impl Rasterizer {
    /// Carga la fuente monoespaciada del sistema; `None` si no hay ninguna legible.
    pub fn load() -> Option<Self> {
        let path = resolve_monospace_font()?;
        let font = Font::from_bytes(fs::read(path).ok()?, FontSettings { scale: FONT_PX, load_substitutions: false, ..FontSettings::default() }).ok()?;
        let line = font.horizontal_line_metrics(FONT_PX)?;
        Some(Self {
            cell_width: font.metrics('M', FONT_PX).advance_width.round().max(1.0) as i32,
            cell_height: line.new_line_size.ceil().max(1.0) as i32,
            ascent: line.ascent.ceil() as i32,
            font: Some(font),
            glyphs: HashMap::new(),
        })
    }

    /// Sin fuente: las máscaras 8x16 del núcleo (sin símbolos que no tengan máscara).
    pub fn builtin() -> Self {
        Self { font: None, glyphs: HashMap::new(), cell_width: BUILTIN_CELL.0, cell_height: BUILTIN_CELL.1, ascent: 0 }
    }

    /// Tamaño en píxeles de una celda con escala 1.
    #[allow(dead_code)] // lo usa el ejemplo shot
    pub fn cell_size(&self) -> (i32, i32) {
        (self.cell_width, self.cell_height)
    }

    pub fn has_font(&self) -> bool {
        self.font.is_some()
    }

    /// Columnas y filas que caben en `width` x `height` píxeles con la escala dada.
    pub fn grid_size(&self, width: i32, height: i32, scale: i32) -> (i32, i32) {
        let scale = scale.max(1);
        ((width / (self.cell_width * scale)).max(1), (height / (self.cell_height * scale)).max(1))
    }

    fn origin(&self, width: i32, height: i32, cols: i32, rows: i32, scale: i32) -> (i32, i32) {
        ((width - cols * self.cell_width * scale) / 2, (height - rows * self.cell_height * scale) / 2)
    }

    /// Pinta la rejilla entera, centrada, sobre fondo negro opaco.
    #[allow(clippy::too_many_arguments)]
    pub fn render(&mut self, pixels: &mut [u8], width: i32, height: i32, cells: &[Cell], cols: i32, rows: i32, scale: i32) -> Result<(), &'static str> {
        validate(pixels, width, height, cells, cols, rows)?;
        fill_rect(pixels, width, height, 0, 0, width, height, [0; 3]);
        self.draw_region(pixels, width, height, cells, cols, rows, scale, (0, cols), (0, rows));
        Ok(())
    }

    /// Rectángulo de píxeles que cubren las celdas que difieren de `previous` (mismo tamaño de rejilla).
    #[allow(clippy::too_many_arguments)]
    pub fn damage(&self, width: i32, height: i32, cells: &[Cell], previous: &[Cell], cols: i32, rows: i32, scale: i32) -> Option<Damage> {
        let (cols_u, rows_u) = (cols.max(0) as usize, rows.max(0) as usize);
        if cells.len() < cols_u * rows_u || previous.len() < cols_u * rows_u {
            return None;
        }
        let (mut min_col, mut min_row, mut max_col, mut max_row) = (cols, rows, -1, -1);
        for row in 0..rows {
            for col in 0..cols {
                let i = row as usize * cols_u + col as usize;
                if cells[i] != previous[i] {
                    (min_col, max_col) = (min_col.min(col), max_col.max(col));
                    (min_row, max_row) = (min_row.min(row), max_row.max(row));
                }
            }
        }
        if max_col < 0 {
            return None;
        }
        let scale = scale.max(1);
        let (cw, ch) = (self.cell_width * scale, self.cell_height * scale);
        let (ox, oy) = self.origin(width, height, cols, rows, scale);
        let x0 = (ox + min_col * cw).clamp(0, width);
        let y0 = (oy + min_row * ch).clamp(0, height);
        let x1 = (ox + (max_col + 1) * cw).clamp(0, width);
        let y1 = (oy + (max_row + 1) * ch).clamp(0, height);
        (x1 > x0 && y1 > y0).then_some(Damage { x: x0, y: y0, width: x1 - x0, height: y1 - y0 })
    }

    /// Repinta solo las celdas que difieren de `previous`, que debe ser lo que ya hay en `pixels`.
    /// Devuelve el rectángulo tocado, o `None` si no cambió nada. Cada glifo se recorta a su celda,
    /// así que el resultado es idéntico a `render`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_delta(&mut self, pixels: &mut [u8], width: i32, height: i32, cells: &[Cell], previous: &[Cell], cols: i32, rows: i32, scale: i32) -> Result<Option<Damage>, &'static str> {
        validate(pixels, width, height, cells, cols, rows)?;
        let count = cols.max(0) as usize * rows.max(0) as usize;
        if previous.len() < count {
            return Err("el búfer anterior es menor que el fotograma");
        }
        let (mut min_col, mut min_row, mut max_col, mut max_row) = (cols, rows, -1, -1);
        for row in 0..rows {
            for col in 0..cols {
                let i = row as usize * cols as usize + col as usize;
                if cells[i] != previous[i] {
                    (min_col, max_col) = (min_col.min(col), max_col.max(col));
                    (min_row, max_row) = (min_row.min(row), max_row.max(row));
                }
            }
        }
        let Some(d) = self.damage(width, height, cells, previous, cols, rows, scale) else {
            return Ok(None);
        };
        fill_rect(pixels, width, height, d.x, d.y, d.width, d.height, [0; 3]);
        self.draw_region(pixels, width, height, cells, cols, rows, scale, (min_col, max_col + 1), (min_row, max_row + 1));
        Ok(Some(d))
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_region(&mut self, pixels: &mut [u8], width: i32, height: i32, cells: &[Cell], cols: i32, rows: i32, scale: i32, (c0, c1): (i32, i32), (r0, r1): (i32, i32)) {
        let scale = scale.max(1);
        let (cw, ch) = (self.cell_width * scale, self.cell_height * scale);
        let (ox, oy) = self.origin(width, height, cols, rows, scale);
        for row in r0..r1 {
            for col in c0..c1 {
                let cell = cells[row as usize * cols as usize + col as usize];
                let (x, y) = (ox + col * cw, oy + row * ch);
                if cell.bg != [0; 3] {
                    fill_rect(pixels, width, height, x, y, cw, ch, cell.bg);
                }
                if cell.ch == ' ' || cell.ch == '\0' {
                    continue;
                }
                let Some(font) = &self.font else {
                    draw_mask(pixels, width, height, x, y, scale, &ssfx_core::raster::mask_for(cell.ch), cell.fg);
                    continue;
                };
                if let Some(block) = block_element(cell.ch) {
                    draw_block(pixels, width, height, x, y, cw, ch, block, cell.fg, cell.bg);
                    continue;
                }
                let glyph = self.glyphs.entry((cell.ch, scale)).or_insert_with(|| {
                    let (metrics, coverage) = font.rasterize(cell.ch, FONT_PX * scale as f32);
                    Glyph { metrics, coverage }
                });
                let gx = x + glyph.metrics.xmin;
                let gy = y + self.ascent * scale - glyph.metrics.ymin - glyph.metrics.height as i32;
                draw_glyph(pixels, width, height, (gx, gy), (x, y, cw, ch), glyph, cell.fg, cell.bg);
            }
        }
    }
}

fn resolve_monospace_font() -> Option<PathBuf> {
    let mut candidates = vec![PathBuf::from("/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Regular.ttf")];
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        candidates.push(home.join(".local/share/fonts/JetBrainsMonoNerdFont-Regular.ttf"));
        candidates.push(home.join(".fonts/JetBrainsMonoNerdFont-Regular.ttf"));
    }
    if let Some(path) = candidates.into_iter().find(|p| p.is_file()) {
        return Some(path);
    }
    let out = Command::new("fc-match").args(["-f", "%{file}\n", "JetBrainsMono Nerd Font,JetBrains Mono,monospace:style=Regular"]).output().ok()?;
    let path = PathBuf::from(String::from_utf8(out.stdout).ok()?.lines().next().unwrap_or_default());
    (out.status.success() && path.is_file()).then_some(path)
}

fn validate(pixels: &[u8], width: i32, height: i32, cells: &[Cell], cols: i32, rows: i32) -> Result<(), &'static str> {
    let pixel_count = width.max(0) as usize * height.max(0) as usize * 4;
    let cell_count = cols.max(0) as usize * rows.max(0) as usize;
    if pixels.len() < pixel_count || cells.len() < cell_count {
        return Err("el destino es menor que el fotograma");
    }
    Ok(())
}

/// Un bloque de `▀▄█░▒▓…`, dibujado como fracciones exactas de la celda: los glifos de la fuente
/// se quedan cortos y dejan una costura entre filas.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Block {
    /// Rectángulos (izquierda, arriba, derecha, abajo) en octavos de celda.
    Rects(&'static [[i32; 4]]),
    /// Toda la celda, con tantos cuartos de frente sobre el fondo.
    Shade(u16),
}

fn block_element(ch: char) -> Option<Block> {
    const UL: [i32; 4] = [0, 0, 4, 4];
    const UR: [i32; 4] = [4, 0, 8, 4];
    const LL: [i32; 4] = [0, 4, 4, 8];
    const LR: [i32; 4] = [4, 4, 8, 8];
    let rects: &'static [[i32; 4]] = match ch {
        '▀' => &[[0, 0, 8, 4]],
        '▁' => &[[0, 7, 8, 8]],
        '▂' => &[[0, 6, 8, 8]],
        '▃' => &[[0, 5, 8, 8]],
        '▄' => &[[0, 4, 8, 8]],
        '▅' => &[[0, 3, 8, 8]],
        '▆' => &[[0, 2, 8, 8]],
        '▇' => &[[0, 1, 8, 8]],
        '█' => &[[0, 0, 8, 8]],
        '▉' => &[[0, 0, 7, 8]],
        '▊' => &[[0, 0, 6, 8]],
        '▋' => &[[0, 0, 5, 8]],
        '▌' => &[[0, 0, 4, 8]],
        '▍' => &[[0, 0, 3, 8]],
        '▎' => &[[0, 0, 2, 8]],
        '▏' => &[[0, 0, 1, 8]],
        '▐' => &[[4, 0, 8, 8]],
        '░' => return Some(Block::Shade(1)),
        '▒' => return Some(Block::Shade(2)),
        '▓' => return Some(Block::Shade(3)),
        '▔' => &[[0, 0, 8, 1]],
        '▕' => &[[7, 0, 8, 8]],
        '▖' => &[LL],
        '▗' => &[LR],
        '▘' => &[UL],
        '▙' => &[UL, LL, LR],
        '▚' => &[UL, LR],
        '▛' => &[UL, UR, LL],
        '▜' => &[UL, UR, LR],
        '▝' => &[UR],
        '▞' => &[UR, LL],
        '▟' => &[UR, LL, LR],
        _ => return None,
    };
    Some(Block::Rects(rects))
}

#[allow(clippy::too_many_arguments)]
fn draw_block(pixels: &mut [u8], width: i32, height: i32, x: i32, y: i32, cw: i32, ch: i32, block: Block, fg: [u8; 3], bg: [u8; 3]) {
    match block {
        Block::Rects(rects) => {
            for [l, t, r, b] in rects {
                // Los bordes caen en los mismos píxeles en celdas vecinas: sin costuras.
                let (x0, y0, x1, y1) = (x + cw * l / 8, y + ch * t / 8, x + cw * r / 8, y + ch * b / 8);
                fill_rect(pixels, width, height, x0, y0, x1 - x0, y1 - y0, fg);
            }
        }
        Block::Shade(q) => {
            let mix = |f: u8, b: u8| ((u16::from(f) * q + u16::from(b) * (4 - q)) / 4) as u8;
            fill_rect(pixels, width, height, x, y, cw, ch, [mix(fg[0], bg[0]), mix(fg[1], bg[1]), mix(fg[2], bg[2])]);
        }
    }
}

/// Máscara 8x16 del núcleo ampliada `scale` veces (bit i = columna i).
#[allow(clippy::too_many_arguments)]
fn draw_mask(pixels: &mut [u8], width: i32, height: i32, x: i32, y: i32, scale: i32, mask: &[u8; 16], fg: [u8; 3]) {
    for (r, bits) in mask.iter().enumerate() {
        for c in 0..8 {
            if bits >> c & 1 == 1 {
                fill_rect(pixels, width, height, x + c * scale, y + r as i32 * scale, scale, scale, fg);
            }
        }
    }
}

/// Rellena un rectángulo (recortado) con un color opaco: en Argb8888 con alfa 255 el
/// premultiplicado es el propio color. El píxel en memoria es B, G, R, A.
#[allow(clippy::too_many_arguments)]
fn fill_rect(pixels: &mut [u8], width: i32, height: i32, x: i32, y: i32, w: i32, h: i32, rgb: [u8; 3]) {
    let (x0, y0) = (x.clamp(0, width), y.clamp(0, height));
    let (x1, y1) = (x.saturating_add(w).clamp(0, width), y.saturating_add(h).clamp(0, height));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let px = [rgb[2], rgb[1], rgb[0], 255];
    for row in y0..y1 {
        let start = (row as usize * width as usize + x0 as usize) * 4;
        let end = (row as usize * width as usize + x1 as usize) * 4;
        for p in pixels[start..end].as_chunks_mut::<4>().0 {
            p.copy_from_slice(&px);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glyph(pixels: &mut [u8], width: i32, height: i32, (gx, gy): (i32, i32), (cx, cy, cw, ch): (i32, i32, i32, i32), glyph: &Glyph, fg: [u8; 3], bg: [u8; 3]) {
    for j in 0..glyph.metrics.height as i32 {
        let ty = gy + j;
        if !(0..height).contains(&ty) || !(cy..cy + ch).contains(&ty) {
            continue;
        }
        for i in 0..glyph.metrics.width as i32 {
            let tx = gx + i;
            if !(0..width).contains(&tx) || !(cx..cx + cw).contains(&tx) {
                continue;
            }
            let cov = glyph.coverage[j as usize * glyph.metrics.width + i as usize];
            if cov == 0 {
                continue;
            }
            let mix = |f: u8, b: u8| ((u16::from(f) * u16::from(cov) + u16::from(b) * u16::from(255 - cov)) / 255) as u8;
            let o = (ty as usize * width as usize + tx as usize) * 4;
            pixels[o..o + 4].copy_from_slice(&[mix(fg[2], bg[2]), mix(fg[1], bg[1]), mix(fg[0], bg[0]), 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(ch: char, fg: [u8; 3]) -> Cell {
        Cell { ch, fg, bg: [0; 3] }
    }

    fn rasterizers() -> Vec<Rasterizer> {
        let mut v = vec![Rasterizer::builtin()];
        v.extend(Rasterizer::load());
        v
    }

    #[test]
    fn stacked_full_blocks_leave_no_seam() {
        for mut r in rasterizers() {
            let fg = [200, 100, 50];
            let (w, h) = (r.cell_width, r.cell_height * 2);
            let mut px = vec![0u8; (w * h * 4) as usize];
            r.render(&mut px, w, h, &[cell('█', fg), cell('█', fg)], 1, 2, 1).unwrap();
            assert!(px.as_chunks::<4>().0.iter().all(|p| *p == [fg[2], fg[1], fg[0], 255]), "font={}", r.has_font());
        }
    }

    #[test]
    fn a_lower_half_meets_the_upper_half_below_it() {
        let mut r = Rasterizer::builtin();
        let fg = [200, 100, 50];
        let (w, ch) = (r.cell_width, r.cell_height);
        let mut px = vec![0u8; (w * ch * 2 * 4) as usize];
        r.render(&mut px, w, ch * 2, &[cell('▄', fg), cell('▀', fg)], 1, 2, 1).unwrap();
        for (i, p) in px.as_chunks::<4>().0.iter().enumerate() {
            let row = i as i32 / w;
            let lit = (ch / 2..ch + ch / 2).contains(&row);
            assert_eq!(*p, if lit { [fg[2], fg[1], fg[0], 255] } else { [0, 0, 0, 255] }, "fila {row}");
        }
    }

    #[test]
    fn render_delta_equals_a_full_render() {
        for mut r in rasterizers() {
            let (cols, rows, scale) = (9, 5, 2);
            let (w, h) = (cols * r.cell_width * scale + 11, rows * r.cell_height * scale + 7);
            let size = (w * h * 4) as usize;
            let mut a: Vec<Cell> = (0..cols * rows).map(|i| cell(['a', '▄', ' ', '█', '▒', 'Ñ'][i as usize % 6], [(i as u8).wrapping_mul(9), 200, 40])).collect();
            let (mut inc, mut full) = (vec![0u8; size], vec![0u8; size]);
            r.render(&mut inc, w, h, &a, cols, rows, scale).unwrap();
            let before = a.clone();
            a[7] = cell('Z', [1, 2, 3]);
            a[30] = Cell { ch: '▀', fg: [9, 9, 9], bg: [5, 6, 7] };
            let d = r.render_delta(&mut inc, w, h, &a, &before, cols, rows, scale).unwrap().expect("hay cambios");
            r.render(&mut full, w, h, &a, cols, rows, scale).unwrap();
            assert!(inc == full, "font={}", r.has_font());
            assert!(d.width > 0 && d.height > 0 && d.x + d.width <= w && d.y + d.height <= h);
            assert_eq!(r.render_delta(&mut inc, w, h, &a, &a, cols, rows, scale).unwrap(), None);
        }
    }

    #[test]
    fn bad_sizes_never_panic() {
        let mut r = Rasterizer::builtin();
        let mut px = vec![0u8; 16];
        assert!(r.render(&mut px, 100, 100, &[], 3, 3, 1).is_err());
        assert!(r.render(&mut px, 0, 0, &[], 0, 0, 1).is_ok());
        assert_eq!(r.grid_size(0, 0, 0), (1, 1));
    }
}
