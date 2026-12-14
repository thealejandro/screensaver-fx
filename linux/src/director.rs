//! Reparte el tiempo entre los efectos propios y los de Omarchy sobre las mismas superficies.
//!
//! Lógica pura, sin Wayland: `tick(t)` avanza el reloj y `frame(i)` da la rejilla de la salida
//! `i`. Un ciclo es un efecto entero. Al acabar el efecto propio (o el de Omarchy) se sortea de
//! qué fuente es el siguiente: `own` es el porcentaje de ciclos propios. Mientras corre un ciclo
//! de Omarchy el reloj de los efectos propios (`t_own`) está parado, así que al volver continúan
//! donde iban. La salida principal es la `0` de la lista que se pasa.

use crate::cells::{from_grid, Cell};
use crate::tte::{self, Anim};
use ssfx_core::color::{accent_palette, Rgb, THEMES};
use ssfx_core::desk::CellScreen;
use ssfx_core::rng::Rng;
use ssfx_core::{Config, Engine, Screens, ThemeSel, WallTime};

/// Un ciclo de Omarchy se queda en su último fotograma este tiempo antes de pasar al siguiente.
const HOLD: f64 = 1.5;
/// Ningún ciclo de Omarchy dura más que esto.
const MAX_CYCLE: f64 = 90.0;
/// Pasos de simulación que se recuperan como máximo en una llamada a `tick`.
const MAX_CATCHUP: u64 = 16;
/// Saltos de reloj mayores (suspensión, parón) se tratan como este tiempo.
const MAX_DT: f64 = 0.25;

/// Qué sale en el siguiente ciclo.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Choice {
    Own,
    Omarchy { name: String, tint: bool },
}

/// La rejilla que hay que pintar en una salida.
pub struct Frame<'a> {
    pub cells: &'a [Cell],
    pub cols: i32,
    pub rows: i32,
}

enum Mode {
    Own { seen_run: bool },
    Omarchy { anim: Box<Anim>, started: f64, steps: u64, hold_until: Option<f64> },
}

pub struct Director {
    cfg: Config,
    own_pct: u32,
    names: Vec<String>,
    tint_pct: u32,
    fixed: Option<String>,
    rng: Rng,
    pal: Vec<Rgb>,
    /// Paleta que dio el tema en caliente; sin ella cada motor usa la de la configuración.
    pal_override: Option<Vec<Rgb>>,
    screens: Vec<CellScreen>,
    engines: Vec<Engine>,
    own_cells: Vec<Vec<Cell>>,
    blank: Vec<Cell>,
    mode: Mode,
    t_own: f64,
    last_t: Option<f64>,
    last_omarchy: Option<String>,
    last_name: String,
    cycles: u64,
    now: WallTime,
    loader: Option<Box<dyn FnMut() -> Option<Vec<Rgb>>>>,
    text: String,
}

impl Director {
    /// `own_pct`: % de ciclos propios; `omarchy`: efectos de Omarchy permitidos (vacío = ninguno);
    /// `tint_pct`: % de ciclos de Omarchy con los colores del tema; `outputs`: las salidas (la
    /// principal primero) ya divididas en celdas. La semilla es la de `cfg.seed`.
    pub fn new(cfg: Config, own_pct: u32, omarchy: Vec<String>, tint_pct: u32, outputs: &[CellScreen]) -> Director {
        let screens = if outputs.is_empty() { vec![CellScreen { x: 0.0, y: 0.0, w: 80.0, h: 24.0, cols: 80, rows: 24 }] } else { outputs.to_vec() };
        let pal = match cfg.theme {
            ThemeSel::Named(i) => THEMES[i].palette(),
            _ => cfg.system_palette.clone().filter(|p| p.len() >= 2).unwrap_or_else(|| accent_palette(cfg.accent)),
        };
        let mut d = Director {
            rng: Rng::new(cfg.seed ^ 0x5DEE_CE66_D1CE_4E5B),
            own_pct: own_pct.min(100),
            names: omarchy,
            tint_pct: tint_pct.min(100),
            fixed: None,
            pal,
            pal_override: None,
            engines: Vec::new(),
            own_cells: Vec::new(),
            blank: Vec::new(),
            mode: Mode::Own { seen_run: false },
            t_own: 0.0,
            last_t: None,
            last_omarchy: None,
            last_name: String::new(),
            cycles: 0,
            now: WallTime::default(),
            loader: None,
            text: String::new(),
            screens,
            cfg,
        };
        d.build_engines();
        d.start_cycle(0.0);
        d
    }

