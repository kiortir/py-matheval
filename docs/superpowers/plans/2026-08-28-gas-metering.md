# Gas Metering Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Опциональный параметр `gas` в `evaluate()`, останавливающий стек-машину при исчерпании лимита, с исключением `GasExhaustedError`.

**Architecture:** `GasMeter` + `opcode_cost()` в `src/vm/gas.rs` (сейчас пустой стаб), списание в начале итерации цикла VM (EVM-стиль), `run()` получает `gas: Option<u64>`, pyo3-слой валидирует параметр и маппит `VmError::OutOfGas` в новый класс `GasExhaustedError` (подкласс RuntimeError, стаб генерится через `pyo3_stub_gen::create_exception!`).

**Tech Stack:** Rust, pyo3 0.28.2, pyo3-stub-gen 0.22.2 (имеет собственный `create_exception!` с поддержкой стабов), rust_decimal 1.41, pytest.

**Спека:** `docs/superpowers/specs/2026-08-28-gas-metering-design.md`

## Global Constraints

- Рабочая директория всех команд: `/home/kiortir/projects/py_matheval`.
- Python: `.venv/bin/python` (3.14); pip в venv отсутствует.
- Пересборка модуля (сеть может быть недоступна, `uv pip install -e .` падает на PyPI): `export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" && VIRTUAL_ENV=$PWD/.venv .venv/bin/maturin develop --uv`.
- Тесты Python: `.venv/bin/python -m pytest` (сейчас 69 passed). Тесты Rust: `cargo test`.
- Коммитить в каждом таске; `.so`, `target/`, `.venv/`, `dist/`, `.env` gitignored — не коммитить никогда (в `.env` секрет!).
- Язык сообщений об ошибках — английский.
- Комментарии в коде не добавлять (стиль проекта).
- Грамматика не меняется — `src/parser/grammar.rs` не трогаем.

---

### Task 1: GasMeter и таблица цен в gas.rs

**Files:**
- Modify: `src/vm/gas.rs` (пустой файл, 0 строк)
- Modify: `src/vm/mod.rs`
- Modify: `src/vm/errors.rs`

**Interfaces:**
- Produces: `pub struct GasMeter` с `new(limit: u64) -> Self` и `charge(&mut self, cost: u64) -> Result<(), VmError>`; `pub fn opcode_cost(op: &OpCode, stack: &[Decimal]) -> u64`; вариант `VmError::OutOfGas { limit: u64, cost: u64, remaining: u64 }` с arm'ом Display.

- [ ] **Step 1: Написать падающие юнит-тесты**

В `src/vm/mod.rs` добавить строку `pub mod gas;` (после `pub mod functions;`).

В `src/vm/gas.rs` записать (целиком):

```rust
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, MathematicalOps};

use super::errors::VmError;
use crate::compiler::bytecode::OpCode;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_ops_cost_one() {
        assert_eq!(opcode_cost(&OpCode::PushConst(Decimal::ONE), &[]), 1);
        assert_eq!(opcode_cost(&OpCode::Jump(0), &[]), 1);
        assert_eq!(opcode_cost(&OpCode::JumpIfFalse(0), &[]), 1);
        assert_eq!(opcode_cost(&OpCode::Eq, &[]), 1);
        assert_eq!(opcode_cost(&OpCode::Not, &[]), 1);
        assert_eq!(opcode_cost(&OpCode::Neg, &[]), 1);
    }

    #[test]
    fn arithmetic_and_call_cost_three() {
        assert_eq!(opcode_cost(&OpCode::Add, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Sub, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Mul, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Div, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::FloorDiv, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Mod, &[]), 3);
        assert_eq!(opcode_cost(&OpCode::Call("max".to_string(), 2), &[]), 3);
    }

    #[test]
    fn pow_cost_scales_with_exponent() {
        let s = vec![Decimal::from(2), Decimal::from(1000)];
        assert_eq!(opcode_cost(&OpCode::Pow, &s), 1001);
    }

    #[test]
    fn pow_cost_fractional_and_negative() {
        let s = vec![Decimal::from(2), Decimal::new(5, 1)];
        assert_eq!(opcode_cost(&OpCode::Pow, &s), 2);
        let s = vec![Decimal::from(2), Decimal::from(-5)];
        assert_eq!(opcode_cost(&OpCode::Pow, &s), 6);
    }

    #[test]
    fn pow_cost_empty_stack_is_one() {
        assert_eq!(opcode_cost(&OpCode::Pow, &[]), 1);
    }

    #[test]
    fn meter_exact_boundary() {
        let mut m = GasMeter::new(9);
        assert!(m.charge(9).is_ok());
        assert!(matches!(m.charge(1), Err(VmError::OutOfGas { limit: 9, cost: 1, remaining: 0 })));
    }

    #[test]
    fn meter_accumulates() {
        let mut m = GasMeter::new(10);
        assert!(m.charge(3).is_ok());
        assert!(m.charge(3).is_ok());
        assert!(matches!(m.charge(5), Err(VmError::OutOfGas { limit: 10, cost: 5, remaining: 4 })));
    }

    #[test]
    fn meter_limit_zero() {
        let mut m = GasMeter::new(0);
        assert!(matches!(m.charge(1), Err(VmError::OutOfGas { limit: 0, cost: 1, remaining: 0 })));
    }
}
```

