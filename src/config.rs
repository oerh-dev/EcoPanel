//! Preferencias en %APPDATA%\EcoPanel\config.json, junto con los valores originales del plan.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub cpu_max: u32,
    pub turbo_off: bool,
    pub prefer_efficiency: bool,
    pub energy_saver: bool,
    pub radios: bool,
    /// Impide que los planes ralenticen el SSD. Activado de fábrica, también con batería.
    pub nvme_full: bool,
    pub hz60: bool,
    pub brightness: Option<u8>,
    /// Segundos; None = no tocar el valor del plan.
    pub screen_off: Option<u32>,
    pub sleep: Option<u32>,
    pub auto_switch: bool,
    /// El icono junto a la tuerca cambia con el plan (recarga el panel de Win+A).
    pub dynamic_icon: bool,
    /// Valores (CA, CC) del plan antes de que EcoPanel los cambiara, por clave de ajuste.
    pub originals: BTreeMap<String, (u32, u32)>,
    /// Brillo que había antes de entrar en Economizador.
    pub saved_brightness: Option<u8>,
    pub hz_changed: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cpu_max: 100,
            turbo_off: false,
            prefer_efficiency: false,
            energy_saver: false,
            radios: false,
            nvme_full: true,
            hz60: false,
            brightness: None,
            screen_off: None,
            sleep: None,
            auto_switch: false,
            dynamic_icon: true,
            originals: BTreeMap::new(),
            saved_brightness: None,
            hz_changed: false,
        }
    }
}

fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("EcoPanel").join("config.json")
}

impl Config {
    pub fn load() -> Self {
        let p = path();
        match fs::read_to_string(&p) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_else(|_| {
                // Conserva el archivo dañado: puede contener los valores originales del plan.
                let _ = fs::rename(&p, p.with_extension("json.bak"));
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let p = path();
        fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(tmp, p)
    }

    /// Quita los ajustes de ahorro. Conserva los originales, el cambio automático y el NVMe sin límites.
    pub fn clear_tweaks(&mut self) {
        *self = Self {
            originals: std::mem::take(&mut self.originals),
            saved_brightness: self.saved_brightness,
            hz_changed: self.hz_changed,
            auto_switch: self.auto_switch,
            nvme_full: self.nvme_full,
            dynamic_icon: self.dynamic_icon,
            ..Self::default()
        };
    }

    pub fn recommended(&mut self) {
        self.cpu_max = 70;
        self.turbo_off = true;
        self.prefer_efficiency = true;
        self.energy_saver = true;
        self.radios = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpiar_conserva_los_originales() {
        let mut c = Config { auto_switch: true, saved_brightness: Some(80), ..Config::default() };
        c.recommended();
        c.originals.insert("cpu_max".into(), (100, 100));
        c.clear_tweaks();
        assert_eq!(c.originals["cpu_max"], (100, 100));
        assert_eq!((c.cpu_max, c.turbo_off, c.auto_switch, c.saved_brightness), (100, false, true, Some(80)));
    }

    #[test]
    fn json_antiguo_o_parcial_se_lee() {
        let c: Config = serde_json::from_str(r#"{"cpu_max":60}"#).unwrap();
        assert_eq!(c.cpu_max, 60);
        assert!(!c.turbo_off);
    }
}
