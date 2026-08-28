# OverflowError + именованные переменные: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Убить все паники (переполнение степени/арифметики, невалидные литералы, `todo!()`-операторы), отдавать вместо них чистые Python-исключения (`OverflowError`, `ValueError`, `ZeroDivisionError`), и добавить именованные переменные (`x`, `value`) рядом с `{uuid}`.

**Architecture:** Rust-расширение pyo3: lalrpop-грамматика → AST → байткод → стековая VM над `rust_decimal::Decimal`. Вводится `enum VarId { Uuid(Uuid), Name(String) }`, сквозной для AST/байткода/VM. Ошибки VM типизируются через `VmError` (добавляется вариант `Overflow`), арифметика переводится на `checked_*`-варианты rust_decimal. Спека: `docs/superpowers/specs/2026-08-28-overflow-and-named-vars-design.md`.

**Tech Stack:** Rust 2024, pyo3 0.28, lalrpop 0.23, rust_decimal 1.33 (feature `maths`), maturin, pytest, uv.

## Global Constraints

- Рабочая директория всех команд: `/home/kiortir/projects/py_matheval` (если не указано иное).
- Python: `.venv/bin/python` (3.14). pip в venv отсутствует — пакеты ставить через `~/.local/bin/uv pip install --python .venv/bin/python <pkg>`.
- Пересборка Rust-модуля после изменений: `~/.local/bin/uv pip install --python .venv/bin/python -e .` (PEP 660 editable; `.so` обновляется в дереве исходников `py_matheval/_lib.*.so`). Editable-сборки uv не кэширует — пересобирается всегда.
- Тесты: `.venv/bin/python -m pytest` (конфиг `testpaths` в `pyproject.toml`).
- Коммитить в каждом таске; `.so`, `target/`, `.venv/`, `dist/`, `.env` gitignored — не коммитить никогда (в `.env` секрет!).
- Сгенерированный lalrpop-файл `src/parser/grammar.rs` коммитится вместе с `grammar.lalrpop` (он в репо).
- Язык сообщений об ошибках — английский.
- Комментарии в коде не добавлять (стиль проекта).

---

### Task 1: pytest-инфраструктура + базовый зелёный набор

**Files:**
- Modify: `pyproject.toml` (добавить секцию pytest)
- Create: `py_matheval/tests/__init__.py` (пустой)
- Create: `py_matheval/tests/test_matheval.py`

**Interfaces:**
- Consumes: готовый модуль `py_matheval.CompiledExpression` (без изменений).
- Produces: тестовый файл, куда последующие таски дописывают тесты; хелперы `uuid_var_test()` и константа `TEST_UUID`.

- [ ] **Step 1: Установить pytest**

```bash
~/.local/bin/uv pip install --python .venv/bin/python pytest
```

Expected: `Resolved ... Installed ... pytest`

- [ ] **Step 2: Добавить конфиг pytest в pyproject.toml**

В конец `pyproject.toml` дописать:

```toml
[tool.pytest.ini_options]
testpaths = ["py_matheval/tests"]
```

- [ ] **Step 3: Создать тестовый файл с базовыми тестами текущего поведения**

`py_matheval/tests/__init__.py` — пустой файл.

`py_matheval/tests/test_matheval.py`:

```python
from decimal import Decimal
from uuid import UUID, uuid4

import pytest

from py_matheval import CompiledExpression

TEST_UUID = UUID("550e8400-e29b-41d4-a716-446655440000")


def evaluate(expr: str, vars=None) -> Decimal:
    return CompiledExpression(expr).evaluate(vars)


class TestLiterals:
    def test_int(self):
        assert evaluate("42") == Decimal("42")

    def test_float(self):
        assert evaluate("3.5") == Decimal("3.5")

    def test_scientific(self):
        assert evaluate("1e10") == Decimal("10000000000")


class TestArithmetic:
    def test_add(self):
        assert evaluate("2 + 3") == Decimal("5")

    def test_sub(self):
        assert evaluate("2 - 3") == Decimal("-1")

    def test_mul(self):
        assert evaluate("2 * 3") == Decimal("6")

    def test_div_exact(self):
        assert evaluate("6 / 3") == Decimal("2")

    def test_decimal_precision(self):
        assert evaluate("0.1 + 0.2") == Decimal("0.3")

    def test_pow_int(self):
        assert evaluate("2 ^ 10") == Decimal("1024")

    def test_pow_frac(self):
        assert evaluate("2 ^ 0.5") == Decimal("1.4142135623730950488016887244")

    def test_unary_minus(self):
        assert evaluate("-5 + 10") == Decimal("5")

    def test_precedence(self):
        assert evaluate("2 + 3 * 4") == Decimal("14")

    def test_pow_right_assoc(self):
        assert evaluate("2 ^ 3 ^ 2") == Decimal("512")


class TestLogic:
    def test_and(self):
        assert evaluate("1 and 0") == Decimal("0")
        assert evaluate("1 and 2") == Decimal("1")

    def test_or(self):
        assert evaluate("0 or 3") == Decimal("1")
        assert evaluate("0 or 0") == Decimal("0")

    def test_not(self):
        assert evaluate("not 0") == Decimal("1")
        assert evaluate("not 5") == Decimal("0")

    def test_eq(self):
        assert evaluate("2 == 2") == Decimal("1")
        assert evaluate("2 == 3") == Decimal("0")

    def test_ternary(self):
        assert evaluate("1 == 1 ? 10 : 20") == Decimal("10")
        assert evaluate("1 == 2 ? 10 : 20") == Decimal("20")
```

