use clap::{Args, Parser, Subcommand};
use primelib::arith::{PowMethod, ReductionMode};
use primelib::primality::lucas::{LucasKind, ParamMethod};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "primelib",
    version,
    about = "Проверка чисел на простоту: Миллер–Рабин и Baillie–PSW"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Тест Миллера–Рабина
    #[command(visible_alias = "miller-rabin")]
    Mr(MrArgs),
    /// Тест Baillie–PSW: Миллер–Рабин по одному основанию + тест Лукаса
    #[command(visible_alias = "baillie-psw")]
    Bpsw(BpswArgs),
}

#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct InputArgs {
    /// Число или выражение: 1000003, 0xFF, 2^127-1, 3*2^1000+1
    #[arg(short = 'n', long, allow_hyphen_values = true)]
    pub number: Option<String>,
    /// Файл с числом или выражением («-» — стандартный ввод)
    #[arg(short = 'f', long)]
    pub file: Option<PathBuf>,
}

#[derive(Args)]
pub struct CommonArgs {
    #[command(flatten)]
    pub input: InputArgs,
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

#[derive(Args)]
pub struct MrArgs {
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
