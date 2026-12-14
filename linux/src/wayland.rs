//! Overlay Wayland: una superficie wlr-layer-shell opaca por salida, con wayland-client puro
//! (sin smithay-client-toolkit ni xkbcommon: el binario sigue siendo musl estático).
//!
//! Estructura de sesión adaptada de `src/wayland.rs` de omarchy-screensaver (MIT, 37signals /
//! omacom-io), versión 1.3.1: capa Overlay con las cuatro anclas, zona exclusiva -1, teclado
//! exclusivo, región opaca y primer commit ya pintado; se sale con una tecla, un botón, la
//! rueda, un toque o el puntero movido respecto a donde entró (perder el foco no cuenta).

use crate::cells::Cell;
use crate::director::Director;
use crate::glyph::{Damage, Rasterizer};
use crate::shm::Shm;
use crate::sys;
use ssfx_core::desk::CellScreen;
use ssfx_core::Config;
use std::os::fd::AsRawFd;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface, wl_touch,
    },
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

/// Espera máxima entre vueltas del bucle: acota lo que tarda en notar una señal.
const POLL_MS: i32 = 8;
/// Si en este tiempo no llega ninguna superficie configurada, se rinde.
const CONFIGURE_TIMEOUT: Duration = Duration::from_secs(5);

/// 0 si hay wl_compositor, wl_shm y zwlr_layer_shell_v1; 3 si falta alguno; 4 sin conexión.
pub fn probe() -> i32 {
    struct P;
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for P {
        fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
    }
    let Ok(conn) = Connection::connect_to_env() else { return 4 };
    let Ok((globals, _queue)) = registry_queue_init::<P>(&conn) else { return 4 };
    let has = |n: &str| globals.contents().with_list(|l| l.iter().any(|g| g.interface == n));
    let (c, s, l) = (has(wl_compositor::WlCompositor::interface().name), has(wl_shm::WlShm::interface().name), has(ZwlrLayerShellV1::interface().name));
    println!("probe: wl_compositor={c} wl_shm={s} zwlr_layer_shell_v1={l}");
    if c && s && l {
        0
    } else {
        3
    }
}

pub struct Options {
    pub cfg: Config,
    pub own: u32,
    pub names: Vec<String>,
    pub tint: u32,
    pub fixed: Option<String>,
    pub namespace: String,
    pub loader: Option<Box<dyn FnMut() -> Option<Vec<ssfx_core::color::Rgb>>>>,
}

struct Buf {
    shm: Shm,
    buffer: wl_buffer::WlBuffer,
    released: Arc<AtomicBool>,
    size: (i32, i32),
    cells: Vec<Cell>,
    grid: (i32, i32),
}

struct Surf {
    surface: wl_surface::WlSurface,
    layer: ZwlrLayerSurfaceV1,
    /// Tamaño lógico que dio el compositor al configurar.
    size: Option<(i32, i32)>,
    scale: i32,
    frame_ready: bool,
    bufs: Vec<Buf>,
    /// Qué hay en pantalla (celdas y rejilla) tras el último commit.
    shown: Option<(Vec<Cell>, (i32, i32))>,
    opaque: (i32, i32),
}

struct Out {
    id: u32,
    global: u32,
    wl: wl_output::WlOutput,
    x: i32,
    y: i32,
    scale: i32,
    done: bool,
    surf: Option<Surf>,
}

struct App {
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    layer_shell: ZwlrLayerShellV1,
    /// Se guarda para que el asiento siga vivo mientras dure la sesión.
    #[allow(dead_code)]
    seat: Option<wl_seat::WlSeat>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    touch: Option<wl_touch::WlTouch>,
    last_pointer: Option<(f64, f64)>,
    outs: Vec<Out>,
    next_id: u32,
    namespace: String,
    rast: Rasterizer,
    director: Option<Director>,
    /// Salidas con las que se construyó el director, para notar cambios.
    layout: Vec<(u32, CellScreen, i32)>,
    dismiss: bool,
    failure: Option<String>,
    conn: Connection,
}

impl App {
    fn out_mut(&mut self, id: u32) -> Option<&mut Out> {
        self.outs.iter_mut().find(|o| o.id == id)
    }

