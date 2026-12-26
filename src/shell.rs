//! Hilo con la ventana oculta: bandeja, atajo de teclado y avisos de energía.
use crate::power;
use std::cell::RefCell;
use std::sync::OnceLock;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, PCWSTR, w};

const CLASS: PCWSTR = w!("EcoPanelShell");
const WM_TRAY: u32 = WM_APP + 1;
pub const WM_SHOW: u32 = WM_APP + 2;
pub const WM_QUIT_APP: u32 = WM_APP + 3;
const WM_TIP: u32 = WM_APP + 4;
const WM_NOTE: u32 = WM_APP + 5;
/// Reintenta poner el icono si la barra de tareas aún no respondía.
const TRAY_TIMER: usize = 1;
const ACTIVE_SCHEME: GUID = GUID::from_u128(0x31f9f286_5084_42fe_b720_2b0264993763);

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Show,
    Toggle,
    /// Otra ventana pasó al frente.
    Blur,
    Plan(GUID),
    /// Cambió el plan activo, quizá desde fuera de EcoPanel.
    PlanChanged,
    /// Se conectó o desconectó el cargador, o cambió la carga.
    PowerSource,
    ThemeChanged,
    /// Cambió la resolución o la frecuencia de algún monitor.
    DisplayChanged,
    /// Windows va a suspender o a apagarse.
    GoingDown,
    Quit,
}

static SINK: OnceLock<fn(Event)> = OnceLock::new();
static SHELL_HWND: OnceLock<isize> = OnceLock::new();

thread_local! {
    static TRAY: RefCell<(bool, String)> = const { RefCell::new((false, String::new())) };
}

fn emit(e: Event) {
    if let Some(f) = SINK.get() {
        f(e);
    }
}

/// Entrega un mensaje a la instancia ya abierta. false si no hay ninguna.
pub fn notify_running(msg: u32) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(CLASS, None) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        PostMessageW(Some(h), msg, WPARAM(0), LPARAM(0)).is_ok()
    }
}

/// Actualiza icono y texto de la bandeja (se puede llamar desde cualquier hilo).
pub fn set_tray(saver: bool, tip: String) {
    if let Some(&h) = SHELL_HWND.get() {
        let p = Box::into_raw(Box::new(tip));
        unsafe {
            if PostMessageW(Some(HWND(h as _)), WM_TIP, WPARAM(saver as usize), LPARAM(p as isize)).is_err() {
                drop(Box::from_raw(p));
            }
        }
    }
}

/// Muestra una notificación de Windows (se puede llamar desde cualquier hilo).
pub fn notify(title: &str, text: &str) {
    if let Some(&h) = SHELL_HWND.get() {
        let p = Box::into_raw(Box::new((title.to_string(), text.to_string())));
        unsafe {
            if PostMessageW(Some(HWND(h as _)), WM_NOTE, WPARAM(0), LPARAM(p as isize)).is_err() {
                drop(Box::from_raw(p));
            }
        }
    }
}

fn balloon(h: HWND, title: &str, text: &str) {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO | NIIF_RESPECT_QUIET_TIME,
        ..Default::default()
    };
    for (o, c) in d.szInfoTitle.iter_mut().take(63).zip(title.encode_utf16()) {
        *o = c;
    }
    for (o, c) in d.szInfo.iter_mut().take(255).zip(text.encode_utf16()) {
        *o = c;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

/// Pone o actualiza el icono. Recién iniciada la sesión la barra puede no estar lista.
fn show_tray(h: HWND) {
    unsafe {
        if tray(h, NIM_MODIFY) || tray(h, NIM_ADD) {
            let _ = KillTimer(Some(h), TRAY_TIMER);
        } else {
            SetTimer(Some(h), TRAY_TIMER, 1000, None);
        }
    }
}

fn tray(h: HWND, action: NOTIFY_ICON_MESSAGE) -> bool {
    TRAY.with_borrow(|(saver, tip)| unsafe {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: h,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_TRAY,
            ..Default::default()
        };
        for (o, c) in d.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
            *o = c;
        }
        let id = PCWSTR(if *saver { 2usize } else { 1 } as *const u16);
        let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        if let Ok(m) = GetModuleHandleW(None)
            && let Ok(i) = LoadImageW(Some(m.into()), id, IMAGE_ICON, cx, cy, LR_SHARED)
        {
            d.hIcon = HICON(i.0);
        }
        let ok = Shell_NotifyIconW(action, &d).as_bool();
        if ok && action == NIM_ADD {
            d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
        }
        ok
    })
}

