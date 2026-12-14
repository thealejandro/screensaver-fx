//! Órdenes de Linux que no son la terminal clásica: `--wayland`, `--headless`, `--probe`,
//! `--list-omarchy`, `--set`/`--get`, `--licenses`. `handle` devuelve el código de salida si
//! atendió la orden, o `None` para que siga el flujo de siempre (la terminal).

use crate::{headless, load_config, seed, settings, tte, wayland, Args};
use ssfx_core::color::Rgb;
use ssfx_core::fx::fx_index;
use ssfx_core::{Config, ThemeSel};
use std::path::PathBuf;

const LICENSES: &str = "\
Screensaver FX es MIT. En Linux enlaza, entre otros:

ttfx (https://github.com/omacom/ttfx), MIT, 37signals / omacom-io; a su vez deriva de
  Terminal Text Effects de Chris Bailey (ChrisBuilds), MIT. Son las animaciones de Omarchy.
omarchy-screensaver (https://github.com/omacom/omarchy-screensaver), MIT, 37signals / omacom-io:
  linux/src/glyph.rs y linux/src/vt.rs están adaptados de su raster.rs y vt.rs, y la capa
  de wlr-layer-shell sigue el esquema de su wayland.rs.
fontdue (MIT o Apache-2.0), wayland-client y wayland-protocols (MIT), font8x8 (MIT), clap (MIT o Apache-2.0).
";

fn fail(msg: &str) -> ! {
    eprintln!("screensaver-fx: {msg}");
    std::process::exit(2)
}

fn ini_path() -> PathBuf {
    crate::env("SCREENSAVER_FX_CONFIG").map(PathBuf::from).unwrap_or_else(|| crate::config_home().join("screensaver-fx/config.ini"))
}

fn ini_text() -> String {
    std::fs::read_to_string(ini_path()).unwrap_or_default()
}

/// Ruta del `colors.toml` del tema activo de Omarchy.
fn theme_path() -> PathBuf {
    crate::env("SCREENSAVER_FX_THEME").map(PathBuf::from).unwrap_or_else(|| crate::home().join(".local/state/omarchy/current/theme/colors.toml"))
}

/// Mira el tema al empezar cada ciclo y devuelve su paleta solo si el archivo cambió.
fn palette_loader() -> Box<dyn FnMut() -> Option<Vec<Rgb>>> {
    let path = theme_path();
    let stamp = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut last = stamp(&path);
    Box::new(move || {
        let now = stamp(&path);
        if now == last {
            return None;
        }
        last = now;
        std::fs::read_to_string(&path).ok().as_deref().and_then(crate::omarchy_palette)
    })
}

/// Qué se va a mostrar: % propio, efectos de Omarchy permitidos y uno fijo si lo piden.
struct Plan {
    cfg: Config,
    own: u32,
    names: Vec<String>,
    tint: u32,
    fixed: Option<String>,
}

fn plan(args: &Args) -> Plan {
    let mut cfg = load_config(seed());
    let st = settings::Settings::parse(&ini_text());
    let all = tte::names();
    let mut names = st.allowed(&all);
    let mut own = if all.is_empty() { 100 } else { st.own };
    let mut fixed = None;
    if let Some(id) = args.effect.as_deref().and_then(|e| e.strip_prefix("omarchy:")) {
        if !all.iter().any(|n| n == id) {
            fail(&format!("efecto de Omarchy desconocido: {id}. Mira --list-omarchy"));
        }
        fixed = Some(id.to_owned());
        own = 0;
    } else if let Some(name) = &args.effect {
        cfg.effects = vec![fx_index(name).unwrap_or_else(|| fail(&format!("efecto desconocido: {name}")))];
        own = 100;
    }
    match args.source.as_deref() {
        None | Some("mix") => {}
        Some("own") => own = 100,
        Some("omarchy") => {
            own = 0;
            if names.is_empty() {
                names = all.clone();
            }
        }
        Some(other) => fail(&format!("--source: «{other}» no es own, omarchy ni mix")),
    }
    if own == 0 && fixed.is_none() && names.is_empty() {
        fail("no hay efectos de Omarchy disponibles (compilado sin ttfx o omarchy=none)");
    }
    Plan { cfg, own, names, tint: st.tint, fixed }
}

pub fn handle(args: &Args) -> Option<i32> {
    match args.command.as_deref() {
        Some("licenses") => {
            print!("{LICENSES}");
            Some(0)
        }
        Some("list-omarchy") => {
            tte::names().iter().for_each(|n| println!("{n}"));
            Some(0)
        }
        Some("probe") => Some(wayland::probe()),
        Some("set") => {
            let Some((k, v)) = args.words.first().and_then(|w| w.split_once('=')) else { fail("--set necesita clave=valor") };
            let (k, v) = (k.trim(), v.trim());
            if let Err(e) = settings::validate(k, v) {
                fail(&e);
            }
            let path = ini_path();
            let out = settings::set_key(&ini_text(), k, v);
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Err(e) = std::fs::write(&path, out) {
                fail(&format!("no se pudo guardar {}: {e}", path.display()));
            }
            println!("{k}={v}");
            Some(0)
        }
        Some("get") => {
            let Some(k) = args.words.first() else { fail("--get necesita una clave") };
            match settings::get_key(&ini_text(), k) {
                Some(v) => {
                    println!("{v}");
                    Some(0)
                }
                None => Some(1),
            }
        }
        None if args.headless => {
            let p = plan(args);
            let cols = args.cols.unwrap_or(137) as i32;
            let rows = args.rows.unwrap_or(33) as i32;
            let frames = args.frames.unwrap_or(600);
            let r = headless::run(p.cfg, p.own, p.names, p.tint, p.fixed.as_deref(), cols, rows, frames);
            println!("frames={} cells={} non_space={} effect={} source={}", r.frames, r.cells, r.non_space, r.effect, r.source);
            if args.dump {
                print!("{}", r.dump);
            }
            Some(0)
        }
        None if args.wayland => {
            let p = plan(args);
            let loader = (p.cfg.theme == ThemeSel::Auto).then(palette_loader);
            let opts = wayland::Options {
                cfg: p.cfg,
                own: p.own,
                names: p.names,
                tint: p.tint,
                fixed: p.fixed,
                namespace: args.namespace.clone().unwrap_or_else(|| "org.omarchy.screensaver".into()),
                loader,
            };
            Some(match wayland::run(opts) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("screensaver-fx: {e}");
                    1
                }
            })
        }
        _ => None,
    }
}