    fn add_output(&mut self, registry: &wl_registry::WlRegistry, name: u32, version: u32, qh: &QueueHandle<App>) {
        let id = self.next_id;
        self.next_id += 1;
        let wl = registry.bind::<wl_output::WlOutput, u32, App>(name, version.min(4), qh, id);
        self.outs.push(Out { id, global: name, wl, x: 0, y: 0, scale: 1, done: false, surf: None });
    }

    /// Crea la capa de las salidas que ya mandaron `done` y aún no la tienen.
    fn create_surfaces(&mut self, qh: &QueueHandle<App>) {
        for o in self.outs.iter_mut().filter(|o| o.done && o.surf.is_none()) {
            let surface = self.compositor.create_surface(qh, o.id);
            let layer = self.layer_shell.get_layer_surface(&surface, Some(&o.wl), Layer::Overlay, self.namespace.clone(), qh, o.id);
            layer.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
            layer.set_size(0, 0);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            if o.scale > 1 && surface.version() >= 3 {
                surface.set_buffer_scale(o.scale);
            }
            surface.commit();
            o.surf = Some(Surf { surface, layer, size: None, scale: o.scale, frame_ready: true, bufs: Vec::new(), shown: None, opaque: (0, 0) });
        }
    }

    /// Salidas configuradas, la principal (en 0,0, o la primera) delante, con su escritorio en celdas.
    fn current_layout(&self) -> Vec<(u32, CellScreen, i32)> {
        let mut v: Vec<(u32, CellScreen, i32)> = self
            .outs
            .iter()
            .filter_map(|o| {
                let s = o.surf.as_ref()?;
                let (w, h) = s.size?;
                let (cols, rows) = self.rast.grid_size(w * o.scale, h * o.scale, o.scale);
                Some((o.id, CellScreen { x: f64::from(o.x), y: f64::from(o.y), w: f64::from(w), h: f64::from(h), cols, rows }, o.scale))
            })
            .collect();
        v.sort_by_key(|(id, s, _)| (!(s.x == 0.0 && s.y == 0.0), *id));
        v
    }

    /// Mantiene el director al día con las salidas y busca nuevas capas que crear.
    fn sync(&mut self, qh: &QueueHandle<App>) {
        self.create_surfaces(qh);
        let layout = self.current_layout();
        if layout.is_empty() || layout == self.layout {
            return;
        }
        let screens: Vec<CellScreen> = layout.iter().map(|l| l.1).collect();
        if let Some(d) = &mut self.director {
            d.resize(&screens);
        }
        for o in &mut self.outs {
            if let Some(s) = &mut o.surf {
                if s.scale != o.scale {
                    s.scale = o.scale;
                    if s.surface.version() >= 3 {
                        s.surface.set_buffer_scale(o.scale);
                    }
                }
                // Con otro tamaño o escala los búferes viejos no sirven.
                let changed = layout.iter().find(|l| l.0 == o.id).is_some_and(|l| self.layout.iter().find(|p| p.0 == o.id).map(|p| (p.1.w, p.1.h, p.2)) != Some((l.1.w, l.1.h, l.2)));
                if changed {
                    for b in s.bufs.drain(..) {
                        b.buffer.destroy();
                    }
                    s.shown = None;
                }
            }
        }
        self.layout = layout;
    }

