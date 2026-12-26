//! Planes de energía de Windows y sus ajustes.
use crate::config::Config;
use windows::Win32::Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree, WIN32_ERROR};
use windows::Win32::System::Power::*;
use windows::core::GUID;

pub const SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
pub const BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);

const PROC: GUID = GUID::from_u128(0x54533251_82be_4824_96c1_47b60b740d00);

const DISK: GUID = GUID::from_u128(0x0012ee47_9041_4b5d_9b77_535fba8b1442);

struct Setting {
    key: &'static str,
    sub: GUID,
    id: GUID,
}

const fn s(key: &'static str, sub: GUID, id: u128) -> Setting {
    Setting { key, sub, id: GUID::from_u128(id) }
}

const SETTINGS: [Setting; 13] = [
    s("cpu_max", PROC, 0xbc5038f7_23e0_4960_96da_33abaf5935ec),
    s("turbo", PROC, 0xbe337238_0d82_4146_a960_4f3749d470c7),
    s("epp", PROC, 0x36687f9e_e3a5_4dbf_b1dc_15eb381c6863),
    s("energy_saver", GUID::from_u128(0xde830923_a562_41af_a086_e3a2c6bad2da), 0xe69653ca_cf7f_4f05_aa73_cb833fa90ad4),
    s("wifi", GUID::from_u128(0x19cbb8fa_5279_450e_9fac_8a3d5fedd0c1), 0x12bbebe6_58d6_4636_95bb_3217ef867c1a),
    s("pcie", GUID::from_u128(0x501a4d13_42af_4429_9fd1_a8218c268e20), 0xee12f906_d277_404b_b6da_e5fa1a576df5),
    s("usb", GUID::from_u128(0x2a737441_1930_4402_8d77_b2bebba308a3), 0x48e6b7a6_50f5_4782_a5d4_53bb8f07e226),
    s("screen_off", GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99), 0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e),
    s("sleep", GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20), 0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da),
    // Tolerancia de latencia del NVMe (primaria y secundaria), potencia máxima y apagado del disco.
    s("nvme_latency", DISK, 0xfc95af4d_40e7_4b6d_835a_56d131dbc80e),
    s("nvme_latency2", DISK, 0xdbc9e238_6de9_49e3_92cd_8c2b4946b472),
    s("disk_max_power", DISK, 0x51dea550_bb38_4bc4_991b_eacf37be5ec8),
    s("disk_off", DISK, 0x6738e2c4_e8a5_4a42_b16a_e040e769756e),
];

/// Los límites del NVMe se quitan también en Equilibrado; el resto solo afecta a Economizador.
const DISK_KEYS: [&str; 5] = ["pcie", "nvme_latency", "nvme_latency2", "disk_max_power", "disk_off"];

/// Valor (CA, CC) que pide la configuración, o None si hay que dejar el original.
fn desired(key: &str, c: &Config, original: (u32, u32)) -> Option<(u32, u32)> {
    let both = |on: bool, v: u32| on.then_some((v, v));
    match key {
        "cpu_max" => both(c.cpu_max < 100, c.cpu_max),
        "turbo" => both(c.turbo_off, 0),
        "epp" => both(c.prefer_efficiency, 100),
        // Solo con batería: umbral 100 % = ahorro de batería siempre activo.
        "energy_saver" => c.energy_saver.then_some((original.0, 100)),
        "wifi" => both(c.radios, 3),
        "pcie" | "nvme_latency" | "nvme_latency2" | "disk_off" => both(c.nvme_full, 0),
        "disk_max_power" => both(c.nvme_full, 100),
        "usb" => both(c.radios, 1),
        "screen_off" => c.screen_off.map(|v| (v, v)),
        "sleep" => c.sleep.map(|v| (v, v)),
        _ => None,
    }
}

fn check(e: WIN32_ERROR) -> windows::core::Result<()> {
    if e == ERROR_SUCCESS { Ok(()) } else { Err(windows::core::Error::from_hresult(e.to_hresult())) }
}

pub fn active() -> windows::core::Result<GUID> {
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        check(PowerGetActiveScheme(None, &mut p))?;
        let g = *p;
        let _ = LocalFree(Some(HLOCAL(p.cast())));
        Ok(g)
    }
}

pub fn set_active(g: &GUID) -> windows::core::Result<()> {
    unsafe { check(PowerSetActiveScheme(None, Some(g))) }
}

fn read(plan: &GUID, st: &Setting) -> windows::core::Result<(u32, u32)> {
    let (mut ac, mut dc) = (0, 0);
    unsafe {
        check(PowerReadACValueIndex(None, Some(plan), Some(&st.sub), Some(&st.id), &mut ac))?;
        check(WIN32_ERROR(PowerReadDCValueIndex(None, Some(plan), Some(&st.sub), Some(&st.id), &mut dc)))?;
    }
    Ok((ac, dc))
}