    /// Fija un único efecto de Omarchy para todos los ciclos.
    pub fn fix_omarchy(&mut self, name: &str) {
        self.fixed = Some(name.to_owned());
        self.start_cycle(self.last_t.unwrap_or(0.0));
    }

    /// Función que se consulta al empezar cada ciclo: si devuelve una paleta nueva (cambió el tema) se usa.
    pub fn set_palette_loader(&mut self, f: Box<dyn FnMut() -> Option<Vec<Rgb>>>) {
        self.loader = Some(f);
    }

    pub fn set_palette(&mut self, pal: Vec<Rgb>) {
        if pal.len() < 2 {
            return;
        }
        for e in &mut self.engines {
            e.set_palette(pal.clone());
        }
        self.pal_override = Some(pal.clone());
        self.pal = pal;
    }

    fn build_engines(&mut self) {
        self.engines = (0..self.screens.len()).map(|i| Engine::for_cells(&self.screens, i, self.cfg.clone())).collect();
        if let Some(p) = &self.pal_override {
            for e in &mut self.engines {
                e.set_palette(p.clone());
            }
        }
        self.own_cells = vec![Vec::new(); self.screens.len()];
        self.text = self.engines[0].banner_text();
        for i in 0..self.engines.len() {
            self.engines[i].tick(self.t_own, self.now);
            from_grid(self.engines[i].grid(), &mut self.own_cells[i]);
        }
    }

    /// Cambia las salidas (hotplug, cambio de resolución). Los efectos propios se reconstruyen y
    /// alcanzan el reloj; un efecto de Omarchy en marcha empieza de nuevo con el tamaño nuevo.
    pub fn resize(&mut self, outputs: &[CellScreen]) {
        if outputs.is_empty() || outputs == self.screens.as_slice() {
            return;
        }
        let was = self.screens.iter().map(|s| (s.cols, s.rows)).collect::<Vec<_>>();
        self.screens = outputs.to_vec();
        self.build_engines();
        if let Mode::Omarchy { .. } = self.mode {
            if was != self.screens.iter().map(|s| (s.cols, s.rows)).collect::<Vec<_>>() {
                let name = self.last_name.clone();
                self.begin_omarchy(name, false, self.last_t.unwrap_or(0.0));
            }
        }
    }

