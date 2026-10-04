# Debugging `sdostream-clust-eval`

Breakpoints, Locals, Watch und Step Into/Over funktionieren in Cursor/VS Code mit **rust-analyzer** + **CodeLLDB**. Die Launch-Configs liegen unter [`.vscode/launch.json`](.vscode/launch.json).

## Voraussetzungen

1. Extension **rust-analyzer** (Rust-Sprachanalyse)
2. Extension **CodeLLDB** (`vadimcn.vscode-lldb`) — unter Linux/macOS der Debugger
3. Datasets unter `../data` (wie in der [README](README.md)), sonst schlagen die Beispiel-Configs fehl

Optional: Setting **Debug: Allow Breakpoints Everywhere** aktivieren, falls Breakpoints in Dependencies nicht greifen.

## Wichtig: Debug-Build, nicht `--release`

Die Scripts (`scripts/run_*.sh`) und die README nutzen `cargo run --release` für Geschwindigkeit.  
Für Debugging **ohne** `--release` bauen: sonst sind Viele Locals wegoptimiert und Breakpoints rutschen.

Debug-Läufe sind deutlich langsamer — für Breakpoints daher möglichst **eine Datei** oder einen **kleinen Grid** wählen (nicht die ganzen Synthetic-Familien).

---

## Alternative A — Cursor/VS Code + Launch Config (empfohlen)

1. Breakpoint in der Gutter setzen (z. B. in `src/main.rs`, `src/grid.rs`, …)
2. **Run and Debug** öffnen (`Ctrl+Shift+D`)
3. Eine der Configs wählen und starten (`F5`):

| Config | Zweck |
|--------|--------|
| **Debug: default ARFF (smoke)** | Default-Datei `synthetic/sequential_clean/sequentialdata_clean_1.arff` |
| **Debug: one file (concept_drift)** | Einzelne ARFF, schnell genug fürs Steppen |
| **Debug: glob family (sequential_clean)** | Eine Familie — länger, gut für Batch-/Report-Pfade |
| **Debug: small grid search (one file)** | Kleiner `--search grid` über `concept_drift` |
| **Debug: small TPE search (one file)** | Kleiner `--search tpe` über `concept_drift` |

Args in `.vscode/launch.json` anpassen (`--file`, `--k`, …). `cwd` ist der Repo-Root; `--data-dir ../data` und `--out-dir out` entsprechen dem üblichen Setup.

**Step Into** in die Library: lokal eingebundenes `../sdo/crates/sdostream-clust` — Breakpoints dort sind möglich, solange der `path`-Dependency-Eintrag in `Cargo.toml` aktiv ist.

---

## Alternative B — CodeLens / Command Palette (ohne Config-Auswahl)

1. Breakpoint setzen
2. Über `fn main` den **Debug**-CodeLens klicken  
   **oder** Command Palette → **Rust Analyzer: Debug**

Nachteil: CLI-Args sind dann oft leer bzw. Defaults — für dieses CLI meist unpraktisch. Besser Launch Config (A) oder Args in einer eigenen Config pflegen.

Neue Configs aus dem `Cargo.toml` erzeugen: Command Palette → **LLDB: Generate Launch Configurations from Cargo.toml**, gewünschte Abschnitte nach `.vscode/launch.json` kopieren und `args` ergänzen.

---

## Alternative C — Terminal: `rust-lldb` / `rust-gdb`

```bash
cargo build --bin sdostream-clust-eval

rust-lldb -- target/debug/sdostream-clust-eval \
  --data-dir ../data --out-dir out \
  --file example/concept_drift.arff
```

In der LLDB-Prompt z. B.:

```text
breakpoint set --file main.rs --line 120
run
frame variable
continue
```

Mit GDB analog: `rust-gdb -- …` (gleiche Binary/Args). Nützlich auf Remote-Maschinen oder wenn die IDE-Integration nervt.

---

## Alternative D — An laufenden Prozess anhängen

1. Im Terminal starten (ohne `--release`):

```bash
cargo build --bin sdostream-clust-eval
./target/debug/sdostream-clust-eval --data-dir ../data --out-dir out --file example/concept_drift.arff
```

2. PID merken (`ps`, Activity-Monitor, …)
3. In `launch.json` eine Attach-Config ergänzen:

```json
{
  "type": "lldb",
  "request": "attach",
  "name": "Attach: sdostream-clust-eval",
  "pid": "${command:pickProcess}",
  "sourceLanguages": ["rust"]
}
```

Sinnvoll bei langen Läufen, wenn der Breakpoint erst spät greifen soll.

---

## Alternative E — `println!` / `dbg!` (schnell, ohne Debugger)

```rust
dbg!(&args);
eprintln!("trial={} metric={:?}", i, score);
```

Kein Breakpoint-Setup, aber bei Streams/Grids oft schon genug. Ausgabe erscheint im Terminal (IDE-Debug-Console oder `cargo run`).

---

## Tipps für dieses Repo

- **Kleine Inputs:** `--file …` statt `--glob …` und statt `./scripts/run_synthetic.sh`
- **Search debuggen:** kleine Listen (`--k 50,100`) oder wenige TPE-Trials (`--search tpe --n-trials 5`), nicht den großen Random-/TPE-Search
- **TPE-Pfad:** Ask/Tell liegt in `src/tpe_search.rs`; Breakpoints dort + in `eval_trial_across_files` / `run_search`
- **Library:** mit lokalem `path = "../sdo/crates/sdostream-clust"` in die Clustering-Logik steppen; bei Git-Dependency ggf. nur Source-Map / checkout lokal spiegeln
- **Viz/Search:** `--no-viz` oder `--search` ändern, was geschrieben wird — Breakpoints in `report.rs` / `scatter.rs` nur treffen, wenn der Pfad auch ausgeführt wird
- **Geschwindigkeit vs. Sichtbarkeit:** einmal mit Debug-Build steppen, danach wieder `--release` für volle Läufe

## Kurz-Checkliste

1. CodeLLDB installiert?
2. Debug-Config in Run and Debug gewählt?
3. Breakpoint rot (nicht grau)?
4. Debug-Binary (`target/debug/…`), nicht `target/release/…`?
5. `--data-dir` zeigt auf vorhandene ARFFs?
