//! Сменный движок арифметики по модулю.
//!
//! Тесты Люка–Лемера, Прота и LLR состоят из длинной последовательности
//! одинаковых шагов «возвести в квадрат, вычесть малую константу, взять
//! остаток по N». Именно этот шаг ускоряют другие движки (gwnum через FFI,
//! GPU), поэтому тесты не держат [`rug::Integer`] внутри цикла: они работают
//! через трейт [`ModEngine`], а конкретный движок выбирается флагом
//! `--engine`.
//!
//! Сейчас работает один движок — [`GmpEngine`] поверх [`crate::arith::ModRing`]
//! со всеми его режимами редукции. Модули `gwnum` и `gpu` — заглушки под
//! cargo-фичами, выключенными по умолчанию.
//!
//! [`ModEngine::square_sub_many`] обязателен именно как пакетный: GPU-движку
//! нужно выполнять много итераций, не возвращая данные на процессор после
//! каждой — пересылка между картой и процессором главное узкое место.

mod gmp;
#[cfg(feature = "gpu")]
pub mod gpu;
#[cfg(feature = "gwnum")]
pub mod gwnum;

pub use gmp::GmpEngine;

use crate::arith::{PowMethod, ReductionMode, RingConfig};
use rug::Integer;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Типизированная ошибка движка. Тесты не проглатывают такие ошибки,
/// а возвращают их наверх и не выдают вердикт.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
    /// Не удалось выделить память под состояние.
    OutOfMemory(String),
    /// Движок или устройство недоступны.
    Unavailable(String),
    /// Ошибка округления превышена — нужен FFT больше (дробный FFT).
    Roundoff(String),
    /// Движок не реализован, не собран или не поддерживает операцию.
    NotSupported(String),
    /// Некорректные параметры теста (например, показатель вне диапазона).
    Invalid(String),
    /// Движок не сошёлся: редукция не сошлась, неверные параметры.
    Internal(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::OutOfMemory(m) => write!(f, "не хватает памяти: {m}"),
            EngineError::Unavailable(m) => write!(f, "движок недоступен: {m}"),
            EngineError::Roundoff(m) => write!(f, "ошибка округления превышена: {m}; нужен FFT больше"),
            EngineError::NotSupported(m) => write!(f, "движок не поддерживает операцию: {m}"),
            EngineError::Invalid(m) => write!(f, "некорректные параметры: {m}"),
            EngineError::Internal(m) => write!(f, "внутренняя ошибка движка: {m}"),
        }
    }
}

impl std::error::Error for EngineError {}

pub type EngineResult<T> = Result<T, EngineError>;

/// Арифметика по модулю N для длинных последовательностей шагов.
pub trait ModEngine {
    /// Состояние по модулю N в `[0, N)`. У GPU может быть удалённый буфер.
    type State;

    fn name(&self) -> &'static str;

    /// Начальное состояние `x mod N`.
    fn init(&mut self, x: &Integer) -> EngineResult<Self::State>;

    /// Модуль N.
    fn modulus(&self) -> &Integer;

    /// `a = a·a − c (mod N)`, `c` — малая неотрицательная константа.
    fn square_sub(&mut self, a: &mut Self::State, c: u32);

    /// `a = a·b − c (mod N)`.
    fn mul_sub(&mut self, a: &mut Self::State, b: &Self::State, c: u32);

    /// `count` подряд идущих шагов [`ModEngine::square_sub`].
    fn square_sub_many(&mut self, a: &mut Self::State, c: u32, count: u64) {
        for _ in 0..count {
            self.square_sub(a, c);
        }
    }

    /// Выгрузка состояния (для сравнений и контрольных точек).
    fn to_integer(&mut self, a: &Self::State) -> Integer;

    fn is_zero(&mut self, a: &Self::State) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum EngineKind {
    /// GMP через ModRing (единственный реализованный движок).
    Gmp,
    /// gwnum: FFT на числах с плавающей точкой (заглушка, фича `gwnum`).
    Gwnum,
    /// GPU: состояние живёт на карте всю пачку итераций (заглушка, фича `gpu`).
    Gpu,
}

impl EngineKind {
    pub fn name(self) -> &'static str {
        match self {
            EngineKind::Gmp => "gmp",
            EngineKind::Gwnum => "gwnum",
            EngineKind::Gpu => "gpu",
        }
    }

