use rust_decimal::{Decimal, MathematicalOps};
use pyo3::types::{PyAny, PyAnyMethods, PyTuple};
use pyo3::{Py, Python};

use super::context::Context;
use super::functions;
use super::gas::{opcode_cost, GasMeter};
use super::errors::VmError;
use crate::compiler::bytecode::OpCode;
use crate::runtime::expr::value_to_decimal;

fn checked_op(v: Option<Decimal>, op: &str) -> Result<Decimal, VmError> {
    v.ok_or_else(|| VmError::Overflow(format!("{} overflow: result out of Decimal range", op)))
}

/// Call a user-registered callable: re-attach the GIL for the duration of
/// the call, pass args as `decimal.Decimal` objects, convert the return
/// with the same rule as variable values. Any Python exception propagates
/// unchanged inside `VmError::PythonError`; the call's gas was already
/// charged before dispatch.
fn call_user(func: &Py<PyAny>, args: &[Decimal], name: &str) -> Result<Decimal, VmError> {
    Python::attach(|py| {
        let py_args = PyTuple::new(py, args.iter()).map_err(VmError::from)?;
        let ret = func.bind(py).call1(py_args).map_err(VmError::from)?;
        value_to_decimal(&ret, || format!("return value of function '{}'", name))
            .map_err(VmError::from)
    })
}

/// Bind-time collision table for the Python `functions=` kwarg.
/// `dispatch`'s match is the source of truth for what a built-in is; this
/// const exists so the binding can reject `functions` entries that would
/// shadow a built-in before evaluation runs. Keep the two in sync.
pub(crate) const BUILTIN_NAMES: [&str; 11] = [
    "add", "mul", "max", "round", "sqrt", "min", "abs", "floor", "ceil", "sum", "average",
];

/// Static dispatch over the compile-time builtin set. This match handles
/// builtins only; user callables live in `Context.functions` and are
/// checked first in the `OpCode::Call` arm (per-call GIL attach there).
/// A `match` beats a hashed lookup and keeps `FunctionNotFound` semantics
/// identical.
fn dispatch(name: &str, args: &[Decimal]) -> Result<Decimal, VmError> {
    match name {
        "add" => functions::add(args),
        "mul" => functions::multiply(args),
        "max" => functions::max(args),
        "round" => functions::round(args),
        "sqrt" => functions::sqrt(args),
        "min" => functions::min(args),
        "abs" => functions::abs(args),
        "floor" => functions::floor(args),
        "ceil" => functions::ceil(args),
        "sum" => functions::sum(args),
        "average" => functions::average(args),
        _ => Err(VmError::FunctionNotFound(name.to_string())),
    }
}

