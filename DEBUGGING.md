# Debugging `sdostream-clust-eval`

Breakpoints, locals, watch, and step into/over work in Cursor/VS Code with **rust-analyzer** + **CodeLLDB**. Launch configs live in [`.vscode/launch.json`](.vscode/launch.json).

## Requirements

1. Extension **rust-analyzer**
2. Extension **CodeLLDB** (`vadimcn.vscode-lldb`) — the debugger on Linux/macOS
3. Datasets under `../data` (as in the [README](README.md)), otherwise the example configs fail

Optional: enable **Debug: Allow Breakpoints Everywhere** if breakpoints in dependencies do not bind.

## Important: a debug build, not `--release`

The scripts (`scripts/run_*.sh`) and the README use `cargo run --release` for speed.
For debugging, build **without** `--release`: otherwise many locals are optimized away and breakpoints slip.

Debug runs are much slower — for breakpoints pick **one file** or a **small grid** (not the whole synthetic families).

---

## Alternative A — Cursor/VS Code + launch config (recommended)

1. Set a breakpoint in the gutter (for example in `src/main.rs`, `src/grid.rs`, …)
2. Open **Run and Debug** (`Ctrl+Shift+D`)
3. Pick one of the configs and start (`F5`):

| Config | Purpose |
|--------|---------|
| **Debug: default ARFF (smoke)** | Default file `synthetic/sequential_clean/sequentialdata_clean_1.arff` |
| **Debug: one file (concept_drift)** | One ARFF, fast enough to step |
| **Debug: glob family (sequential_clean)** | One family — longer, useful for batch and report paths |
| **Debug: small grid search (one file)** | A small `--search grid` over `concept_drift` |
| **Debug: small TPE search (one file)** | A small `--search tpe` over `concept_drift` |

Adjust args in `.vscode/launch.json` (`--file`, `--k`, …). `cwd` is the repo root; `--data-dir ../data` and `--out-dir out` match the usual setup.

**Step Into** the library: the locally linked `../sdo/crates/sdostream-clust` — breakpoints there work as long as the `path` dependency in `Cargo.toml` is active.

---

## Alternative B — CodeLens / command palette (no config pick)

1. Set a breakpoint
2. Click the **Debug** CodeLens above `fn main`
   **or** Command Palette → **Rust Analyzer: Debug**

Downside: CLI args are then often empty or defaults — usually impractical for this CLI. Prefer launch config (A), or keep args in a config of your own.

Generate new configs from `Cargo.toml`: Command Palette → **LLDB: Generate Launch Configurations from Cargo.toml**, copy the sections you want into `.vscode/launch.json`, and add `args`.

---

## Alternative C — Terminal: `rust-lldb` / `rust-gdb`

```bash
cargo build --bin sdostream-clust-eval

rust-lldb -- target/debug/sdostream-clust-eval \
  --data-dir ../data --out-dir out \
  --file example/concept_drift.arff
```

At the LLDB prompt, for example:

```text
breakpoint set --file main.rs --line 120
run
frame variable
continue
```

With GDB the same way: `rust-gdb -- …` (same binary and args). Useful on remote machines or when the IDE integration gets in the way.

---

## Alternative D — Attach to a running process

1. Start in a terminal (without `--release`):

```bash
cargo build --bin sdostream-clust-eval
./target/debug/sdostream-clust-eval --data-dir ../data --out-dir out --file example/concept_drift.arff
```

2. Note the PID (`ps`, Activity Monitor, …)
3. Add an attach config in `launch.json`:

```json
{
  "type": "lldb",
  "request": "attach",
  "name": "Attach: sdostream-clust-eval",
  "pid": "${command:pickProcess}",
  "sourceLanguages": ["rust"]
}
```

Useful for long runs when the breakpoint should hit only late.

---

## Alternative E — `println!` / `dbg!` (fast, no debugger)

```rust
dbg!(&args);
eprintln!("trial={} metric={:?}", i, score);
```

No breakpoint setup, and often enough for streams and grids. Output appears in the terminal (IDE debug console or `cargo run`).

---

## Tips for this repo

- **Small inputs:** `--file …` instead of `--glob …` and instead of `./scripts/run_synthetic.sh`
- **Debug a search:** small lists (`--k 50,100`) or few TPE trials (`--search tpe --n-trials 5`), not the large random or TPE search
- **TPE path:** ask/tell lives in `src/tpe_search.rs`; breakpoints there and in `eval_trial_across_files` / `run_search`
- **Library:** with a local `path = "../sdo/crates/sdostream-clust"` you can step into the clustering logic; a git dependency may need a local source map or checkout
- **Viz/search:** `--no-viz` or `--search` changes what is written — breakpoints in `report.rs` / `scatter.rs` only hit when that path actually runs
- **Speed vs visibility:** step once with a debug build, then use `--release` again for full runs

## Short checklist

1. CodeLLDB installed?
2. Debug config selected in Run and Debug?
3. Breakpoint red (not grey)?
4. Debug binary (`target/debug/…`), not `target/release/…`?
5. `--data-dir` points at existing ARFFs?