fn write(plan: &GUID, st: &Setting, (ac, dc): (u32, u32)) -> windows::core::Result<()> {
    unsafe {
        check(PowerWriteACValueIndex(None, plan, Some(&st.sub), Some(&st.id), ac))?;
        check(WIN32_ERROR(PowerWriteDCValueIndex(None, plan, Some(&st.sub), Some(&st.id), dc)))
    }
}

/// Lleva los planes a lo que pide la configuración. Guarda en disco el valor
/// original de cada ajuste antes de tocarlo por primera vez.
pub fn apply(c: &mut Config) -> Result<(), String> {
    let mut errors = Vec::new();
    let mut changed = Vec::new();
    let saver = SETTINGS.iter().map(|st| (SAVER, st, st.key.to_string()));
    let balanced = SETTINGS.iter().filter(|st| DISK_KEYS.contains(&st.key));
    for (plan, st, key) in saver.chain(balanced.map(|st| (BALANCED, st, format!("balanced/{}", st.key)))) {
        // Hay equipos sin algunos ajustes (por ejemplo, sin Wi-Fi): se omiten.
        let Ok(now) = read(&plan, st) else { continue };
        let original = c.originals.get(&key).copied();
        let target = match desired(st.key, c, original.unwrap_or(now)) {
            Some(v) => v,
            None => match original {
                Some(o) => o,
                None => continue,
            },
        };
        if target == now {
            continue;
        }
        if original.is_none() {
            c.originals.insert(key.clone(), now);
            if let Err(e) = c.save() {
                c.originals.remove(&key);
                return Err(format!("No se pudo guardar la copia de los valores originales: {e}"));
            }
        }
        match write(&plan, st, target) {
            Ok(()) => changed.push(plan),
            Err(e) => errors.push(format!("{key}: {}", e.message())),
        }
    }
    // Windows no usa los valores nuevos hasta que se vuelve a activar el plan.
    if let Ok(g) = active()
        && changed.contains(&g)
        && let Err(e) = set_active(&g)
    {
        errors.push(e.message().to_string());
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Battery {
    pub present: bool,
    pub on_ac: bool,
    pub percent: u8,
    /// Milivatios; negativo al descargar. None si la batería no informa.
    pub rate_mw: Option<i32>,
    pub remaining_mwh: f32,
    pub full_mwh: f32,
}

pub fn battery() -> Battery {
    let mut b = Battery::default();
    unsafe {
        let mut sps = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut sps).is_ok() {
            // 255 = desconocido (posible recién iniciado): no se toma por desconectado.
            b.on_ac = sps.ACLineStatus != 0;
            b.percent = sps.BatteryLifePercent.min(100);
            b.present = sps.BatteryFlag & 128 == 0 && sps.BatteryFlag != 255;
        }
        let mut st = SYSTEM_BATTERY_STATE::default();
        let size = size_of::<SYSTEM_BATTERY_STATE>() as u32;
        if CallNtPowerInformation(SystemBatteryState, None, 0, Some((&raw mut st).cast()), size).is_ok() {
            // 0x80000000 significa "desconocido".
            let r = st.Rate as i32;
            b.rate_mw = (r != i32::MIN && r != 0).then_some(r);
            b.remaining_mwh = st.RemainingCapacity as f32;
            b.full_mwh = st.MaxCapacity as f32;
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_ajustes_no_se_pide_nada() {
        let c = Config { nvme_full: false, ..Config::default() };
        for st in &SETTINGS {
            assert_eq!(desired(st.key, &c, (7, 9)), None, "{}", st.key);
        }
    }

    #[test]
    fn el_ahorro_nunca_limita_el_nvme() {
        let mut c = Config::default();
        c.recommended();
        for key in ["pcie", "nvme_latency", "nvme_latency2", "disk_off"] {
            assert_eq!(desired(key, &c, (2, 2)), Some((0, 0)), "{key}");
        }
        c.clear_tweaks();
        assert_eq!(desired("pcie", &c, (2, 2)), Some((0, 0)));
    }

    #[test]
    fn recomendado_pide_lo_esperado() {
        let mut c = Config::default();
        c.recommended();
        assert_eq!(desired("cpu_max", &c, (100, 100)), Some((70, 70)));
        assert_eq!(desired("turbo", &c, (2, 2)), Some((0, 0)));
        assert_eq!(desired("energy_saver", &c, (0, 20)), Some((0, 100)));
        assert_eq!(desired("screen_off", &c, (300, 120)), None);
    }
}
