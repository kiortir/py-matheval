# Инфраструктура и упаковка — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Сделать пакет корректным и безопасным к публикации: MIT-лицензия, отсутствие мaturin в runtime-зависимостях, тесты как гейт релиза в CI, чистка мёртвого файла.

**Architecture:** Четыре независимые задачи конфигурации: метаданные лицензии в pyproject + LICENSE; удаление runtime-зависимости с регенерацией uv.lock; удаление мёртвого файла; новый джоб `test` в CI, блокирующий джоб `release`.

**Tech Stack:** maturin 1.13 (PEP 639: `license = "MIT"` + классификатор — проверено, пишет `License-Expression: MIT` без ошибок), GitHub Actions, uv 0.11.6.

## Global Constraints

- Спека: `docs/superpowers/specs/2026-08-28-infra-packaging-design.md`
- Лицензия: MIT, строка копирайта `Copyright (c) 2026 kiortir`
- Существующие сборочные джобы CI (linux/musllinux/windows/macos/sdist) НЕ изменяются
- Rust-код не изменяется вовсе
- Команды среды этого компьютера:
  - cargo: `PATH="$HOME/.cargo/bin:$PATH" cargo ...`
  - maturin: `.venv/bin/maturin` (локальные сборки wheel — с `--skip-auditwheel`, т.к. системный glibc свежее manylinux2014; это не влияет на CI, где сборка идёт в контейнере)
  - pytest: `.venv/bin/pytest`
  - uv: `~/.local/bin/uv`
  - системный python3 имеет модуль `yaml`
- Базовые линии тестов (до и после должны совпадать): `cargo test` → 11 passed; `.venv/bin/pytest` → 83 passed
- Валидация METADATA wheel (python-однострочник):
  ```
  python3 -c "import zipfile,glob; w=sorted(glob.glob('<DIR>/*.whl'))[-1]; m=zipfile.ZipFile(w).read('py_matheval-0.1.0.dist-info/METADATA').decode(); print([l for l in m.splitlines() if 'License' in l or 'Requires-Dist' in l])"
  ```

---

### Task 1: LICENSE и метаданные лицензии

**Files:**
- Create: `LICENSE`
- Modify: `pyproject.toml`

**Interfaces:**
- Consumes: ничего
- Produces: `LICENSE` в корне; `license = "MIT"` + классификатор в `[project]` — последующие задачи не зависят от них

- [ ] **Step 1: Создать LICENSE**

Создать файл `LICENSE` с содержимым (каноничный текст MIT):