(Тернарник на данном этапе тестируем только через `==`: операторы `<`, `<=` и др. ещё не компилируются — вернутся в Task 6.)

Следом — остальные классы:


class TestFunctions:
    def test_min_max(self):
        assert evaluate("min(3, 1, 2)") == Decimal("1")
        assert evaluate("max(3, 1, 2)") == Decimal("3")

    def test_sqrt(self):
        assert evaluate("sqrt(16)") == Decimal("4")

    def test_abs_floor_ceil(self):
        assert evaluate("abs(-5)") == Decimal("5")
        assert evaluate("floor(2.7)") == Decimal("2")
        assert evaluate("ceil(2.1)") == Decimal("3")

    def test_sum_average(self):
        assert evaluate("sum(1, 2, 3)") == Decimal("6")
        assert evaluate("average(2, 4)") == Decimal("3")

    def test_add_mul_functions(self):
        assert evaluate("add(1, 2)") == Decimal("3")
        assert evaluate("mul(2, 3)") == Decimal("6")

    def test_round(self):
        assert evaluate("round(2.567, 2)") == Decimal("2.57")

    def test_unknown_function(self):
        with pytest.raises(RuntimeError, match="Function not found"):
            evaluate("foo(1)")


class TestUuidVars:
    def test_uuid_var(self):
        expr = "{550e8400-e29b-41d4-a716-446655440000} * 2"
        assert evaluate(expr, {TEST_UUID: Decimal("21")}) == Decimal("42")

    def test_uuid_var_str_key(self):
        expr = "{550e8400-e29b-41d4-a716-446655440000} + 1"
        vars = {"550e8400-e29b-41d4-a716-446655440000": Decimal("1")}
        assert evaluate(expr, vars) == Decimal("2")

    def test_missing_var(self):
        with pytest.raises(RuntimeError, match="Variable not found"):
            evaluate("{550e8400-e29b-41d4-a716-446655440000}")


class TestBytecodeJson:
    def test_roundtrip(self):
        expr = CompiledExpression("1 + {550e8400-e29b-41d4-a716-446655440000} * 2")
        restored = CompiledExpression.from_bytecode_json(expr.to_bytecode_json())
        assert restored.evaluate({TEST_UUID: Decimal("2")}) == Decimal("5")
```

- [ ] **Step 4: Прогнать тесты — все должны пройти (baseline зелёный)**

```bash
.venv/bin/python -m pytest -q
```

Expected: `... passed` (0 failed). Если что-то падает с `PanicException` — значит в тест попал ещё не реализованный оператор (`<`, `//` и т.п.): уберите его из baseline (он вернётся в Task 6).

- [ ] **Step 5: Commit**

```bash
git add pyproject.toml py_matheval/tests/
git commit -m "test: add pytest baseline suite"
```

---

### Task 2: Рефакторинг VarId (сквозной тип переменной)

**Files:**
- Modify: `src/parser/ast.rs`
- Modify: `src/parser/grammar.lalrpop`
- Modify: `src/compiler/bytecode.rs`
- Modify: `src/compiler/compile.rs:56-58`
- Modify: `src/vm/context.rs`
- Modify: `src/vm/vm.rs:72-79`
- Modify (сгенерированный): `src/parser/grammar.rs` — обновится при сборке
- Test: `py_matheval/tests/test_matheval.py` (без изменений, baseline должен остаться зелёным)

**Interfaces:**
- Produces: `crate::parser::ast::VarId` с вариантами `Uuid(Uuid)` и `Name(String)`, derives `Debug, PartialEq, Eq, Hash, Clone, Serialize, Deserialize`, и `impl fmt::Display` (`{uuid}` / имя). Все последующие таски используют этот тип в `Expr::Var(VarId)`, `OpCode::LoadVar(VarId)`, `Context.vars: HashMap<VarId, Decimal>`.

- [ ] **Step 1: Добавить VarId в ast.rs**

В `src/parser/ast.rs` заменить строку `use uuid::Uuid;` на `use serde::{Deserialize, Serialize};` + `use uuid::Uuid;` (двумя use) и добавить после импортов:

```rust
#[derive(Debug, PartialEq, Eq, Hash, Clone, Serialize, Deserialize)]
pub enum VarId {
    Uuid(Uuid),
    Name(String),
}

impl std::fmt::Display for VarId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VarId::Uuid(u) => write!(f, "{{{}}}", u),
            VarId::Name(n) => write!(f, "{}", n),
        }
    }
}
```

И заменить `Var(Uuid),` на `Var(VarId),`.

Итоговый `src/parser/ast.rs`:

```rust
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq, Hash, Clone, Serialize, Deserialize)]
pub enum VarId {
    Uuid(Uuid),
    Name(String),
}

impl std::fmt::Display for VarId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VarId::Uuid(u) => write!(f, "{{{}}}", u),
            VarId::Name(n) => write!(f, "{}", n),
        }
    }
}

#[derive(Debug, PartialEq, Clone)]
pub enum Expr {
    Number(Decimal),
    Var(VarId),
    Call(String, Vec<Expr>),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    FloorDiv(Box<Expr>, Box<Expr>),
    Mod(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Pos(Box<Expr>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Eq(Box<Expr>, Box<Expr>),
    Ne(Box<Expr>, Box<Expr>),
    Lt(Box<Expr>, Box<Expr>),
    Le(Box<Expr>, Box<Expr>),
    Gt(Box<Expr>, Box<Expr>),
    Ge(Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
}
```

- [ ] **Step 2: Грамматика возвращает VarId (пока только uuid-альтернатива)**

В `src/parser/grammar.lalrpop` заменить первую строку на:

```rust
use crate::parser::ast::{Expr, VarId};
```

и правило `Var`:

```rust
Var: VarId = {
    "{" <u:r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"> "}" =>
        VarId::Uuid(Uuid::from_str(u).unwrap())
};
```

(uuid-регекс гарантирует валидность — `unwrap` здесь безопасен.)

- [ ] **Step 3: Байткод**

`src/compiler/bytecode.rs`, заменить `LoadVar(Uuid),` на `LoadVar(VarId),` и добавить импорт `use crate::parser::ast::VarId;` (при этом `use uuid::Uuid;` больше не нужен — удалить).

- [ ] **Step 4: Компилятор**

`src/compiler/compile.rs`, ветка `Expr::Var`:

```rust
Expr::Var(id) => {
    out.push(OpCode::LoadVar(id.clone()));
}
```

- [ ] **Step 5: Context**

`src/vm/context.rs`: `use uuid::Uuid;` заменить на `use crate::parser::ast::VarId;`, поле `pub vars: HashMap<VarId, Decimal>,`.

- [ ] **Step 6: VM LoadVar**

`src/vm/vm.rs`, ветка `LoadVar` (тип ошибки пока остаётся String):

```rust
OpCode::LoadVar(name) => {
    let value = ctx
        .vars
        .get(name)
        .ok_or_else(|| format!("Variable not found: {}", name))?;
    stack.push(*value);
    ip += 1;
}
```

- [ ] **Step 7: Собрать и прогнать baseline**

```bash
~/.local/bin/uv pip install --python .venv/bin/python -e . && .venv/bin/python -m pytest -q
```

Expected: сборка успешна, все тесты PASS (в т.ч. `TestUuidVars`).

- [ ] **Step 8: Commit**

```bash
git add src/parser/ast.rs src/parser/grammar.lalrpop src/parser/grammar.rs src/compiler/bytecode.rs src/compiler/compile.rs src/vm/context.rs src/vm/vm.rs
git commit -m "refactor: introduce VarId enum for variable references"
```

---

### Task 3: Типизированные ошибки VM + checked-арифметика + OverflowError

**Files:**
- Modify: `src/vm/errors.rs` (добавить вариант `Overflow`)
- Modify: `src/vm/mod.rs` (`mod errors;` → `pub mod errors;` — VmError нужен снаружи crate::vm)
- Modify: `src/vm/vm.rs` (полный переход на `VmError` + `checked_*`)
- Modify: `src/vm/functions.rs` (checked-суммы/произведения)
- Modify: `src/runtime/expr.rs` (маппинг VmError → Python-исключения)
- Test: `py_matheval/tests/test_matheval.py` (новые классы)

**Interfaces:**
- Consumes: `VarId` из Task 2.
- Produces: `run() -> Result<Decimal, VmError>`; `VmError::Overflow(String)`. Граница pyo3: `Overflow` → `OverflowError`, `DivisionByZero` → `ZeroDivisionError`, прочее → `RuntimeError`.

- [ ] **Step 1: Написать падающие тесты**

Дописать в конец `py_matheval/tests/test_matheval.py`:

