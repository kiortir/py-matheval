# Дизайн: Газ-метринг стек-машины (опциональный параметр gas)

Дата: 2026-08-28
Статус: согласован с пользователем

## Контекст

`py_matheval` — Rust-расширение (pyo3 + lalrpop + rust_decimal): грамматика → AST → байткод → стековая VM (`run()` в src/vm/vm.rs). API: `CompiledExpression(expr).evaluate(vars)`. Все паники устранены (OverflowError/ZeroDivisionError/RuntimeError/ValueError), 69 тестов зелёные.

Новая потребность: ограничение стоимости вычисления — опциональный параметр API, останавливающий VM при исчерпании лимита. Мотив: единственный опкод, чьё реальное время растёт со значением операнда, — `^` (`powd` итеративен: `1^1000000` ≈ миллион умножений) — вектор DoS. Остальные опкоды O(1) над фиксированными 96-битными Decimal: величина чисел не удорожает исполнение, газ масштабируется только там, где масштабируется работа.

Решения пользователя:

- Модель тарификации — дифференцированная (вариант A): лёгкие опкоды 1, арифметика и вызовы 3, степень пропорциональна модулю экспоненты.
- При исчерпании — отдельный класс исключения `GasExhaustedError`, экспортируемый из модуля (вариант B).
- Архитектура — подход 1: `GasMeter` в `src/vm/gas.rs` (пустой стаб с исходного скелета; даже не объявлен в `mod.rs`).
- Статическая оценка на компиляции отклонена: цена `^` зависит от рантайм-значения экспоненты; тернарник считает обе ветки; «остановить машину» — рантайм-семантика по определению.

## Дизайн

### 1. API (`src/runtime/expr.rs`)

```python
expr.evaluate(vars: dict | None = None, gas: int | None = None) -> Decimal
```

- `gas=None` (умолчание) — лимит отключён, метринг не выполняется вовсе; поведение и стоимость существующих вызовов не меняются (полная обратная совместимость).
- `gas` — целое ≥ 0. `gas < 0` → `ValueError("gas must be non-negative")` на границе pyo3 до запуска VM.
- `gas=0` — валиден, исчерпание на первой же инструкции (любой непустой байткод).
- Сигнатура pyo3: `#[pyo3(signature = (vars=None, gas=None))]`, параметр `gas: Option<i64>`, внутри `u64::try_from` после валидации.

### 2. Тарификация (списание ДО исполнения, EVM-стиль)

| Опкод | Цена |
|---|---|
| PushConst, LoadVar, Jump, JumpIfFalse | 1 |
| And, Or, Not, Eq, Ne, Lt, Le, Gt, Ge, Neg, Pos | 1 |
| Add, Sub, Mul, Div, FloorDiv, Mod | 3 |
| Call | 3 |
| Pow | 1 + ⌈\|b\|⌉, где b — экспонента (вершина стека) |

- Проверка и списание в начале итерации цикла VM, инструкция с непокрытой ценой не выполняется.
- Для Pow экспонента — верхний элемент стека (компилятор кладёт левый операнд, затем правый); заглядываем `stack.last()` ДО pop'ов. Пустой стек → цена 1, затем штатный StackUnderflow.
- ⌈|b|⌉: `b.abs().ceil()`, к u64 через `to_u64()` с сатурацией в `u64::MAX`. Примеры: `2^1000` → 1001; `2^-5` → 6; `1^0.5` → 2; `1^1000000` → 1000001.
- Переполнения по-прежнему ловит арифметика (OverflowError и т.п.) — газ не заменяет и не меняет существующие ошибки; порядок: сначала списание газа, затем исполнение (возможный OverflowError той же инструкции).

Примеры полной стоимости: `1+2*3` → 1+1+1+3+3 = 9; `2^1000` → 1+1+1001 = 1003; `max(1,2)` → 1+1+3 = 5.

### 3. Газ-метр (`src/vm/gas.rs`, `mod.rs` → `pub mod gas;`)

```rust
pub struct GasMeter { limit: u64, spent: u64 }
impl GasMeter {
    pub fn new(limit: u64) -> Self;
    pub fn charge(&mut self, cost: u64) -> Result<(), VmError>; // spent += cost; if spent > limit → Err(OutOfGas)
}

pub fn opcode_cost(op: &OpCode, stack: &[Decimal]) -> u64; // таблица выше; Pow смотрит stack.last()
```

Юнит-тесты Rust в `gas.rs` (`#[cfg(test)]`): цены всех категорий опкодов, Pow с целой/дробной/отрицательной/огромной экспонентой, GasMeter на точной границе (limit == стоимость → Ok) и за ней (Err).

### 4. VM (`src/vm/vm.rs`)

- Сигнатура: `run(bytecode: &[OpCode], ctx: &Context, gas: Option<u64>) -> Result<Decimal, VmError>`.
- В начале цикла: `if let Some(meter) = &mut meter { meter.charge(opcode_cost(&bytecode[ip], &stack))?; }` — единственная правка цикла, все руки match не трогаются.

### 5. Ошибки и исключение

- `errors.rs`: вариант `VmError::OutOfGas { limit: u64, cost: u64, remaining: u64 }` (remaining = limit − spent до списания). Display: `Out of gas: instruction cost {cost} exceeds remaining {remaining} (limit {limit})`.
- `lib.rs`: `pyo3::create_exception!(py_matheval._lib, GasExhaustedError, pyo3::exceptions::PyRuntimeError)` + регистрация `m.add("GasExhaustedError", GasExhaustedError)`. Базовый класс RuntimeError — согласовано с существующим маппингом (прочие ошибки VM → RuntimeError), ловится и как GasExhaustedError, и как RuntimeError.
- `expr.rs` маппинг: `VmError::OutOfGas { .. }` → `GasExhaustedError` (текст из Display).
- Реэкспорт: `from ._lib import *` в `py_matheval/__init__.py` подхватывает автоматически.
- Стаб `.pyi`: `#[gen_stub_exception]` на create_exception, если поддерживает установленная версия pyo3-stub-gen; иначе добавить строку `class GasExhaustedError(RuntimeError): ...` вручную после `cargo run --bin stub_gen`.

### 6. Тесты (pytest, `TestGas` в py_matheval/tests/test_matheval.py)

- Точная граница: `evaluate("1+2*3", gas=9)` → 7 (Ok, цена 9); `gas=8` → GasExhaustedError.
- Степень: `evaluate("2^1000", gas=1003)` → OverflowError (газ хватает, исполнение ловит переполнение — порядок «газ, затем арифметика»); `gas=1002` → GasExhaustedError. Дешёвая степень без переполнения: `evaluate("1^1000000", gas=1000003)` → 1 (полная цена 1+1+1000001); `gas=1000002` → GasExhaustedError.
- `gas=0` → GasExhaustedError; `gas=-1` → ValueError; `gas=None` → безлимит.
- `isinstance(exc, RuntimeError)` is True; `pytest.raises(RuntimeError)` ловит GasExhaustedError.
- Функции: `evaluate("max(1,2)", gas=5)` ок / `gas=4` ошибка.
- Все 69 существующих тестов не меняются и проходят (совместимость).

## Вне области

- Возврат потраченного газа (spent) — ни в исключении, ни отдельным API.
- `gas_estimate()` — статическая оценка цены как свойство выражения (возможное будущее дополнение).
- Лимиты на количество вызовов evaluate, глубину стека, размер словаря vars.
- Изменение цен существующих категорий; конфигурируемость таблицы цен.