    /// Проверка `--engine`: выбранный движок должен быть собран и доступен.
    /// Молча подставлять другой движок нельзя.
    pub fn ensure_available(self) -> EngineResult<()> {
        match self {
            EngineKind::Gmp => Ok(()),
            EngineKind::Gwnum => Err(if cfg!(feature = "gwnum") {
                EngineError::Unavailable(
                    "движок gwnum собран, но FFI-привязки к C-библиотеке ещё не реализованы \
                     (src/engine/gwnum.rs)"
                        .into(),
                )
            } else {
                EngineError::Unavailable(
                    "движок gwnum не собран: пересоберите проект с --features gwnum \
                     (GNU-тулчейн и C-библиотека gwnum)"
                        .into(),
                )
            }),
            EngineKind::Gpu => Err(if cfg!(feature = "gpu") {
                EngineError::Unavailable(
                    "движок gpu собран, но ядро для карты ещё не реализовано (src/engine/gpu.rs)".into(),
                )
            } else {
                EngineError::Unavailable("движок gpu не собран: пересоберите проект с --features gpu".into())
            }),
        }
    }
}

impl fmt::Display for EngineKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Размер пачки итераций по умолчанию.
pub const DEFAULT_BATCH: u64 = 1000;
/// Чаще этого прогресс не печатается.
pub const PROGRESS_INTERVAL: Duration = Duration::from_secs(1);
/// Короче этого прогоны прогресс не показывают.
pub const PROGRESS_MIN_STEPS: u64 = 10_000;

/// Флаги командной строки, переведённые в модель движения.
#[derive(Clone, Debug)]
pub struct RunConfig {
    pub engine: EngineKind,
    /// Пробное деление на простые до этой границы (0 — отключить).
    pub trial_limit: u32,
    pub reduction: ReductionMode,
    pub pow: PowMethod,
    /// Размер пачки итераций.
    pub batch: u64,
    /// Печатать прогресс в stderr.
    pub progress: bool,
    pub checkpoint: Option<CheckpointConfig>,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            engine: EngineKind::Gmp,
            trial_limit: 0,
            reduction: ReductionMode::Auto,
            pow: PowMethod::Window,
            batch: DEFAULT_BATCH,
            progress: false,
            checkpoint: None,
        }
    }
}

impl RunConfig {
    pub fn ring(&self) -> RingConfig {
        RingConfig {
            reduction: self.reduction,
            pow: self.pow,
        }
    }
}

/// Контрольная точка: файл и период записи.
#[derive(Clone, Debug)]
pub struct CheckpointConfig {
    pub path: PathBuf,
    pub every: Duration,
}

impl CheckpointConfig {
    pub fn new(path: impl AsRef<Path>, every: Duration) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            every,
        }
    }
}

/// Содержимое файла контрольной точки (не JSON, а простой текст):
///
/// ```text
/// primelib-checkpoint 1
/// form lucas-lehmer
/// params p=127
/// iteration 42
/// total 125
/// state 7714790161143...
/// checksum 3f1a...
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub form: String,
    pub params: Vec<(String, String)>,
    pub iteration: u64,
    pub total: u64,
    pub state: Integer,
    pub checksum: String,
}

const CHECKPOINT_HEADER: &str = "primelib-checkpoint 1";

impl Checkpoint {
    /// Контрольная сумма — FNV-1a по всем полям, кроме самой суммы.
    pub fn checksum_of(
        form: &str,
        params: &[(String, String)],
        iteration: u64,
        total: u64,
        state: &Integer,
    ) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |s: &str| {
            for b in s.as_bytes() {
                h ^= *b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            h ^= 0xff;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        eat(form);
        for (k, v) in params {
            eat(k);
            eat(v);
        }
        eat(&iteration.to_string());
        eat(&total.to_string());
        eat(&state.to_string());
        format!("{h:016x}")
    }

    pub fn new(
        form: impl Into<String>,
        params: Vec<(String, String)>,
        iteration: u64,
        total: u64,
        state: Integer,
    ) -> Self {
        let form = form.into();
        let checksum = Self::checksum_of(&form, &params, iteration, total, &state);
        Self {
            form,
            params,
            iteration,
            total,
            state,
            checksum,
        }
    }

    pub fn render(&self) -> String {
        let params = self
            .params
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "{CHECKPOINT_HEADER}\nform {}\nparams {params}\niteration {}\ntotal {}\nstate {}\nchecksum {}\n",
            self.form, self.iteration, self.total, self.state, self.checksum
        )
    }

