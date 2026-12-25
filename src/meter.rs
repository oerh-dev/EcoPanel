//! Medidor de batería propio.
//!
//! El porcentaje de Windows depende de la capacidad que declara la batería, que salta al
//! enchufar o desenchufar. Aquí se cuenta la energía que entra y sale de verdad (vatios por
//! tiempo) y se aprende, descarga a descarga, cuánta energía contiene cada punto del
//! porcentaje de Windows. Con eso, el porcentaje baja en línea recta.
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

/// Pausas más largas son suspensión: no se cuentan.
const MAX_GAP: f32 = 45.0;
/// Tras enchufar o desenchufar, la batería recalcula: no se aprende durante este tiempo.
/// (Medido en un HP Pavilion: la energía declarada queda congelada más de un minuto.)
const SETTLE: f32 = 300.0;
/// Peso, en segundos, que tiene el promedio histórico frente a la sesión actual.
const HISTORY_WEIGHT: f32 = 1200.0;
const MAX_SESSIONS: usize = 300;

#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub on_ac: bool,
    /// Porcentaje que muestra Windows.
    pub percent: u8,
    /// Milivatios: positivo al cargar, negativo al descargar.
    pub rate_mw: Option<i32>,
    pub remaining_mwh: f32,
    pub full_mwh: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub start: u64,
    pub battery_secs: f32,
    pub used_mwh: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Last {
    unix: u64,
    percent: u8,
    /// Carga según EcoPanel, de 0 a 1.
    charge: f32,
    discharging: bool,
    /// Falso si el equipo se apagó de golpe.
    clean: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// mWh medidos en cada punto: `levels[p - 1]` va de p % a p - 1 %. (media, veces)
    levels: Vec<(f32, u32)>,
    /// Capacidades que ha declarado la batería.
    fulls: Vec<f32>,
    /// Porcentajes de Windows en los que el equipo se apagó sin batería.
    cutoffs: Vec<u8>,
    pub sessions: Vec<Session>,
    last: Option<Last>,
}

impl Default for History {
    fn default() -> Self {
        Self { levels: vec![(0.0, 0); 100], fulls: Vec::new(), cutoffs: Vec::new(), sessions: Vec::new(), last: None }
    }
}

fn median(v: &[f32]) -> Option<f32> {
    let mut v = v.to_vec();
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied()
}

fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("EcoPanel").join("bateria.json")
}

impl History {
    pub fn load() -> Self {
        let mut h: Self =
            fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        h.levels.resize(100, (0.0, 0));
        h
    }

