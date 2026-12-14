//! Convierte el fotograma VT completo de ttfx en una rejilla de celdas de ancho fijo.
//!
//! Adaptado de `src/vt.rs` de omarchy-screensaver (MIT, 37signals / omacom-io), versión 1.3.1.
//! ttfx escribe cada símbolo en una sola celda: mantener esa regla aquí evita un segundo
//! emulador de terminal con otra política de anchos Unicode. Solo entiende posición (H, f),
//! borrado (J, K) y color SGR de 24 bits (38;2 y 48;2), que es todo lo que emite ttfx.

use crate::cells::Cell;

/// Escribe `vt` sobre `out` (de `cols * rows` celdas). Devuelve si cambió alguna celda.
pub fn raster(vt: &[u8], out: &mut [Cell], cols: i32, rows: i32) -> Result<bool, &'static str> {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let need = (cols as usize).saturating_mul(rows as usize);
    if out.len() < need {
        return Err("búfer de celdas demasiado pequeño");
    }
    Ok(parse(vt, &mut out[..need], cols, rows))
}

fn parse(data: &[u8], out: &mut [Cell], cols: i32, rows: i32) -> bool {
    let (mut x, mut y) = (0i32, 0i32);
    let (mut fg, mut bg) = ([220u8; 3], [0u8; 3]);
    let mut changed = false;
    let mut i = 0usize;
    while i < data.len() {
        let byte = data[i];
        if byte == 0x1b && i + 1 < data.len() && data[i + 1] == b'[' {
            i += 2;
            let mut nums = [0i32; 16];
            let mut count = 0usize;
            let (mut current, mut have) = (0i32, false);
            while i < data.len() {
                let control = data[i];
                i += 1;
                if control.is_ascii_digit() {
                    current = current.saturating_mul(10).saturating_add(i32::from(control - b'0'));
                    have = true;
                } else if control == b';' {
                    if count < nums.len() {
                        nums[count] = if have { current } else { 0 };
                        count += 1;
                    }
                    (current, have) = (0, false);
                } else {
                    if have && count < nums.len() {
                        nums[count] = current;
                        count += 1;
                    }
                    match control {
                        b'm' => {
                            if count == 0 {
                                count = 1;
                            }
                            let mut k = 0;
                            while k < count {
                                match nums[k] {
                                    0 => {
                                        fg = [220; 3];
                                        bg = [0; 3];
                                    }
                                    38 if k + 4 < count && nums[k + 1] == 2 => {
                                        fg = [nums[k + 2] as u8, nums[k + 3] as u8, nums[k + 4] as u8];
                                        k += 4;
                                    }
                                    48 if k + 4 < count && nums[k + 1] == 2 => {
                                        bg = [nums[k + 2] as u8, nums[k + 3] as u8, nums[k + 4] as u8];
                                        k += 4;
                                    }
                                    _ => {}
                                }
                                k += 1;
                            }
                        }
                        b'H' | b'f' => {
                            y = (if count > 0 { nums[0] } else { 1 } - 1).max(0);
                            x = (if count >= 2 { nums[1] } else { 1 } - 1).max(0);
                        }
                        b'J' => {
                            changed |= fill(out, Cell::default());
                            (x, y) = (0, 0);
                        }
                        b'K' if y >= 0 && y < rows => {
                            let start = y as usize * cols as usize;
                            let from = start + (x.max(0) as usize).min(cols as usize);
                            changed |= fill(&mut out[from..start + cols as usize], Cell::default());
                        }
                        _ => {}
                    }
                    break;
                }
            }
            continue;
        }
        match byte {
            b'\n' => {
                y += 1;
                x = 0;
                i += 1;
                continue;
            }
            b'\r' => {
                x = 0;
                i += 1;
                continue;
            }
            0..=0x1f => {
                i += 1;
                continue;
            }
            _ => {}
        }
        let ch = if byte < 0x80 {
            i += 1;
            char::from(byte)
        } else {
            let (cp, len) = utf8_at(data, i);
            i += len;
            char::from_u32(cp).unwrap_or('\u{fffd}')
        };
        if y >= 0 && y < rows && x >= 0 && x < cols {
            let index = y as usize * cols as usize + x as usize;
            let cell = Cell { ch, fg, bg };
            changed |= out[index] != cell;
            out[index] = cell;
        }
        x += 1;
    }
    changed
}

fn fill(cells: &mut [Cell], value: Cell) -> bool {
    let mut changed = false;
    for c in cells {
        changed |= *c != value;
        *c = value;
    }
    changed
}

fn utf8_at(data: &[u8], index: usize) -> (u32, usize) {
    let byte = data[index];
    if byte < 0x80 {
        return (u32::from(byte), 1);
    }
    let (need, mut cp) = if byte & 0xe0 == 0xc0 {
        (1, u32::from(byte & 0x1f))
    } else if byte & 0xf0 == 0xe0 {
        (2, u32::from(byte & 0x0f))
    } else if byte & 0xf8 == 0xf0 {
        (3, u32::from(byte & 0x07))
    } else {
        return (u32::from(byte), 1);
    };
    let mut len = 1;
    for _ in 0..need {
        if index + len >= data.len() || data[index + len] & 0xc0 != 0x80 {
            return (0xfffd, len);
        }
        cp = (cp << 6) | u32::from(data[index + len] & 0x3f);
        len += 1;
    }
    (cp, len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_only_visible_changes() {
        let mut cells = vec![Cell::default(); 4];
        assert!(!raster(b"  \n  ", &mut cells, 2, 2).unwrap());
        assert!(raster(b"A \n  ", &mut cells, 2, 2).unwrap());
        assert!(!raster(b"A \n  ", &mut cells, 2, 2).unwrap());
        assert!(raster(b"  \n  ", &mut cells, 2, 2).unwrap());
        assert!(cells.iter().all(|c| *c == Cell::default()));
    }

    #[test]
    fn positions_colors_and_erases() {
        let mut cells = vec![Cell::default(); 6];
        let vt = "\x1b[2;3H\x1b[38;2;10;20;30;48;2;1;2;3mñ\x1b[0mZ";
        raster(vt.as_bytes(), &mut cells, 3, 2).unwrap();
        assert_eq!(cells[5], Cell { ch: 'ñ', fg: [10, 20, 30], bg: [1, 2, 3] });
        // La segunda fila ya está llena: Z cae fuera y no hace nada.
        assert_eq!(cells.iter().filter(|c| c.ch != ' ').count(), 1);
        // Borrar desde la posición hasta el final de la línea y borrar todo.
        raster(b"\x1b[2;3H\x1b[K", &mut cells, 3, 2).unwrap();
        assert_eq!(cells[5], Cell::default());
        raster(b"AB\x1b[2J", &mut cells, 3, 2).unwrap();
        assert!(cells.iter().all(|c| *c == Cell::default()));
    }

    #[test]
    fn rejects_small_buffers_and_survives_garbage() {
        let mut cells = vec![Cell::default(); 2];
        assert!(raster(b"x", &mut cells, 3, 2).is_err());
        let mut cells = vec![Cell::default(); 4];
        raster(b"\x1b[99999999999999;1H\x1b[38;2;999m\xff\xe2\x82\x1b[", &mut cells, 2, 2).unwrap();
    }
}