```python
class TestOverflow:
    def test_pow_overflow(self):
        with pytest.raises(OverflowError):
            evaluate("2 ^ 1000")

    def test_pow_huge(self):
        with pytest.raises(OverflowError):
            evaluate("10 ^ 100000")

    def test_mul_overflow(self):
        with pytest.raises(OverflowError):
            evaluate("1e28 * 10")

    def test_add_overflow(self):
        with pytest.raises(OverflowError):
            evaluate("1e28 + 1e28")

    def test_function_add_overflow(self):
        with pytest.raises(OverflowError):
            evaluate("add(1e28, 1e28)")


class TestDivisionByZero:
    def test_div(self):
        with pytest.raises(ZeroDivisionError):
            evaluate("1 / 0")

    def test_floor_div(self):
        with pytest.raises(ZeroDivisionError):
            evaluate("7 // 0")

    def test_mod(self):
        with pytest.raises(ZeroDivisionError):
            evaluate("7 % 0")
```

Примечание: `7 // 0` и `7 % 0` пока упадут с `PanicException` (todo! в компиляторе — Task 6), на этом шаге их допустимые ожидания: любой не-pass. После Task 6 они станут зелёными как написано.

- [ ] **Step 2: Прогнать — убедиться, что новые тесты падают**

```bash
.venv/bin/python -m pytest -q -k "Overflow or DivisionByZero"
```

Expected: FAIL/ERROR (PanicException) в новых классах; baseline зелёный.

- [ ] **Step 3: errors.rs — вариант Overflow**

В `src/vm/errors.rs` добавить в enum `VmError` вариант:

```rust
Overflow(String),
```

и в `impl fmt::Display`:

```rust
VmError::Overflow(msg) => write!(f, "Overflow: {}", msg),
```

- [ ] **Step 4: vm.rs — VmError и checked-арифметика**

Сигнатура: `pub fn run(bytecode: &[OpCode], ctx: &Context) -> Result<Decimal, VmError>`. Добавить `use super::errors::VmError;` в vm.rs. В `src/vm/mod.rs` заменить `mod errors;` на `pub mod errors;` (иначе `crate::vm::errors::VmError` недоступен из `runtime/expr.rs`).

Хелпер над `run`:

```rust
fn checked_op(v: Option<Decimal>, op: &str) -> Result<Decimal, VmError> {
    v.ok_or_else(|| VmError::Overflow(format!("{} overflow: result out of Decimal range", op)))
}
```

Заменить арифметические ветки:

```rust
OpCode::Add => {
    let b = stack.pop().ok_or(VmError::StackUnderflow)?;
    let a = stack.pop().ok_or(VmError::StackUnderflow)?;
    stack.push(checked_op(a.checked_add(b), "Addition")?);
    ip += 1;
}

OpCode::Sub => {
    let b = stack.pop().ok_or(VmError::StackUnderflow)?;
    let a = stack.pop().ok_or(VmError::StackUnderflow)?;
    stack.push(checked_op(a.checked_sub(b), "Subtraction")?);
    ip += 1;
}

OpCode::Mul => {
    let b = stack.pop().ok_or(VmError::StackUnderflow)?;
    let a = stack.pop().ok_or(VmError::StackUnderflow)?;
    stack.push(checked_op(a.checked_mul(b), "Multiplication")?);
    ip += 1;
}

OpCode::Pow => {
    let b = stack.pop().ok_or(VmError::StackUnderflow)?;
    let a = stack.pop().ok_or(VmError::StackUnderflow)?;
    stack.push(a.checked_powd(b).ok_or_else(|| {
        VmError::Overflow(format!(
            "Pow overflow: {}^{} exceeds Decimal range (max ~7.9e28)",
            a, b
        ))
    })?);
    ip += 1;
}

OpCode::Div => {
    let b = stack.pop().ok_or(VmError::StackUnderflow)?;
    let a = stack.pop().ok_or(VmError::StackUnderflow)?;
    if b == Decimal::ZERO {
        return Err(VmError::DivisionByZero);
    }
    stack.push(checked_op(a.checked_div(b), "Division")?);
    ip += 1;
}

OpCode::FloorDiv => {
    let b = stack.pop().ok_or(VmError::StackUnderflow)?;
    let a = stack.pop().ok_or(VmError::StackUnderflow)?;
    if b == Decimal::ZERO {
        return Err(VmError::DivisionByZero);
    }
    let q = checked_op(a.checked_div(b), "Division")?;
    stack.push(q.floor());
    ip += 1;
}

OpCode::Mod => {
    let b = stack.pop().ok_or(VmError::StackUnderflow)?;
    let a = stack.pop().ok_or(VmError::StackUnderflow)?;
    if b == Decimal::ZERO {
        return Err(VmError::DivisionByZero);
    }
    stack.push(checked_op(a.checked_rem(b), "Modulo")?);
    ip += 1;
}
```

Ветку `Call`:

```rust
OpCode::Call(name, argc) => {
    let mut args = Vec::new();
    for _ in 0..*argc {
        args.push(stack.pop().ok_or(VmError::StackUnderflow)?);
    }
    args.reverse();

    let func = ctx
        .functions
        .get(name)
        .ok_or_else(|| VmError::FunctionNotFound(name.clone()))?;
    let result = func(args)?;
    stack.push(result);
    ip += 1;
}
```