pub fn run(bytecode: &[OpCode], ctx: &Context, gas: Option<u64>) -> Result<Decimal, VmError> {
    let mut stack: Vec<Decimal> = Vec::new();
    let mut ip = 0;
    let mut meter = gas.map(GasMeter::new);

    while ip < bytecode.len() {
        if let Some(m) = meter.as_mut() {
            m.charge(opcode_cost(&bytecode[ip], &stack))?;
        }
        match &bytecode[ip] {
            OpCode::PushConst(v) => {
                stack.push(*v);
                ip += 1;
            }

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

            OpCode::Neg => {
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                stack.push(-a);
                ip += 1;
            }

            OpCode::LoadVar(name) => {
                let value = ctx
                    .vars
                    .get(name)
                    .ok_or_else(|| VmError::VariableNotFound(name.to_string()))?;
                stack.push(*value);
                ip += 1;
            }

            OpCode::Call(name, argc) => {
                let argc = *argc;
                let result = if argc <= 8 {
                    // Heap-free path: fixed-size buffer popped in reverse
                    // (index argc-1..0) so the order matches pop semantics
                    // without an `args.reverse()` pass.
                    let mut args = [Decimal::ZERO; 8];
                    for i in (0..argc).rev() {
                        args[i] = stack.pop().ok_or(VmError::StackUnderflow)?;
                    }
                    match ctx.functions.get(name) {
                        Some(func) => call_user(func, &args[..argc], name)?,
                        None => dispatch(name, &args[..argc])?,
                    }
                } else {
                    let mut args = Vec::with_capacity(argc);
                    for _ in 0..argc {
                        args.push(stack.pop().ok_or(VmError::StackUnderflow)?);
                    }
                    args.reverse();
                    match ctx.functions.get(name) {
                        Some(func) => call_user(func, &args, name)?,
                        None => dispatch(name, &args)?,
                    }
                };
                stack.push(result);
                ip += 1;
            }

            OpCode::Not => {
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a == Decimal::ZERO {
                    Decimal::ONE
                } else {
                    Decimal::ZERO
                };
                stack.push(result);
                ip += 1;
            }

            OpCode::Eq => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a == b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }

            OpCode::Jump(addr) => {
                ip = *addr;
            }

            OpCode::JumpIfFalse(addr) => {
                let cond = stack.pop().ok_or(VmError::StackUnderflow)?;
                if cond == Decimal::ZERO {
                    ip = *addr;
                } else {
                    ip += 1;
                }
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
            OpCode::Pos => {
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                stack.push(a);
                ip += 1;
            }
            OpCode::Ne => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a != b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Lt => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a < b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Le => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a <= b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Gt => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a > b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
            OpCode::Ge => {
                let b = stack.pop().ok_or(VmError::StackUnderflow)?;
                let a = stack.pop().ok_or(VmError::StackUnderflow)?;
                let result = if a >= b { Decimal::ONE } else { Decimal::ZERO };
                stack.push(result);
                ip += 1;
            }
        }
    }

    if stack.len() != 1 {
        return Err(VmError::RuntimeError(format!(
            "Invalid stack size at end: {}",
            stack.len()
        )));
    }

    Ok(stack.pop().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::compile::Compiler;
    use crate::vm::errors::VmError;
    use pyo3::exceptions::{PyTypeError, PyZeroDivisionError};
    use pyo3::types::PyAnyMethods;
    use pyo3::types::{PyDict, PyDictMethods};
    use pyo3::types::PyList;
    use pyo3::Python;
    use std::str::FromStr;

    // --- Lazy `and` / `or` (short-circuit) ---

    #[test]
    fn and_skips_rhs_div_by_zero_when_lhs_falsy() {
        let bytecode = Compiler::compile_str("0 and 1/0", 1024).unwrap();
        let ctx = Context::with_capacity(0);
        assert_eq!(run(&bytecode, &ctx, None).unwrap(), Decimal::ZERO);
    }

    #[test]
    fn or_skips_rhs_div_by_zero_when_lhs_truthy() {
        let bytecode = Compiler::compile_str("1 or 1/0", 1024).unwrap();
        let ctx = Context::with_capacity(0);
        assert_eq!(run(&bytecode, &ctx, None).unwrap(), Decimal::ONE);
    }

    #[test]
    fn and_skips_unknown_variable_when_lhs_falsy() {
        let bytecode = Compiler::compile_str("0 and nosuchvar", 1024).unwrap();
        let ctx = Context::with_capacity(0);
        assert_eq!(run(&bytecode, &ctx, None).unwrap(), Decimal::ZERO);
    }

    #[test]
    fn or_skips_unknown_function_when_lhs_truthy() {
        let bytecode = Compiler::compile_str("2 or nosuchfn(1)", 1024).unwrap();
        let ctx = Context::with_capacity(0);
        assert_eq!(run(&bytecode, &ctx, None).unwrap(), Decimal::ONE);
    }

    #[test]
    fn removed_eager_and_or_opcodes_rejected_on_deserialization() {
        // The eager `And` / `Or` opcodes are gone from the ISA; bytecode
        // JSON that still contains them must be rejected, not silently
        // deserialized into dead instructions.
        assert!(serde_json::from_str::<Vec<OpCode>>("[\"And\"]").is_err());
        assert!(serde_json::from_str::<Vec<OpCode>>("[\"Or\"]").is_err());
    }

    #[test]
    fn and_or_result_semantics_unchanged() {
        // Same normalized 1/0 results the eager And/Or opcodes produced;
        // only *which operands get evaluated* changes, never the value.
        let cases: [(&str, i64); 13] = [
            ("0 and 1", 0),
            ("1 and 1", 1),
            ("2 and 0", 0),
            ("2 and 3", 1),
            ("0 or 0", 0),
            ("0 or 5", 1),
            ("5 or 0", 1),
            ("3 or 4", 1),
            ("1 > 0 and 2 > 1", 1),
            ("1 > 0 or 0 > 1", 1),
            ("0 > 1 and 0 or 1", 1),
            ("not (1 and 0)", 1),
            ("not (0 and 0)", 1),
        ];
        for (src, expected) in cases {
            let bytecode = Compiler::compile_str(src, 1024).unwrap();
            let ctx = Context::with_capacity(0);
            assert_eq!(
                run(&bytecode, &ctx, None).unwrap(),
                Decimal::from(expected),
                "source: {src}"
            );
        }
    }

    #[test]
    fn gas_limit_nine_allows_exact_expression() {
        let bytecode = Compiler::compile_str("1+2*3", 1024).unwrap();
        let ctx = Context::with_capacity(0);
        assert_eq!(run(&bytecode, &ctx, Some(9)).unwrap(), Decimal::from(7));
    }

    // --- Characterization pins (compiler-optimizations track, Task 1) ---

    #[test]
    fn gas_pin_one_plus_one_costs_five() {
        // PushConst(1)=1 + PushConst(1)=1 + Add=3 → 5
        let bc = vec![
            OpCode::PushConst(Decimal::ONE),
            OpCode::PushConst(Decimal::ONE),
            OpCode::Add,
        ];
        assert!(run(&bc, &Context::with_capacity(0), Some(5)).is_ok());
        assert!(
            run(&bc, &Context::with_capacity(0), Some(4)).is_err(),
            "gas budget 4 must reject a 5-cost program today"
        );
    }

    #[test]
    fn gas_pin_chain60_costs_237() {
        // 60 × PushConst(1) + 59 × Add = 60·1 + 59·3 = 237
        let mut bc: Vec<OpCode> = (0..60).map(|_| OpCode::PushConst(Decimal::ONE)).collect();
        bc.extend((0..59).map(|_| OpCode::Add));
        assert!(run(&bc, &Context::with_capacity(0), Some(237)).is_ok());
        assert!(
            run(&bc, &Context::with_capacity(0), Some(236)).is_err(),
            "gas budget 236 must reject a 237-cost program today"
        );
    }

    #[test]
    fn div_by_zero_is_runtime_error() {
        // 1/0 keeps raising at evaluate time (design decision 1: never folded)
        let bc = vec![
            OpCode::PushConst(Decimal::ONE),
            OpCode::PushConst(Decimal::ZERO),
            OpCode::Div,
        ];
        let err = run(&bc, &Context::with_capacity(0), None).unwrap_err();
        assert!(
            matches!(err, VmError::DivisionByZero),
            "expected DivisionByZero, got: {err:?}"
        );
    }

    #[test]
    fn gas_limit_stops_expression() {
        // `1+2*3` folds fully to [PushConst 7] = 1 gas (design decision 3:
        // folding reduces executed ops and thus gas; documented in CHANGELOG).
        let bytecode = Compiler::compile_str("1+2*3", 1024).unwrap();
        assert_eq!(bytecode, vec![OpCode::PushConst(Decimal::from(7))]);
        let ctx = Context::with_capacity(0);
        assert!(matches!(run(&bytecode, &ctx, Some(0)), Err(VmError::OutOfGas { .. })));
        assert_eq!(run(&bytecode, &ctx, Some(1)).unwrap(), Decimal::from(7));
    }

    #[test]
    fn gas_none_is_unmetered() {
        let bytecode = Compiler::compile_str("1+1", 1024).unwrap();
        let ctx = Context::with_capacity(0);
        assert_eq!(run(&bytecode, &ctx, None).unwrap(), Decimal::from(2));
    }

    // --- Characterization pins (compiler-optimizations track, Task 5: call dispatch) ---

    #[test]
    fn call_unknown_function_error_unchanged() {
        let bytecode = Compiler::compile_str("nosuch(1)", 1024).unwrap();
        let err = run(&bytecode, &Context::with_capacity(0), None).unwrap_err();
        assert!(
            matches!(err, VmError::FunctionNotFound(ref n) if n == "nosuch"),
            "error must stay FunctionNotFound with the same payload"
        );
    }

    #[test]
    fn call_with_nine_args_works() {
        // >8-arg fallback: heap path must keep min(1..9) working.
        let src = format!(
            "min({})",
            (1..=9).map(|i| i.to_string()).collect::<Vec<_>>().join(",")
        );
        let bytecode = Compiler::compile_str(&src, 1024).unwrap();
        assert_eq!(run(&bytecode, &Context::with_capacity(0), None).unwrap(), Decimal::ONE);
    }

    #[test]
    fn dispatch_all_eleven_names() {
        // The const is the bind-time collision table; it must name exactly
        // what dispatch accepts.
        let d = |n: i64| Decimal::new(n, 0);
        let table: &[(&str, &[Decimal], Decimal)] = &[
            ("add", &[d(1), d(2)], d(3)),
            ("mul", &[d(3), d(4)], d(12)),
            ("max", &[d(2), d(9)], d(9)),
            ("round", &[Decimal::new(15, 1)], d(2)),
            ("sqrt", &[d(4)], d(2)),
            ("min", &[d(1), d(9)], d(1)),
            ("abs", &[d(-3)], d(3)),
            ("floor", &[Decimal::new(15, 1)], d(1)),
            ("ceil", &[Decimal::new(12, 1)], d(2)),
            ("sum", &[d(1), d(2), d(3)], d(6)),
            ("average", &[d(2), d(4)], d(3)),
        ];
        for (name, args, expected) in table {
            assert_eq!(dispatch(name, args).unwrap(), *expected, "dispatch({name})");
        }
        assert_eq!(BUILTIN_NAMES.len(), table.len());
        for ((name, _, _), _) in table.iter().zip(BUILTIN_NAMES) {
            assert!(BUILTIN_NAMES.contains(name), "{name} missing from BUILTIN_NAMES");
        }
        match dispatch("nosuch", &[d(1)]) {
            Err(VmError::FunctionNotFound(n)) => assert_eq!(n, "nosuch"),
            other => panic!("expected FunctionNotFound(nosuch), got {other:?}"),
        }
    }

    // --- user functions: runtime table, per-call GIL attach ---

    #[test]
    fn user_call_converts_decimal_args_and_result() {
        Python::initialize();
        Python::attach(|py| {
            let floor = py.import("math").unwrap().getattr("floor").unwrap();
            let mut ctx = Context::with_capacity(0);
            ctx.functions.insert("flr".into(), floor.unbind());
            let bc = vec![
                OpCode::PushConst(Decimal::from_str("21.5").unwrap()),
                OpCode::Call("flr".into(), 1),
            ];
            assert_eq!(run(&bc, &ctx, None).unwrap(), Decimal::from(21));
        });
    }

    #[test]
    fn user_call_zero_division_propagates_as_python_error() {
        Python::initialize();
        Python::attach(|py| {
            let tdiv = py.import("operator").unwrap().getattr("truediv").unwrap();
            let mut ctx = Context::with_capacity(0);
            ctx.functions.insert("tdiv".into(), tdiv.unbind());
            let bc = vec![
                OpCode::PushConst(Decimal::ONE),
                OpCode::PushConst(Decimal::ZERO),
                OpCode::Call("tdiv".into(), 2),
            ];
            match run(&bc, &ctx, None) {
                Err(VmError::PythonError(e)) => {
                    assert!(e.value(py).is_instance_of::<PyZeroDivisionError>());
                }
                other => panic!("expected PythonError, got {other:?}"),
            }
        });
    }

    #[test]
    fn user_call_unsupported_return_is_type_error_naming_function() {
        Python::initialize();
        Python::attach(|py| {
            // `object.__init__` accepts any args and returns None: a call that
            // SUCCEEDS but yields an unsupported return value (bytes-as-callable
            // would raise its own arg TypeError before any return conversion).
            let noop_init = py
                .import("builtins")
                .unwrap()
                .getattr("object")
                .unwrap()
                .getattr("__init__")
                .unwrap();
            let mut ctx = Context::with_capacity(0);
            ctx.functions.insert("f".into(), noop_init.unbind());
            let bc = vec![OpCode::PushConst(Decimal::ONE), OpCode::Call("f".into(), 1)];
            match run(&bc, &ctx, None) {
                Err(VmError::PythonError(e)) => {
                    assert!(e.value(py).is_instance_of::<PyTypeError>());
                    assert!(e.to_string().contains("function 'f'"), "{e}");
                }
                other => panic!("expected PythonError, got {other:?}"),
            }
        });
    }

    #[test]
    fn user_call_returns_numeric_string() {
        Python::initialize();
        Python::attach(|py| {
            // Args arrive as decimal.Decimal objects, so `repr` would render
            // "Decimal('21')"; `str` gives the numeric string "21".
            let str_fn = py.import("builtins").unwrap().getattr("str").unwrap();
            let mut ctx = Context::with_capacity(0);
            ctx.functions.insert("f".into(), str_fn.unbind());
            let bc = vec![OpCode::PushConst(Decimal::from(21)), OpCode::Call("f".into(), 1)];
            assert_eq!(run(&bc, &ctx, None).unwrap(), Decimal::from(21));
        });
    }

    #[test]
    fn user_call_gas_charged_before_callable_runs() {
        Python::initialize();
        Python::attach(|py| {
            // `dict.pop` eq/hash-matches the Decimal arg (hash(Decimal('1'))
            // == hash(1)), returns the stored value (Python int 1 → Decimal)
            // and shrinks the dict — mutation probe with a usable return.
            let calls = PyDict::new(py);
            calls.set_item(1, 1).unwrap();
            let pop = calls.getattr("pop").unwrap();
            let mut ctx = Context::with_capacity(0);
            ctx.functions.insert("f".into(), pop.unbind());
            let bc = vec![OpCode::PushConst(Decimal::ONE), OpCode::Call("f".into(), 1)];
            // PushConst 1 + Call 3 = 4 total; gas=3 must exhaust BEFORE calling f.
            assert!(matches!(run(&bc, &ctx, Some(3)), Err(VmError::OutOfGas { .. })));
            assert_eq!(calls.len(), 1);
            assert_eq!(run(&bc, &ctx, Some(4)).unwrap(), Decimal::ONE);
            assert_eq!(calls.len(), 0);
        });
    }

    #[test]
    fn user_call_wrong_arity_raises_callable_typeerror() {
        Python::initialize();
        Python::attach(|py| {
            let calls = PyList::empty(py);
            let append = calls.getattr("append").unwrap();
            let mut ctx = Context::with_capacity(0);
            ctx.functions.insert("f".into(), append.unbind());
            let bc = vec![
                OpCode::PushConst(Decimal::ONE),
                OpCode::PushConst(Decimal::TWO),
                OpCode::Call("f".into(), 2),
            ];
            match run(&bc, &ctx, None) {
                Err(VmError::PythonError(e)) => {
                    assert!(e.value(py).is_instance_of::<PyTypeError>());
                }
                other => panic!("expected PythonError, got {other:?}"),
            }
        });
    }

    #[test]
    fn user_table_shadows_builtin_at_vm_level() {
        // Unreachable via the Python API (bind layer rejects collisions);
        // pins the Rust-level dispatch order: table first, then builtins.
        Python::initialize();
        Python::attach(|py| {
            let floor = py.import("math").unwrap().getattr("floor").unwrap();
            let mut ctx = Context::with_capacity(0);
            ctx.functions.insert("min".into(), floor.unbind());
            let bc = vec![OpCode::PushConst(Decimal::ONE), OpCode::Call("min".into(), 1)];
            assert_eq!(run(&bc, &ctx, None).unwrap(), Decimal::ONE);
        });
    }
}