    pub fn source(&self) -> &'static str {
        match self.mode {
            Mode::Own { .. } => "own",
            Mode::Omarchy { .. } => "omarchy",
        }
    }

    /// Nombre del efecto en pantalla (vacío entre dos efectos propios).
    pub fn effect_name(&self) -> String {
        match &self.mode {
            Mode::Own { .. } => self.engines[0].current_effect().unwrap_or("").to_owned(),
            Mode::Omarchy { anim, .. } => anim.name().to_owned(),
        }
    }

    #[allow(dead_code)] // lo usan las pruebas
    pub fn cycles(&self) -> u64 {
        self.cycles
    }

    #[allow(dead_code)] // lo usan las pruebas
    pub fn outputs(&self) -> usize {
        self.screens.len()
    }

    /// Mayor rejilla de las salidas: en un ciclo de Omarchy todas muestran una sola, centrada.
    fn big_grid(&self) -> (i32, i32) {
        self.screens.iter().map(|s| (s.cols, s.rows)).max_by_key(|g| i64::from(g.0) * i64::from(g.1)).unwrap_or((80, 24))
    }

    /// Rejilla de la salida `i` en este momento.
    pub fn frame(&mut self, i: usize) -> Frame<'_> {
        let i = i.min(self.screens.len() - 1);
        let blank = self.cfg.screens == Screens::Main && i != 0;
        match &self.mode {
            Mode::Omarchy { anim, .. } if !blank => {
                let (cols, rows) = self.big_grid();
                Frame { cells: anim.cells(), cols, rows }
            }
            Mode::Omarchy { .. } => {
                let (cols, rows) = (self.screens[i].cols, self.screens[i].rows);
                self.blank.resize(cols.max(0) as usize * rows.max(0) as usize, Cell::default());
                self.blank.fill(Cell::default());
                Frame { cells: &self.blank, cols, rows }
            }
            Mode::Own { .. } => {
                let g = self.engines[i].grid();
                Frame { cells: &self.own_cells[i], cols: g.cols, rows: g.rows }
            }
        }
    }

    /// Sorteo del siguiente ciclo. Con `fixed` siempre sale ese efecto de Omarchy.
    pub fn choose(&mut self) -> Choice {
        let tint = self.rng.below(100) as u32 >= 100 - self.tint_pct.min(100);
        if let Some(name) = &self.fixed {
            return Choice::Omarchy { name: name.clone(), tint };
        }
        let own_roll = self.rng.below(100) as u32;
        if self.names.is_empty() || own_roll < self.own_pct {
            return Choice::Own;
        }
        // Un efecto nunca sale dos veces seguidas (si hay más de uno).
        let pool: Vec<&String> = self.names.iter().filter(|n| self.names.len() < 2 || Some(*n) != self.last_omarchy.as_ref()).collect();
        let name = pool[self.rng.below(pool.len())].clone();
        Choice::Omarchy { name, tint }
    }

    fn start_cycle(&mut self, t: f64) {
        self.cycles += 1;
        if let Some(p) = self.loader.as_mut().and_then(|f| f()) {
            self.set_palette(p);
        }
        match self.choose() {
            Choice::Omarchy { name, tint } => self.begin_omarchy(name, tint, t),
            Choice::Own => self.mode = Mode::Own { seen_run: false },
        }
    }

    fn begin_omarchy(&mut self, name: String, tint: bool, t: f64) {
        let extra: Vec<String> = if tint {
            let stops = self.pal.iter().take(6).map(|c| format!("{:06x}", c.u32()));
            std::iter::once("--final-gradient-stops".to_owned()).chain(stops).collect()
        } else {
            Vec::new()
        };
        let (cols, rows) = self.big_grid();
        let seed = self.rng.next_u64();
        match Anim::new(&self.text, &name, &extra, cols, rows, seed) {
            Ok(mut anim) => {
                // La capa se pinta opaca desde el primer commit: ya con el primer fotograma.
                anim.step();
                self.last_omarchy = Some(name.clone());
                self.last_name = name;
                self.mode = Mode::Omarchy { anim: Box::new(anim), started: t, steps: 1, hold_until: None };
            }
            // Sin ttfx o con un efecto roto no se queda la pantalla sin animar.
            Err(_) => self.mode = Mode::Own { seen_run: false },
        }
    }

    /// Avanza hasta `t` segundos (monótonos) con la hora local `now` para el efecto del reloj.
    pub fn tick(&mut self, t: f64, now: WallTime) {
        if !t.is_finite() {
            return;
        }
        let dt = self.last_t.map_or(0.0, |l| (t - l).clamp(0.0, MAX_DT));
        self.last_t = Some(t);
        self.now = now;
        let calm = if self.cfg.calm { 2 } else { 1 };
        let mut next = false;
        match &mut self.mode {
            Mode::Own { seen_run } => {
                self.t_own += dt;
                for (e, cells) in self.engines.iter_mut().zip(&mut self.own_cells) {
                    e.tick(self.t_own, now);
                    from_grid(e.grid(), cells);
                }
                if self.engines[0].current_effect().is_some() {
                    *seen_run = true;
                } else if *seen_run {
                    next = true;
                }
            }
            Mode::Omarchy { anim, started, steps, hold_until } => {
                match hold_until {
                    Some(until) => next = t >= *until,
                    None => {
                        let due = ((t - *started).max(0.0) * f64::from(tte::RATE / calm)) as u64;
                        let target = due.min(*steps + MAX_CATCHUP);
                        while *steps < target {
                            *steps += 1;
                            if !anim.step() {
                                *hold_until = Some(t + HOLD);
                                break;
                            }
                        }
                        // Si no se da abasto, se olvida el atraso en vez de acumularlo.
                        if due > target {
                            *started = t - *steps as f64 / f64::from(tte::RATE / calm);
                        }
                    }
                }
                if t - *started >= MAX_CYCLE {
                    next = true;
                }
            }
        }
        if next {
            self.start_cycle(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outputs(n: usize) -> Vec<CellScreen> {
        (0..n).map(|i| CellScreen { x: i as f64 * 1920.0, y: 0.0, w: 1920.0, h: 1080.0, cols: 137, rows: 33 }).collect()
    }

    fn cfg(seed: u64) -> Config {
        Config::parse("", Rgb(0, 0, 0), seed, true)
    }

    fn names() -> Vec<String> {
        ["beams", "decrypt", "rain", "wipe"].map(String::from).to_vec()
    }

    fn run(d: &mut Director, secs: f64) -> Vec<(u64, &'static str, String)> {
        let mut seq: Vec<(u64, &'static str, String)> = Vec::new();
        let mut t = 0.0;
        while t < secs {
            t += 1.0 / 60.0;
            d.tick(t, WallTime::default());
            if seq.last().map(|s| s.0) != Some(d.cycles()) {
                seq.push((d.cycles(), d.source(), d.effect_name()));
            }
        }
        seq
    }

    #[test]
    fn choose_respects_the_percentages() {
        let mut all_own = Director::new(cfg(1), 100, names(), 50, &outputs(1));
        let mut none = Director::new(cfg(1), 35, Vec::new(), 50, &outputs(1));
        let mut all_om = Director::new(cfg(1), 0, names(), 50, &outputs(1));
        for _ in 0..200 {
            assert_eq!(all_own.choose(), Choice::Own);
            assert_eq!(none.choose(), Choice::Own);
            assert!(matches!(all_om.choose(), Choice::Omarchy { .. }));
        }
    }

    #[test]
    fn four_hundred_cycles_at_35_percent_are_about_35_percent_own() {
        let mut d = Director::new(cfg(42), 35, names(), 50, &outputs(1));
        let own = (0..400).filter(|_| d.choose() == Choice::Own).count();
        assert!((108..=172).contains(&own), "{own} de 400 ({}%)", own as f64 / 4.0);
        let mut tinted = 0;
        for _ in 0..400 {
            tinted += matches!(d.choose(), Choice::Omarchy { tint: true, .. }) as u32;
        }
        assert!(tinted > 60 && tinted < 200, "teñidos {tinted}");
    }

    #[test]
    fn an_omarchy_effect_never_repeats() {
        let mut d = Director::new(cfg(7), 0, names(), 0, &outputs(1));
        let mut last = None;
        for _ in 0..300 {
            let Choice::Omarchy { name, .. } = d.choose() else { panic!() };
            d.last_omarchy = Some(name.clone());
            assert_ne!(last.replace(name.clone()), Some(name));
        }
    }

    #[test]
    fn fix_omarchy_forces_one_effect() {
        let mut d = Director::new(cfg(7), 100, names(), 0, &outputs(1));
        d.fix_omarchy("wipe");
        for _ in 0..20 {
            assert!(matches!(d.choose(), Choice::Omarchy { name, .. } if name == "wipe"));
        }
    }

    #[test]
    fn own_only_cycles_through_own_effects() {
        let mut d = Director::new(cfg(3), 100, names(), 50, &outputs(2));
        let seq = run(&mut d, 40.0);
        assert!(seq.len() >= 3 && seq.iter().all(|s| s.1 == "own"), "{seq:?}");
        assert_eq!(d.outputs(), 2);
        let f = d.frame(1);
        assert_eq!((f.cols, f.rows, f.cells.len()), (137, 33, 137 * 33));
    }

    #[test]
    fn same_seed_same_sequence() {
        let a = run(&mut Director::new(cfg(11), 50, names(), 50, &outputs(1)), 60.0);
        let b = run(&mut Director::new(cfg(11), 50, names(), 50, &outputs(1)), 60.0);
        assert_eq!(a, b);
        assert!(a.len() >= 3);
    }

    #[test]
    fn resize_never_panics() {
        let mut d = Director::new(cfg(5), 50, names(), 50, &outputs(1));
        run(&mut d, 2.0);
        for set in [outputs(2), outputs(1), vec![CellScreen { x: 0.0, y: 0.0, w: 10.0, h: 10.0, cols: 1, rows: 1 }], Vec::new(), outputs(3)] {
            d.resize(&set);
            for i in 0..4 {
                let f = d.frame(i);
                assert!(f.cells.len() >= (f.cols * f.rows) as usize);
            }
            for k in 0..30 {
                d.tick(10.0 + k as f64 * 0.05, WallTime::default());
            }
        }
    }

    #[cfg(feature = "ttfx")]
    #[test]
    fn all_omarchy_when_own_is_zero() {
        let mut d = Director::new(cfg(9), 0, names(), 100, &outputs(1));
        let seq = run(&mut d, 30.0);
        assert!(seq.iter().all(|s| s.1 == "omarchy"), "{seq:?}");
        let f = d.frame(0);
        assert!(f.cells.iter().any(|c| c.ch != ' '));
    }

    #[test]
    fn screens_main_blanks_other_outputs_in_omarchy_cycles() {
        let mut c = cfg(9);
        c.screens = Screens::Main;
        let mut d = Director::new(c, 0, names(), 0, &outputs(2));
        run(&mut d, 1.0);
        assert!(d.frame(1).cells.iter().all(|c| *c == Cell::default()));
    }
}