Ветку `LoadVar`:

```rust
OpCode::LoadVar(name) => {
    let value = ctx
        .vars
        .get(name)
        .ok_or_else(|| VmError::VariableNotFound(name.to_string()))?;
    stack.push(*value);
    ip += 1;
}
```

Конец `run`:

```rust
if stack.len() != 1 {
    return Err(VmError::RuntimeError(format!(
        "Invalid stack size at end: {}",
        stack.len()
    )));
}
```

- [ ] **Step 5: functions.rs — checked-свертки**

Заменить `add`, `multiply`, `sum`, `average`:

```rust
pub fn add(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    checked_fold(args)
}

pub fn multiply(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    let mut acc = Decimal::ONE;
    for a in args {
        acc = acc
            .checked_mul(a)
            .ok_or_else(|| VmError::Overflow("Multiplication overflow: result out of Decimal range".to_string()))?;
    }
    Ok(acc)
}

fn checked_fold(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    let mut acc = Decimal::ZERO;
    for a in args {
        acc = acc
            .checked_add(a)
            .ok_or_else(|| VmError::Overflow("Addition overflow: result out of Decimal range".to_string()))?;
    }
    Ok(acc)
}

pub fn sum(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    Ok(checked_fold(args)?)
}

pub fn average(args: Vec<Decimal>) -> Result<Decimal, VmError> {
    if args.is_empty() {
        return Err(VmError::InvalidArgumentCount {
            expected: 1,
            got: 0,
        });
    }
    let sum = checked_fold(args)?;
    sum.checked_div(Decimal::from(args.len()))
        .ok_or_else(|| VmError::Overflow("Division overflow: result out of Decimal range".to_string()))
}
```

- [ ] **Step 6: expr.rs — маппинг исключений**

В `src/runtime/expr.rs` заменить вызов `run`:

```rust
let result = run(&self.bytecode, &ctx).map_err(|e| match e {
    VmError::Overflow(msg) => pyo3::exceptions::PyOverflowError::new_err(msg),
    VmError::DivisionByZero => pyo3::exceptions::PyZeroDivisionError::new_err("Division by zero"),
    other => pyo3::exceptions::PyRuntimeError::new_err(other.to_string()),
})?;
```

и добавить `use crate::vm::errors::VmError;`.

- [ ] **Step 7: Собрать, прогнать всё**

```bash
~/.local/bin/uv pip install --python .venv/bin/python -e . && .venv/bin/python -m pytest -q
```

Expected: `TestOverflow` PASS, `TestDivisionByZero::test_div` PASS; `test_floor_div`/`test_mod` — ещё падают (`todo!()` компилятора, Task 6). Базовый набор зелёный.

- [ ] **Step 8: Commit**

```bash
git add src/vm/errors.rs src/vm/mod.rs src/vm/vm.rs src/vm/functions.rs src/runtime/expr.rs py_matheval/tests/test_matheval.py
git commit -m "feat: typed VM errors, checked arithmetic, OverflowError on pow/mul overflow"
```

---

### Task 4: Невалидные литералы → ValueError

**Files:**
- Modify: `src/parser/grammar.lalrpop` (правило `Number` + `Primary`)
- Modify (сгенерированный): `src/parser/grammar.rs`
- Test: `py_matheval/tests/test_matheval.py`

**Interfaces:**
- Produces: грамматика с fallible-действием `Number: Result<Decimal, String>`; `to_ast` по-прежнему возвращает `Result<Expr, String>` — поведение `CompiledExpression.__new__` (ValueError) не меняется, меняется только текст ошибки.

- [ ] **Step 1: Падающие тесты**

Дописать в `py_matheval/tests/test_matheval.py`:

```python
class TestInvalidLiterals:
    def test_too_big_scientific(self):
        with pytest.raises(ValueError, match="Invalid decimal literal"):
            evaluate("1e30")

    def test_too_small_scale(self):
        with pytest.raises(ValueError, match="Invalid decimal literal"):
            evaluate("1e-30")

    def test_too_long_int(self):
        with pytest.raises(ValueError, match="Invalid decimal literal"):
            evaluate("99999999999999999999999999999999")

    def test_valid_extremes_still_ok(self):
        assert evaluate("1e28") == Decimal("1E+28")
        assert evaluate("1e-28") == Decimal("1E-28")

    def test_scientific_notation(self):
        assert evaluate("1e10") == Decimal("10000000000")
    ```

(`test_scientific_notation` возвращает удалённый в Task 1 `test_scientific`: научная нотация сейчас паникует в `Decimal::from_str`, после этого таска парсится через `from_scientific`.)

- [ ] **Step 2: Прогнать — новые падают (PanicException), остальные зелёные**

```bash
.venv/bin/python -m pytest -q
```

