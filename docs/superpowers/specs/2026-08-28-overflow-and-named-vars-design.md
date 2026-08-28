# Дизайн: OverflowError для больших степеней + именованные переменные

Дата: 2026-08-28
Статус: согласован с пользователем

## Контекст

`py_matheval` — Rust-расширение (pyo3 + lalrpop + rust_decimal) для Python: грамматика → AST → байткод → стековая VM. API: `CompiledExpression(expr).evaluate(vars)`.

Обнаруженные при ревью проблемы (все воспроизведены):

1. `PanicException: Pow overflowed` — `powd` паникует при переполнении (vm.rs), процесс Python умирает. Пример: `2^1000`, `10^100000`.
2. `PanicException` на литералах, невлезающих в Decimal: `1e30`, `1e-30` (масштаб > 28), целые > 29 цифр — `Decimal::from_str(...).unwrap()` в grammar.lalrpop:72.
3. `todo!()`-паника в compile.rs:115 для операторов `//`, `%`, `!=`, `<`, `<=`, `>`, `>=`, унарный `+` (в VM опкоды есть, компиляция не реализована).
4. Арифметическое переполнение `+ - * / %` тоже паникует (`1e28 * 10`).
5. Переменные только в формате `{uuid}`; именованных (`x`, `value`) нет.

Решения пользователя:

- Переполнение степени → чистый Python `OverflowError` (не сатурация, не bigint).
- Переменные: оба формата сосуществуют — `{uuid}` остаётся, добавляются голые идентификаторы (подход 1: единый `enum VarId`).
- Значения переменных: `Decimal | int | float | str`; str при неудачном парсинге → `ValueError`.
- Фиксим все паники (пп. 1–4) в рамках этой задачи.

## Дизайн

### 1. Парсер / грамматика (`src/parser/grammar.lalrpop`)

- Новый тип `VarId` (в `ast.rs`), `Var` возвращает `VarId`:
  - `{uuid}` — как сейчас;
  - голый идентификатор `[a-zA-Z_][a-zA-Z0-9_]*` — именованная переменная.
- Идентификатор, за которым следует `(`, лексируется как вызов функции (лукахед, конфликтов с `Var` нет — lalrpop разрешает по `(`).
- Литерал числа: fallible-действие (`Result<Decimal, String>`) вместо `unwrap()`. Невалидные литералы (`1e30`, `1e-30`, сверхдлинные целые) → ошибка парсинга → `ValueError` на границе pyo3 с текстом `Invalid decimal literal '<литерал>'`.
- Зарезервированные имена: `and`, `or`, `not` — ключевые слова грамматики, переменные так назвать нельзя (литералы в lalrpop приоритетнее regex-терминалов). Документируем как ограничение.

### 2. AST / байткод

- `ast.rs`: `pub enum VarId { Uuid(Uuid), Name(String) }` с derives `Debug, PartialEq, Eq, Hash, Clone, Serialize, Deserialize`.
- `Expr::Var(Uuid)` → `Expr::Var(VarId)`.
- `bytecode.rs`: `LoadVar(Uuid)` → `LoadVar(VarId)`.
- `context.rs`: `vars: HashMap<VarId, Decimal>`.
- Следствие: JSON-сериализация байткода меняет форму `LoadVar` — старый кэш байткода несовместим (принято, версия 0.1.0).

### 3. VM (`src/vm/`)

- `run()` возвращает `Result<Decimal, VmError>` вместо `Result<Decimal, String>`.
- `errors.rs`: добавить вариант `VmError::Overflow(String)`.
- `Pow`: `a.checked_powd(b).ok_or_else(|| VmError::Overflow(format!("Pow overflow: {}^{} exceeds Decimal range (max ~7.9e28)", a, b)))`. Замечание: `checked_powd` возвращает `None` и при невалидной области определения (например, отрицательное основание с дробной степенью) — сообщение упоминает диапазон, но не гарантирует причину; приемлемо.
- Арифметика через checked-варианты: `checked_add/checked_sub/checked_mul/checked_div/checked_rem` → `None` = `VmError::Overflow`. Явная проверка делителя на ноль для `Div`, `FloorDiv` и `Mod` → `VmError::DivisionByZero` (иначе `checked_rem`/`checked_div` на ноле дали бы ложный Overflow). `FloorDiv` = `checked_div` + `.floor()`.

