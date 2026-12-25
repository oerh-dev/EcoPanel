//! Botón junto a la tuerca de Acciones rápidas e inicio con Windows.
use std::sync::Mutex;
use std::{fs, io, path::PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{IShellLinkW, SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, IsWindowVisible};
use windows::core::{BSTR, HSTRING, Interface, PCWSTR, PWSTR, w};

/// Debe coincidir con AppUserModelID en installer/EcoPanel.iss.
pub const APP_ID: &str = "EcoPanel.App";
const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

fn button_file() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join(r"Microsoft\Windows\Shell\QuickSettingsEntrypointConfiguration.json")
}

fn is_ours(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
        .is_ok_and(|v| v["entryPoints"][0]["appId"] == APP_ID)
}

pub fn button_enabled() -> bool {
    fs::read_to_string(button_file()).is_ok_and(|t| is_ours(&t))
}

/// Evita dos recargas a la vez.
static PANEL: Mutex<()> = Mutex::new(());

fn panel_open() -> bool {
    unsafe {
        let Ok(h) = FindWindowExW(None, None, w!("ControlCenterWindow"), None) else { return false };
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        IsWindowVisible(h).as_bool() && cloaked == 0
    }
}

/// Pone en el acceso directo el icono azul (0) o el verde de Economizador (1): de ahí lo
/// toma Windows para el botón. Devuelve si hubo que cambiarlo.
fn set_shortcut_icon(saver: bool) -> windows::core::Result<bool> {
    let lnk = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join(r"Microsoft\Windows\Start Menu\Programs\EcoPanel.lnk");
    if !lnk.exists() {
        return Ok(false);
    }
    let lnk = HSTRING::from(lnk.as_path());
    let exe = HSTRING::from(std::env::current_exe().unwrap_or_default().as_path());
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = link.cast()?;
            file.Load(&lnk, STGM_READWRITE)?;
            let mut path = [0u16; 1024];
            let mut index = 0;
            link.GetIconLocation(&mut path, &mut index)?;
            if index == saver as i32 {
                return Ok(false);
            }
            link.SetIconLocation(&exe, saver as i32)?;
            file.Save(&lnk, true)?;
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(lnk.as_ptr().cast()), None);
            Ok(true)
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

/// Aplica el botón recién activado o quitado. Bloquea hasta que el panel vuelve.
pub fn apply_button(saver_icon: bool) -> bool {
    let _guard = PANEL.lock().unwrap_or_else(|e| e.into_inner());
    let _ = set_shortcut_icon(saver_icon);
    reload_panel()
}

/// Cambia el icono del botón. Espera a que el usuario cierre Win+A para no quitárselo de delante.
pub fn sync_icon(want_saver: impl Fn() -> bool) {
    let _guard = PANEL.lock().unwrap_or_else(|e| e.into_inner());
    while panel_open() {
        std::thread::sleep(Duration::from_millis(500));
    }
    if button_enabled() && set_shortcut_icon(want_saver()) == Ok(true) {
        reload_panel();
    }
}

