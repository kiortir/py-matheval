# Дизайн: API/UX-улучшения (подпроект 2)

Дата: 2026-08-29
Статус: согласован с пользователем
Основание: декомпозиция общего улучшения библиотеки (подпроекты 1–4); подпроект 1 и мини-подпроект «лимит глубины» закрыты.

## Контекст и цель

`CompiledExpression` — единственный публичный класс: компиляция в конструкторе, `evaluate(vars, gas)`, `to/from_bytecode_json`. Текущие неудобства:

- нет модульного шортката `evaluate()` — даже разовое вычисление требует два шага;
- нельзя узнать, какие переменные нужны выражению;
- `repr` — дефолтный `<py_matheval._lib.CompiledExpression object at 0x...>`, бесполезен;
- объект нельзя пиклить, хотя сериализация байткода уже есть;
- во время работы VM GIL удерживается — параллельные вычисления в потоках не масштабируются;
- `.pyi`-стаб устарел: в `__new__` нет `max_depth`.

## Решения (согласованы)

Все шесть пунктов входят в объём. Ключевые решения: `variables()` — sorted `list[str]`; pickle — байткод + source через `__reduce__`; `__repr__` — eval-стиль с показом `max_depth` только при нестандартном значении; добавлен `__eq__` по байткоду.

## 1. Модульный `evaluate()`

Новая pyfunction в `src/runtime/expr.rs`:

```rust
#[pyfunction]
#[gen_stub_pyfunction]
#[pyo3(signature = (expression, vars = None, gas = None, max_depth = None))]
fn evaluate(
    expression: &str,
    vars: Option<Bound<'_, PyDict>>,
    gas: Option<i64>,
    max_depth: Option<i64>,
) -> PyResult<Decimal> {
    let compiled = CompiledExpression::new(expression, max_depth)?;
    compiled.evaluate(vars, gas)
}
```

Регистрация в `#[pymodule] fn _lib` (src/lib.rs): `m.add_function(wrap_pyfunction!(evaluate, m)?)?;` (+ импорт/видимость `pub(crate)` по необходимости). Реэкспорт в `py_matheval/__init__.py` не требуется — уже есть `from ._lib import *`.

Без кэша: каждый вызов парсит заново (осознанно; для повторных вычислений — `CompiledExpression`).

## 2. `variables()`

```rust
fn variables(&self) -> Vec<String> {
    let mut names = BTreeSet::new();
    for op in &self.bytecode {
        if let OpCode::LoadVar(id) = op {
            names.insert(id.to_string());
        }
    }
    names.into_iter().collect()
}
```

- Источник — скан байткода (`OpCode::LoadVar`), не AST: работает и для объектов, созданных `from_bytecode_json`.
- Возврат: отсортированный список уникальных имён. Имена — как в источнике; UUID — канонический вид в фигурных скобках (`{...}`, lowercase). Ключи напрямую применимы как ключи dict для `evaluate()` (проверено: `Uuid::parse_str` принимает braced-формат, а `VarId::Display` рендерит `{uuid}`).
- Выражение без переменных → `[]`.

## 3. Поля структуры, `__repr__`, `__eq__`

Структура получает два приватных поля:

```rust
#[pyclass]
#[gen_stub_pyclass]
pub struct CompiledExpression {
    pub bytecode: Vec<OpCode>,
    source: Option<String>,
    max_depth: usize,
}
```

- Конструктор: `source: Some(expression.to_string())`, `max_depth` — валидированное значение.
- `from_bytecode_json`: `source: None`, `max_depth: DEFAULT_MAX_DEPTH`.

`__repr__`:

| Состояние | Формат | Пример |
|---|---|---|
| source есть, depth = 15 | `CompiledExpression('{src}')` | `CompiledExpression('1+1')` |
| source есть, depth ≠ 15 | `CompiledExpression('{src}', max_depth={n})` | `CompiledExpression('1+1', max_depth=32)` |
| source нет | `<CompiledExpression ({n} ops)>` | `<CompiledExpression (7 ops)>` |

`__eq__` — равенство байткода (требуется для `eval(repr(x)) == x`):

```rust
fn __eq__(&self, other: &Self) -> bool {
    self.bytecode == other.bytecode
}
```

