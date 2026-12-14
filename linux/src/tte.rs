//! Animaciones de Omarchy: los 37 efectos de ttfx (omacom/ttfx, MIT) enlazados como biblioteca y
//! pasados a celdas. Sin la feature `ttfx` no hay ninguno (`names()` devuelve una lista vacía).
//!
//! Un `Anim` es un efecto en marcha: `step()` avanza un paso de simulación (el director da 120 por
//! segundo) y `cells()` es el último fotograma ya convertido.

#[cfg(feature = "ttfx")]
mod imp {
    use crate::cells::Cell;
    use crate::vt;
    use clap::{CommandFactory, Parser};
    use ttfx::{
        cli::Cli,
        effects::EffectCommand,
        engine::{
            canvas::Anchor,
            ctx::{Clock, EngineCtx},
            effect::Effect,
            terminal::TerminalConfig,
        },
        utils::rng::Rng,
    };

    /// Pasos de simulación por segundo de ttfx.
    pub const RATE: u32 = 120;

    pub struct Anim {
        ctx: EngineCtx,
        effect: Box<dyn Effect>,
        cells: Vec<Cell>,
        cols: i32,
        rows: i32,
        name: String,
    }

    /// Nombres de los efectos, en el orden de ttfx.
    pub fn names() -> Vec<String> {
        Cli::command().get_subcommands().map(|c| c.get_name().to_owned()).collect()
    }

    fn command(name: &str, extra: &[String]) -> Result<EffectCommand, String> {
        let args = || ["ttfx", name].into_iter().map(str::to_owned).chain(extra.iter().cloned());
        match Cli::try_parse_from(args()).or_else(|_| Cli::try_parse_from(["ttfx", name])) {
            Ok(Cli { effect: Some(e), .. }) => Ok(e),
            Ok(_) => Err(format!("«{name}» no es un efecto")),
            Err(e) => Err(format!("efecto «{name}»: {e}")),
        }
    }

    impl Anim {
        /// `extra_args`: opciones de ttfx para el efecto (p. ej. `--final-gradient-stops` con el tema);
        /// si el efecto no las acepta se usa sin ellas.
        pub fn new(text: &str, name: &str, extra_args: &[String], cols: i32, rows: i32, seed: u64) -> Result<Anim, String> {
            let (cols, rows) = (cols.clamp(1, 1000), rows.clamp(1, 500));
            let cmd = command(name, extra_args)?;
            let cfg = TerminalConfig {
                frame_rate: i64::from(RATE),
                canvas_width: i64::from(cols),
                canvas_height: i64::from(rows),
                ignore_terminal_dimensions: true,
                anchor_canvas: Anchor::C,
                anchor_text: Anchor::C,
                ..TerminalConfig::default()
            };
            let clock = Clock::virtual_with_frame_rate(cfg.frame_rate);
            let mut ctx = EngineCtx::new(text, cfg, Rng::seeded(seed), clock).map_err(|e| format!("{name}: {e}"))?;
            let mut effect = cmd.build_effect();
            effect.build(&mut ctx).map_err(|e| format!("{name}: {e}"))?;
            Ok(Anim { ctx, effect, cells: vec![Cell::default(); cols as usize * rows as usize], cols, rows, name: name.to_owned() })
        }

        /// Un paso. `false` si el efecto ya terminó (las celdas conservan el último fotograma).
        pub fn step(&mut self) -> bool {
            match self.effect.next_frame(&mut self.ctx) {
                Some(frame) => {
                    let _ = vt::raster(frame.as_bytes(), &mut self.cells, self.cols, self.rows);
                    true
                }
                None => false,
            }
        }

        pub fn cells(&self) -> &[Cell] {
            &self.cells
        }

        pub fn name(&self) -> &str {
            &self.name
        }
    }
}

#[cfg(not(feature = "ttfx"))]
mod imp {
    use crate::cells::Cell;

    pub const RATE: u32 = 120;

    pub struct Anim;

    pub fn names() -> Vec<String> {
        Vec::new()
    }

    impl Anim {
        pub fn new(_: &str, _: &str, _: &[String], _: i32, _: i32, _: u64) -> Result<Anim, String> {
            Err("compilado sin ttfx".into())
        }
        pub fn step(&mut self) -> bool {
            false
        }
        pub fn cells(&self) -> &[Cell] {
            &[]
        }
        pub fn name(&self) -> &str {
            ""
        }
    }
}

pub use imp::{names, Anim, RATE};

#[cfg(all(test, feature = "ttfx"))]
mod tests {
    use super::*;

    #[test]
    fn has_the_37_effects() {
        let n = names();
        assert_eq!(n.len(), 37, "{n:?}");
        assert!(n.iter().any(|x| x == "decrypt") && n.iter().any(|x| x == "beams"));
    }

    #[test]
    fn every_effect_runs_50_frames_in_two_sizes() {
        for name in names() {
            for (c, r) in [(137, 33), (20, 6)] {
                let mut a = Anim::new("SCREENSAVER FX\nXACode", &name, &[], c, r, 7).unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(a.cells().len(), (c * r) as usize);
                for _ in 0..50 {
                    if !a.step() {
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn extra_args_are_optional() {
        let tint = ["--final-gradient-stops".to_string(), "ff0000".into(), "00ff00".into()];
        for name in names() {
            let mut a = Anim::new("hola", &name, &tint, 40, 12, 1).unwrap();
            a.step();
        }
        assert!(Anim::new("x", "no-existe", &[], 10, 5, 1).is_err());
    }
}