```
MIT License

Copyright (c) 2026 kiortir

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

- [ ] **Step 2: Поправить pyproject.toml**

В секции `[project]` добавить `license = "MIT"` после `requires-python` и строку классификатора первой в списке `classifiers`. Итоговая секция:

```toml
[project]
name = "py_matheval"
requires-python = ">=3.8"
license = "MIT"
classifiers = [
    "License :: OSI Approved :: MIT License",
    "Programming Language :: Rust",
    "Programming Language :: Python :: Implementation :: CPython",
    "Programming Language :: Python :: Implementation :: PyPy",
]
dynamic = ["version"]
```

Секции `dependencies`, `[tool.maturin]`, `[tool.pytest.ini_options]` в этой задаче не трогать.

- [ ] **Step 3: Собрать wheel и проверить METADATA**

```bash
PATH="$HOME/.cargo/bin:$PATH" .venv/bin/maturin build --skip-auditwheel --out /tmp/opencode/dist-t1
python3 -c "import zipfile,glob; w=sorted(glob.glob('/tmp/opencode/dist-t1/*.whl'))[-1]; m=zipfile.ZipFile(w).read('py_matheval-0.1.0.dist-info/METADATA').decode(); print([l for l in m.splitlines() if 'License' in l or 'Requires-Dist' in l])"
```

Expected: `['Classifier: License :: OSI Approved :: MIT License', 'License-Expression: MIT', 'Requires-Dist: maturin (>=1.13.1)']` (maturin в зависимостях уберём в Task 2).

- [ ] **Step 4: Коммит**

```bash
git add LICENSE pyproject.toml
git commit -m "chore: add MIT license and packaging metadata"
```

---

### Task 2: Убрать maturin из runtime-зависимостей

**Files:**
- Modify: `pyproject.toml`
- Modify: `uv.lock` (регенерация)

**Interfaces:**
- Consumes: pyproject из Task 1
- Produces: пакет без `Requires-Dist` — влияет на публикуемые wheel; CI-джоб из Task 4 ставит пакет с `pip install -e .` и от этого не зависит

- [ ] **Step 1: Удалить dependencies из pyproject.toml**

Удалить целиком строки:

```toml
dependencies = [
    "maturin>=1.13.1",
]
```

(ключ вместе со значением; секции `[build-system].requires` это не затрагивает — maturin остаётся сборочной зависимостью).

- [ ] **Step 2: Регенерировать uv.lock**

```bash
~/.local/bin/uv lock
git diff --stat uv.lock
```

Expected: uv.lock изменён, в нём исчезли строки про maturin (`grep -c maturin uv.lock` → `0`).

- [ ] **Step 3: Собрать wheel и проверить отсутствие Requires-Dist**

```bash
PATH="$HOME/.cargo/bin:$PATH" .venv/bin/maturin build --skip-auditwheel --out /tmp/opencode/dist-t2
python3 -c "import zipfile,glob; w=sorted(glob.glob('/tmp/opencode/dist-t2/*.whl'))[-1]; m=zipfile.ZipFile(w).read('py_matheval-0.1.0.dist-info/METADATA').decode(); print([l for l in m.splitlines() if 'Requires-Dist' in l])"
```

Expected: `[]`.

- [ ] **Step 4: Тесты не сломаны**

```bash
PATH="$HOME/.cargo/bin:$PATH" cargo test 2>&1 | grep "test result"
.venv/bin/pytest -q 2>&1 | tail -1
```

Expected: `11 passed` (все строки), `83 passed`.

- [ ] **Step 5: Коммит**

```bash
git add pyproject.toml uv.lock
git commit -m "fix: drop maturin from runtime dependencies"
```

---

### Task 3: Удалить мёртвый файл py_matheval.py

**Files:**
- Delete: `py_matheval/py_matheval.py`

**Interfaces:**
- Consumes: ничего
- Produces: wheel больше не содержит `py_matheval/py_matheval.py` (сейчас входит в wheel — видно по содержимому dist/*.whl)

- [ ] **Step 1: Удалить файл**

```bash
git rm py_matheval/py_matheval.py
```

- [ ] **Step 2: Тесты не сломаны**

```bash
.venv/bin/pytest -q 2>&1 | tail -1
```

Expected: `83 passed`.

- [ ] **Step 3: Проверить, что файла нет в wheel**

```bash
PATH="$HOME/.cargo/bin:$PATH" .venv/bin/maturin build --skip-auditwheel --out /tmp/opencode/dist-t3
python3 -c "import zipfile,glob; w=sorted(glob.glob('/tmp/opencode/dist-t3/*.whl'))[-1]; names=zipfile.ZipFile(w).namelist(); print('py_matheval/py_matheval.py' in names)"
```

Expected: `False`.

- [ ] **Step 4: Коммит**

```bash
git commit -m "chore: remove dead py_matheval.py module"
```

(файл уже в индексе после `git rm` — новых `git add` не нужно).

---

### Task 4: CI — джоб test и блокировка релиза

**Files:**
- Modify: `.github/workflows/CI.yml`

**Interfaces:**
- Consumes: пакет из Tasks 1–3 (ставится через `pip install -e .`)
- Produces: джоб `test`, входящий в `needs` джоба `release`

- [ ] **Step 1: Добавить джоб test**

Вставить после джоба `macos` и перед джобом `sdist`:

```yaml
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6
      - uses: dtolnay/rust-toolchain@stable
      - uses: Swatinem/rust-cache@v2
      - uses: actions/setup-python@v6
        with:
          python-version: "3.x"
      - name: Rust tests
        run: cargo test
      - name: Install project and pytest
        run: pip install -e . pytest
      - name: Python tests
        run: pytest
```

Обоснование рецепта: wheel не содержит `py_matheval/tests` (maturin исключает), а pytest из чекаута репозитория импортирует локальный пакет `py_matheval` — поэтому ставим editable (`pip install -e .` кладёт скомпилированный `.so` в дерево исходников), это ровно то, как устроена локальная разработка.

- [ ] **Step 2: Заблокировать release падением тестов**

У джоба `release` заменить строку:

```yaml
    needs: [linux, musllinux, windows, macos, sdist]
```

на:

```yaml
    needs: [linux, musllinux, windows, macos, sdist, test]
```

- [ ] **Step 3: Валидация YAML**

```bash
python3 -c "import yaml; d=yaml.safe_load(open('.github/workflows/CI.yml')); print(sorted(d['jobs'].keys()), d['jobs']['release']['needs'])"
```

Expected: `['linux', 'macos', 'musllinux', 'release', 'sdist', 'test'] ['linux', 'musllinux', 'windows', 'macos', 'sdist', 'test']`.

- [ ] **Step 4: Финальный локальный смоук**

```bash
PATH="$HOME/.cargo/bin:$PATH" cargo test 2>&1 | grep "test result"
.venv/bin/pytest -q 2>&1 | tail -1
```

Expected: `11 passed` (все строки), `83 passed`.

- [ ] **Step 5: Коммит**

```bash
git add .github/workflows/CI.yml
git commit -m "ci: add test job and gate release on it"
```

Полная верификация джоба — после пуша в main: джоб `test` должен быть зелёным.

---

## Самопроверка плана (выполнена при написании)

1. **Покрытие спеки:** п.1 спеки (pyproject) → Tasks 1–2; п.2 (LICENSE) → Task 1; п.3 (CI) → Task 4; п.4 (чистка) → Task 3; верификация спеки → шаги 4 каждого task + финальный пуш. Гэпов нет.
2. **Плейсхолдеры:** отсутствуют, все команды и код приведены полностью.
3. **Консистентность:** команды окружения сверены с реальным расположением инструментов (cargo в `~/.cargo/bin`, maturin/pytest в `.venv/bin`, uv в `~/.local/bin`).