Следствия (приняты): без `__hash__` → объекты хешируемы перестают быть (unhashable); `x == "строка"` → TypeError от pyo3 (кросс-типовое сравнение не поддерживается).

## 4. Pickle

Протокол 2+ требует явный `__reduce__` (дефолтный `__reduce_ex__` через `copyreg.__newobj__` вызвал бы `cls.__new__(cls)` — наш `#[new]` требует `expression` → TypeError):

```rust
fn __reduce__<'py>(
    &self,
    py: Python<'py>,
) -> PyResult<(Bound<'py, PyAny>, (String,), (Option<String>, usize))> {
    let callable = py.get_type::<Self>().getattr("from_bytecode_json")?;
    Ok((callable, (self.to_bytecode_json()?), (self.source.clone(), self.max_depth)))
}

fn __setstate__(&mut self, state: (Option<String>, usize)) {
    self.source = state.0;
    self.max_depth = state.1;
}
```

- Восстановление — без репарса: `from_bytecode_json(json)` + `__setstate__`.
- Состояние — кортеж `(source, max_depth)`: кастомный `max_depth` и точный `repr` переживают roundtrip.
- Работает и для source-less объектов (source = None → repr остаётся fallback-формой).

## 5. Освобождение GIL в `evaluate`

```rust
fn evaluate(&self, py: Python<'_>, vars: ..., gas: ...) -> PyResult<Decimal> {
    // ...валидация gas, сборка Context (нужен GIL)...
    let result = py.allow_threads(|| run(&self.bytecode, &ctx, gas_limit));
    // ...маппинг VmError → PyErr (снова с GIL)...
}
```

Все захваты замыкания `Send` (`&Vec<OpCode>`, `&Context`, `Option<u64>`; `Decimal` и `VmError` — `Send`). Python API сигнатура `evaluate` не меняется — `py` добавляется только в Rust-сигнатуру.

## 6. Регенерация `.pyi`

`cargo run --bin stub_gen` обновляет `py_matheval/_lib/__init__.pyi`. После изменений стаб обязан содержать: `max_depth` в `__new__`, модульную `evaluate(`, `variables(`. Точные механики запуска stub_gen проверяются при планировании.

## Тестирование

**Python** — новый `py_matheval/tests/test_api.py`:

- модульный `evaluate`: паритет с `CompiledExpression(...).evaluate(...)` (vars/gas/max_depth), проброс ошибок (ValueError глубины/газа, GasExhaustedError, неизвестная переменная);
- `variables`: сортировка+уникальность (`"b + a + a"` → `["a", "b"]`), UUID-переменная в списке как `{...}` и пригодна как ключ dict, работает после `from_bytecode_json`, без переменных → `[]`;
- `repr`: три формы, `eval(repr(x)) == x` для объектов из конструктора;
- pickle: roundtrip (дефолтный протокол) — равенство через `==`, `repr` сохранён (включая кастомный `max_depth`), `evaluate`/`variables` работают; source-less объект тоже;
- потоки: smoke-тест 4 потока × 50 вычислений — результаты корректны (регрессия на GIL-изменение);
- `.pyi`: текстовые проверки — содержит `max_depth`, `def evaluate(`, `def variables(`.

**Rust** — ~2 юнит-теста в `expr.rs` на `variables()` от hand-made байткода (имя+UUID+дубликаты → отсортированный уникальный список).

Базлайны: cargo 16 → 18, pytest 93 → ~115 (точный счёт фиксируется планом).

## Не-цели

- Кэш компиляции в модульном `evaluate()` — нет.
- `__hash__` — сознательно нет (unhashable принято).
- Изменения грамматики/семантики вычислений, позиции ошибок парсинга — подпроект 3.
- README/CHANGELOG/метаданные PyPI — подпроект 4.
- Свойства (properties) для source/max_depth наружу — не раскрываем.

## Верификация

- `cargo test` — 18 passed (без варнингов).
- `pytest` — все тесты, включая новые ~20.
- Ручная проверка: `repr`, `pickle.loads(pickle.dumps(...))`, `variables()` на UUID-выражении, потоковый smoke.
- `.pyi` регенерирован и закоммичен.
