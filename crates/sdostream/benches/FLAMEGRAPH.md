# Flamegraph / perf für `learn_parallel`

Schritt-für-Schritt, ohne die typischen Stolperfallen (`sudo`+rustup, Criterion `--bench`-Konflikt).

## Was du brauchst

- `perf` (`perf --version`)
- `cargo flamegraph` (`cargo install flamegraph` falls fehlend)
- Repo-Root: `~/Documents/Repos/rust/sdo`

## 0. Aufräumen

```bash
cd /home/simon/Documents/Repos/rust/sdo
rm -f perf.data perf.data.old
rm -f crates/sdostream/benches/flamegraph_learn_parallel.svg
```

## 1. Debug-Symbole + perf erlauben

```bash
export CARGO_PROFILE_BENCH_DEBUG=true

# einmal pro Session (Passwort); danach reicht oft ohne --root
sudo sysctl -w kernel.perf_event_paranoid=1
```

## 2. Flamegraph erzeugen (empfohlen)

**Wichtig:** Filter als Positionsargument (`learn_parallel`), **nicht** `--bench learn_parallel`
(Cargo hängt sonst ein zweites `--bench` an → Criterion-Konflikt mit `--profile-time`).

```bash
cd /home/simon/Documents/Repos/rust/sdo
export CARGO_PROFILE_BENCH_DEBUG=true

cargo flamegraph -p sdostream --bench sdostream_bench \
  -o crates/sdostream/benches/flamegraph_learn_parallel.svg \
  -- --profile-time 20 learn_parallel
```

Erwartung in der Ausgabe:

```text
Benchmarking learn_parallel/k=50_dim=32: Complete (Analysis Disabled)
Benchmarking learn_parallel/k=200_dim=32: Complete (Analysis Disabled)
writing flamegraph to "crates/sdostream/benches/flamegraph_learn_parallel.svg"
```

Öffnen:

```bash
xdg-open crates/sdostream/benches/flamegraph_learn_parallel.svg
```

Im SVG suchen: `query_chunk` / `query_row` / `knn` (Query), `update_observations` (Fit),
`observers_worst_first` (Sort). Rayon verteilt Query über Worker-Threads — Breite über alle Stacks lesen.

Wenn `perf` trotz paranoid=1 scheitert:

```bash
cargo flamegraph -p sdostream --bench sdostream_bench \
  --root \
  -o crates/sdostream/benches/flamegraph_learn_parallel.svg \
  -- --profile-time 20 learn_parallel
```

## 3. Optional: `perf report` (Zahlen)

**Nicht** `sudo cargo …` — rustup kennt unter root oft keine Default-Toolchain.
Stattdessen: als User bauen, nur das Binary unter `perf`.

```bash
cd /home/simon/Documents/Repos/rust/sdo
export CARGO_PROFILE_BENCH_DEBUG=true
rm -f perf.data perf.data.old

# Warm build (kann mit Criterion-Konflikt enden — egal, Binary existiert danach)
cargo bench -p sdostream --bench sdostream_bench -- --profile-time 1 learn_parallel || true

BIN=$(ls -t target/release/deps/sdostream_bench-* | grep -vE '\.(d|rlib)$' | head -1)
echo "Using: $BIN"
test -x "$BIN"

# nur perf braucht ggf. Rechte; kein cargo unter sudo
sudo perf record -F 997 -g -o perf.data -- "$BIN" --profile-time 20 learn_parallel

sudo perf report -i perf.data --stdio --no-children --percent-limit 1 | head -80
```

## 4. Aufräumen danach

`perf.data` kann mehrere GB groß werden.

```bash
rm -f perf.data perf.data.old
# paranoid optional zurück:
# sudo sysctl -w kernel.perf_event_paranoid=4
```

## Schnell-Checkliste bei Fehlern

| Symptom | Ursache | Fix |
|--------|---------|-----|
| `Access to performance monitoring… paranoid` | keine CAP | `sysctl …=1` oder `flamegraph --root` |
| `argument cannot be used with…` + argv endet auf `--bench` | Criterion: `--bench` + `--profile-time` | nur `--profile-time 20 learn_parallel` |
| `env: 'cargo': No such file` | `sudo` ohne PATH | kein `sudo cargo`; Binary direkt profilieren |
| `rustup could not choose a version` | `sudo` → falsches HOME | wie oben: Binary als User, `perf` allein mit sudo |
| Report zeigt nur `env`/`rustup`/`malloc` | Bench lief nie | Flamegraph-Schritt 2; oder `BIN=…` prüfen |

## Ohne perf (Fallback)

Wall-Clock Query/Fit/Sort:

```bash
cargo test -p sdostream --features profile --release profile_learn_parallel_phases -- --nocapture
# → crates/sdostream/benches/phase_profile_learn_parallel.txt
```
