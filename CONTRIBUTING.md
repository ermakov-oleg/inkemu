# Contributing

How the repository is laid out, how to build and test it, and what CI checks. This page is for working on inkemu
itself; to use it, start at [the documentation](https://ermakov-oleg.github.io/inkemu/docs/).

## How it fits together

The emulator core (Lua, drawing, text, network replay, lock screen) is Rust, the same one the page runs. The CLI, the
daemon, the MCP server and the window's server are Rust too; the window itself is the browser page.

| Part | What it is |
| --- | --- |
| `crates/inkcore` | The emulator core: one app, its Lua state, virtual time and lifecycle. |
| `crates/inkcore-wasm` | The core for the web page: a small C ABI with JSON commands, built by `scripts/build-web.sh` as an emscripten ES module and wrapped by `web/js/core.js`. |
| `crates/inkcore-mlua`, `crates/inkcore-mlua-sys` | Forks of mlua and mlua-sys (with lua-src and Lua 5.5.1 folded in) built with 32-bit Lua numbers, as on the reader; published only so that `inkcore` builds from crates.io. Their READMEs list the changes. |
| `crates/inkemu` | The native shell around `inkcore` (the app folder and the state directory on disk). With the default `cli` feature it is the `inkemu` binary: the command line, the command daemon, the window's server and the stdio MCP server (`inkemu mcp`). `crates/inkemu/pyproject.toml` packs that binary as the `inkemu-cli` wheel. |
| `crates/inkemu-py` | The PyO3 module `inkemu._core`: the native session behind the Python `Emu`. It uses `inkemu` without the `cli` feature. |
| `src/inkemu` | The Python package `inkemu`: `Emu` over `inkemu._core`, for pytest. It has no commands. |
| `web/` | The browser page; the `inkemu` binary embeds it for [the window](https://ermakov-oleg.github.io/inkemu/docs/guides/cli/#the-window). |

## Build and test

Building needs a Rust toolchain (rustup). `uv sync` builds both `inkemu._core` and the `inkemu` binary of the
`inkemu-cli` dev dependency into the venv, so `uv run inkemu` and the CLI and MCP tests run the code of the checkout.

```bash
cargo test
uv sync
uv run pytest
uv run ruff check && uv run ruff format --check
uv run python tools/make_images.py    # regenerate the screenshots in docs/images
```

`INKEMU_DEVICE_FONTS=DIR uv run pytest` also checks text widths against a captured device font: `DIR` holds the three
BDF files and `device-fonts.json` with widths measured on a reader. Without it that test is skipped.

### Updating the Lua forks

The reader's Lua has 32-bit integers and floats; `patches/lua32.patch` holds the changes that give the same to
mlua, mlua-sys and lua-src. `patches/makeseed-syscall.patch` keeps mlua-sys off glibc's `getrandom()` (glibc 2.25), so
the Linux binary links against manylinux2014's glibc 2.17. To move to a new upstream version:

1. Set `MLUA`, `MLUA_SYS`, `LUA_SRC` and `LUA_DIR` in `scripts/update-lua-fork.sh` to the new versions.
2. Run `scripts/update-lua-fork.sh`. It downloads them from crates.io, applies `patches/*.patch` (fix a patch and
   rerun if it does not apply) and replaces the upstream files in `crates/inkcore-mlua` and `crates/inkcore-mlua-sys`.
3. By hand: bump `version` in both forks' `Cargo.toml`, the `ffi` version in `crates/inkcore-mlua/Cargo.toml` and
   the `mlua` version in `crates/inkcore/Cargo.toml`; follow upstream dependency changes in the forks'
   `Cargo.toml`; update the versions in the forks' READMEs.
4. `cargo test` and `uv run pytest`; `inkcore` asserts the number types whenever it creates a Lua state, and CI's
   `wasm` job checks them under Wasm.

## The browser page

```bash
scripts/build-web.sh                 # builds the Wasm core into web/core/ (needs emscripten)
python3 -m http.server -d web        # then open http://localhost:8000
node --test 'web/tests/**/*.test.mjs'
```

## The documentation site

The documentation is an mkdocs-material site in `docs/`, built from the `docs` dependency group:

```bash
uv run --only-group docs mkdocs serve    # preview at http://127.0.0.1:8000
scripts/stage-pages.sh OUT_DIR           # the Pages artifact: the emulator at the root, these docs under docs/
```

`scripts/stage-pages.sh` needs `scripts/build-web.sh` first and builds the site with `--strict`. The Changelog page
includes `CHANGELOG.md` as it is. The site is written for app authors; the conformance checks, the deviations and
other notes about inkemu itself stay in the repository.

## Conformance and the contract

[`tests/conformance/`](tests/conformance/) holds one small Lua app plus JSON expectations per rule of the official
API contract; its [README](tests/conformance/README.md) describes the format.
`uv run python tools/conformance.py [SECTION ...]` runs them and `uv run pytest -q tests/test_conformance.py` does the
same under pytest.
[`tests/conformance/GAPS.md`](tests/conformance/GAPS.md) lists the rules each section pins and what no check covers
yet, and [`tests/conformance/pending.json`](tests/conformance/pending.json) holds the checks known to fail (none now). Where the
reader was measured and differs from the contract, inkemu follows the reader; each case is in
[`spec/deviations.md`](spec/deviations.md).

[`tools/spec_sync.py`](tools/spec_sync.py) compares the official contract with
[`spec/contract.lock`](spec/contract.lock) (the lock keeps only hashes, no contract text). When the contract changes,
the `spec-sync` skill in [`.claude/skills/spec-sync/`](.claude/skills/spec-sync/SKILL.md) walks through updating the
checks, the deviations and the lock.

## CI

`.github/workflows/ci.yml` runs on pushes to `main` and on pull requests:

- `lint`: `ruff check` and `ruff format --check`.
- `test`: `pytest` on Ubuntu and macOS with Python 3.11, 3.12, 3.13 and 3.14.
- `rust`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` (without the Lua forks, and once more for
  `inkemu` without the `cli` feature) and `cargo test` for the workspace except `inkemu-py`.
- `wasm`: builds two `inkcore` examples for `wasm32-unknown-emscripten`, runs them under Node and checks that the Wasm
  frame hash of the hello app equals the native one.
- `web`: builds the page's Wasm core, stages the Pages artifact (which builds this site), runs clippy on
  `inkcore-wasm` and the Node tests of `web/tests`.
- `package`: builds the wheels and sdists of `inkemu` and `inkemu-cli` with maturin, checks them with twine,
  smoke-tests the `inkemu-cli` wheel in a clean venv (`run`, `serve` with client commands, `window`, the `inkemu mcp`
  tool list), imports the `inkemu` wheel in another one and installs both sdists.

The other workflows:

- `pages.yml`: on pushes to `main`, builds the Wasm core, stages the site and deploys it to GitHub Pages.
- `publish.yml`: builds the sdists and wheels of `inkemu` and `inkemu-cli` (macOS arm64 and x86_64, manylinux
  x86_64 and aarch64), checks them and runs `cargo publish --workspace --dry-run`. A `vX.Y.Z` tag (it must match the
  versions in `pyproject.toml` and `Cargo.toml`) publishes both packages to PyPI, the four crates to crates.io
  (`inkcore-mlua-sys`, `inkcore-mlua`, `inkcore`, `inkemu`, skipping versions already there; trusted publishing) and a GitHub release with the
  binaries taken from the `inkemu-cli` wheels. A manual run uploads to TestPyPI; a pull request into `main` only
  builds and checks.
- `spec-sync.yml`: every Monday and on demand, compares the official contract with `spec/contract.lock` and opens a
  `spec-sync` issue when it changed.

## Credits

The API notes come from [omer-faruq-xteink/touch-licorice-apps](https://github.com/omer-faruq-xteink/touch-licorice-apps)
(`docs/firmware-notes.md`) and kycube/x4pro-emu. MIT licence, see
[LICENSE](https://github.com/ermakov-oleg/inkemu/blob/main/LICENSE).
