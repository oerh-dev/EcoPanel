//! Brillo de la pantalla integrada y frecuencia de los monitores.
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::{PCWSTR, w};

const QUERY_BRIGHTNESS: u32 = 0x230498;
const SET_BRIGHTNESS: u32 = 0x23049C;

fn with_lcd<T>(f: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let h = CreateFileW(
            w!(r"\\.\LCD"),
            (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?;
        let r = f(h);
        let _ = CloseHandle(h);
        r
    }
}

/// Brillo actual, o None si no hay pantalla con brillo regulable.
pub fn brightness() -> Option<u8> {
    with_lcd(|h| unsafe {
        let mut out = [0u8; 3];
        let mut n = 0;
        DeviceIoControl(h, QUERY_BRIGHTNESS, None, 0, Some(out.as_mut_ptr().cast()), 3, Some(&mut n), None).ok()?;
        // Política 1 = corriente, 2 = batería, 3 = ambas.
        (n >= 3).then_some(if out[0] == 2 { out[2] } else { out[1] })
    })
}

pub fn set_brightness(v: u8) -> bool {
    with_lcd(|h| unsafe {
        let v = v.min(100);
        let data = [3u8, v, v];
        let mut n = 0;
        DeviceIoControl(h, SET_BRIGHTNESS, Some(data.as_ptr().cast()), 3, None, 0, Some(&mut n), None).ok()
    })
    .is_some()
}

fn monitors() -> Vec<([u16; 32], DEVMODEW)> {
    let mut v = Vec::new();
    unsafe {
        for i in 0.. {
            let mut d = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            if !EnumDisplayDevicesW(None, i, &mut d, 0).as_bool() {
                break;
            }
            if !d.StateFlags.contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) {
                continue;
            }
            let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
            if EnumDisplaySettingsW(PCWSTR(d.DeviceName.as_ptr()), ENUM_CURRENT_SETTINGS, &mut m).as_bool() {
                v.push((d.DeviceName, m));
            }
        }
    }
    v
}

pub fn max_hz() -> u32 {
    monitors().iter().map(|(_, m)| m.dmDisplayFrequency).max().unwrap_or(0)
}

/// Baja a 60 Hz los monitores que van más rápido, solo para esta sesión.
pub fn limit_to_60hz() -> bool {
    let mut any = false;
    for (name, cur) in monitors() {
        if cur.dmDisplayFrequency <= 61 {
            continue;
        }
        unsafe {
            for i in 0.. {
                let mut m = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
                if !EnumDisplaySettingsW(PCWSTR(name.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(i), &mut m).as_bool() {
                    break;
                }
                let same = m.dmPelsWidth == cur.dmPelsWidth
                    && m.dmPelsHeight == cur.dmPelsHeight
                    && m.dmBitsPerPel == cur.dmBitsPerPel;
                if same && matches!(m.dmDisplayFrequency, 59 | 60) {
                    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
                    any |= ChangeDisplaySettingsExW(PCWSTR(name.as_ptr()), Some(&m), None, CDS_TYPE(0), None)
                        == DISP_CHANGE_SUCCESSFUL;
                    break;
                }
            }
        }
    }
    any
}

/// Vuelve a los modos de pantalla guardados en Windows.
pub fn restore_hz() {
    for (name, _) in monitors() {
        unsafe {
            ChangeDisplaySettingsExW(PCWSTR(name.as_ptr()), None, None, CDS_TYPE(0), None);
        }
    }
}
