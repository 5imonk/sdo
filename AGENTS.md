# AGENTS.md — Hinweise für KI-Agenten und Beiträger

Kurzkontext für Arbeit an diesem Workspace. Was die App kann und welche Laufarten, Views und Artefakte es gibt: [APP.md](APP.md) — dort zuerst lesen, bevor eine Aufgabe nur aus dem Diff erraten wird. Nutzer-Einstieg (Flags, Defaults, Beispiele): [README.md](README.md). Bibliothek und Thesis: Geschwister-Checkout `../sdo`.

## Repo und Branch

Dieser Baum ist **kein** eigenes Repository `sdo-eval`. Der Ordnername ist nur der lokale Checkout. Remote ist [`5imonk/sdo`](https://github.com/5imonk/sdo) (`origin`), Branch **`eval/standalone`** (`origin/eval/standalone`). Issues, PRs, CI und Dateien auf GitHub gehören dorthin — nicht in ein separates Eval-Repo suchen.

`../sdo` ist ein zweiter Checkout **desselben** Repos, in der Regel auf `main` (Bibliothek, Thesis). Path-Dependencies zeigen auf diesen Checkout, nicht auf einen anderen Git-Host.

## Workspace

- Ein Binary: `sdostream-clust-eval` (`src/`). Kein Library-Crate.
- Path-Dependencies auf `../sdo/crates/sdostream-clust` und `../sdo/crates/sdostream`. Nicht stillschweigend auf Git umstellen. `mtree` hängt am sdo-Workspace (`../mtree`), nicht an diesem Baum.
- Daten außerhalb des Trees (Default `--data-dir ../data`). Reports unter `out/` (gitignored), Pfad spiegelt den Datensatz.
- Sprache im Dialog mit dem Maintainer: **Deutsch**. README und CLI-Hilfe: Englisch — bestehende Konvention beibehalten. Die Oberfläche (`viz/`) ist Deutsch.
- Keine Secrets committen; keine Force-Pushes auf `main`; Commits nur auf ausdrückliche Anweisung.

## Thesis

Die fachliche Quelle ist die LaTeX-Thesis im **sdo**-Repo: [`../sdo/thesis/thesis.tex`](../sdo/thesis/thesis.tex) (Literatur: `thesis.bib`). Semantik, Formeln und Begründungen (SDOstreamclust, Metriken, Parameter, Evaluation) dort nachschlagen, bevor Annahmen über die Implementierung getroffen werden. Code in `../sdo` und diese Eval-CLI können von der Thesis abweichen; bei Widerspruch den Ist-Zustand im Code prüfen und die Abweichung nicht stillschweigend „korrigieren“.

## Oberflächen mitziehen

Eine Anweisung nennt oft nur eine Stelle (CLI-Flag, ein View, ein Plot). Dieselbe Semantik sitzt fast immer an mehreren Oberflächen. Vor dem Abschluss **jede** betroffene Stelle im Ist-Code suchen und mitändern, auch wenn der Auftrag nur eine nennt.

| Oberfläche | Wo |
|------------|----|
| CLI | `src/main.rs` (clap), Defaults, Help |
| Lauf-Logik | `src/experiment.rs`, `grid.rs`, `tpe_search.rs`, `baselines/` |
| Reports | `src/report.rs` — `summary.csv` / `summary.md` / `index.html`, Search-CSVs |
| Scatter | `src/scatter.rs` und der Player in `viz/js/views/viz.js` |
| Dashboard | `viz/index.html`, `viz/js/views/{run,results,viz,searchspace,experiments}.js`, `viz/js/params.js` |
| Server | `scripts/viz_server.py` (ein Lauf, `out/`, Form-State) |
| Shell-Läufe | `scripts/run_synthetic.sh`, `scripts/run_example_real.sh` |

Typische Kopplungen, die nicht nur die genannte Datei treffen:

- Neues oder geändertes Hyperparameter-Flag: clap, Config-Durchreichung an `SdoStreamClust`, Search-Space (`grid` / random / TPE), Formular `#trial` / `#random` / `#optimizer` (`params.js`, `run.js`), Form-State, Spalten in `summary.csv` / `search.csv` / Markdown / `index.html`, Experiment-Ansicht, Shell-Skripte wenn sie den Flag durchreichen.
- Metrik oder Ranking (`--metric`, Fenster, `--score-offset`, Rauschen `−1`): `src/metrics.rs`, Search-Ranking, KPI-Tabelle in `#results` und `#experiments`, Report-Header.
- Scatter-Feld (Observer, Cutoff, Labels, Warmup): JSON aus `scatter.rs` **und** Canvas/Sidebar/Tabelle in `#viz`.
- Trial-Slots (`trials/trial-*`, `.active-trial`, Search vs. Einzellauf): `src/slots.rs`, `#results`, `#trial`, Server.

Nach dem Diff kurz gegenprüfen: Flag-Name, Default und Einheit sind in CLI, GUI und Report dieselbe Sache. Ein View, der den Wert nur anzeigt, zählt mit.

## Dokumentation aktuell halten

Bei Änderungen, die der Nutzer sieht (Flags, Defaults, Report-Dateien, Dashboard-Verhalten, Datenlayout), **dieselbe Session** [README.md](README.md) am Ist-Zustand nachziehen (Tabellen, Beispiele, Oberflächen-Abschnitt). Doc-only ist ok, wenn der Code schon voraus ist.

[APP.md](APP.md) ist der Fähigkeiten-Überblick für neue Aufgaben (Laufarten, Metriken, Artefakte, Dashboard-Views). Sie **mitziehen**, sobald sich ändert, was die App kann oder welche Oberflächen und Report-Dateien es gibt — nicht erst, wenn ein Flag-Default wandert. Reine Flag-Defaults und Beispiele bleiben in der README.

Kleine lokale Fixes (Tippfehler, private Hilfe ohne Wirkung auf CLI, Reports oder `viz/`) brauchen keine Doc-Runde. Keine neuen Markdown-Dateien außer explizit gewünscht.

## Bibliothek

Semantik von Sampling, Observe, Predict, Cutoff, Graph und Labels lebt in `../sdo` ([`../sdo/AGENTS.md`](../sdo/AGENTS.md), `crates/sdostream/docs/`, `crates/sdostream-clust/docs/`). Hier nur verdrahten und auswerten. API-Änderungen an sdo nicht aus diesem Repo „mitflicken“, ohne dass der Nutzer das will. Die Library-Ref muss `learn_with_observer_scatter` / `observer_scatter_snapshot` enthalten.

## Tests

```bash
cargo test
```

Release für Läufe auf echten ARFFs (`cargo run --release`); Debug ist auf ~10k Zeilen spürbar langsam. Die Oberfläche ist statisches JS ohne Test-Runner: betroffene Views im Browser gegen `python3 scripts/viz_server.py` prüfen (`http://127.0.0.1:8766/viz/`), nicht nur den CLI-Pfad.

## Scope

Keine unaufgeforderten Refactors. `out/` und Datensätze nicht committen. Feature-Branches für größere Themen anlegen, wenn der Nutzer das will.