- [ ] **Step 3: Грамматика**

В `src/parser/grammar.lalrpop` заменить правило `Number` и использование в `Primary`:

```rust
Primary: Expr = {
    <n:Number> => Expr::Number(n?),
    <v:Var> => Expr::Var(v),
    <f:FuncCall> => f,
    "(" <e:Expr> ")" => e,
};

Number: Result<Decimal, String> = {
    <s:r"-?\d+(\.\d+)?([eE][+-]?\d+)?"> =>
        Decimal::from_str(s)
            .or_else(|_| Decimal::from_scientific(s))
            .map_err(|e| format!("Invalid decimal literal '{}': {}", s, e))
};
```

(`?` в действии `Primary` — оператор lalrpop для fallible-действий, превращает ошибку в `ParseError::UserError`; `to_ast` в `src/parser/parser.rs` уже сворачивает её в строку — не менять. `Decimal::from_str` в rust_decimal НЕ принимает научную нотацию — `1e10` сейчас паникует на `unwrap`; `from_scientific` парсит только форму с экспонентой и корректно отвергает выход за MAX_SCALE=28: `1e30`/`1e-30` → Err, `1e28`/`1e-28` → Ok. Поэтому цепочка `or_else`.)

- [ ] **Step 4: Собрать, прогнать всё**

```bash
~/.local/bin/uv pip install --python .venv/bin/python -e . && .venv/bin/python -m pytest -q
```

Expected: `TestInvalidLiterals` PASS (включая `1e-28` — 28 знаков после запятой валидны); всё, кроме `test_floor_div`/`test_mod` (Task 6), зелёное.

- [ ] **Step 5: Commit**

```bash
git add src/parser/grammar.lalrpop src/parser/grammar.rs py_matheval/tests/test_matheval.py
git commit -m "feat: raise ValueError on decimal literals out of range instead of panic"
```

---

### Task 5: Именованные переменные

**Files:**
- Modify: `src/parser/grammar.lalrpop` (идентификатор-альтернатива в `Var`)
- Modify (сгенерированный): `src/parser/grammar.rs`
- Modify: `src/runtime/expr.rs` (ключи и значения `evaluate`)
- Test: `py_matheval/tests/test_matheval.py`

**Interfaces:**
- Consumes: `VarId` из Task 2; `VmError::VariableNotFound` из Task 3.
- Produces: `evaluate(vars: dict[UUID | str, Decimal | int | float | str])`; хелперы в expr.rs `key_to_varid` и `value_to_decimal`.

- [ ] **Step 1: Падающие тесты**

```python
class TestNamedVars:
    def test_simple(self):
        assert evaluate("x * 2 + value", {"x": Decimal("5"), "value": Decimal("10")}) == Decimal("20")

    def test_mixed_with_uuid(self):
        expr = "{550e8400-e29b-41d4-a716-446655440000} + y"
        vars = {TEST_UUID: Decimal("1"), "y": Decimal("2")}
        assert evaluate(expr, vars) == Decimal("3")

    def test_int_value(self):
        assert evaluate("x + 1", {"x": 41}) == Decimal("42")

    def test_float_value(self):
        assert evaluate("x + 0.5", {"x": 2.5}) == Decimal("3")

    def test_str_value(self):
        assert evaluate("x * 2", {"x": "21"}) == Decimal("42")

    def test_bool_value(self):
        assert evaluate("x + 0", {"x": True}) == Decimal("1")

    def test_bad_str_value(self):
        with pytest.raises(ValueError, match="x"):
            evaluate("x", {"x": "not_a_number"})

    def test_bad_value_type(self):
        with pytest.raises(TypeError):
            evaluate("x", {"x": None})

    def test_missing_named_var(self):
        with pytest.raises(RuntimeError, match="Variable not found: y"):
            evaluate("x + y", {"x": 1})

    def test_name_shadowing_function(self):
        assert evaluate("sqrt + 1", {"sqrt": 3}) == Decimal("4")

    def test_keyword_cannot_be_var(self):
        with pytest.raises(ValueError):
            evaluate("and + 1", {"and": 1})

    def test_uuid_str_key_still_works(self):
        expr = "{550e8400-e29b-41d4-a716-446655440000} * 2"
        assert evaluate(expr, {"550e8400-e29b-41d4-a716-446655440000": 21}) == Decimal("42")

    def test_spec_acceptance(self):
        result = CompiledExpression("x * 2 + value").evaluate({"x": 5, "value": "10"})
        assert result == Decimal("20")
```

- [ ] **Step 2: Прогнать — новые падают (parse error `x` / TypeError значений)**

```bash
.venv/bin/python -m pytest -q
```

- [ ] **Step 3: Грамматика — идентификатор как переменная**

В `src/parser/grammar.lalrpop` правило `Var`:

