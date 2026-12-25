//! Estado de la GPU NVIDIA sin despertarla: solo se consultan los procesos si ya está encendida.
use std::collections::BTreeMap;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Threading::*;
use windows::core::{PWSTR, w};

const VENDOR_NVIDIA: u32 = 0x10DE;
const MIN_BYTES: i64 = 8 << 20;

fn nvidia_powered() -> Option<bool> {
    unsafe {
        let set = SetupDiGetClassDevsW(Some(&GUID_DEVCLASS_DISPLAY), None, None, DIGCF_PRESENT).ok()?;
        let mut result = None;
        for i in 0.. {
            let mut d = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut d).is_err() {
                break;
            }
            let mut id = [0u16; 512];
            if SetupDiGetDeviceInstanceIdW(set, &d, Some(&mut id), None).is_err()
                || !String::from_utf16_lossy(&id).to_uppercase().contains("VEN_10DE")
            {
                continue;
            }
            let mut buf = [0u8; 256];
            let mut ty = DEVPROPTYPE::default();
            if SetupDiGetDevicePropertyW(set, &d, &DEVPKEY_Device_PowerData, &mut ty, Some(&mut buf), None, 0).is_ok() {
                // CM_POWER_DATA.PD_MostRecentPowerState: 1 = D0 (encendida).
                result = Some(u32::from_le_bytes(buf[4..8].try_into().unwrap()) == 1);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        result
    }
}

/// (sufijo de instancia PDH con el LUID, tiene un monitor conectado)
fn nvidia_adapter() -> Option<(String, bool)> {
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for i in 0.. {
            let a = f.EnumAdapters1(i).ok()?;
            let d = a.GetDesc1().ok()?;
            if d.VendorId == VENDOR_NVIDIA {
                let l = d.AdapterLuid;
                return Some((format!("luid_0x{:08x}_0x{:08x}", l.HighPart, l.LowPart), a.EnumOutputs(0).is_ok()));
            }
        }
        None
    }
}

fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(h);
        r.ok()?;
        let p = String::from_utf16_lossy(&buf[..n as usize]);
        Some(std::path::Path::new(&p).file_stem()?.to_string_lossy().into_owned())
    }
}

/// "pid_1234_luid_0x..._phys_0" -> 1234, si es del adaptador indicado.
fn parse_instance(name: &str, luid: &str) -> Option<u32> {
    let n = name.to_lowercase();
    if !n.contains(luid) {
        return None;
    }
    n.strip_prefix("pid_")?.split('_').next()?.parse().ok()
}

fn processes(luid: &str) -> Vec<String> {
    let mut mem: BTreeMap<String, i64> = BTreeMap::new();
    unsafe {
        let mut q = PDH_HQUERY::default();
        if PdhOpenQueryW(None, 0, &mut q) != 0 {
            return Vec::new();
        }
        let mut c = PDH_HCOUNTER::default();
        if PdhAddEnglishCounterW(q, w!(r"\GPU Process Memory(*)\Dedicated Usage"), 0, &mut c) == 0
            && PdhCollectQueryData(q) == 0
        {
            let (mut size, mut count) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut size, &mut count, None);
            // u64 para respetar la alineación de la estructura.
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if size > 0 && PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut size, &mut count, Some(items)) == 0 {
                for it in std::slice::from_raw_parts(items, count as usize) {
                    let bytes = it.FmtValue.Anonymous.largeValue;
                    let Ok(name) = it.szName.to_string() else { continue };
                    if bytes >= MIN_BYTES
                        && let Some(p) = parse_instance(&name, luid).and_then(process_name)
                    {
                        *mem.entry(p).or_default() += bytes;
                    }
                }
            }
        }
        PdhCloseQuery(q);
    }
    let mut v: Vec<_> = mem.into_iter().collect();
    v.sort_by_key(|(_, b)| -b);
    v.into_iter().map(|(n, _)| n).collect()
}

/// Texto para el panel; vacío si no hay GPU NVIDIA.
pub fn summary() -> String {
    match nvidia_powered() {
        None => String::new(),
        Some(false) => "GPU NVIDIA en reposo".into(),
        Some(true) => {
            let Some((luid, monitor)) = nvidia_adapter() else { return "GPU NVIDIA encendida".into() };
            if monitor {
                return "GPU NVIDIA encendida: tiene un monitor conectado".into();
            }
            let p = processes(&luid);
            match p.len() {
                0 => "GPU NVIDIA encendida".into(),
                n if n > 2 => format!("GPU NVIDIA en uso: {}, {} y {} más", p[0], p[1], n - 2),
                _ => format!("GPU NVIDIA en uso: {}", p.join(", ")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_instance;

    #[test]
    fn instancia_del_adaptador() {
        let l = "luid_0x00000000_0x0000d1f2";
        assert_eq!(parse_instance("pid_4321_luid_0x00000000_0x0000D1F2_phys_0", l), Some(4321));
        assert_eq!(parse_instance("pid_4321_luid_0x00000000_0x0000AAAA_phys_0", l), None);
    }
}