    fn present(&mut self, qh: &QueueHandle<App>) -> Result<(), String> {
        let Some(director) = &mut self.director else { return Ok(()) };
        for (index, (id, _, _)) in self.layout.iter().enumerate() {
            let Some(o) = self.outs.iter_mut().find(|o| o.id == *id) else { continue };
            let scale = o.scale;
            let Some(s) = &mut o.surf else { continue };
            let Some((lw, lh)) = s.size else { continue };
            if !s.frame_ready {
                continue;
            }
            let (width, height) = (lw * scale, lh * scale);
            let frame = director.frame(index);
            let (cells, cols, rows) = (frame.cells, frame.cols, frame.rows);
            if cells.len() < (cols.max(0) as usize * rows.max(0) as usize) {
                continue;
            }
            let same_grid = s.shown.as_ref().filter(|(_, g)| *g == (cols, rows));
            let screen_damage = match same_grid {
                Some((shown, _)) => match self.rast.damage(width, height, cells, shown, cols, rows, scale) {
                    Some(d) => Some(d),
                    // Nada cambió respecto a lo que se ve.
                    None => continue,
                },
                None => Some(Damage { x: 0, y: 0, width, height }),
            };
            let Some(screen_damage) = screen_damage else { continue };
            // Un búfer libre del tamaño actual, o uno nuevo (como mucho dos por salida).
            let free = s.bufs.iter().position(|b| b.size == (width, height) && b.released.load(Ordering::Acquire));
            let bi = match free {
                Some(i) => i,
                None if s.bufs.len() < 2 => {
                    s.bufs.push(new_buf(&self.shm, width, height, qh)?);
                    s.bufs.len() - 1
                }
                None => continue,
            };
            let b = &mut s.bufs[bi];
            let stride = width as usize * 4;
            let bytes = &mut b.shm.bytes()[..stride * height as usize];
            if b.grid == (cols, rows) && b.cells.len() == cells.len() {
                self.rast.render_delta(bytes, width, height, cells, &b.cells, cols, rows, scale)?;
            } else {
                self.rast.render(bytes, width, height, cells, cols, rows, scale)?;
            }
            b.cells.clear();
            b.cells.extend_from_slice(cells);
            b.grid = (cols, rows);
            b.released.store(false, Ordering::Release);
            if s.opaque != (lw, lh) {
                let region = self.compositor.create_region(qh, ());
                region.add(0, 0, lw, lh);
                s.surface.set_opaque_region(Some(&region));
                region.destroy();
                s.opaque = (lw, lh);
            }
            s.surface.attach(Some(&b.buffer), 0, 0);
            s.surface.damage_buffer(screen_damage.x, screen_damage.y, screen_damage.width, screen_damage.height);
            s.surface.frame(qh, o.id);
            s.surface.commit();
            s.frame_ready = false;
            s.shown = Some((b.cells.clone(), (cols, rows)));
        }
        Ok(())
    }

    fn destroy(&mut self) {
        for o in &mut self.outs {
            if let Some(s) = o.surf.take() {
                for b in s.bufs {
                    b.buffer.destroy();
                }
                s.layer.destroy();
                s.surface.destroy();
            }
        }
        let _ = self.conn.flush();
    }
}

fn new_buf(shm: &wl_shm::WlShm, width: i32, height: i32, qh: &QueueHandle<App>) -> Result<Buf, String> {
    let stride = width.checked_mul(4).ok_or("superficie demasiado grande")?;
    let len = stride.checked_mul(height).ok_or("superficie demasiado grande")?;
    let mem = Shm::new(len as usize).map_err(|e| format!("memoria compartida: {e}"))?;
    let pool = shm.create_pool(mem.fd(), len, qh, ());
    let released = Arc::new(AtomicBool::new(true));
    let buffer = pool.create_buffer(0, width, height, stride, wl_shm::Format::Argb8888, qh, released.clone());
    pool.destroy();
    Ok(Buf { shm: mem, buffer, released, size: (width, height), cells: Vec::new(), grid: (0, 0) })
}

/// Toma el candado de instancia única de Omarchy. `None` si otra instancia lo tiene.
fn lock_instance() -> Result<Option<std::fs::File>, String> {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(format!("{dir}/omarchy-screensaver.lock")).map_err(|e| format!("candado: {e}"))?;
    Ok(sys::try_lock(file.as_raw_fd()).then_some(file))
}