    pub fn save(&self) -> io::Result<()> {
        let p = path();
        fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string(self)?)?;
        fs::rename(tmp, p)
    }

    fn cutoff(&self) -> usize {
        // Hacen falta dos apagones: uno solo puede ser un apagado forzado.
        if self.cutoffs.len() < 2 {
            return 0;
        }
        let v: Vec<f32> = self.cutoffs.iter().map(|c| *c as f32).collect();
        median(&v).unwrap_or(0.0) as usize
    }

    /// Energía de cada punto; los que faltan por medir usan la media de los medidos.
    fn model(&self) -> [f32; 100] {
        let seen: Vec<f32> = self.levels.iter().filter(|l| l.1 > 0).map(|l| l.0).collect();
        let declared = median(&self.fulls).unwrap_or(0.0) / 100.0;
        let guess = if seen.len() >= 15 { seen.iter().sum::<f32>() / seen.len() as f32 } else { declared };
        let cut = self.cutoff();
        std::array::from_fn(|i| match self.levels[i] {
            _ if i < cut => 0.0,
            (e, n) if n > 0 => e,
            _ => guess,
        })
    }

    fn learn(&mut self, level: usize, mwh: f32) {
        if (1..=100).contains(&level) {
            let l = &mut self.levels[level - 1];
            l.1 += 1;
            // Media de las últimas veces: se adapta si la batería envejece.
            l.0 += (mwh - l.0) / l.1.min(5) as f32;
        }
    }

    fn average_mw(&self) -> Option<f32> {
        let (mut e, mut t) = (0.0, 0.0);
        for s in self.sessions.iter().filter(|s| s.battery_secs >= 60.0) {
            e += s.used_mwh;
            t += s.battery_secs;
        }
        (t > 0.0).then(|| e / t * 3600.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub percent: f32,
    pub windows: u8,
    pub on_ac: bool,
    pub watts: Option<f32>,
    pub remaining_secs: Option<f32>,
    /// Desde que se abrió el programa, sin contar suspensión.
    pub open_secs: f32,
    pub battery_secs: f32,
    pub used_percent: f32,
    pub session_watts: Option<f32>,
    pub history_watts: Option<f32>,
    pub full_secs: Option<f32>,
    pub sessions: usize,
    pub capacity_mwh: f32,
    /// Puntos del porcentaje ya medidos, de 0 a 100.
    pub learned: usize,
    pub jumps: u32,
}

pub struct Meter {
    pub history: History,
    session: Session,
    session_index: Option<usize>,
    /// Carga de 0 a 1. Se guarda como fracción para que reajustar la capacidad no la haga saltar.
    charge: Option<f32>,
    prev: Option<(f32, Sample)>,
    open_secs: f32,
    settle: f32,
    /// Energía movida sin que cambie la que declara la batería.
    stuck: f32,
    /// Energía gastada desde el último cambio de porcentaje, y si se vio entero.
    spent: f32,
    whole: bool,
    jumps: u32,
}

impl Meter {
    /// `boot` es la hora (Unix) en que arrancó Windows.
    pub fn new(mut history: History, now: u64, boot: u64) -> Self {
        if let Some(l) = &history.last
            && l.discharging
            && !l.clean
            && l.percent <= 30
            && boot > l.unix
        {
            history.cutoffs.push(l.percent);
            let extra = history.cutoffs.len().saturating_sub(7);
            history.cutoffs.drain(..extra);
        }
        Self {
            history,
            session: Session { start: now, ..Default::default() },
            session_index: None,
            charge: None,
            prev: None,
            open_secs: 0.0,
            settle: SETTLE,
            stuck: 0.0,
            spent: 0.0,
            whole: false,
            jumps: 0,
        }
    }

    fn total(&self) -> f32 {
        self.history.model().iter().sum::<f32>().max(1.0)
    }

    /// Carga (de 0 a 1) que debería quedar según el porcentaje de Windows y lo aprendido.
    fn expected(&self, s: &Sample) -> f32 {
        let m = self.history.model();
        let p = s.percent.min(100) as usize;
        let base: f32 = m[..p].iter().sum();
        // Sin haber visto empezar este punto, lo más probable es ir por la mitad.
        let used = if self.whole { self.spent } else if p > 0 && p < 100 { m[p - 1] / 2.0 } else { 0.0 };
        ((base - used) / m.iter().sum::<f32>().max(1.0)).clamp(0.0, 1.0)
    }

    /// `t`: segundos de reloj monótono. `now`: hora Unix.
    pub fn tick(&mut self, t: f32, now: u64, s: Sample) {
        if s.full_mwh > 0.0 && self.history.fulls.last() != Some(&s.full_mwh) {
            self.history.fulls.push(s.full_mwh);
            let extra = self.history.fulls.len().saturating_sub(40);
            self.history.fulls.drain(..extra);
        }
        let total = self.total();
        if self.charge.is_none() {
            let model = self.expected(&s);
            // Sigue donde se quedó si cuadra con lo que dice Windows; si no, empieza de nuevo.
            let saved = self.history.last.as_ref().filter(|l| now.saturating_sub(l.unix) < 12 * 3600).map(|l| l.charge);
            self.charge = Some(saved.filter(|c| (c - model).abs() < 0.08).unwrap_or(model));
        }
        let Some((t0, p)) = self.prev.replace((t, s)) else {
            self.remember(now, &s);
            return;
        };
        let dt = t - t0;
        if dt <= 0.0 {
            return;
        }
        if dt > MAX_GAP {
            // Suspensión: la energía gastada no se vio, así que no se aprende de ella.
            self.whole = false;
            self.spent = 0.0;
            let model = self.expected(&s);
            if (self.charge.unwrap_or(model) - model).abs() > 0.05 {
                self.charge = Some(model);
            }
            self.remember(now, &s);
            return;
        }
        self.open_secs += dt;
        if s.on_ac != p.on_ac {
            self.settle = SETTLE;
            self.whole = false;
            self.spent = 0.0;
        } else {
            self.settle -= dt;
        }

        let mw = match (p.rate_mw, s.rate_mw) {
            (Some(a), Some(b)) if a.signum() == b.signum() => (a + b) as f32 / 2.0,
            (_, Some(b)) => b as f32,
            _ => 0.0,
        };
        let e = mw * dt / 3600.0;
        // La batería dice haber ganado o perdido mucho más de lo que cabe en este tiempo.
        let leap = s.percent.abs_diff(p.percent) >= 3;
        if leap || p.remaining_mwh > 0.0 && (s.remaining_mwh - p.remaining_mwh - e).abs() > total * 0.008 + e.abs() {
            self.jumps += 1;
        }
        // Dato congelado: se gasta energía y la batería sigue declarando la misma. Mientras
        // dure no se corrige con él, pero se sigue midiendo para aprender del salto siguiente.
        self.stuck = if s.remaining_mwh == p.remaining_mwh { self.stuck + e.abs() } else { 0.0 };
        let frozen = self.stuck > total * 0.004;
        if self.settle > 0.0 {
            self.whole = false;
            self.spent = 0.0;
        }

        let discharging = !s.on_ac && mw < 0.0;
        if discharging {
            let used = -e;
            self.session.battery_secs += dt;
            self.session.used_mwh += used;
            if self.settle <= 0.0 {
                self.spent += used;
                if s.percent < p.percent {
                    if self.whole {
                        let steps = (p.percent - s.percent) as usize;
                        for level in s.percent as usize + 1..=p.percent as usize {
                            self.history.learn(level, self.spent / steps as f32);
                        }
                    }
                    self.whole = true;
                    self.spent = 0.0;
                } else if s.percent > p.percent {
                    self.whole = false;
                    self.spent = 0.0;
                }
            }
        } else {
            self.whole = false;
            self.spent = 0.0;
        }

        // Cuenta de energía, con una corrección suave hacia el modelo que nunca invierte el sentido.
        let charge = self.charge.unwrap_or(0.0);
        let de = e / self.total();
        let low = s.percent <= 10;
        // Recién enchufada o desenchufada, el porcentaje de Windows no es de fiar.
        let pull = if frozen || self.settle > 0.0 {
            0.0
        } else {
            (self.expected(&s) - charge) * (dt / if low { 120.0 } else { 900.0 }).min(1.0)
        };
        let room = de.abs() * if low { 3.0 } else { 1.0 };
        let next = if s.percent >= 100 && s.on_ac {
            1.0
        } else if discharging {
            charge + de + pull.clamp(-room, de.abs() * 0.8)
        } else if mw > 0.0 {
            charge + de + pull.clamp(-de.abs() * 0.8, room)
        } else {
            charge
        };
        self.charge = Some(next.clamp(0.0, 1.0));
        self.remember(now, &s);
    }

    fn remember(&mut self, now: u64, s: &Sample) {
        if self.session.battery_secs > 0.0 {
            match self.session_index {
                Some(i) => self.history.sessions[i] = self.session.clone(),
                None => {
                    if self.history.sessions.len() >= MAX_SESSIONS {
                        self.history.sessions.remove(0);
                    }
                    self.history.sessions.push(self.session.clone());
                    self.session_index = Some(self.history.sessions.len() - 1);
                }
            }
        }
        self.history.last = Some(Last {
            unix: now,
            percent: s.percent,
            charge: self.charge.unwrap_or(0.0),
            discharging: !s.on_ac,
            clean: false,
        });
    }

    /// Apagado, suspensión o cierre normales: lo que pase después no es quedarse sin batería.
    pub fn mark_clean(&mut self) {
        if let Some(l) = &mut self.history.last {
            l.clean = true;
        }
    }

    pub fn forget(&mut self) {
        let now = self.session.start;
        *self = Self::new(History::default(), now, 0);
    }

    pub fn reading(&self) -> Option<Reading> {
        let (_, s) = self.prev?;
        let total = self.total();
        let charge = self.charge?;
        let history = self.history.average_mw();
        let (t, e) = (self.session.battery_secs, self.session.used_mwh);
        let now = s.rate_mw.filter(|r| *r < 0).map(|r| -r as f32);
        // La sesión pesa más cuanto más dura; al principio manda el historial.
        let blend = match history.or(now) {
            Some(h) => Some((e * 3600.0 + h * HISTORY_WEIGHT) / (t + HISTORY_WEIGHT)),
            None => None,
        }
        .filter(|p| *p > 100.0);
        Some(Reading {
            percent: charge * 100.0,
            windows: s.percent,
            on_ac: s.on_ac,
            watts: s.rate_mw.map(|r| r as f32 / 1000.0),
            remaining_secs: blend.filter(|_| !s.on_ac).map(|p| charge * total / p * 3600.0),
            open_secs: self.open_secs,
            battery_secs: t,
            used_percent: e / total * 100.0,
            session_watts: (t >= 30.0).then(|| e / t * 3.6),
            history_watts: history.map(|h| h / 1000.0),
            full_secs: history.filter(|h| *h > 100.0).map(|h| total / h * 3600.0),
            sessions: self.history.sessions.iter().filter(|s| s.battery_secs >= 60.0).count(),
            capacity_mwh: total,
            learned: self.history.levels.iter().filter(|l| l.1 > 0).count(),
            jumps: self.jumps,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 10.0;

    /// Porcentaje que diría un Windows descalibrado: casi plano al principio, salto a la
    /// mitad y apagado cuando aún marca un 12 %.
    fn bad_windows(real: f32) -> u8 {
        let p = if real > 0.55 { 70.0 + (real - 0.55) / 0.45 * 30.0 } else { 12.0 + real / 0.55 * 33.0 };
        p.round() as u8
    }

    struct Run {
        worst: f32,
        worst_windows: f32,
        biggest_step: f32,
        rises: u32,
    }

    /// Descarga completa de una batería de 40 Wh que declara 50 Wh.
    fn discharge(history: History, day: u64) -> (History, Run) {
        let start = day * 86_400;
        let mut m = Meter::new(history, start, start);
        let (cap, mut left) = (40_000.0f32, 40_000.0f32);
        let mut r = Run { worst: 0.0, worst_windows: 0.0, biggest_step: 0.0, rises: 0 };
        let (mut i, mut prev) = (0u32, None::<f32>);
        while left > 0.0 {
            let mw = 24_000.0 + 8_000.0 * (i as f32 / 40.0).sin();
            let real = left / cap;
            let w = bad_windows(real);
            let s = Sample {
                on_ac: false,
                percent: w,
                rate_mw: Some(-mw as i32),
                remaining_mwh: w as f32 * 500.0 + real * 10.0,
                full_mwh: 50_000.0,
            };
            m.tick(i as f32 * DT, start + (i as f32 * DT) as u64, s);
            let p = m.reading().unwrap().percent;
            r.worst = r.worst.max((p - real * 100.0).abs());
            r.worst_windows = r.worst_windows.max((w as f32 - real * 100.0).abs());
            if let Some(q) = prev {
                r.biggest_step = r.biggest_step.max(q - p);
                r.rises += (p > q + 0.01) as u32;
            }
            prev = Some(p);
            left -= mw * DT / 3600.0;
            i += 1;
        }
        (m.history, r)
    }

    #[test]
    fn aprende_y_baja_en_linea_recta() {
        let mut h = History::default();
        let mut runs = Vec::new();
        for day in 1..=5 {
            let (next, r) = discharge(h, day);
            println!(
                "descarga {day}: error {:.1} (Windows {:.1}), paso max {:.2}, subidas {}",
                r.worst, r.worst_windows, r.biggest_step, r.rises
            );
            h = next;
            runs.push(r);
        }
        let last = runs.last().unwrap();
        assert!(last.worst < 4.0, "error {}", last.worst);
        assert!(last.worst_windows > 10.0);
        assert!(runs.iter().all(|r| r.biggest_step < 1.0 && r.rises == 0));
        assert!(h.cutoff() >= 12);
    }

    #[test]
    fn enchufar_no_provoca_saltos() {
        // Datos reales: al conectar, la batería "ganó" 1.370 mWh en 5 s.
        let mut m = Meter::new(History::default(), 0, 0);
        let s = |on_ac, percent, rate, rem, full| Sample { on_ac, percent, rate_mw: Some(rate), remaining_mwh: rem, full_mwh: full };
        for i in 0..12 {
            m.tick(i as f32 * 5.0, 0, s(false, 75, -29_000, 34_370.0 - i as f32 * 40.0, 45_490.0));
        }
        let before = m.reading().unwrap().percent;
        m.tick(60.0, 0, s(true, 76, 51_753, 35_660.0, 46_870.0));
        m.tick(65.0, 0, s(true, 77, 38_165, 35_930.0, 46_870.0));
        let r = m.reading().unwrap();
        assert!((r.percent - before).abs() < 1.0, "{} -> {}", before, r.percent);
        // Y al desconectar, Windows cayó de 78 % a 71 % en 5 s.
        m.tick(70.0, 0, s(true, 78, 40_157, 36_480.0, 46_870.0));
        let before = m.reading().unwrap().percent;
        m.tick(75.0, 0, s(false, 71, -34_438, 36_520.0, 51_560.0));
        let r = m.reading().unwrap();
        assert!((r.percent - before).abs() < 1.0, "{} -> {}", before, r.percent);
        assert!(r.jumps >= 2);
    }

    #[test]
    fn un_porcentaje_congelado_no_frena_el_medidor() {
        // Datos reales: 71 % fijo durante minutos gastando 30 W.
        let mut m = Meter::new(History::default(), 0, 0);
        let s = Sample { on_ac: false, percent: 71, rate_mw: Some(-30_000), remaining_mwh: 36_520.0, full_mwh: 51_560.0 };
        m.tick(0.0, 0, s);
        let before = m.reading().unwrap().percent;
        for i in 1..=120 {
            m.tick(i as f32 * 10.0, 0, s);
        }
        let used = before - m.reading().unwrap().percent;
        // 20 min a 30 W son 10 Wh de 51,56.
        assert!((used - 19.4).abs() < 0.3, "{used}");
    }

    #[test]
    fn la_suspension_no_cuenta() {
        let mut m = Meter::new(History::default(), 0, 0);
        let s = Sample { on_ac: false, percent: 80, rate_mw: Some(-20_000), remaining_mwh: 36_000.0, full_mwh: 45_000.0 };
        m.tick(0.0, 0, s);
        m.tick(10.0, 10, s);
        m.tick(4000.0, 4000, s);
        m.tick(4010.0, 4010, s);
        let r = m.reading().unwrap();
        assert_eq!((r.open_secs, r.battery_secs), (20.0, 20.0));
    }

    #[test]
    fn el_promedio_pondera_por_tiempo() {
        let mut h = History { fulls: vec![40_000.0], ..Default::default() };
        // 1 h a 10 W y 3 h a 30 W: la media real es 25 W, no 20.
        h.sessions.push(Session { start: 1, battery_secs: 3600.0, used_mwh: 10_000.0 });
        h.sessions.push(Session { start: 2, battery_secs: 10_800.0, used_mwh: 90_000.0 });
        assert!((h.average_mw().unwrap() - 25_000.0).abs() < 1.0);
    }

    #[test]
    fn un_apagado_normal_no_es_quedarse_sin_bateria() {
        let last = |clean| Some(Last { unix: 100, percent: 14, charge: 0.0, discharging: true, clean });
        let m = Meter::new(History { last: last(true), ..Default::default() }, 900, 500);
        assert!(m.history.cutoffs.is_empty());
        let m = Meter::new(History { last: last(false), ..Default::default() }, 900, 500);
        assert_eq!(m.history.cutoffs, vec![14]);
        // Se cerró EcoPanel, pero Windows no se reinició.
        let m = Meter::new(History { last: last(false), ..Default::default() }, 900, 50);
        assert!(m.history.cutoffs.is_empty());
    }
}
