//! Claves de config.ini propias del frontend Linux (`own`, `omarchy`, `tint`) y edición del
//! archivo conservando comentarios y orden. El resto de claves las lee el núcleo.

/// Qué efectos de Omarchy entran en el reparto.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OmarchySel {
    All,
    None,
    List(Vec<String>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Settings {
    /// % de ciclos con un efecto propio (0 a 100).
    pub own: u32,
    pub omarchy: OmarchySel,
    /// % de los ciclos de Omarchy teñidos con la paleta del tema (0 a 100).
    pub tint: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { own: 35, omarchy: OmarchySel::All, tint: 50 }
    }
}

/// Pares `clave = valor` de un ini, con la clave en minúsculas; las líneas de comentario y las
/// secciones no cuentan.
fn pairs(ini: &str) -> impl Iterator<Item = (String, &str)> {
    ini.lines().filter_map(|l| {
        let l = l.trim().trim_start_matches('\u{feff}');
        if l.starts_with('#') || l.starts_with(';') || l.starts_with('[') {
            return None;
        }
        l.split_once('=').map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim()))
    })
}

fn percent(v: &str) -> Option<u32> {
    v.trim_end_matches('%').trim().parse::<u32>().ok().map(|n| n.min(100))
}

impl Settings {
    /// Lee las tres claves; lo que falte o no se entienda queda en su valor por defecto.
    pub fn parse(ini: &str) -> Settings {
        let mut s = Settings::default();
        for (k, v) in pairs(ini) {
            match k.as_str() {
                "own" => s.own = percent(v).unwrap_or(s.own),
                "tint" => s.tint = percent(v).unwrap_or(s.tint),
                "omarchy" => s.omarchy = parse_sel(v),
                _ => {}
            }
        }
        s
    }

    /// Efectos de Omarchy que pueden salir, entre los `available` y en su orden.
    pub fn allowed(&self, available: &[String]) -> Vec<String> {
        match &self.omarchy {
            OmarchySel::All => available.to_vec(),
            OmarchySel::None => Vec::new(),
            OmarchySel::List(l) => available.iter().filter(|a| l.contains(a)).cloned().collect(),
        }
    }
}

fn parse_sel(v: &str) -> OmarchySel {
    match v.trim().to_ascii_lowercase().as_str() {
        "" | "all" | "todos" | "todo" | "*" => OmarchySel::All,
        "none" | "no" | "ninguno" | "off" => OmarchySel::None,
        other => {
            let list: Vec<String> = other.split([',', ' ', ';']).filter(|s| !s.is_empty()).map(str::to_owned).collect();
            if list.is_empty() {
                OmarchySel::All
            } else {
                OmarchySel::List(list)
            }
        }
    }
}

/// Valor de `key` en el ini (la última aparición manda, como al leerlo).
pub fn get_key(ini: &str, key: &str) -> Option<String> {
    let key = key.to_ascii_lowercase();
    pairs(ini).filter(|(k, _)| *k == key).last().map(|(_, v)| v.to_owned())
}

/// Comprueba una pareja antes de guardarla: clave simple y valor de una sola línea; para las
/// claves propias, además un valor que se entienda.
pub fn validate(key: &str, value: &str) -> Result<(), String> {
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("clave no válida: «{key}»"));
    }
    if value.contains(['\n', '\r']) {
        return Err("el valor no puede tener saltos de línea".into());
    }
    match key.to_ascii_lowercase().as_str() {
        "own" | "tint" if value.trim().parse::<u32>().map_or(true, |n| n > 100) => Err(format!("{key} es un porcentaje de 0 a 100")),
        _ => Ok(()),
    }
}

/// Devuelve `ini` con `key=value`: cambia las líneas que ya tienen la clave y, si no hay,
/// la añade al final. Comentarios, orden y finales de línea se conservan; repetirlo no cambia nada.
pub fn set_key(ini: &str, key: &str, value: &str) -> String {
    let lower = key.to_ascii_lowercase();
    let mut found = false;
    let mut out = String::with_capacity(ini.len() + key.len() + value.len() + 2);
    for line in ini.split_inclusive('\n') {
        let body = line.trim();
        let hit = !(body.starts_with('#') || body.starts_with(';') || body.starts_with('['))
            && body.trim_start_matches('\u{feff}').split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(&lower));
        if hit {
            found = true;
            let eol = if line.ends_with("\r\n") { "\r\n" } else if line.ends_with('\n') { "\n" } else { "" };
            out.push_str(&format!("{key}={value}{eol}"));
        } else {
            out.push_str(line);
        }
    }
    if !found {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("{key}={value}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_parsing() {
        assert_eq!(Settings::parse(""), Settings::default());
        let s = Settings::parse("# own=1\nown = 20%\nTINT=80\nomarchy = beams, decrypt\n");
        assert_eq!((s.own, s.tint), (20, 80));
        assert_eq!(s.omarchy, OmarchySel::List(vec!["beams".into(), "decrypt".into()]));
        assert_eq!(Settings::parse("own=900\ntint=x").own, 100);
        assert_eq!(Settings::parse("tint=x").tint, 50);
        assert_eq!(Settings::parse("omarchy=none").omarchy, OmarchySel::None);
        assert_eq!(Settings::parse("omarchy=all").omarchy, OmarchySel::All);
    }

    #[test]
    fn allowed_follows_the_available_order() {
        let av: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        let mut s = Settings::default();
        assert_eq!(s.allowed(&av), av);
        s.omarchy = OmarchySel::List(vec!["c".into(), "a".into(), "zz".into()]);
        assert_eq!(s.allowed(&av), ["a", "c"]);
        s.omarchy = OmarchySel::None;
        assert!(s.allowed(&av).is_empty());
    }

    #[test]
    fn set_key_keeps_comments_and_order() {
        let ini = "# mi config\ntheme=aero\r\nown=10\n; own=99\n\neffects=plasma";
        let a = set_key(ini, "own", "35");
        assert_eq!(a, "# mi config\ntheme=aero\r\nown=35\n; own=99\n\neffects=plasma");
        // Idempotente.
        assert_eq!(set_key(&a, "own", "35"), a);
        // Conserva el final de línea de Windows.
        assert_eq!(set_key(ini, "theme", "x"), "# mi config\ntheme=x\r\nown=10\n; own=99\n\neffects=plasma");
        // Sin salto final al añadir.
        assert_eq!(set_key(ini, "tint", "5"), format!("{ini}\ntint=5\n"));
        assert_eq!(set_key("", "tint", "5"), "tint=5\n");
        assert_eq!(set_key("a=1\n", "OWN", "3"), "a=1\nOWN=3\n");
    }

    #[test]
    fn get_and_validate() {
        assert_eq!(get_key("own=1\nown=2\n", "own").as_deref(), Some("2"));
        assert_eq!(get_key("# own=1", "own"), None);
        assert!(validate("own", "101").is_err());
        assert!(validate("own", "35").is_ok());
        assert!(validate("a b", "1").is_err());
        assert!(validate("title", "a\nb").is_err());
        assert!(validate("title", "Hola").is_ok());
    }
}