/// Ejecuta la sesión. `Ok(())` al salir por una tecla, el ratón o una señal; sale 0 también si ya
/// hay otra instancia.
pub fn run(opts: Options) -> Result<(), String> {
    sys::catch_overlay_signals();
    let Some(_lock) = lock_instance()? else { return Ok(()) };
    let conn = Connection::connect_to_env().map_err(|e| format!("no hay sesión Wayland: {e}"))?;
    let (globals, mut queue): (_, EventQueue<App>) = registry_queue_init(&conn).map_err(|e| format!("registro de Wayland: {e}"))?;
    let qh = queue.handle();
    let need = |e: wayland_client::globals::BindError| format!("al compositor le falta un protocolo: {e}");
    let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(&qh, 1..=4, ()).map_err(need)?;
    let shm = globals.bind::<wl_shm::WlShm, _, _>(&qh, 1..=1, ()).map_err(need)?;
    let layer_shell = globals.bind::<ZwlrLayerShellV1, _, _>(&qh, 1..=4, ()).map_err(need)?;
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(&qh, 1..=5, ()).ok();
    let rast = Rasterizer::load().unwrap_or_else(Rasterizer::builtin);
    let names = if rast.has_font() { opts.names.clone() } else { Vec::new() };
    let mut app = App {
        compositor,
        shm,
        layer_shell,
        seat,
        keyboard: None,
        pointer: None,
        touch: None,
        last_pointer: None,
        outs: Vec::new(),
        next_id: 0,
        namespace: opts.namespace.clone(),
        rast,
        director: None,
        layout: Vec::new(),
        dismiss: false,
        failure: None,
        conn: conn.clone(),
    };
    let outputs: Vec<(u32, u32)> = globals.contents().with_list(|l| l.iter().filter(|g| g.interface == "wl_output").map(|g| (g.name, g.version)).collect());
    for (name, version) in outputs {
        app.add_output(globals.registry(), name, version, &qh);
    }
    // Primero llega la geometría de cada salida (hasta su `done`), luego se crean las capas.
    for _ in 0..4 {
        queue.roundtrip(&mut app).map_err(|e| format!("Wayland: {e}"))?;
        if app.outs.iter().all(|o| o.done) {
            break;
        }
    }
    if app.outs.is_empty() {
        return Err("no hay ninguna salida".into());
    }
    let started = Instant::now();
    let mut director_opts = Some((opts.cfg, opts.own, names, opts.tint, opts.fixed, opts.loader));
    loop {
        queue.dispatch_pending(&mut app).map_err(|e| format!("Wayland: {e}"))?;
        if sys::stop_requested() || app.dismiss {
            break;
        }
        if let Some(e) = app.failure.take() {
            app.destroy();
            return Err(e);
        }
        app.sync(&qh);
        // El director nace con la primera superficie configurada; así el primer commit ya lleva imagen.
        if app.director.is_none() && !app.layout.is_empty() {
            let (cfg, own, names, tint, fixed, loader) = director_opts.take().expect("solo se crea una vez");
            let screens: Vec<CellScreen> = app.layout.iter().map(|l| l.1).collect();
            let mut d = Director::new(cfg, own, names, tint, &screens);
            if let Some(f) = loader {
                d.set_palette_loader(f);
            }
            if let Some(name) = &fixed {
                d.fix_omarchy(name);
            }
            app.director = Some(d);
        } else if app.director.is_none() && started.elapsed() > CONFIGURE_TIMEOUT {
            app.destroy();
            return Err("el compositor no configuró ninguna capa".into());
        }
        if let Some(d) = &mut app.director {
            d.tick(started.elapsed().as_secs_f64(), crate::sys::now());
        }
        if let Err(e) = app.present(&qh) {
            app.destroy();
            return Err(e);
        }
        match conn.flush() {
            Ok(()) | Err(wayland_client::backend::WaylandError::Io(_)) => {}
            Err(e) => {
                app.destroy();
                return Err(format!("Wayland: {e}"));
            }
        }
        if let Some(guard) = queue.prepare_read() {
            if sys::readable(guard.connection_fd().as_raw_fd(), POLL_MS) {
                let _ = guard.read();
            }
        }
        if app.outs.is_empty() {
            break;
        }
    }
    app.destroy();
    Ok(())
}