    /// Разбор с проверкой контрольной суммы.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        if lines.next() != Some(CHECKPOINT_HEADER) {
            return Err("неизвестный формат файла".into());
        }
        let mut form = None;
        let mut params = Vec::new();
        let mut iteration = None;
        let mut total = None;
        let mut state = None;
        let mut checksum = None;
        for line in lines.map(str::trim).filter(|l| !l.is_empty()) {
            let Some((key, value)) = line.split_once(' ') else {
                return Err(format!("строка без значения: «{line}»"));
            };
            match key {
                "form" => form = Some(value.to_string()),
                "params" => {
                    for item in value.split_whitespace() {
                        let Some((k, v)) = item.split_once('=') else {
                            return Err(format!("параметр без «=»: «{item}»"));
                        };
                        params.push((k.to_string(), v.to_string()));
                    }
                }
                "iteration" => iteration = Some(value.parse::<u64>().map_err(|e| e.to_string())?),
                "total" => total = Some(value.parse::<u64>().map_err(|e| e.to_string())?),
                "state" => state = Some(Integer::from_str_radix(value, 10).map_err(|e| e.to_string())?),
                "checksum" => checksum = Some(value.to_string()),
                other => return Err(format!("неизвестное поле «{other}»")),
            }
        }
        let (form, iteration, total, state, checksum) = match (form, iteration, total, state, checksum) {
            (Some(f), Some(i), Some(t), Some(s), Some(c)) => (f, i, t, s, c),
            _ => return Err("в файле не хватает полей".into()),
        };
        let expect = Self::checksum_of(&form, &params, iteration, total, &state);
        if expect != checksum {
            return Err(format!("контрольная сумма не совпала: {checksum} ≠ {expect}"));
        }
        Ok(Self {
            form,
            params,
            iteration,
            total,
            state,
            checksum,
        })
    }

    /// Атомарная запись: сначала временный файл, затем переименование.
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.render())?;
        std::fs::rename(&tmp, path)
    }

    /// Читает файл, если он есть.
    pub fn load(path: &Path) -> Option<Result<Self, String>> {
        let text = std::fs::read_to_string(path).ok()?;
        Some(Self::parse(&text))
    }
}

/// Результат поиска контрольной точки для продолжения.
#[derive(Debug, Default)]
pub struct Resume {
    pub point: Option<Checkpoint>,
    /// Почему точка не подошла (печатается как предупреждение).
    pub warning: Option<String>,
}

impl Resume {
    /// Номер уже пройденной итерации (0 — начинаем с начала).
    pub fn done(&self) -> u64 {
        self.point.as_ref().map(|p| p.iteration).unwrap_or(0)
    }
}

/// Ищет контрольную точку, пригодную для продолжения этого теста.
/// Отсутствие файла — обычный первый запуск, а не ошибка.
pub fn resume_from(run: &RunConfig, form: &str, params: &[(String, String)], total: u64) -> Resume {
    let Some(cp) = &run.checkpoint else {
        return Resume::default();
    };
    if !cp.path.exists() {
        return Resume::default();
    }
    let text = match std::fs::read_to_string(&cp.path) {
        Ok(t) => t,
        Err(e) => {
            return Resume {
                point: None,
                warning: Some(format!(
                    "не удалось прочитать {}: {e}; тест начнётся заново",
                    cp.path.display()
                )),
            }
        }
    };
    let point = match Checkpoint::parse(&text) {
        Ok(p) => p,
        Err(e) => {
            return Resume {
                point: None,
                warning: Some(format!(
                    "{} непригоден: {e}; тест начнётся заново",
                    cp.path.display()
                )),
            }
        }
    };
    let mismatch = if point.form != form || sorted(&point.params) != sorted(params) {
        Some("относится к другим параметрам")
    } else if point.total != total || point.iteration >= total {
        Some("сделана для другой длины цикла")
    } else {
        None
    };
    match mismatch {
        Some(why) => Resume {
            point: None,
            warning: Some(format!(
                "контрольная точка {} {why}; тест начнётся заново",
                cp.path.display()
            )),
        },
        None => Resume {
            point: Some(point),
            warning: None,
        },
    }
}

fn sorted(params: &[(String, String)]) -> Vec<(String, String)> {
    let mut v = params.to_vec();
    v.sort();
    v
}