/// Proceso que dibuja Acciones rápidas (Win+A), si está abierto.
fn panel_pid() -> Option<u32> {
    unsafe {
        let h = FindWindowExW(None, None, w!("ControlCenterWindow"), None).ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

/// Windows lee la configuración del botón una sola vez, al arrancar el proceso del panel.
/// Lo cierra para que Windows lo abra de nuevo, sin tocar el Explorador ni otras apps.
/// Devuelve false si el panel no volvió a tiempo.
pub fn reload_panel() -> bool {
    let Some(pid) = panel_pid() else { return true };
    unsafe {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE;
        let Ok(h) = OpenProcess(access, false, pid) else { return false };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        // Solo si es de verdad el ShellHost de Windows.
        let is_host = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok()
            && String::from_utf16_lossy(&buf[..n as usize]).to_lowercase().ends_with(r"\system32\shellhost.exe");
        let stopped = is_host && TerminateProcess(h, 0).is_ok();
        if stopped {
            WaitForSingleObject(h, 5000);
        }
        let _ = CloseHandle(h);
        if !stopped {
            return false;
        }
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(15) {
        if panel_pid().is_some_and(|p| p != pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

/// Si el fabricante ya tenía un botón, guarda una copia y la repone al desactivar el nuestro.
/// Devuelve si hubo cambios, para recargar el panel solo cuando hace falta.
pub fn set_button(on: bool) -> io::Result<bool> {
    let f = button_file();
    let backup = f.with_extension("json.ecopanel-bak");
    if on == button_enabled() {
        return Ok(false);
    }
    if on {
        if f.exists() {
            fs::rename(&f, &backup)?;
        }
        fs::create_dir_all(f.parent().unwrap())?;
        fs::write(&f, serde_json::json!({ "entryPoints": [{ "appId": APP_ID }] }).to_string())?;
    } else {
        fs::remove_file(&f)?;
        if backup.exists() {
            fs::rename(&backup, &f)?;
        }
    }
    Ok(true)
}

fn in_run_key() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("EcoPanel"), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

fn set_run_key(on: bool) -> io::Result<()> {
    let r = unsafe {
        if on {
            let cmd = HSTRING::from(format!("\"{}\" --tray", std::env::current_exe()?.display()));
            let bytes = (cmd.len() as u32 + 1) * 2;
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("EcoPanel"), REG_SZ.0, Some(cmd.as_ptr().cast()), bytes)
        } else if in_run_key() {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("EcoPanel"))
        } else {
            ERROR_SUCCESS
        }
    };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(r.0 as i32)) }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Tarea al iniciar sesión. Los valores por defecto no sirven: no arrancaría con batería, se
/// cerraría a los 3 días y tendría prioridad baja (7). Aquí es 3, por encima de lo normal.
fn task_xml(user: &str, exe: &str) -> String {
    let (user, exe) = (escape_xml(user), escape_xml(exe));
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Abre EcoPanel al iniciar sesión.</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>3</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>--tray</Arguments></Exec></Actions>
</Task>"#
    )
}

/// Abre el Programador de tareas y pasa la carpeta, el nombre de la tarea y el usuario.
fn with_tasks<T>(f: impl FnOnce(&ITaskFolder, &BSTR, &str) -> windows::core::Result<T>) -> windows::core::Result<T> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| {
            let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let none = VARIANT::default();
            service.Connect(&none, &none, &none, &none)?;
            let name = String::from_utf16_lossy(&service.ConnectedUser()?);
            let user = format!(r"{}\{name}", String::from_utf16_lossy(&service.ConnectedDomain()?));
            // Cada usuario la suya: la carpeta es común a todo el equipo.
            f(&service.GetFolder(&BSTR::from(r"\"))?, &BSTR::from(format!("EcoPanel-{name}")), &user)
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

fn has_task() -> bool {
    with_tasks(|folder, name, _| unsafe { folder.GetTask(name)?.Enabled() }).is_ok_and(|v| v.as_bool())
}

fn create_task() -> windows::core::Result<()> {
    let exe = std::env::current_exe().unwrap_or_default().display().to_string();
    with_tasks(|folder, name, user| unsafe {
        let none = VARIANT::default();
        let xml = BSTR::from(task_xml(user, &exe));
        folder.RegisterTask(name, &xml, TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, &none)?;
        Ok(())
    })
}

fn delete_task() -> windows::core::Result<()> {
    with_tasks(|folder, name, _| unsafe {
        if folder.GetTask(name).is_ok() { folder.DeleteTask(name, 0) } else { Ok(()) }
    })
}

pub fn autostart() -> bool {
    in_run_key() || has_task()
}

/// Usa una tarea de inicio de sesión, que no espera la cola de programas de inicio de Windows.
/// Si el equipo no permite crearla, recurre a esa cola.
pub fn set_autostart(on: bool) -> io::Result<()> {
    if on {
        return if create_task().is_ok() { set_run_key(false) } else { set_run_key(true) };
    }
    let task = delete_task();
    set_run_key(false)?;
    task.map_err(io::Error::other)
}

/// Pasa a la tarea a quien venga de una versión que usaba la cola de inicio.
pub fn upgrade_autostart() {
    if in_run_key() {
        let _ = set_autostart(true);
    }
}

/// La tarea arranca con prioridad alta solo para abrir antes: después vuelve a la normal.
pub fn normal_priority() {
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
    }
}

#[cfg(test)]
mod tests {
    use super::{is_ours, task_xml};

    #[test]
    fn reconoce_solo_nuestro_boton() {
        assert!(is_ours(r#"{"entryPoints":[{"appId":"EcoPanel.App"}]}"#));
        assert!(!is_ours(r#"{"entryPoints":[{"appId":"Acer.Sense"}]}"#));
        assert!(!is_ours("no es json"));
    }

    #[test]
    fn la_tarea_arranca_con_bateria_y_escapa_nombres() {
        let x = task_xml(r"PC\Ana & Leo", r"C:\Users\Ana & Leo\EcoPanel.exe");
        assert!(x.contains("<DisallowStartIfOnBatteries>false<"));
        assert!(x.contains(r"<UserId>PC\Ana &amp; Leo</UserId>"));
        assert!(!x.contains("Ana & Leo"));
    }
}
