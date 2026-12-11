//! Заглушка движка gwnum (фича `gwnum`, по умолчанию выключена).
//!
//! # Что здесь должно быть
//!
//! [gwnum](https://www.mersenneforum.org/gwnum/) — библиотека George Woltman,
//! на которой работают Prime95 и LLR. Она ведёт арифметику в FFT на числах
//! с плавающей точкой, написанном на ассемблере (SSE2/AVX/AVX-512), и знает
//! «изнутри» модуль вида `k·2^n ± 1`: перенос, свёртка и редукция по такому
//! модулю выполняются одним проходом, без деления длинных чисел.
//!
//! План подключения:
//!
//! 1. **Сборка.** gwnum распространяется исходниками (`gwnum/`, `pfgw/`,
//!    `linux64/` и т. п.) и собирается GCC/make. Для проекта это значит, что
//!    движок доступен только под тот же GNU-тулчейн, что нужен GMP
//!    (`stable-x86_64-pc-windows-gnu` + MSYS2 на Windows, gcc на Linux).
//!    Сборка оформляется в `build.rs` под фичей `gwnum`: `cc`-скрипт компилирует
//!    `gwnum.c`, `gwnum-avx.c`, `mulmod.c` … и привязывает результат к crate.
//!    Новая обязательная зависимость при этом не нужна: `build.rs` может
//!    вызвать компилятор напрямую через `std::process::Command`.
//! 2. **FFI-привязки.** `extern "C"` к нужному подмножеству API:
//!    - `gwnum_alloc` / `gwnum_free` / `gwnum_init` — выделение и инициализация;
//!    - `gi_initset` с моделью FFT и настройками `k·2^n + 1` / `k·2^n − 1`;
//!    - `gi_square` / `gi_mulsub` / `gi_subsq` — квадрат и вычитание константы;
//!    - `gi_copy` / `gi_set_ui` / `gi_isdone` — сравнение с нулём;
//!    - `gi_set_bits` / `gi_get_bits` — загрузка и выгрузка состояния.
//! 3. **Модель FFT.** Размер FFT (число полос в `gi_d`-структуре) подбирается
//!    по n и k. Если данных влезло больше, чем FFT может переварить,
//!    gwnum поднимает `GWNUM_FFT_TOO_SMALL` — это ровно тот случай, когда
//!    `ModEngine` обязан вернуть [`crate::engine::EngineError::Roundoff`],
//!    а не выдавать вердикт.
//! 4. **Отличия от GMP.** gwnum считает по модулю, на который инициализирована
//!    структура; модуль задаёт константы `k`, `n` и знак. Поэтому
//!    [`crate::engine::ModEngine::init`] должен копировать модуль из состояния
//!    в gwnum, а `square_sub_many` — вызвать `gi_subsq` `count` раз подряд,
//!    не выгружая состояние. `to_integer` нужен только для контрольных точек
//!    и итогового сравнения с нулём.
//!
//! Сейчас движок не реализован: любой вызов паникует. Флаг
//! `--engine gwnum` при сборке без этой фичи печатает понятную ошибку.

use super::{EngineError, ModEngine};
use rug::Integer;

/// Публичный фасад: только флаг `--engine gwnum` и doc-комментарий.
#[derive(Clone, Copy, Debug, Default)]
pub struct GwnumEngine;

impl GwnumEngine {
    pub fn new() -> Self {
        Self
    }
}

impl ModEngine for GwnumEngine {
    type State = Integer;

    fn name(&self) -> &'static str {
        "gwnum"
    }

    fn init(&mut self, _x: &Integer) -> Result<Self::State, EngineError> {
        unimplemented!("gwnum: FFI-привязки и сборка C-библиотеки — см. doc-комментарий модуля")
    }

    fn modulus(&self) -> &Integer {
        unimplemented!("gwnum: модуль хранится внутри структуры gwnum")
    }

    fn square_sub(&mut self, _a: &mut Self::State, _c: u32) {
        unimplemented!("gwnum: gi_subsq")
    }

    fn mul_sub(&mut self, _a: &mut Self::State, _b: &Self::State, _c: u32) {
        unimplemented!("gwnum: gi_mulsub")
    }

    fn square_sub_many(&mut self, _a: &mut Self::State, _c: u32, _count: u64) {
        unimplemented!("gwnum: count вызовов gi_subsq без выгрузки состояния")
    }

    fn to_integer(&mut self, _a: &Self::State) -> Integer {
        unimplemented!("gwnum: gi_get_bits")
    }

    fn is_zero(&mut self, _a: &Self::State) -> bool {
        unimplemented!("gwnum: gi_isdone")
    }
}
