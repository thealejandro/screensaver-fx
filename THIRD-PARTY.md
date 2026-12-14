# Software de terceros

Screensaver FX es MIT (ver `LICENSE`). Este archivo reúne los avisos de lo que se enlaza o se
adapta; `screensaver-fx --licenses` lo imprime. Todas las dependencias son de licencia permisiva
(MIT, Apache-2.0, Zlib, Unlicense, 0BSD o combinaciones), comprobadas con `cargo metadata`.

## ttfx 0.5.1 (animaciones de Omarchy)

- Origen: https://github.com/omacom/ttfx (etiqueta v0.5.1), enlazado como biblioteca en Linux
  con la característica `ttfx` (activa por defecto).
- Licencia: MIT. Es un port a Rust de TerminalTextEffects de Chris Bailey (ChrisBuilds), MIT.

Texto de `LICENSE` de ttfx v0.5.1:

    MIT License

    Copyright (c) 2026 37signals / omacom-io
    Copyright (c) 2023 ChrisBuilds (TerminalTextEffects, from which this is ported)

    Permission is hereby granted, free of charge, to any person obtaining a copy
    of this software and associated documentation files (the "Software"), to deal
    in the Software without restriction, including without limitation the rights
    to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
    copies of the Software, and to permit persons to whom the Software is
    furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in all
    copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
    OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
    SOFTWARE.

Texto de `NOTICE` de ttfx v0.5.1:

    ttfx is a port of TerminalTextEffects (TTE).

        TerminalTextEffects
        https://github.com/ChrisBuilds/terminaltexteffects
        MIT License, Copyright (c) 2023 ChrisBuilds

    Every effect in this program, the animation engine's architecture, and the
    command-line interface are that project's design. This port translates the
    work to Rust and reproduces its rendering exactly — frame for frame, byte for
    byte — but originates none of the art.

    The parity test suite compares against upstream at commit
    7a91dd9ca6ee0c4f4b1484efee0ecac1bb84104e (v0.15.0). That source is not
    vendored here; tools/parity/fetch_reference.sh clones it on demand.

    If you enjoy these effects, the credit belongs upstream.

## omarchy-screensaver 1.3.1

- Origen: https://github.com/omacom/omarchy-screensaver (etiqueta v1.3.1).
- Licencia: MIT, 37signals / omacom-io.
- Uso: `linux/src/glyph.rs` y `linux/src/vt.rs` están adaptados de su `raster.rs` y `vt.rs`, y la
  capa de wlr-layer-shell de `linux/src/wayland.rs` sigue el esquema de su `wayland.rs`.

Texto de `LICENSE` de omarchy-screensaver v1.3.1:

    MIT License

    Copyright (c) 2026 Tobias Lütke

    Permission is hereby granted, free of charge, to any person obtaining a copy
    of this software and associated documentation files (the "Software"), to deal
    in the Software without restriction, including without limitation the rights
    to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
    copies of the Software, and to permit persons to whom the Software is
    furnished to do so, subject to the following conditions:

    The above copyright notice and this permission notice shall be included in all
    copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
    AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
    OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
    SOFTWARE.

## Bibliotecas de Rust

Versiones de Cargo.lock; licencias según `cargo metadata`.

| Biblioteca | Licencia | Uso |
|---|---|---|
| fontdue 0.9 | MIT o Apache-2.0 o Zlib | rasterizado de la letra del overlay (Linux) |
| wayland-client 0.31, wayland-protocols-wlr 0.3 (y wayland-backend, wayland-scanner, wayland-sys, wayland-protocols), de wayland-rs | MIT | protocolo Wayland y wlr-layer-shell (Linux) |
| font8x8 0.3 | MIT | letra de mapa de bits 8x8 del núcleo |
| clap 4 (con clap_builder, clap_derive, clap_lex) | MIT o Apache-2.0 | argumentos de ttfx (Linux) |
| el resto de dependencias transitivas de ttfx, fontdue y wayland-rs (rustix, memchr, hashbrown, miniz_oxide, unicode-ident, etc.) | MIT, Apache-2.0, Zlib, Unlicense, 0BSD o combinaciones | ver `cargo tree` |

Los textos completos de MIT, Apache-2.0 y Zlib de cada una van en su paquete publicado en
crates.io, que `cargo vendor` conserva.
