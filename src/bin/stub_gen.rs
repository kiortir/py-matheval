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
            let line = if line.trim_start().starts_with("def ") && !line.contains(" = ") {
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
            } else {
                line.to_string()
            };
            line.replace("(self, other: CompiledExpression)", "(self, other: builtins.object)")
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