- [ ] **Step 2: Запустить, убедиться в падении**

Run: `cargo test`
Expected: FAIL — компиляция: `cannot find function opcode_cost`, `cannot find type GasMeter`, `no variant named OutOfGas` (тесты ссылаются на ещё не существующие сущности).

- [ ] **Step 3: Реализовать**

В `src/vm/errors.rs` добавить вариант в enum `VmError` (после `Overflow(String)`):

```rust
OutOfGas { limit: u64, cost: u64, remaining: u64 },
```

и arm в impl Display (в конец, после arm'а `Overflow`):

```rust
VmError::OutOfGas { limit, cost, remaining } => write!(
    f,
    "Out of gas: instruction cost {} exceeds remaining {} (limit {})",
    cost, remaining, limit
),
```

В `src/vm/gas.rs` ПЕРЕД модулем `#[cfg(test)] mod tests` добавить:

```rust
pub struct GasMeter {
    limit: u64,
    spent: u64,
}

impl GasMeter {
    pub fn new(limit: u64) -> Self {
        GasMeter { limit, spent: 0 }
    }

    pub fn charge(&mut self, cost: u64) -> Result<(), VmError> {
        let remaining = self.limit - self.spent;
        if cost > remaining {
            return Err(VmError::OutOfGas { limit: self.limit, cost, remaining });
        }
        self.spent += cost;
        Ok(())
    }
}

pub fn opcode_cost(op: &OpCode, stack: &[Decimal]) -> u64 {
    match op {
        OpCode::Add
        | OpCode::Sub
        | OpCode::Mul
        | OpCode::Div
        | OpCode::FloorDiv
        | OpCode::Mod
        | OpCode::Call(..) => 3,
        OpCode::Pow => {
            let exponent = stack
                .last()
                .map(|b| b.abs().ceil().to_u64().unwrap_or(u64::MAX))
                .unwrap_or(0);
            1u64.saturating_add(exponent)
        }
        _ => 1,
    }
}
```

- [ ] **Step 4: Запустить, убедиться в прохождении**

Run: `cargo test`
Expected: PASS — 8 tests, 0 failed (все в модуле `vm::gas::tests`; warnings допустимы).

- [ ] **Step 5: Коммит**

```bash
git add src/vm/gas.rs src/vm/mod.rs src/vm/errors.rs
git commit -m "feat: add gas meter, opcode cost table and OutOfGas error"
```

---

### Task 2: Лимит газа в цикле VM

**Files:**
- Modify: `src/vm/vm.rs:1-15` (сигнатура run, шапка цикла) и конец файла (тесты)
- Modify: `src/runtime/expr.rs:99`

**Interfaces:**
- Consumes: `GasMeter::new(u64)`, `GasMeter::charge(u64) -> Result<(), VmError>`, `opcode_cost(&OpCode, &[Decimal]) -> u64` из Task 1.
- Produces: `pub fn run(bytecode: &[OpCode], ctx: &Context, gas: Option<u64>) -> Result<Decimal, VmError>` (третий параметр обязателен для всех вызовов).

- [ ] **Step 1: Написать падающие интеграционные тесты**

В конец `src/vm/vm.rs` добавить:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::compile::Compiler;
    use crate::vm::errors::VmError;

    #[test]
    fn gas_limit_nine_allows_exact_expression() {
        let bytecode = Compiler::compile_str("1+2*3").unwrap();
        let ctx = Context::new();
        assert_eq!(run(&bytecode, &ctx, Some(9)).unwrap(), Decimal::from(9));
    }

    #[test]
    fn gas_limit_eight_stops_expression() {
        let bytecode = Compiler::compile_str("1+2*3").unwrap();
        let ctx = Context::new();
        assert!(matches!(run(&bytecode, &ctx, Some(8)), Err(VmError::OutOfGas { .. })));
    }

    #[test]
    fn gas_none_is_unmetered() {
        let bytecode = Compiler::compile_str("1+1").unwrap();
        let ctx = Context::new();
        assert_eq!(run(&bytecode, &ctx, None).unwrap(), Decimal::from(2));
    }
}
```

- [ ] **Step 2: Запустить, убедиться в падении**

Run: `cargo test`
Expected: FAIL — компиляция: `this function takes 2 arguments but 3 were supplied` (run ещё двухаргументный).

- [ ] **Step 3: Реализовать**

В `src/vm/vm.rs`:

строку 3 `use super::context::Context;` дополнить (вставить после неё):
```rust
use super::gas::{opcode_cost, GasMeter};
```

Заменить сигнатуру и шапку цикла (строки 11-15):
```rust
pub fn run(bytecode: &[OpCode], ctx: &Context, gas: Option<u64>) -> Result<Decimal, VmError> {
    let mut stack: Vec<Decimal> = Vec::new();
    let mut ip = 0;
    let mut meter = gas.map(GasMeter::new);

    while ip < bytecode.len() {
        if let Some(m) = meter.as_mut() {
            m.charge(opcode_cost(&bytecode[ip], &stack))?;
        }
```

(тело match и всё до конца функции не меняются).

В `src/runtime/expr.rs:99` единственный вызов привести к виду:
```rust
let result = run(&self.bytecode, &ctx, None).map_err(|e| match e {
```
(временно None — параметр API появится в Task 3).

- [ ] **Step 4: Запустить тесты**

Run: `cargo test`
Expected: PASS — 11 tests (8 из Task 1 + 3 новых), 0 failed.

Run: `export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" && VIRTUAL_ENV=$PWD/.venv .venv/bin/maturin develop --uv && .venv/bin/python -m pytest`
Expected: 69 passed (поведение Python-API не изменилось).

- [ ] **Step 5: Коммит**

```bash
git add src/vm/vm.rs src/runtime/expr.rs
git commit -m "feat: enforce optional gas limit in the VM loop"
```

---

### Task 3: Параметр gas в API + GasExhaustedError

**Files:**
- Modify: `src/lib.rs`
- Modify: `src/runtime/expr.rs:86-106`
- Test: `py_matheval/tests/test_matheval.py` (дополнить в конец)

**Interfaces:**
- Consumes: `run(bytecode, ctx, Option<u64>)` из Task 2; `VmError::OutOfGas { .. }` из Task 1.
- Produces (Python): `CompiledExpression.evaluate(vars: dict | None = None, gas: int | None = None) -> Decimal`; исключение `py_matheval.GasExhaustedError` (подкласс RuntimeError).

- [ ] **Step 1: Написать падающие pytest-тесты**

В `py_matheval/tests/test_matheval.py` заменить строку импорта:

```python
from py_matheval import CompiledExpression, GasExhaustedError
```

и добавить в конец файла:

```python
class TestGas:
    def test_exact_boundary_ok(self):
        assert CompiledExpression("1+2*3").evaluate(gas=9) == Decimal("9")

    def test_exact_boundary_exhausted(self):
        expr = CompiledExpression("1+2*3")
        with pytest.raises(GasExhaustedError, match="Out of gas"):
            expr.evaluate(gas=8)

    def test_pow_gas_ok_but_arithmetic_overflows(self):
        expr = CompiledExpression("2^1000")
        with pytest.raises(OverflowError, match="Pow overflow"):
            expr.evaluate(gas=1003)

    def test_pow_gas_exhausted_before_execution(self):
        expr = CompiledExpression("2^1000")
        with pytest.raises(GasExhaustedError):
            expr.evaluate(gas=1002)

    def test_cheap_pow_no_overflow(self):
        assert CompiledExpression("1^1000000").evaluate(gas=1000003) == Decimal("1")

    def test_cheap_pow_exhausted(self):
        with pytest.raises(GasExhaustedError):
            CompiledExpression("1^1000000").evaluate(gas=1000002)

    def test_zero_gas(self):
        with pytest.raises(GasExhaustedError):
            CompiledExpression("1").evaluate(gas=0)

    def test_negative_gas(self):
        with pytest.raises(ValueError, match="gas must be non-negative"):
            CompiledExpression("1").evaluate(gas=-1)

    def test_none_gas_unmetered(self):
        assert CompiledExpression("1^1000000").evaluate() == Decimal("1")

    def test_function_call_cost(self):
        assert CompiledExpression("max(1,2)").evaluate(gas=5) == Decimal("2")

    def test_function_call_exhausted(self):
        with pytest.raises(GasExhaustedError):
            CompiledExpression("max(1,2)").evaluate(gas=4)

    def test_is_runtime_error_subclass(self):
        assert issubclass(GasExhaustedError, RuntimeError)

    def test_catchable_as_runtime_error(self):
        expr = CompiledExpression("1")
        with pytest.raises(RuntimeError, match="Out of gas"):
            expr.evaluate(gas=0)
```

- [ ] **Step 2: Запустить, убедиться в падении**

Run: `.venv/bin/python -m pytest -k TestGas`
Expected: FAIL — collection error: `ImportError: cannot import name 'GasExhaustedError'`.

- [ ] **Step 3: Реализовать**

В `src/lib.rs`: строку `use pyo3_stub_gen::define_stub_info_gatherer;` заменить на:

```rust
use pyo3_stub_gen::{create_exception, define_stub_info_gatherer};
```

после строки `mod vm;` добавить:

```rust
create_exception!(py_matheval._lib, GasExhaustedError, pyo3::exceptions::PyRuntimeError);
```

в теле `#[pymodule] fn _lib` после `m.add_class::<CompiledExpression>()?;` добавить:

```rust
    m.add("GasExhaustedError", m.py().get_type::<GasExhaustedError>())?;
```

В `src/runtime/expr.rs` заменить метод evaluate (строки 86-106) целиком на:

```rust
    #[pyo3(signature = (vars=None, gas=None))]
    fn evaluate(&self, vars: Option<Bound<'_, PyDict>>, gas: Option<i64>) -> PyResult<Decimal> {
        let gas_limit = match gas {
            None => None,
            Some(g) if g >= 0 => Some(g as u64),
            Some(_) => {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "gas must be non-negative",
                ))
            }
        };

        let mut ctx = Context::new();

        if let Some(dict) = vars {
            for (key, value) in dict.iter() {
                let varid = key_to_varid(&key)?;
                let key_desc = varid.to_string();
                let value_dec = value_to_decimal(&value, &key_desc)?;
                ctx.vars.insert(varid, value_dec);
            }
        }

        let result = run(&self.bytecode, &ctx, gas_limit).map_err(|e| match e {
            VmError::Overflow(msg) => pyo3::exceptions::PyOverflowError::new_err(msg),
            VmError::DivisionByZero => pyo3::exceptions::PyZeroDivisionError::new_err("Division by zero"),
            VmError::OutOfGas { .. } => crate::GasExhaustedError::new_err(e.to_string()),
            other => pyo3::exceptions::PyRuntimeError::new_err(other.to_string()),
        })?;

        Ok(result)
    }
```

- [ ] **Step 4: Пересобрать и запустить тесты**

Run: `export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" && VIRTUAL_ENV=$PWD/.venv .venv/bin/maturin develop --uv && .venv/bin/python -m pytest`
Expected: 82 passed, 0 failed (69 старых + 13 TestGas).

Run: `cargo test`
Expected: PASS — 11 tests, 0 failed.

- [ ] **Step 5: Коммит**

```bash
git add src/lib.rs src/runtime/expr.rs py_matheval/tests/test_matheval.py
git commit -m "feat: optional gas parameter in evaluate raising GasExhaustedError"
```

---

### Task 4: Регенерация стабов и финальная проверка

**Files:**
- Modify: `py_matheval/_lib/__init__.pyi` (генерацией)

**Interfaces:**
- Consumes: публичный API из Task 3 (`evaluate(vars, gas)`, `GasExhaustedError`).

- [ ] **Step 1: Регенерировать стаб**

Run: `export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" && cargo run --bin stub_gen`
Expected: перезаписан `py_matheval/_lib/__init__.pyi`.

- [ ] **Step 2: Проверить содержимое стаба**

Run: `cat py_matheval/_lib/__init__.pyi`
Expected: содержит `class GasExhaustedError(RuntimeError): ...` и сигнатуру `def evaluate(self, vars: typing.Optional[dict] = None, gas: typing.Optional[int] = None) -> decimal.Decimal`.

- [ ] **Step 3: Финальная проверка**

Run: `cargo build 2>&1 | grep -c warning || true`
Expected: 0 (новых предупреждений нет).

Run: `cargo test`
Expected: 11 passed, 0 failed.

Run: `export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH" && VIRTUAL_ENV=$PWD/.venv .venv/bin/maturin develop --uv && .venv/bin/python -m pytest`
Expected: 82 passed, 0 failed.

Smoke (ручной критерий приёмки): `.venv/bin/python -c "from py_matheval import CompiledExpression, GasExhaustedError; CompiledExpression('2^100000000').evaluate(gas=1000)"` → `py_matheval.GasExhaustedError: Out of gas: instruction cost 100000001 exceeds remaining 998 (limit 1000)`.

- [ ] **Step 4: Коммит**

```bash
git add py_matheval/_lib/__init__.pyi
git commit -m "chore: regenerate type stubs for gas API"
```