```rust
Var: VarId = {
    "{" <u:r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"> "}" =>
        VarId::Uuid(Uuid::from_str(u).unwrap()),
    <n:r"[a-zA-Z_][a-zA-Z0-9_]*"> => VarId::Name(n.to_string()),
};
```

Лукахед `(` в `FuncCall` разрешает конфликт с идентификатор-переменной (shift в сторону вызова). Если lalrpop при сборке сообщит о конфликте — в `Primary` заменить строку `<f:FuncCall> => f,` на две строки (развёрнутый вызов и голый идентификатор):

```rust
<name:r"[a-zA-Z_][a-zA-Z0-9_]*"> "(" <args:Args?> ")" =>
    Expr::Call(name.to_string(), args.unwrap_or(vec![])),
<name:r"[a-zA-Z_][a-zA-Z0-9_]*"> => Expr::Var(VarId::Name(name.to_string())),
```

(при этом правило `Var` снова содержит только uuid-альтернативу, а `FuncCall` остаётся неиспользуемым или удаляется).

- [ ] **Step 4: expr.rs — конвертация ключей и значений**

В `src/runtime/expr.rs` добавить импорты:

```rust
use crate::parser::ast::VarId;
use rust_decimal::prelude::FromPrimitive;
use std::str::FromStr;
```

Добавить свободные функции над `impl`-блоком:

```rust
fn key_to_varid(key: &Bound<'_, pyo3::PyAny>) -> PyResult<VarId> {
    if let Ok(u) = key.extract::<Uuid>() {
        return Ok(VarId::Uuid(u));
    }
    if let Ok(s) = key.extract::<String>() {
        if let Ok(u) = Uuid::parse_str(&s) {
            return Ok(VarId::Uuid(u));
        }
        return Ok(VarId::Name(s));
    }
    Err(pyo3::exceptions::PyTypeError::new_err(
        "Variable keys must be UUID or str",
    ))
}

fn value_to_decimal(value: &Bound<'_, pyo3::PyAny>, key: &str) -> PyResult<Decimal> {
    if let Ok(d) = value.extract::<Decimal>() {
        return Ok(d);
    }
    if let Ok(i) = value.extract::<i64>() {
        return Ok(Decimal::from(i));
    }
    if let Ok(f) = value.extract::<f64>() {
        return Decimal::from_f64(f).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "Invalid float value for key '{}': not finite",
                key
            ))
        });
    }
    if let Ok(s) = value.extract::<String>() {
        return Decimal::from_str(&s).map_err(|e| {
            pyo3::exceptions::PyValueError::new_err(format!(
                "Invalid numeric string for key '{}': {}",
                key, e
            ))
        });
    }
    Err(pyo3::exceptions::PyTypeError::new_err(format!(
        "Unsupported value type for key '{}': expected Decimal, int, float or str",
        key
    )))
}
```

Тело цикла `if let Some(dict) = vars` в `evaluate` заменить на:

```rust
if let Some(dict) = vars {
    for (key, value) in dict.iter() {
        let varid = key_to_varid(&key)?;
        let key_desc = varid.to_string();
        let value_dec = value_to_decimal(&value, &key_desc)?;
        ctx.vars.insert(varid, value_dec);
    }
}
```

- [ ] **Step 5: Собрать, прогнать всё**

```bash
~/.local/bin/uv pip install --python .venv/bin/python -e . && .venv/bin/python -m pytest -q
```

Expected: `TestNamedVars` PASS; всё, кроме `test_floor_div`/`test_mod`, зелёное.

- [ ] **Step 6: Commit**

```bash
git add src/parser/grammar.lalrpop src/parser/grammar.rs src/runtime/expr.rs py_matheval/tests/test_matheval.py
git commit -m "feat: named variables (x, value) alongside uuid format"
```

---

### Task 6: Недостающие операторы в компиляторе

**Files:**
- Modify: `src/compiler/compile.rs` (ветки emit; убрать `_ => todo!()`)
- Test: `py_matheval/tests/test_matheval.py`

**Interfaces:**
- Consumes: опкоды `FloorDiv, Mod, Pos, Ne, Lt, Le, Gt, Ge` уже существуют в `bytecode.rs` и обрабатываются в `vm.rs` (Task 3 дал им checked-обработку).

- [ ] **Step 1: Падающие тесты**

