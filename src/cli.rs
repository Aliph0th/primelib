use clap::{Args, Parser, Subcommand};
use primelib::arith::{PowMethod, ReductionMode};
use primelib::engine::EngineKind;
use primelib::primality::lucas::{LucasKind, ParamMethod};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "primelib",
    version,
    about = "Проверка чисел на простоту: Миллер–Рабин, BPSW, Люка–Лемера, Прота и LLR"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    #[command(visible_alias = "miller-rabin")]
    Mr(MrArgs),
    #[command(visible_alias = "baillie-psw")]
    Bpsw(BpswArgs),
    #[command(visible_alias = "ll")]
    LucasLehmer(LlArgs),
    Proth(ProthArgs),
    Llr(LlrArgs),
    Special(SpecialCmdArgs),
}

#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct InputArgs {
    #[arg(short = 'n', long, allow_hyphen_values = true)]
    pub number: Option<String>,
    #[arg(short = 'f', long)]
    pub file: Option<PathBuf>,
}

#[derive(Args)]
pub struct CommonArgs {
    /// Пробное деление на простые до этой границы (0 — отключить)
    #[arg(long, default_value_t = 10_000, value_parser = clap::value_parser!(u32).range(0..=100_000_000))]
    pub trial_limit: u32,
    /// Способ взятия остатка по модулю n
    #[arg(long, value_enum, default_value_t = ReductionMode::Auto)]
    pub reduction: ReductionMode,
    /// Реализация модульного возведения в степень
    #[arg(long, value_enum, default_value_t = PowMethod::Window)]
    pub powm: PowMethod,
    /// Потоков для параллельных раундов (0 — по числу ядер)
    #[arg(short = 'j', long, default_value_t = 0)]
    pub threads: usize,
    /// Seed генератора случайных оснований (по умолчанию — от времени)
    #[arg(long)]
    pub seed: Option<u64>,
    /// Вывод в JSON
    #[arg(long, conflicts_with = "quiet")]
    pub json: bool,
    /// Вывести только prime / probable_prime / not_prime
    #[arg(short, long)]
    pub quiet: bool,
    /// Печатать число полностью, даже если оно длинное
    #[arg(long)]
    pub show_number: bool,
}

/// Флаги, общие для трёх «особых» тестов: движок, пачки, прогресс,
/// контрольные точки.
#[derive(Args)]
pub struct SpecialFlags {
    /// Движок арифметики по модулю
    #[arg(long, value_enum, default_value_t = EngineKind::Gmp)]
    pub engine: EngineKind,
    /// Итераций между печатью прогресса и контрольными точками
    #[arg(
        long,
        default_value_t = primelib::engine::DEFAULT_BATCH,
        value_parser = clap::value_parser!(u64).range(1..)
    )]
    pub batch: u64,
    /// Не печатать прогресс в stderr
    #[arg(long)]
    pub no_progress: bool,
    /// Файл контрольной точки: продолжение длинного теста
    #[arg(long, value_name = "FILE")]
    pub checkpoint: Option<PathBuf>,
    /// Период записи контрольной точки, секунд (0 — после каждой пачки)
    #[arg(
        long,
        default_value_t = 300,
        value_parser = clap::value_parser!(u64)
    )]
    pub checkpoint_every: u64,
}

#[derive(Args)]
pub struct MrArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    /// Число случайных оснований (по умолчанию 20, если основания не заданы иначе)
    #[arg(short, long)]
    pub rounds: Option<usize>,
    /// Явные основания через запятую: --bases 2,3,5 (можно выражения)
    #[arg(short, long, value_delimiter = ',')]
    pub bases: Vec<String>,
    /// Добавить первые K простых чисел как основания
    #[arg(long, default_value_t = 0)]
    pub prime_bases: usize,
    /// Не подставлять детерминированный набор оснований для n < 3.3·10^24
    #[arg(long)]
    pub no_deterministic: bool,
}

#[derive(Args)]
pub struct BpswArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    /// Вид теста Лукаса
    #[arg(long, value_enum, default_value_t = LucasKind::Strong)]
    pub lucas: LucasKind,
    /// Выбор параметров P, Q для обычного и сильного теста
    #[arg(long, value_enum, default_value_t = ParamMethod::Selfridge)]
    pub params: ParamMethod,
    /// Доп. проверки: V_{n+1} ≡ 2Q и критерий Эйлера для Q
    #[arg(long)]
    pub strengthen: bool,
    /// Основание первого этапа (Миллер–Рабин)
    #[arg(long, default_value = "2")]
    pub mr_base: String,
    /// Дополнительные раунды Миллера–Рабина со случайными основаниями
    #[arg(long, default_value_t = 0)]
    pub extra_rounds: usize,
}

/// Люка–Лемер: число задаётся как N = 2^p − 1 либо прямо показателем p.
#[derive(Args)]
pub struct LlArgs {
    /// Число или выражение
    #[arg(short = 'n', long, allow_hyphen_values = true)]
    pub number: Option<String>,
    /// Файл с числом или выражением («-» — стандартный ввод)
    #[arg(short = 'f', long)]
    pub file: Option<PathBuf>,
    /// Показатель p для N = 2^p − 1 (вместо -n/-f)
    #[arg(long, value_name = "P", conflicts_with_all = ["number", "file"])]
    pub exponent: Option<u64>,
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(flatten)]
    pub special: SpecialFlags,
    /// Предел перебора j в делителях q = 2·j·p + 1 (0 — отключить)
    #[arg(long, default_value_t = primelib::primality::lucas_lehmer::DEFAULT_FACTOR_LIMIT)]
    pub factor_limit: u64,
}

#[derive(Args)]
pub struct ProthArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(flatten)]
    pub special: SpecialFlags,
    /// Лимит попыток подобрать основание a
    #[arg(
        long,
        default_value_t = primelib::primality::proth::DEFAULT_MAX_BASES,
        value_parser = clap::value_parser!(usize)
    )]
    pub max_bases: usize,
}

#[derive(Args)]
pub struct LlrArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(flatten)]
    pub special: SpecialFlags,
}

#[derive(Args)]
pub struct SpecialCmdArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(flatten)]
    pub special: SpecialFlags,
    /// Лимит попыток подобрать основание a (только для Прота)
    #[arg(long, default_value_t = primelib::primality::proth::DEFAULT_MAX_BASES)]
    pub max_bases: usize,
    /// Предел перебора j в делителях Мерсенна
    #[arg(long, default_value_t = primelib::primality::lucas_lehmer::DEFAULT_FACTOR_LIMIT)]
    pub factor_limit: u64,
}
