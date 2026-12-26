#![windows_subsystem = "windows"]

mod config;
mod display;
mod gpu;
mod integration;
mod meter;
mod power;
mod shell;

use config::Config;
use meter::{History, Meter, Reading};
use shell::Event;
use slint::{ComponentHandle, PhysicalPosition, Timer, TimerMode};
use std::cell::RefCell;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, PCWSTR, w};

slint::include_modules!();

/// Opciones de tiempo en segundos; la primera deja el valor del plan.
const TIMES: [Option<u32>; 9] =
    [None, Some(60), Some(120), Some(180), Some(300), Some(600), Some(900), Some(1800), Some(0)];

struct App {
    ui: Panel,
    cfg: Config,
    visible: bool,
    hidden_at: Instant,
    shown_at: Instant,
    on_ac: bool,
    timer: Timer,
    /// Icono pedido por última vez para el botón: true = verde.
    icon: Option<bool>,
    icon_timer: Timer,
    meter: Meter,
    started: Instant,
    saved_at: Instant,
    meter_timer: Timer,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Ejecuta en el hilo de la interfaz. Las llamadas anidadas se posponen.
fn with_app(f: impl FnOnce(&mut App) + 'static) {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => {
            if let Some(app) = g.as_mut() {
                f(app);
            }
        }
        Err(_) => Timer::single_shot(Duration::from_millis(1), move || with_app(f)),
    });
}

fn reg_dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut v = 0u32;
    let mut n = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n))
    };
    (r == ERROR_SUCCESS).then_some(v)
}

fn time_label(v: Option<u32>) -> String {
    match v {
        None => "Del plan".into(),
        Some(0) => "Nunca".into(),
        Some(s) => format!("{} min", s / 60),
    }
}

fn step_time(v: Option<u32>, d: i32) -> Option<u32> {
    let i = TIMES.iter().position(|t| *t == v).unwrap_or(0) as i32;
    TIMES[(i + d.signum()).clamp(0, TIMES.len() as i32 - 1) as usize]
}

fn hz_note(on: bool, saver: bool, hz: u32) -> String {
    match (on, saver) {
        (true, false) if hz > 61 => format!("En Economizador  ·  ahora {hz} Hz"),
        (false, _) if hz <= 61 => "Ya están a 60 Hz".into(),
        _ => format!("Ahora: {hz} Hz"),
    }
}