```python
class TestMissingOperators:
    def test_floor_div(self):
        assert evaluate("7 // 2") == Decimal("3")

    def test_floor_div_negative(self):
        assert evaluate("-7 // 2") == Decimal("-4")

    def test_floor_div_fractional(self):
        assert evaluate("7.5 // 2") == Decimal("3")

    def test_mod(self):
        assert evaluate("7 % 3") == Decimal("1")

    def test_unary_plus(self):
        assert evaluate("+5") == Decimal("5")

    def test_ne(self):
        assert evaluate("1 != 2") == Decimal("1")
        assert evaluate("2 != 2") == Decimal("0")

    def test_lt(self):
        assert evaluate("1 < 2") == Decimal("1")
        assert evaluate("2 < 1") == Decimal("0")

    def test_le(self):
        assert evaluate("2 <= 2") == Decimal("1")
        assert evaluate("3 <= 2") == Decimal("0")

    def test_gt(self):
        assert evaluate("3 > 2") == Decimal("1")
        assert evaluate("2 > 3") == Decimal("0")

    def test_ge(self):
        assert evaluate("2 >= 2") == Decimal("1")
        assert evaluate("1 >= 2") == Decimal("0")

    def test_comparison_chain_in_ternary(self):
        assert evaluate("1 <= 1 ? 10 : 20") == Decimal("10")
```

- [ ] **Step 2: Прогнать — новые падают (PanicException `not yet implemented`)**

```bash
.venv/bin/python -m pytest -q
```

- [ ] **Step 3: Ветки emit в compile.rs**

В `src/compiler/compile.rs` внутрь `fn emit` добавить (и удалить `_ => todo!("{:?}", expr)`):

```rust
Expr::FloorDiv(a, b) => {
    Self::emit(a, out);
    Self::emit(b, out);
    out.push(OpCode::FloorDiv);
}

Expr::Mod(a, b) => {
    Self::emit(a, out);
    Self::emit(b, out);
    out.push(OpCode::Mod);
}

Expr::Pos(a) => {
    Self::emit(a, out);
    out.push(OpCode::Pos);
}

Expr::Ne(a, b) => {
    Self::emit(a, out);
    Self::emit(b, out);
    out.push(OpCode::Ne);
}

Expr::Lt(a, b) => {
    Self::emit(a, out);
    Self::emit(b, out);
    out.push(OpCode::Lt);
}

Expr::Le(a, b) => {
    Self::emit(a, out);
    Self::emit(b, out);
    out.push(OpCode::Le);
}

Expr::Gt(a, b) => {
    Self::emit(a, out);
    Self::emit(b, out);
    out.push(OpCode::Gt);
}

Expr::Ge(a, b) => {
    Self::emit(a, out);
    Self::emit(b, out);
    out.push(OpCode::Ge);
}
```

- [ ] **Step 4: Собрать, прогнать всё — полностью зелёный набор**

```bash
~/.local/bin/uv pip install --python .venv/bin/python -e . && .venv/bin/python -m pytest -q
```

Expected: все тесты PASS (включая отложенные `TestDivisionByZero::test_floor_div`/`test_mod` и обновлённые тернарники).

- [ ] **Step 5: Commit**

```bash
git add src/compiler/compile.rs py_matheval/tests/test_matheval.py
git commit -m "feat: compile floor-div, mod, unary plus and comparison operators"
```

---

### Task 7: Регенерация стаба + финальная верификация

**Files:**
- Modify: `py_matheval/_lib/__init__.pyi` (генерируется)
- Test: полный прогон

**Interfaces:**
- Consumes: финальное API `evaluate(vars: dict[UUID | str, Decimal | int | float | str])`.

- [ ] **Step 1: Регенерировать .pyi**

```bash
cargo run --bin stub_gen && git status --porcelain
```

Expected: бинарник отработает; `git status` покажет изменённый/новый `.pyi`. Если файл появился не в `py_matheval/_lib/__init__.pyi`, а рядом (например `_lib.pyi` в корне) — перенести содержимое в `py_matheval/_lib/__init__.pyi` и удалить лишний файл.

- [ ] **Step 2: Проверить итоговый стаб**

Открыть `py_matheval/_lib/__init__.pyi` и убедиться, что сигнатура `evaluate` присутствует и тип возврата `decimal.Decimal`. При необходимости ручной правки — только фактологические строки, не менять структуру генератора.

- [ ] **Step 3: Финальный полный прогон + предупреждения компилятора**

```bash
cargo build 2>&1 | grep -i "warning" | head; ~/.local/bin/uv pip install --python .venv/bin/python -e . && .venv/bin/python -m pytest -q
```

Expected: предупреждений по изменённому коду нет; все тесты PASS.

- [ ] **Step 4: Commit**

```bash
git add py_matheval/_lib/__init__.pyi
git commit -m "chore: regenerate type stubs"
```

---

## Критерии приёмки (из спеки)

- `2^1000` → `OverflowError`; `1e30` → `ValueError`; `7 // 2` → `3`; `7 % 3` → `1`; `1 != 2` → `1`; `1 < 2` → `1`; `+5` → `5`; `1/0` → `ZeroDivisionError` — всё без паник процесса.
- `CompiledExpression('x * 2 + value').evaluate({'x': 5, 'value': '10'})` → `Decimal('20')`.
- `{uuid}`-формат работает как раньше (объекты `UUID`, uuid-строки, смешанные словари).
- `pytest` зелёный; `cargo build` без новых предупреждений; `.pyi` актуален.