fn menu(h: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let active = power::active().ok();
        let check = |g: GUID| if active == Some(g) { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(m, MF_STRING | check(power::SAVER), 1, w!("Economizador"));
        let _ = AppendMenuW(m, MF_STRING | check(power::BALANCED), 2, w!("Equilibrado"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(m, MF_STRING, 3, w!("Abrir EcoPanel"));
        let _ = AppendMenuW(m, MF_STRING, 4, w!("Salir"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Sin esto el menú no se cierra al hacer clic fuera.
        let _ = SetForegroundWindow(h);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
        let _ = DestroyMenu(m);
        match r.0 {
            1 => emit(Event::Plan(power::SAVER)),
            2 => emit(Event::Plan(power::BALANCED)),
            3 => emit(Event::Show),
            4 => emit(Event::Quit),
            _ => {}
        }
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    static TASKBAR: OnceLock<u32> = OnceLock::new();
    let taskbar = *TASKBAR.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    match msg {
        WM_TRAY => match (lp.0 as u32) & 0xffff {
            WM_LBUTTONUP | 0x401 => emit(Event::Toggle), // 0x401 = NIN_KEYSELECT
            WM_CONTEXTMENU => menu(h),
            _ => {}
        },
        WM_SHOW => emit(Event::Show),
        WM_QUIT_APP => emit(Event::Quit),
        WM_TIP => {
            let tip = unsafe { *Box::from_raw(lp.0 as *mut String) };
            TRAY.set((wp.0 != 0, tip));
            show_tray(h);
        }
        WM_TIMER if wp.0 == TRAY_TIMER => show_tray(h),
        WM_NOTE => {
            let n = unsafe { *Box::from_raw(lp.0 as *mut (String, String)) };
            balloon(h, &n.0, &n.1);
        }
        WM_HOTKEY => emit(Event::Toggle),
        WM_DISPLAYCHANGE => emit(Event::DisplayChanged),
        WM_SETTINGCHANGE => emit(Event::ThemeChanged),
        WM_POWERBROADCAST => {
            if wp.0 as u32 == PBT_POWERSETTINGCHANGE {
                emit(Event::PlanChanged);
            } else if wp.0 as u32 == PBT_APMSUSPEND {
                emit(Event::GoingDown);
            } else if matches!(wp.0 as u32, PBT_APMPOWERSTATUSCHANGE | PBT_APMRESUMEAUTOMATIC) {
                emit(Event::PowerSource);
            }
            return LRESULT(1);
        }
        WM_ENDSESSION if wp.0 != 0 => {
            emit(Event::GoingDown);
            // Al volver de aquí Windows puede cerrar el proceso: da tiempo a guardar.
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        WM_DESTROY => {
            tray(h, NIM_DELETE);
            unsafe { PostQuitMessage(0) };
        }
        m if m == taskbar => show_tray(h),
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    if pid != std::process::id() {
        emit(Event::Blur);
    }
}

pub fn start(sink: fn(Event)) {
    let _ = SINK.set(sink);
    std::thread::spawn(|| unsafe {
        let Ok(m) = GetModuleHandleW(None) else { return };
        let c = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: m.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&c);
        let title = HSTRING::from("EcoPanel");
        let Ok(h) = CreateWindowExW(
            WS_EX_TOOLWINDOW, CLASS, &title, WS_POPUP, 0, 0, 0, 0, None, None, Some(m.into()), None,
        ) else {
            return;
        };
        let _ = SHELL_HWND.set(h.0 as isize);
        TRAY.set((false, "EcoPanel".into()));
        show_tray(h);
        // Win+Alt+B ya lo usa Windows (HDR), por eso Ctrl+Alt+B.
        let _ = RegisterHotKey(Some(h), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'B' as u32);
        let _ = RegisterPowerSettingNotification(HANDLE(h.0), &ACTIVE_SCHEME, DEVICE_NOTIFY_WINDOW_HANDLE);
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT,
        );
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

pub fn remove_tray() {
    if let Some(&h) = SHELL_HWND.get() {
        let d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: HWND(h as _), uID: 1, ..Default::default() };
        unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &d); }
    }
}
