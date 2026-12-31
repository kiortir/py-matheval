use pyo3_stub_gen::Result;
use std::fs;

fn main() -> Result<()> {
    let stub = py_matheval::stub_info()?;
    stub.generate()?;
    let path = "py_matheval/_lib/__init__.pyi";
    let src = fs::read_to_string(path)?;
    let patched = src
        .lines()
        .map(|line| {
            // Apply the Optional-default rules to every def line: the guard
            // must NOT skip lines that already carry other defaults (the
            // module-level evaluate line gained defaults when release_gil
            // landed, which silently left a bare `vars: Optional[Any]`).
            // Each rule matches only the bare pattern, so re-running on an
            // already-defaulted param is a no-op.
            let line = if line.trim_start().starts_with("def ") {
                line.replace(": typing.Optional[dict],", ": typing.Optional[dict] = None,")
                    .replace(
                        ": typing.Optional[builtins.int],",
                        ": typing.Optional[builtins.int] = None,",
                    )
                    .replace(
                        ": typing.Optional[builtins.int])",
                        ": typing.Optional[builtins.int] = None)",
                    )
                    .replace(
                        ": typing.Optional[dict])",
                        ": typing.Optional[dict] = None)",
                    )
                    .replace(
                        ": typing.Optional[builtins.bool],",
                        ": typing.Optional[builtins.bool] = None,",
                    )
                    .replace(
                        ": typing.Optional[builtins.bool])",
                        ": typing.Optional[builtins.bool] = None)",
                    )
                    // `vars`-shaped params render as Optional[Any] once the
                    // generic expansion lands; they are always defaulted.
                    .replace(
                        ": typing.Optional[typing.Any],",
                        ": typing.Optional[typing.Any] = None,",
                    )
                    .replace(
                        ": typing.Optional[typing.Any])",
                        ": typing.Optional[typing.Any] = None)",
                    )
            } else {
                line.to_string()
            };
            // pyo3-stub-gen renders a `#[new] fn new(...)` as a plain method
            // when its first parameter is not `py: Python<'_>` (our VarContext
            // takes `data` directly); Python constructors are `__new__(cls)`.
            line.replace(
                "    def new(self, data:",
                "    def __new__(cls, data:",
            )
            .replace("(self, other: CompiledExpression)", "(self, other: builtins.object)")
                .replace(
                    "typing.Optional[dict]",
                    "typing.Optional[dict[typing.Any, typing.Any]]",
                )
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(path, patched)?;
    Ok(())
}