/// Plan al que hay que cambiar según el cargador, o None si ya está bien.
fn charger_plan(auto: bool, on_ac: bool, active: Option<GUID>) -> Option<GUID> {
    let want = if on_ac { power::BALANCED } else { power::SAVER };
    (auto && active != Some(want)).then_some(want)
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn duration(secs: f32) -> String {
    let m = (secs / 60.0) as u32;
    if m < 60 { format!("{m} min") } else { format!("{} h {:02} min", m / 60, m % 60) }
}

fn decimal(v: f32) -> String {
    format!("{v:.1}").replace('.', ",")
}

/// Resumen para el pie del panel y la bandeja, con el porcentaje de EcoPanel.
fn battery_text(r: &Reading) -> String {
    let mut t = format!("{:.0} %", r.percent);
    match r.watts {
        Some(w) if w < 0.0 => t += &format!("  ·  consumo {} W", decimal(-w)),
        Some(w) => t += &format!("  ·  carga {} W", decimal(w)),
        None if r.on_ac => t += "  ·  con cargador",
        None => {}
    }
    if let Some(s) = r.remaining_secs {
        t += &format!("  ·  {}", duration(s));
    }
    t
}

impl App {
    fn hwnd(&self) -> Option<HWND> {
        unsafe { FindWindowW(None, w!("EcoPanelFlyout")).ok() }
    }

    fn theme(&self) {
        let t = self.ui.global::<Theme>();
        let dark = reg_dword(w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), w!("SystemUsesLightTheme")) != Some(1);
        t.set_dark(dark);
        // AccentPalette: 8 colores RGBA, de más claro a más oscuro.
        let mut p = [0u8; 32];
        let mut n = 32u32;
        let ok = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent"), w!("AccentPalette"),
                RRF_RT_REG_BINARY, None, Some(p.as_mut_ptr().cast()), Some(&mut n),
            )
        } == ERROR_SUCCESS;
        if ok && n == 32 {
            let c = &p[if dark { 4 } else { 16 }..];
            t.set_accent(slint::Color::from_rgb_u8(c[0], c[1], c[2]));
        }
    }

    /// Copia el estado real a la interfaz.
    fn refresh(&mut self) {
        let (u, c) = (&self.ui, &self.cfg);
        let active = power::active().unwrap_or_default();
        let saver = active == power::SAVER;
        u.set_plan(if saver { 1 } else if active == power::BALANCED { 0 } else { 2 });
        u.set_cpu_max(c.cpu_max as i32);
        u.set_turbo_off(c.turbo_off);
        u.set_brightness_on(c.brightness.is_some());
        if let Some(b) = c.brightness {
            u.set_brightness(b as i32);
        }
        u.set_efficiency(c.prefer_efficiency);
        u.set_energy_saver(c.energy_saver);
        u.set_radios(c.radios);
        u.set_nvme_full(c.nvme_full);
        u.set_hz60(c.hz60);
        u.set_screen_off(time_label(c.screen_off).into());
        u.set_sleep(time_label(c.sleep).into());
        u.set_auto_switch(c.auto_switch);
        u.set_dynamic_icon(c.dynamic_icon);
        u.set_hz_note(hz_note(c.hz60, saver, display::max_hz()).into());
        self.refresh_battery();
        self.schedule_icon();
    }

    fn wants_saver_icon(&self) -> bool {
        self.cfg.dynamic_icon && power::active().is_ok_and(|g| g == power::SAVER)
    }

    /// Cambiar el icono del botón recarga el panel de Windows: agrupa los cambios seguidos.
    fn schedule_icon(&mut self) {
        let want = self.wants_saver_icon();
        if self.icon == Some(want) {
            return;
        }
        self.icon = Some(want);
        let dynamic = self.cfg.dynamic_icon;
        self.icon_timer.start(TimerMode::SingleShot, Duration::from_secs(2), move || {
            // El plan se lee al final, por si cambió mientras esperaba.
            std::thread::spawn(move || {
                integration::sync_icon(|| dynamic && power::active().is_ok_and(|g| g == power::SAVER))
            });
        });
    }

    /// Añade o quita el botón y avisa cuando Windows ya lo tiene aplicado.
    fn set_quick_button(&mut self, on: bool) {
        match integration::set_button(on) {
            Ok(false) => {}
            Ok(true) => {
                self.ui.set_quick_busy(true);
                self.ui.set_quick_note(if on { "Aplicando…" } else { "Quitando…" }.into());
                let saver = self.wants_saver_icon();
                std::thread::spawn(move || {
                    let ok = integration::apply_button(saver);
                    let (note, title, text) = match (ok, on) {
                        (true, true) => (
                            "Listo: ya está en Win+A",
                            "EcoPanel ya está junto a la tuerca",
                            "Abre Win+A para verlo. La primera vez puede tardar unos segundos en aparecer.",
                        ),
                        (true, false) => ("Quitado de Win+A", "Botón quitado", "EcoPanel ya no aparece junto a la tuerca."),
                        (false, _) => (
                            "Cierra sesión para aplicarlo",
                            "Falta un paso",
                            "Windows no recargó el panel. Cierra sesión y vuelve a entrar para aplicar el cambio.",
                        ),
                    };
                    shell::notify(title, text);
                    let _ = slint::invoke_from_event_loop(move || {
                        with_app(move |a| {
                            a.ui.set_quick_busy(false);
                            a.ui.set_quick_note(note.into());
                        })
                    });
                });
            }
            Err(e) => self.ui.set_error_text(format!("No se pudo cambiar el botón: {e}").into()),
        }
        self.ui.set_quick_button(integration::button_enabled());
    }

    fn sample(&mut self) {
        let b = power::battery();
        if !b.present {
            return;
        }
        let was_ac = self.meter.reading().is_some_and(|r| r.on_ac);
        let s = meter::Sample {
            on_ac: b.on_ac,
            percent: b.percent,
            rate_mw: b.rate_mw,
            remaining_mwh: b.remaining_mwh,
            full_mwh: b.full_mwh,
        };
        self.meter.tick(self.started.elapsed().as_secs_f32(), unix_now(), s);
        // Con batería se guarda cada minuto, por si el equipo se apaga de golpe.
        let every = if b.on_ac { 300 } else { 60 };
        if was_ac != b.on_ac || self.saved_at.elapsed().as_secs() >= every {
            self.save_history();
        }
        self.refresh_battery();
    }

    fn save_history(&mut self) {
        self.saved_at = Instant::now();
        if let Err(e) = self.meter.history.save() {
            self.ui.set_error_text(format!("No se pudo guardar el historial de batería: {e}").into());
        }
    }

    fn refresh_battery(&self) {
        let u = &self.ui;
        let (text, level, on_ac) = match self.meter.reading() {
            Some(r) => {
                u.set_meter_percent(r.percent);
                u.set_meter_windows(r.windows as i32);
                u.set_meter_left(
                    match (r.on_ac, r.remaining_secs) {
                        (true, _) => "Con cargador".into(),
                        (_, Some(s)) => format!("Quedan unas {}", duration(s)).replace("unas 0 min", "menos de 1 min"),
                        _ => "Calculando el tiempo restante…".into(),
                    }
                    .into(),
                );
                u.set_meter_open(duration(r.open_secs).into());
                u.set_meter_battery(duration(r.battery_secs).into());
                u.set_meter_used(
                    match r.session_watts {
                        Some(w) => format!("{} %  ·  {} W de media", decimal(r.used_percent), decimal(w)),
                        None => "Aún sin datos".into(),
                    }
                    .into(),
                );
                u.set_meter_full(r.full_secs.map_or("Aún sin datos".into(), |s| duration(s).into()));
                u.set_meter_history(
                    match r.history_watts {
                        Some(w) => format!(
                            "{} W en {} {}",
                            decimal(w),
                            r.sessions,
                            if r.sessions == 1 { "sesión" } else { "sesiones" }
                        ),
                        None => "Aún sin sesiones".into(),
                    }
                    .into(),
                );
                u.set_meter_capacity(format!("{} Wh", decimal(r.capacity_mwh / 1000.0)).into());
                u.set_meter_learned(r.learned as i32);
                u.set_meter_jumps(r.jumps as i32);
                (battery_text(&r), (r.percent / 10.0) as u32, r.on_ac)
            }
            None => ("Sin batería".into(), 10, false),
        };
        // Segoe Fluent Icons: Battery0..10 y BatteryCharging0..10.
        let glyph = match (on_ac, level.min(10)) {
            (false, 10) => 0xE83F,
            (false, l) => 0xE850 + l,
            (true, 9) => 0xE83E,
            (true, 10) => 0xEA93,
            (true, l) => 0xE85A + l,
        };
        u.set_battery_icon(char::from_u32(glyph).unwrap_or(' ').to_string().into());
        u.set_battery_text(text.as_str().into());
        let saver = power::active().is_ok_and(|g| g == power::SAVER);
        let plan = if saver { "Economizador" } else { "EcoPanel" };
        shell::set_tray(saver, format!("{plan}\n{text}"));
    }

    fn save(&self) {
        if let Err(e) = self.cfg.save() {
            self.ui.set_error_text(format!("No se pudo guardar la configuración: {e}").into());
        }
    }

    fn apply(&mut self) {
        let r = power::apply(&mut self.cfg);
        self.ui.set_error_text(r.err().unwrap_or_default().into());
        self.sync_extras();
        self.save();
        self.refresh();
    }

    /// Brillo y hercios no son parte del plan: se ponen al entrar en Economizador y se reponen al salir.
    fn sync_extras(&mut self) {
        let saver = power::active().is_ok_and(|g| g == power::SAVER);
        match self.cfg.brightness.filter(|_| saver) {
            Some(b) => {
                if self.cfg.saved_brightness.is_none() {
                    self.cfg.saved_brightness = display::brightness();
                    self.save();
                }
                display::set_brightness(b);
            }
            None => {
                if let Some(b) = self.cfg.saved_brightness.take() {
                    display::set_brightness(b);
                }
            }
        }
        let want = saver && self.cfg.hz60;
        // Windows olvida los 60 Hz al reiniciar: se mira la pantalla, no lo que se hizo antes.
        if want && display::max_hz() > 61 {
            self.cfg.hz_changed |= display::limit_to_60hz();
        } else if !want && self.cfg.hz_changed {
            display::restore_hz();
            self.cfg.hz_changed = false;
        }
    }

    /// Pone el plan que toca según el cargador, aunque este no haya cambiado: al iniciar o al
    /// activar el cambio automático.
    fn follow_charger(&mut self) {
        self.on_ac = power::battery().on_ac;
        match charger_plan(self.cfg.auto_switch, self.on_ac, power::active().ok()) {
            Some(g) => self.set_plan(g),
            None => self.apply(),
        }
    }

    fn set_plan(&mut self, g: GUID) {
        // El brillo se mide antes: Windows puede cambiarlo al activar otro plan.
        if g == power::SAVER && self.cfg.brightness.is_some() && self.cfg.saved_brightness.is_none() {
            self.cfg.saved_brightness = display::brightness();
        }
        match power::set_active(&g) {
            Ok(()) => self.apply(),
            Err(e) => {
                self.ui.set_error_text(format!("No se pudo cambiar de plan: {}", e.message()).into());
                self.refresh();
            }
        }
    }

    fn show(&mut self) {
        self.theme();
        self.refresh();
        self.ui.set_has_brightness(display::brightness().is_some());
        self.ui.set_autostart(integration::autostart());
        self.ui.set_quick_button(integration::button_enabled());
        if !self.ui.get_quick_busy() {
            self.ui.set_quick_note("En Acciones rápidas (Win+A)".into());
        }
        if !self.visible {
            self.ui.set_page(0);
            // Fuera de pantalla hasta colocarla, para que no parpadee.
            self.ui.window().set_position(PhysicalPosition::new(-20000, -20000));
            if self.ui.show().is_err() {
                return;
            }
        }
        self.visible = true;
        self.shown_at = Instant::now();
        Timer::single_shot(Duration::from_millis(15), || with_app(|a| a.place()));
        self.timer.start(TimerMode::Repeated, Duration::from_secs(3), || with_app(|a| a.sample()));
        // Consultar la GPU tarda: va en otro hilo.
        std::thread::spawn(|| {
            let t = gpu::summary();
            let _ = slint::invoke_from_event_loop(move || with_app(move |a| a.ui.set_gpu_text(t.into())));
        });
    }

    fn place(&mut self) {
        let Some(h) = self.hwnd() else { return };
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(h, GWL_EXSTYLE, ((ex | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0) as isize);
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY), &mut mi);
            let mut r = RECT::default();
            let _ = GetWindowRect(h, &mut r);
            let gap = (12.0 * self.ui.window().scale_factor()) as i32;
            let (x, y) = (mi.rcWork.right - (r.right - r.left) - gap, mi.rcWork.bottom - (r.bottom - r.top) - gap);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_FRAMECHANGED | SWP_SHOWWINDOW);
            if !SetForegroundWindow(h).as_bool() || GetForegroundWindow() != h {
                // Windows solo cede el foco a quien recibió la última entrada: una tecla sin uso basta.
                let key = |flags| INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: flags, ..Default::default() } },
                };
                SendInput(&[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
                let _ = SetForegroundWindow(h);
            }
        }
        self.ui.set_open(true);
    }

    fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            self.hidden_at = Instant::now();
            self.timer.stop();
            self.ui.set_open(false);
            let _ = self.ui.hide();
        }
    }

    fn on_event(&mut self, e: Event) {
        match e {
            Event::Show => self.show(),
            Event::Toggle => {
                // El clic en la bandeja ya cerró el panel al quitarle el foco: no reabrirlo.
                if self.visible {
                    self.hide();
                } else if self.hidden_at.elapsed() > Duration::from_millis(300) {
                    self.show();
                }
            }
            Event::Blur => {
                if self.shown_at.elapsed() > Duration::from_millis(400) {
                    self.hide();
                }
            }
            Event::Plan(g) => self.set_plan(g),
            Event::PlanChanged => {
                self.sync_extras();
                self.save();
                self.refresh();
            }
            Event::PowerSource => {
                let ac = power::battery().on_ac;
                if ac != self.on_ac {
                    self.on_ac = ac;
                    if self.cfg.auto_switch {
                        self.set_plan(if ac { power::BALANCED } else { power::SAVER });
                    }
                }
                self.sample();
            }
            Event::GoingDown => {
                self.meter.mark_clean();
                self.save_history();
            }
            Event::ThemeChanged => self.theme(),
            Event::DisplayChanged => self.refresh(),
            Event::Quit => {
                self.meter.mark_clean();
                self.save_history();
                self.hide();
                shell::remove_tray();
                let _ = slint::quit_event_loop();
            }
        }
    }

    fn set_number(&mut self, key: &str, v: i32) {
        let c = &mut self.cfg;
        match key {
            "cpu_max" => c.cpu_max = v.clamp(30, 100) as u32,
            "brightness" => c.brightness = Some(v.clamp(0, 100) as u8),
            "screen_off" => c.screen_off = step_time(c.screen_off, v),
            "sleep" => c.sleep = step_time(c.sleep, v),
            _ => return,
        }
        self.apply();
    }

    fn set_flag(&mut self, key: &str, on: bool) {
        let c = &mut self.cfg;
        let r = match key {
            "autostart" => integration::set_autostart(on),
            "quick_button" => return self.set_quick_button(on),
            _ => {
                match key {
                    "turbo_off" => c.turbo_off = on,
                    "prefer_efficiency" => c.prefer_efficiency = on,
                    "energy_saver" => c.energy_saver = on,
                    "radios" => c.radios = on,
                    "nvme_full" => c.nvme_full = on,
                    "hz60" => c.hz60 = on,
                    "auto_switch" => {
                        c.auto_switch = on;
                        return self.follow_charger();
                    }
                    "dynamic_icon" => c.dynamic_icon = on,
                    "brightness_on" => c.brightness = on.then_some(40),
                    _ => return,
                }
                return self.apply();
            }
        };
        self.ui.set_error_text(r.err().map(|e| e.to_string()).unwrap_or_default().into());
        self.ui.set_autostart(integration::autostart());
    }
}