// --- Eventos de Wayland ---

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for App {
    fn event(app: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &GlobalListContents, _: &Connection, qh: &QueueHandle<Self>) {
        match event {
            wl_registry::Event::Global { name, interface, version } if interface == "wl_output" => app.add_output(registry, name, version, qh),
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(i) = app.outs.iter().position(|o| o.global == name) {
                    let mut o = app.outs.remove(i);
                    if let Some(s) = o.surf.take() {
                        s.layer.destroy();
                        s.surface.destroy();
                    }
                    app.layout.retain(|l| l.0 != o.id);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for App {
    fn event(app: &mut Self, _: &wl_output::WlOutput, event: wl_output::Event, id: &u32, _: &Connection, _: &QueueHandle<Self>) {
        let Some(o) = app.out_mut(*id) else { return };
        match event {
            wl_output::Event::Geometry { x, y, .. } => (o.x, o.y) = (x, y),
            wl_output::Event::Scale { factor } => o.scale = factor.max(1),
            wl_output::Event::Done => o.done = true,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, u32> for App {
    fn event(app: &mut Self, layer: &ZwlrLayerSurfaceV1, event: zwlr_layer_surface_v1::Event, id: &u32, _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                layer.ack_configure(serial);
                if let Some(s) = app.out_mut(*id).and_then(|o| o.surf.as_mut()) {
                    let old = s.size.unwrap_or((1, 1));
                    s.size = Some((if width > 0 { width as i32 } else { old.0 }, if height > 0 { height as i32 } else { old.1 }));
                    s.frame_ready = true;
                }
            }
            zwlr_layer_surface_v1::Event::Closed => {
                // El compositor la retira (la salida se apagó): sin capas no hay nada que mostrar.
                if let Some(i) = app.outs.iter().position(|o| o.id == *id) {
                    let mut o = app.outs.remove(i);
                    if let Some(s) = o.surf.take() {
                        s.layer.destroy();
                        s.surface.destroy();
                    }
                    app.layout.retain(|l| l.0 != *id);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, u32> for App {
    fn event(app: &mut Self, _: &wl_callback::WlCallback, event: wl_callback::Event, id: &u32, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_callback::Event::Done { .. } = event {
            if let Some(s) = app.out_mut(*id).and_then(|o| o.surf.as_mut()) {
                s.frame_ready = true;
            }
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, Arc<AtomicBool>> for App {
    fn event(_: &mut Self, _: &wl_buffer::WlBuffer, event: wl_buffer::Event, released: &Arc<AtomicBool>, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = event {
            released.store(true, Ordering::Release);
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(app: &mut Self, seat: &wl_seat::WlSeat, event: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event else { return };
        if caps.contains(wl_seat::Capability::Keyboard) && app.keyboard.is_none() {
            app.keyboard = Some(seat.get_keyboard(qh, ()));
        }
        if caps.contains(wl_seat::Capability::Pointer) && app.pointer.is_none() {
            app.pointer = Some(seat.get_pointer(qh, ()));
        }
        if caps.contains(wl_seat::Capability::Touch) && app.touch.is_none() {
            app.touch = Some(seat.get_touch(qh, ()));
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(app: &mut Self, _: &wl_keyboard::WlKeyboard, event: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        // Basta cualquier pulsación; el mapa de teclas (su descriptor se cierra solo) no hace falta.
        // Que el foco pase de una capa a otra al arrancar no cuenta.
        if let wl_keyboard::Event::Key { state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } = event {
            app.dismiss = true;
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(app: &mut Self, pointer: &wl_pointer::WlPointer, event: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use wl_pointer::Event as E;
        match event {
            E::Enter { serial, surface_x, surface_y, .. } => {
                // Sin imagen de cursor: se oculta mientras la capa tiene el puntero.
                pointer.set_cursor(serial, None, 0, 0);
                app.last_pointer = Some((surface_x, surface_y));
            }
            E::Motion { surface_x, surface_y, .. } => {
                if app.last_pointer.is_some_and(|p| p != (surface_x, surface_y)) {
                    app.dismiss = true;
                }
                app.last_pointer = Some((surface_x, surface_y));
            }
            E::Button { state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } => app.dismiss = true,
            // El cierre de una rueda no trae distancia: solo cuenta una rueda que se mueve.
            E::Axis { value, .. } if value != 0.0 => app.dismiss = true,
            E::AxisDiscrete { discrete, .. } if discrete != 0 => app.dismiss = true,
            E::AxisValue120 { value120, .. } if value120 != 0 => app.dismiss = true,
            E::Leave { .. } => app.last_pointer = None,
            _ => {}
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for App {
    fn event(app: &mut Self, _: &wl_touch::WlTouch, event: wl_touch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_touch::Event::Down { .. } = event {
            app.dismiss = true;
        }
    }
}

macro_rules! no_events {
    ($($iface:ty),*) => {$(
        impl Dispatch<$iface, ()> for App {
            fn event(_: &mut Self, _: &$iface, _: <$iface as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
no_events!(wl_compositor::WlCompositor, wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_region::WlRegion, ZwlrLayerShellV1);

impl Dispatch<wl_surface::WlSurface, u32> for App {
    fn event(_: &mut Self, _: &wl_surface::WlSurface, _: wl_surface::Event, _: &u32, _: &Connection, _: &QueueHandle<Self>) {}
}