### 4. Компилятор (`src/compiler/compile.rs`)

- Реализовать emit-ветки для `FloorDiv`, `Mod`, `Pos`, `Ne`, `Lt`, `Le`, `Gt`, `Ge` (симметрично существующим). Убрать `_ => todo!()`.

### 5. pyo3-слой (`src/runtime/expr.rs`)

- Ключи словаря `evaluate(vars)`:
  - объект `UUID` или строка, парсящаяся как UUID → `VarId::Uuid`;
  - любая другая строка → `VarId::Name`;
  - прочие типы ключей → `TypeError`.
- Значения — единая конвертация для обоих форматов ключей:
  1. `Decimal` (как сейчас);
  2. `int` (включая `bool` как подкласс int) → Decimal;
  3. `float` → Decimal через `from_f64`; NaN/inf (конвертация не удалась) → `ValueError` с именем ключа;
  4. `str` → `Decimal::from_str`; неудача → `ValueError` с именем ключа в сообщении;
  5. иначе → `TypeError`.
- Маппинг исключений:
  - `VmError::Overflow` → `OverflowError`;
  - `VmError::DivisionByZero` → `ZeroDivisionError`;
  - прочие ошибки VM → `RuntimeError` (как сейчас);
  - ошибки парсинга/компиляции в `CompiledExpression.__new__` → `ValueError` (как сейчас).
- Перегенерировать стаб: `cargo run --bin stub_gen` → обновить `py_matheval/_lib/__init__.pyi`.

### 6. Тесты (новое; сейчас тестов нет)

pytest, `py_matheval/tests/test_matheval.py`:

- литералы: валидные (целые, дробные, научная запись в диапазоне), невалидные → `ValueError` (`1e30`, `1e-30`, 30-значное целое);
- операторы: `+ - * / // % ^`, сравнения `== != < <= > >=`, унарные `+ -`, `not`, `and`/`or`, тернарник `? :`, приоритеты и правоассоциативность `^`;
- переменные: `{uuid}`-формат, именованные, смешанные в одном выражении; отсутствующая → `RuntimeError`; значения int/float/str/bool; str-мусор → `ValueError`; невалидный тип значения → `TypeError`;
- overflow: `2^1000` → `OverflowError`, `1e28 * 10` → `OverflowError` (теперь без паник);
- `1/0` → `ZeroDivisionError`;
- функции: `min`, `max`, `sqrt`, `round`, `abs`, `floor`, `ceil`, `sum`, `average`, `add`, `mul`; неверное число аргументов → `RuntimeError`;
- сериализация: `to_bytecode_json` → `from_bytecode_json` roundtrip, включая `LoadVar(VarId::Name)`.

Конфигурация pytest в `pyproject.toml`; для прогона — `uv pip install pytest` (или `uv add --dev pytest`).

## Вне скоупа

- gas.rs (остаётся пустым).
- Bigint / научная запись для переполненных степеней (пользователь явно выбрал OverflowError).
- Новые математические функции, контексты/переменные-выражения, README.

## Проверка приёмки

- Все кейсы из раздела «Контекст» выполняются без паник: `2^1000` → `OverflowError`; `1e30` → `ValueError`; `7 // 2` → `3`; `7 % 3` → `1`; `1 != 2` → `1`; `1 < 2` → `1`; `+5` → `5`.
- `CompiledExpression('x * 2 + value').evaluate({'x': 5, 'value': '10'})` → `Decimal('20')`.
- `CompiledExpression('{uuid}').evaluate({Uuid(...): 3})` работает как раньше.
- `pytest` зелёный; `cargo build` без warning-ов нового кода; стаб `.pyi` актуален.