/// Ход главного цикла: печатает прогресс и пишет контрольные точки
/// между пачками шагов.
pub struct Driver<'a> {
    engine: &'a mut dyn ModEngine<State = Integer>,
    run: &'a RunConfig,
    label: String,
    form: String,
    params: Vec<(String, String)>,
    total: u64,
    done: u64,
    started: Instant,
    last_report: Instant,
    last_write: Instant,
}

impl<'a> Driver<'a> {
    pub fn new(
        engine: &'a mut dyn ModEngine<State = Integer>,
        run: &'a RunConfig,
        label: impl Into<String>,
        form: &str,
        params: Vec<(String, String)>,
        total: u64,
        done: u64,
    ) -> Self {
        let now = Instant::now();
        Self {
            engine,
            run,
            label: label.into(),
            form: form.to_string(),
            params,
            total,
            done,
            started: now,
            last_report: now,
            last_write: now,
        }
    }

    pub fn done(&self) -> u64 {
        self.done
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    /// Сколько шагов ещё осталось.
    pub fn left(&self) -> u64 {
        self.total.saturating_sub(self.done)
    }

    /// Выполняет не больше `count` шагов `a = a² − c` пачками.
    pub fn advance(&mut self, a: &mut Integer, c: u32, count: u64) -> EngineResult<()> {
        let mut left = count.min(self.left());
        while left > 0 {
            let take = self.run.batch.min(left);
            self.engine.square_sub_many(a, c, take);
            self.done += take;
            left -= take;
            self.after_batch(a)?;
        }
        Ok(())
    }

    /// Выгрузка состояния движка.
    pub fn to_integer(&mut self, a: &Integer) -> Integer {
        self.engine.to_integer(a)
    }

    fn after_batch(&mut self, a: &Integer) -> EngineResult<()> {
        // Прогресс нужен только долгим прогонам: на коротких он мешает.
        let worth_reporting = self.total > PROGRESS_MIN_STEPS;
        if self.run.progress
            && worth_reporting
            && self.last_report.elapsed() >= PROGRESS_INTERVAL
            && self.done < self.total
        {
            self.last_report = Instant::now();
            eprintln!("{}", self.line());
        }
        if let Some(cp) = &self.run.checkpoint {
            if self.last_write.elapsed() >= cp.every {
                self.write_checkpoint(a)?;
            }
        }
        Ok(())
    }

    fn line(&self) -> String {
        let frac = if self.total == 0 {
            1.0
        } else {
            self.done as f64 / self.total as f64
        };
        let elapsed = self.started.elapsed().as_secs_f64();
        let eta = if self.done == 0 || frac >= 1.0 {
            0.0
        } else {
            elapsed * (1.0 - frac) / frac
        };
        format!(
            "{}: итерация {} / {} ({:.1}%), прошло {}, ETA {}",
            self.label,
            self.done,
            self.total,
            frac * 100.0,
            format_secs(elapsed),
            format_secs(eta)
        )
    }

    /// Пишет контрольную точку сейчас.
    pub fn write_checkpoint(&mut self, a: &Integer) -> EngineResult<()> {
        let Some(cp) = &self.run.checkpoint else {
            return Ok(());
        };
        let point = Checkpoint::new(
            self.form.clone(),
            self.params.clone(),
            self.done,
            self.total,
            a.clone(),
        );
        point
            .write(&cp.path)
            .map_err(|e| EngineError::Internal(format!("не удалось записать {}: {e}", cp.path.display())))?;
        self.last_write = Instant::now();
        Ok(())
    }
}

/// Полный цикл теста с постоянным вычитанием: старт → `steps` шагов
/// `S = S² − c`. Возвращает последнее значение и признак продолжения.
pub fn constant_loop(
    engine: &mut GmpEngine,
    run: &RunConfig,
    label: &str,
    form: &str,
    params: Vec<(String, String)>,
    start: &Integer,
    c: u32,
    steps: u64,
    resume: &Resume,
) -> EngineResult<(Integer, bool)> {
    let mut s = engine.init(start)?;
    let resumed = resume.point.is_some();
    if let Some(point) = &resume.point {
        s = engine.init(&point.state)?;
    }
    let mut driver = Driver::new(engine, run, label, form, params, steps, resume.done());
    driver.advance(&mut s, c, steps - resume.done())?;
    Ok((engine.to_integer(&s), resumed))
}

fn format_secs(s: f64) -> String {
    if s < 90.0 {
        format!("{s:.0} с")
    } else if s < 5400.0 {
        format!("{:.1} мин", s / 60.0)
    } else {
        format!("{:.2} ч", s / 3600.0)
    }
}