/// Deja Windows como estaba antes de EcoPanel (lo usa el desinstalador).
fn restore_everything() -> bool {
    let mut c = Config::load();
    c.clear_tweaks();
    c.nvme_full = false;
    let mut ok = power::apply(&mut c).is_ok();
    if let Some(b) = c.saved_brightness.take() {
        display::set_brightness(b);
    }
    if std::mem::take(&mut c.hz_changed) {
        display::restore_hz();
    }
    c.auto_switch = false;
    ok &= c.save().is_ok();
    ok &= integration::set_autostart(false).is_ok();
    match integration::set_button(false) {
        // Recarga el panel para que no quede un botón que apunte a una app borrada.
        Ok(changed) => ok &= !changed || integration::reload_panel(),
        Err(_) => ok = false,
    }
    ok
}

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    let exit = |ok: bool| std::process::exit(if ok { 0 } else { 1 });
    match arg.as_str() {
        "--quit" => {
            // Espera a que la otra instancia termine, para poder reemplazar el ejecutable.
            for _ in 0..30 {
                if !shell::notify_running(shell::WM_QUIT_APP) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            exit(false);
        }
        "--restore" => exit(restore_everything()),
        // El instalador lo llama siempre: recarga aunque el archivo ya estuviera, por si el panel mostraba otra cosa.
        "--register-button" => exit(integration::set_button(true).is_ok() && integration::reload_panel()),
        "--autostart" => exit(integration::set_autostart(true).is_ok()),
        "--tray" => {
            if shell::notify_running(0) {
                return;
            }
        }
        _ => {
            if shell::notify_running(shell::WM_SHOW) {
                return;
            }
        }
    }

    let ui = Panel::new().expect("no se pudo crear la ventana");
    ui.on_set_plan(|p| with_app(move |a| a.set_plan(if p == 1 { power::SAVER } else { power::BALANCED })));
    ui.on_set_number(|k, v| with_app(move |a| a.set_number(&k, v)));
    ui.on_set_flag(|k, v| with_app(move |a| a.set_flag(&k, v)));
    ui.on_recommended(|| {
        with_app(|a| {
            a.cfg.recommended();
            a.apply();
        })
    });
    ui.on_restore(|| {
        with_app(|a| {
            a.cfg.clear_tweaks();
            a.apply();
        })
    });
    ui.on_forget_history(|| {
        with_app(|a| {
            a.meter.forget();
            a.sample();
            a.save_history();
        })
    });
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    ui.on_close_panel(|| with_app(App::hide));

    let past = Instant::now().checked_sub(Duration::from_secs(5)).unwrap_or_else(Instant::now);
    APP.set(Some(App {
        ui,
        cfg: Config::load(),
        visible: false,
        hidden_at: past,
        shown_at: past,
        on_ac: power::battery().on_ac,
        timer: Timer::default(),
        icon: None,
        icon_timer: Timer::default(),
        meter: Meter::new(History::load(), unix_now(), unix_now() - unsafe { GetTickCount64() } / 1000),
        started: Instant::now(),
        saved_at: Instant::now(),
        meter_timer: Timer::default(),
    }));
    shell::start(|e| {
        let _ = slint::invoke_from_event_loop(move || with_app(move |a| a.on_event(e)));
    });
    let tray_only = arg == "--tray";
    Timer::single_shot(Duration::from_millis(50), move || {
        with_app(move |a| {
            a.theme();
            // También deja el NVMe sin límites desde el primer arranque.
            a.follow_charger();
            a.sample();
            a.meter_timer.start(TimerMode::Repeated, Duration::from_secs(10), || with_app(|a| a.sample()));
            if !tray_only {
                a.show();
            }
            integration::normal_priority();
            if tray_only {
                std::thread::spawn(integration::upgrade_autostart);
            }
        })
    });
    slint::run_event_loop_until_quit().expect("falló el bucle de eventos");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasos_de_tiempo_no_se_salen() {
        assert_eq!(step_time(None, -1), None);
        assert_eq!(step_time(None, 1), Some(60));
        assert_eq!(step_time(Some(0), 1), Some(0));
        assert_eq!(time_label(Some(300)), "5 min");
    }

    #[test]
    fn el_plan_sigue_al_cargador_al_iniciar() {
        let (s, b) = (power::SAVER, power::BALANCED);
        assert_eq!(charger_plan(true, false, Some(b)), Some(s));
        assert_eq!(charger_plan(true, true, Some(s)), Some(b));
        assert_eq!(charger_plan(true, false, Some(s)), None);
        assert_eq!(charger_plan(false, false, Some(b)), None);
    }

    #[test]
    fn nota_de_hercios() {
        assert_eq!(hz_note(false, true, 144), "Ahora: 144 Hz");
        assert_eq!(hz_note(true, true, 60), "Ahora: 60 Hz");
        assert_eq!(hz_note(true, false, 144), "En Economizador  ·  ahora 144 Hz");
        assert_eq!(hz_note(false, false, 60), "Ya están a 60 Hz");
    }

    #[test]
    fn texto_de_bateria() {
        let r = Reading { percent: 79.6, watts: Some(-12.34), remaining_secs: Some(3_900.0), ..Default::default() };
        assert_eq!(battery_text(&r), "80 %  ·  consumo 12,3 W  ·  1 h 05 min");
        assert_eq!(duration(59.0 * 60.0), "59 min");
    }
}
