# APP.md — Was diese App kann

Überblick für neue Aufgaben. Flag-Tabellen, Defaults und Beispiele: [README.md](README.md). Arbeitsregeln: [AGENTS.md](AGENTS.md). Fachliche Semantik (SDOstreamclust, Metriken, Parameter): Thesis in `../sdo/thesis/thesis.tex`. Die Bibliothek selbst liegt in `../sdo`, nicht hier.

Dieses Dokument beschreibt den **Ist-Zustand**. Wenn sich Fähigkeiten, Laufarten, Views oder Report-Artefakte ändern, **dieselbe Session** hier nachziehen (siehe AGENTS.md, „Dokumentation aktuell halten“).

## Zweck

Ein Binary, `sdostream-clust-eval`, wertet Stream-Clustering auf numerischen ARFF-Dateien aus und schreibt Berichte unter `out/` (gitignored). Der Pfad spiegelt den Datensatz.

Standardalgorithmus ist **SDOstream-clust** (Path-Dependency `../sdo`). Dieselbe CLI kann stattdessen die Baselines **DBSTREAM**, **DenStream** und **CluStream** bewerten (`--baseline`). Die App trainiert die Modelle nicht als Bibliothek und ändert die Library-API nicht.

Eingabe: `@data` mit Komma-Floats, letzte Spalte = Klasse. Nach dem Laden wird jede Feature-Spalte min-max auf `[0, 1]` skaliert. Es gibt kein Zeit-Attribut; der Index ist `1 … n`. Klasse `−1` gilt als Rauschen und fällt aus ARI, NMI und Purity.

## Drei Laufarten

Dieselbe CLI, unterschieden über Flags:

1. **Einzelauswertung** (ohne `--search` und ohne `--experiment`). Ein `--file` oder ein `--glob` über eine Familie. Feste Hyperparameter. Schreibt Summary, SVG-Plots und optional den Scatter-Player.
2. **Hyperparameter-Suche** (`--search grid|random|tpe|de`). Listen und Bereiche sind nur hier erlaubt. Keine SVGs, keine Prediction-CSV, kein Scatter. Ranking über `--metric` (Default `ari`); bei einem Glob der Mittelwert über die Dateien. TPE und DE stoppen vor `--n-trials`, sobald die KPI ihre Obergrenze erreicht (derzeit 1 für jede Ranking-Metrik), und optional per Patience oder Plateau.
3. **Experiment** (`--experiment`). Vergleicht Arme (SDO und/oder Baselines) auf einem Datensatz: Suchbudget, Seeds, Aggregatoren (u. a. penalized-median, CVaR). `--n-experiments` wiederholt Val-Suche und Test mit versetztem Such- und Modell-Seed (`run-<r>/`, sobald es mehr als einen Lauf gibt). Artefakte liegen in einem eigenen Experiment-Ordner (`budget.csv`, Seed-Tabellen), nicht im Search-Slot eines Einzellaufs.

Shell-Schleifen: `scripts/run_synthetic.sh` (jede Familie unter `synthetic/`) und `scripts/run_example_real.sh` (`example/` und `real/`). Extra-Flags werden durchgereicht.

## Was ein Lauf misst und schreibt

Externe Scores auf Punkten mit wahrer Klasse ≠ `−1`: **ARI**, **NMI**, **Purity**, plus **Temporal Silhouette** (abschaltbar). Dieselben Scores optional auf den letzten `--window` Zeilen. `--score-offset` wirft die ersten Punkte nur aus ARI/NMI/Purity, das Modell sieht sie trotzdem.

| Artefakt | Wann |
|----------|------|
| `summary.csv`, `summary.md`, `index.html` | Einzelauswertung |
| `{stem}_hist.svg`, `_clusters.svg`, `_scores.svg` | Einzelauswertung |
| `{stem}_predictions.csv` | nur `--write-predictions` |
| `{stem}_scatter.html` | Einzeldatei, sofern nicht `--no-viz` / Suche |
| `search.csv`, `search_detail.csv`, `search.md`, `search.html` | Suche; bleibt liegen, wenn später evaluiert wird |
| `trials/trial-<n>/` bzw. `trials/trial-eN/` | materialisierte Läufe; `.active-trial` zeigt den aktiven Slot |

Scatter (nur SDO-Observer-Pipeline): zwei Canvas (Ground Truth vs. Vorhersage), Play/Pause, Fenster, Observer (aktiv/idle, `hard_label`, `cluster_of`, Cutoff-Ellipse, Komplementarität). Höhere Dimensionen über `--viz-x` / `--viz-y`.

## Oberfläche

Statisches Dashboard, Deutsch, kein npm. Server: `python3 scripts/viz_server.py` → `http://127.0.0.1:8766/viz/`. Ein Lauf zur Zeit. Formularzustand in `out/.form-state.json`.

| View | Aufgabe |
|------|---------|
| `#trial` | Einzelauswertung: Flags setzen, lokal starten oder als GitHub-Entwurf speichern (`gh`-Befehle zum Kopieren) |
| `#random` | Parameteranalyse (`--search random`) |
| `#optimizer` | Hyperparametersuche mit TPE oder DE |
| `#experiment` | Experiment starten: Validierung, Test und Arme |
| `#results` | Einzelläufe und Search-Trials; Stern setzt den aktiven Trial; Spalten sortierbar. Suche archivieren, wiederherstellen oder löschen |
| `#experiments` | KPI-Tabelle, Laufzeit und Verteilung der Trials bis zum Gewinner. Ordner und Datensatz filtern die Tabellen und Grafiken. Wiederholungen eines Laufs bleiben in der Datei. Datensätze eines Starts bleiben ein Experiment. Experiment archivieren, wiederherstellen oder löschen |
| `#searchspace` | `search.csv`: Importance, Laufzeit, Vergleich nach Datensatz oder Algorithmus |
| `#viz` | Scatter-Player eines fertigen Trials |
| `#settings` | Pfade für Daten und Berichte |

Ein neues Flag, eine neue Metrik oder ein neues Scatter-Feld muss CLI, Lauf, Report **und** den View treffen, der den Wert anzeigt. Die Kopplungen stehen in [AGENTS.md](AGENTS.md).
