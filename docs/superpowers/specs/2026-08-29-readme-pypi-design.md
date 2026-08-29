# Дизайн: README + метаданные PyPI + CHANGELOG (подпроект 4)

Дата: 2026-08-29
Статус: одобрен пользователем
Предыдущие спеки: docs/superpowers/specs/ (gas-metering, infra-packaging, nesting-depth-limit, overflow-and-named-vars, api-ux)

## 1. Контекст и цель

Библиотека готова к публикации: рабочий функционал (4 закрытых подпроекта), CI с тестами и релизом по тегам, MIT-лицензия. Не хватает публичного лица: README, метаданных PyPI и CHANGELOG. Подпроект 4 закрывает этот пробел одним docs/config-изменением без единой строки кода в вычислительном пути.

Точка ветвления: main @ 748c335 (чистое дерево).

## 2. Решения (из брейнсторминга)

| Вопрос | Решение |
|---|---|
| Язык README | Английский |
| URL репозитория | https://github.com/kiortir/py-matheval (с дефисом!) |
| Формат CHANGELOG | Keep a Changelog; секция [Unreleased] сейчас, 0.1.0 появится при теге |
| Метаданные | Полный пакет: description, readme, authors, urls; email публичен |
| License-классификатор | УБРАТЬ (PEP 639: License-Expression: MIT заменяет; рекомендация финального ревью подпроекта 1) |
| Размер README | Подход B «стандартный» (~250 строк): туториал + справочник |

## 3. README.md

Язык: английский. Без бейджей. Структура:

1. **Заголовок + однострочник** — `# py_matheval` + description-текст.
2. **Features** — буллеты: точная Decimal-арифметика; gas-метринг; лимит глубины вложенности; pickle/repr; bytecode JSON; именованные + UUID-переменные; потокобезопасный evaluate (GIL release).
3. **Installation** — `pip install py_matheval` (PyPI) + из исходников через maturin.
4. **Quickstart** — исполняемые сниппеты:
   - модульный `evaluate()`;
   - `CompiledExpression` + `evaluate(vars=...)` + gas;
   - `variables()`, `repr()`, pickle round-trip.
5. **API overview** — сигнатуры: `evaluate(expression, vars=None, gas=None, max_depth=None)`, класс `CompiledExpression(expression, max_depth=None)` с методами `evaluate(vars=None, gas=None)`, `variables()`, `to_bytecode_json()`, `from_bytecode_json(json)` (classmethod); `GasExhaustedError`; таблица операторов (арифметика, `//`, `%`, `^`, сравнения, `and/or/not`, тернарный `? :`); список функций: min, max, sqrt, abs, floor, ceil, sum, average, add, mul, round.
6. **Safety** — gas-метринг (единицы: light 1, arith/Call 3, Pow 1+⌈|b|⌉), max_depth (default 15, cap 1024), overflow/div-by-zero защиты.
7. **Local development** — `cargo test`; `PATH=$HOME/.cargo/bin:$HOME/.local/bin:$PATH .venv/bin/maturin develop --uv` (cargo ищется в ~/.cargo/bin, uv в ~/.local/bin); `.venv/bin/pytest`; регенерация стабов `cargo run --bin stub_gen`.
8. **License** — MIT.

Контракт: все сниппеты в Quickstart обязаны исполняться на текущем API (проверка прогоном в шаге верификации).

## 4. pyproject.toml

Точное состояние [project] после изменения:

```toml
[project]
name = "py_matheval"
description = "Math expression evaluator with exact Decimal arithmetic, gas metering and nesting-depth limits — powered by Rust"
readme = "README.md"
requires-python = ">=3.8"
license = "MIT"
authors = [{ name = "kiortir", email = "kiortir@yandex.ru" }]
classifiers = [
    "Programming Language :: Rust",
    "Programming Language :: Python :: Implementation :: CPython",
    "Programming Language :: Python :: Implementation :: PyPy",
]
dynamic = ["version"]

[project.urls]
Homepage = "https://github.com/kiortir/py-matheval"
Repository = "https://github.com/kiortir/py-matheval"
```

Изменения: +description, +readme, +authors, +urls; из classifiers удалена строка License (осталось 3). Всё остальное (build-system, tool.maturin, pytest) не трогается.

## 5. CHANGELOG.md

Формат Keep a Changelog 1.1.0 (заголовок-ссылка на keep-a-changelog.com, сем-ver). Секция `## [Unreleased]` → `### Added` — весь начальный API:

- `CompiledExpression` с компиляцией в bytecode и `evaluate(vars, gas)`
- Модульный `evaluate(expression, vars, gas, max_depth)` шорткат
- Gas-метринг + `GasExhaustedError`
- Лимит глубины вложенности `max_depth` (default 15, диапазон 1..=1024; оговорка: `max_depth=None` → 15)
- `variables()`, `__repr__`, `__eq__`, pickle-поддержка
- `to_bytecode_json` / `from_bytecode_json`
- Именованные и UUID-переменные
- Защиты: overflow, деление на ноль

## 6. Верификация

1. `PATH=$HOME/.cargo/bin:$HOME/.local/bin:$PATH .venv/bin/maturin build` (uv ищется в ~/.local/bin; точный флаговый набор уточняется в плане по поведению локального maturin 1.13.1) → распаковать METADATA из wheel в target/wheels и проверить: `Description` из README, `Description-Content-Type: text/markdown`, `Project-URL: Homepage` и `Project-URL: Repository`, `Author-email: kiortir <kiortir@yandex.ru>`, `License-Expression: MIT` остаётся, классификатора License НЕТ, `Requires-Dist` пуст.
2. Quickstart-сниппеты из README прогнать через `.venv/bin/python` — все обязаны исполниться без ошибок.
3. Sanity: `PATH=$HOME/.cargo/bin:$PATH cargo test` → 18 passed; `.venv/bin/pytest` → 114 passed (документация не ломает код).

## 7. Не-цели

- Бейджи (CI/PyPI) — пока нет remote/публикации
- Докс-сайт, doctests
- Изменения CI
- Смена requires-python (остаётся >=3.8)
- Фикс стаб-дефолтов pyfunction (артефакт pyo3-stub-gen 0.22.2; принят, апстрим-вопрос; README не обещает дефолты в сигнатурах типов)
- Категория Development Status и прочие классификаторы — добавить при первом релизе
