# KPI: Qualität × Sampling-Rate × Durchsatz

Konzept- und Roadmap-Dokument für das Eval-CLI (`sdostream-clust-eval`) und die Bibliotheken **SDOstream** / **SDOstream-clust**. Es baut auf Literatur zu Stream-Clustering-Benchmarks (Throughput vs. Ankunftsrate, Budget-Evaluation, Quality–Throughput-Kurven) auf und übersetzt diese Ideen auf die konkrete SDO-Implementierung.

**Stand:** Planungsdokument — beschriebene KPIs und Protokolle sind noch nicht (vollständig) im Code. Bestehende Oberflächen: [README.md](README.md) (Metriken, Flags), [APP.md](APP.md) (Fähigkeiten), [RUNTIME.md](RUNTIME.md) (Laufzeitmodell), [src/metrics.rs](src/metrics.rs) (Scores), [../sdo-benches/README.md](../sdo-benches/README.md) (Phase-Profile).

---

## 1. Motivation und Forschungsfragen

In vielen Evaluationsläufen wird **`target_sampling_rate`** (`rate`) als Hyperparameter gesucht oder gegen AMI/ARI geplottet. Das misst vor allem einen **Qualitäts–Parameter-Trade-off**, nicht den **Echtzeit-Trade-off**: Ob der Algorithmus einen Strom mit gegebener Ankunftsrate λ verarbeiten kann, und wie stark Qualität sinkt, wenn Rechenbudget oder Backpressure eine Rolle spielen.

Für SDO gilt zusätzlich:

- Höhere `rate` erhöht die **Anzahl der Observer-Ersätze pro Zeiteinheit** und damit (bei SDOstream-clust) die **Graph-Arbeit** — Laufzeit und Qualitätsdynamik sind gekoppelt, nicht nur „mehr CPU“.
- **`T` / Fading** arbeitet **zeitstempelbasiert**; die **Ersatzrate** ist ein **separates** Ziel pro Zeiteinheit (nicht Paper-`k/T`). Rate-Sweeps ohne dokumentierte Zeitnormalisierung vermischen „schneller vergessen“ mit „öfter updaten“.
- Das Eval-CLI läuft heute **so schnell wie möglich** über alle Zeilen; es simuliert weder Warteschlangen noch Load Shedding. `elapsed_s` ist ein **Offline-Durchsatz**, kein Nachweis von μ ≥ λ unter Echtzeit-Replay.

**Leitfragen für Thesis und Benchmarks**

1. Bei geschätztem λ des Datensatzes (Zeit- oder Index-Uhr): ist **μ/λ ≥ 1** für typische Hyperparameter und Hardware-Klassen?
2. Wie verändert sich **h-AMI** (oder point-CMM), wenn `rate` und `k`/`χ` gemeinsam steigen — und wie verändert sich gleichzeitig **elapsed_s**? (Pareto statt Einzelzahl.)
3. Unter **festem Zeitbudget** pro Fenster: wie stark brechen AMI und Outlier-KPIs ein, wenn nicht alle Punkte „rechtzeitig“ klassifiziert werden?
4. Sind **zeitbasierte** Horizonte (Sekunden) konsistenter als **instanzbasierte**, wenn λ schwankt?

Dieses Dokument schlägt KPI-Familien und Umsetzungsstufen vor; es ersetzt keine bestehenden Rank-Metriken ([README.md](README.md), `--metric`).

---

## 2. Begriffe und Notation

| Symbol / Name | Bedeutung im SDO-Kontext |
|---------------|---------------------------|
| **λ** (lambda) | Ankunftsrate des Streams: Instanzen pro Zeiteinheit der **Uhr** (Sekunden bei `time`/`timestamp`-Spalte, sonst „1 Einheit pro Zeile“ → λ ≈ 1). |
| **r** | `--target_sampling_rate`: erwartete **Samples (Ersätze)** pro Zeiteinheit der Uhr ([SAMPLE.md](../sdo/crates/sdostream/docs/SAMPLE.md)). |
| **μ** | Verarbeitungsdurchsatz: verarbeitete Stream-Instanzen (oder Updates) pro **Wandzeit** Sekunde während `learn`+`predict` im Eval-Lauf. |
| **μ/λ** | **Kapazitätsverhältnis** (`capacity_ratio`): ≥ 1 bedeutet: der Lauf schafft theoretisch alle eintreffenden Punkte im Echtzeit-Takt, wenn die Verarbeitungszeit gleichmäßig über den Stream verteilt wäre. |
| **t_proc** | Mittlere (oder Perzentil-) Wandzeit pro Instanz oder pro Pipeline-Schritt. |
| **Backpressure** | Daten eintreffen schneller als Verarbeitung; Warteschlange wächst oder es wird verworfen. |
| **Load shedding** | Bewusstes Überspringen von Punkten unter Überlast; in der Literatur oft mit **Drop rate** und Qualitätsverlust gemessen. |
| **Budget-Evaluation** | Feste simulierte Ankunftsrate; alles, was im Zeitfenster nicht bearbeitet wird, zählt als nicht klassifiziert → drückt externe Metriken. |

**Abgrenzung CMM**

- Eval **`cmm`** / **`h-cmm`**: **punktbasiertes** Cluster-Mapping mit exponentieller Gewichtung nach **Instanz-Alter** (`--cmm-horizon` Punkte Halbwertszeit), siehe [`point_cmm`](src/metrics.rs). Rauschen und `UNASSIGNED` sind falsch.
- **MOA / Kremer et al.**: Micro-Cluster-CMM über Drift und verzögerte Anpassung — **nicht** dasselbe. Zeit-CMM-Vorschläge unten orientieren sich eher an „Recency“ in Sekunden als an Micro-Cluster-Identität.

Verwandte bestehende Metriken: **Horizon-Means** (`--horizon`, instanzbasiert), **Temporal Silhouette** (`--ts-sigma`, Inter-Arrival-Strafe), siehe [README.md](README.md).

---

## 3. Literatur-Ideen → SDO / Eval (Mapping)

| Konzept (Literatur / Frameworks) | Was es messen soll | SDO-taugliche Umsetzung (Stufe) |
|----------------------------------|-------------------|--------------------------------|
| Throughput μ vs. λ | Echtzeitfähigkeit | `capacity_ratio` aus `n_rows/elapsed_s` und λ̂ (A) |
| Latenz pro Instanz (p50/p99) | Update-Zeit < 1/λ | Per-Chunk- oder globale Schätzung; optional `profile` (C) |
| Drop rate unter Last | Qualitätsverlust durch Shedding | Shed-AMI-Simulation (B) |
| Time-/Budget-constrained eval | Fairness langsamer vs. schneller Modelle | Budget-AMI: virtuelle Uhr + `unassigned` (B) |
| Quality-per-second, AUC Quality–Throughput | Pareto-Vergleich | Rate-Sweep + Fläche unter AMI–μ-Kurve (A/D) |
| CMM mit Driftbezug | Verspätete Clusterauflösung | Drift-Latency-Penalty auf Blöcken (B); libnahe Drift-Labels optional |
| Zeitnorm. Zerfall bei variablem λ | Vergleichbare Memory-Zeit | Protokoll: feste Halbwertszeit in Sekunden bei Rate-Sweeps (D); `T` ist bereits zeitbasiert |

---

## 4. Mechanismen in SDOstream und SDOstream-clust

Kurzüberblick für KPI-Interpretation; Details: [RUNTIME.md](RUNTIME.md), [SAMPLE.md](../sdo/crates/sdostream/docs/SAMPLE.md), [ARCHITECTURE.md](../sdo/ARCHITECTURE.md).

### 4.1 Sampling und Ersatz

- Pro Batch: Budget `E[l] ≈ r · Δt · mean(w)` mit Complementarity-Gewichten `w(p)` bei IPW.
- Jeder **Ersatz** eines Observers löst schwere Arbeit aus (bei clust: Active-RkNN / Graph-Refresh).
- **`k`** begrenzt Modellgröße; **`r`** steuert, wie oft Ersatz (und damit Graph) pro **Stream-Zeit** vorkommt.

### 4.2 Laufzeittreiber (clust)

Gröb skaliert die Graph-Arbeit pro Zeiteinheit mit **r · a · c(χ)** (`a ≈ (1−ρ)k`, χ relativ zu k möglich). Höhere `rate` bei festem `k`, `χ` erhöht also **μ-Anforderung** (weniger Instanzen/Sekunde Wandzeit) und oft **Qualitäts-Reaktivität** (mehr echte Observer-Updates).

### 4.3 Zeit vs. Instanz

- **Observer-Age / Fading**: `batch_age` über **Timestamps** und `T` (`f = exp(−1/T)`).
- **Eval-Horizonte** heute: **Punkte** (`--horizon`, `--cmm-horizon`), nicht Sekunden — bei variabler λ verzerren sie „wie viel Stream-Zeit“ ein Block abdeckt.

### 4.4 Outlier-Pfad

- Predict und Score-Pfad addieren Nachbarsuche; dieselben **μ/λ**- und Budget-Argumente gelten für **ROC-AUC**, **h-outlier-*** und Verzögerung bis zur Detektion.

### Abhängigkeiten (Überblick)

```mermaid
flowchart LR
  lambda["lambda aus Uhr"]
  rate["target_sampling_rate r"]
  kchi["k chi x"]
  graph["Graph pro Ersatz"]
  wall["elapsed_s"]
  qual["AMI CMM h_star"]
  rate --> graph
  kchi --> graph
  graph --> wall
  rate --> qual
  kchi --> qual
  lambda -.->|"capacity_ratio"| wall
```

---

## 5. KPI-Familien (Kern)

Jede Familie: **Definition**, **Interpretation**, **Datenbedarf**, **Aufwand** (S/M/L), **betroffene Surfaces** (CLI, `summary.csv`, Dashboard, Search).

### Stufe A — Postprocessing ohne Bibliotheksänderung

| KPI / Protokoll | Definition | Interpretation | Daten | Aufwand | Surfaces |
|-----------------|------------|----------------|-------|---------|----------|
| `throughput_rows_s` | `n_rows / elapsed_s` | Offline-μ: alle Zeilen in Wandzeit | `summary.csv`, `elapsed_s` | **S** | Report-Spalte, `#results` |
| `lambda_hat` | Mit Uhr: `(n−1)/(t_end−t_0)` oder `1/median(Δt)`; ohne Uhr: `1` (Index-Takt) | Geschätzte Ankunftsrate λ | ARFF-Zeitspalte ([README.md](README.md)) | **S** | Metadaten in Report |
| `capacity_ratio` | `throughput_rows_s / lambda_hat` | ≥ 1: Echtzeit-Takt theoretisch machbar | wie oben | **S** | KPI-Zeile, optional Badge im Dashboard |
| `ami_per_wall_s`, `h_ami_per_wall_s` | `ami * throughput_rows_s` (analog h-*) | Heuristik „Nutzen pro Sekunde“; **nicht** ohne Kontext ranken | bestehende Scores | **S** | nur Analyse / Plots |
| **Rate-Sweep-Protokoll** | Fixes ARFF; Grid nur über `r` (ggf. `k`/`χ`); alle Trials: AMI, elapsed, capacity_ratio | Pareto und AUC AMI vs. μ | Search/Grid | **M** | `rate_sweep.csv`, `#searchspace` |

**Hinweise**

- `capacity_ratio` ist eine **Necessary-Condition-Heuristik**: gleichmäßige `t_proc` wird angenommen; Burstiness und Batch-Parallelismus (`chunk_size`) werden nicht modelliert.
- Dashboard hat bereits **Runtime × Parameter** ([`viz/js/views/searchspace.js`](viz/js/views/searchspace.js)); Erweiterung: zweite Achse AMI oder farbcodiertes `capacity_ratio`.

### Stufe B — Neue Metriken in Eval (`src/metrics.rs`, CLI)

| KPI | Definition | Interpretation | Daten | Aufwand | Surfaces |
|-----|------------|----------------|-------|---------|----------|
| **Zeit-CMM** | Gewicht `2^(−Δt/H_sec)` mit Halbwertszeit `H_sec` (`--cmm-time-horizon`) | Recency in **Stream-Sekunden** | Timestamps, nicht Index-only | **M** | `cmm_time`, Flag, README |
| **Zeit-Horizon** | Tumbling-Blöcke nach `Δt` (`--horizon-seconds`) | `h_*` über gleiche Stream-Zeit pro Block | Timestamps | **M** | `horizon_time.csv`, `h_*_time` Spalten |
| **Budget-AMI** | Virtuelle Uhr mit Takt `1/λ̂`; kumulierte `t_proc`-Schätzung; Punkt i erst bei „fertig“ in Kontingenz, sonst `unassigned` | Qualität unter **fester** Echtzeit-Annahme | λ̂, `t_proc` (uniform oder kalibriert) | **L** | neue Spalte, optional `--metric budget-h-ami` |
| **Shed-AMI** | Wie Budget, aber bei Queue > Q: eintreffende Punkte verwerfen (Drop) oder nie predicten | Drop rate + AMI | Q, Shed-Policy | **L** | `drop_rate`, `shed_ami` |
| **Drift-Latency-Penalty** | Pro Ground-Truth-Wechsel: Abzug bis Block-AMI wieder ≥ Schwellwert (Verzögerung in Punkten/Zeit) | „Wie spät reagiert das Modell?“ | Wahre Labels, Blöcke | **M–L** | Zusatzspalte oder Post-Report |

**`t_proc`-Schätzung (Budget/Shed)**

1. **Global:** `elapsed_s / n_rows` (einfach, grob).
2. **Kalibriert:** `t_proc` pro (k, r, χ, chunk) aus [sdo-benches `phase_profile`](../sdo-benches/README.md) auf Referenz-Hardware.
3. **Später:** gleitendes Fenster aus Lib-Countern (Stufe C).

### Stufe C — Library-Zähler und Profiling (Hauptrepo `../sdo`)

| Feld / KPI | Definition | Nutzen | Aufwand |
|------------|------------|--------|---------|
| `n_replacements` | Zähler erfolgreicher Observer-Ersätze | `realized_rate = n_replacements / stream_time_span` vs. `r` | **M** |
| `stream_time_span` | `t_end − t_0` der verarbeiteten Uhr | Normierung von Raten | **S** |
| `n_rows_seen`, `n_batches` | Chunk-Statistik | Aufschlüsselung Batch-Modus | **S** |
| `ProfileReport`-Summen | optional `--features profile` | Phase-Anteile Sample/Replace/Density | **M** (nicht Default-CLI) |
| Per-Chunk-Zeiten p50/p99 | Wandzeit pro `chunk_size` | Latenz-KPI | **L** |

Eval konsumiert diese Werte in `PointEval` / `summary.csv` (analog `elapsed_s`).

**μ pro Ersatz vs. μ pro Zeile:** `elapsed_s / n_replacements` vs. `elapsed_s / n_rows` zeigt die Dominanz der Graph-Phase bei hohem `r`.

### Stufe D — Search, Multi-Ziel und Normalisierung

| Idee | Beschreibung | Aufwand |
|------|--------------|---------|
| `--metric capacity-ratio` | Rank nach μ/λ (mit Dokumentation: maschinengebunden) | **M** nach P1 |
| `--metric budget-h-ami` | Rank nach Budget-Simulation | **L** nach P4 |
| **Constraint-Search** | Maximiere `h-ami` unter `capacity_ratio ≥ 1` oder skalarisiert `h_ami − α·max(0, 1−capacity_ratio)` | **L** |
| **Rate-Sweep-Normalisierung** | Bei Sweeps über `r`: feste **effektive Memory-Dauer** in Sekunden halten (T adjustieren oder berichten) | Protokoll + Doku, **M** |

---

## 6. Outlier-Task

| Aspekt | Vorschlag |
|--------|-----------|
| Budget | `h_outlier_roc_auc` / AP unter Budget-AMI (nicht klassifiziert = schlechtester Score) |
| **Detection delay** | Zeit von Einfügen (Uhr) bis Score > τ; Mittel/Perzentil über echte Outlier |
| TS | [`temporal_silhouette`](src/metrics.rs) nutzt bereits Inter-Arrival-Gewichtung (`--ts-sigma`); bei Zeit-Horizonten konsistent halten |

---

## 7. Baselines und Fairness

Geplante Baselines ([IDEAS.md](IDEAS.md): DBSTREAM, DenStream, CluStream) sollten **dieselben** λ- und Budget-Protokolle nutzen:

- Modellgröße **q ≈ k** ([RUNTIME.md](RUNTIME.md)).
- Gleicher ARFF-Zeitgeber.
- Report: AMI (oder comparable) **und** `capacity_ratio` auf einem **Rate-Sweep**.

Erwartung aus RUNTIME: SDOstream-clust teurer pro Punkt vor allem durch Graph; Budget-KPIs machen diesen Trade-off explizit statt nur Wall-Clock neben AMI.

---

## 8. Visualisierung und Artefakte

| Artefakt | Inhalt |
|----------|--------|
| `summary.csv` / `search_detail.csv` | Spalten: `lambda_hat`, `throughput_rows_s`, `capacity_ratio` (P1); später Budget-/Shed-Felder |
| `rate_sweep.csv` | Aggregiert aus dediziertem Grid (eine Datei, viele `r`) |
| `summary.md` / `index.html` | Abschnitt **Kapazität** (μ, λ, Verhältnis, Warnung wenn < 1) |
| Dashboard `#searchspace` | Scatter AMI vs. `r`; AMI vs. elapsed; Heatmap capacity_ratio über (`r`, `k`) |
| Dashboard `#results` | KPI-Zeile capacity_ratio neben Time |
| CI / GHA | Referenz-`elapsed_s` und μ auf festem Runner ([IDEAS.md](IDEAS.md)) — relative Vergleiche zwischen Commits, nicht absolute μ |

`DESIGN.md` sollte neue Controls (Flags, Metrik-Namen) aufnehmen, sobald implementiert ([AGENTS.md](AGENTS.md)).

---

## 9. Risiken und Grenzen

- **`elapsed_s` ist maschinen- und lastabhängig** — absolute μ-Werte nur mit Referenz-Hardware oder normalisiert zu einem Baseline-Lauf berichten.
- **Budget-Simulation mit uniformem `t_proc`** ignoriert JIT-Warmup, Parallel-Chunks und Spike-Last durch Ersatz-Bursts.
- **Ohne Zeitspalte** ist λ künstlich (1 Punkt/Zeiteinheit); `capacity_ratio` reduziert sich auf `n_rows/elapsed_s`.
- **Point-CMM ≠ MOA-CMM** — Drift-Latency-KPIs sind ergänzend, nicht „die“ Kremer-Zahl.
- **Visualisierungsläufe** zählen bewusst nicht in KPI-Zeit ([`report.rs`](src/report.rs)); μ nur aus KPI-Läufen.

---

## 10. Priorisierte Roadmap

| Priorität | Inhalt | Abhängigkeiten |
|-----------|--------|----------------|
| **P1** | `lambda_hat`, `throughput_rows_s`, `capacity_ratio` in Reports + Dashboard (ohne neues `--metric`) | nur Eval |
| **P2** | Rate-Sweep-Szenario (CI oder `scripts/`), Pareto-Plots in `#searchspace` | P1 |
| **P3** | Zeit-CMM, Zeit-Horizon (`--cmm-time-horizon`, `--horizon-seconds`) | Timestamps |
| **P4** | Budget-AMI / Shed-AMI Simulation | P1, ggf. Bench-Kalibrierung |
| **P5** | Lib-Counter (`n_replacements`, …), gekoppelte Search-Metriken, Constraint-Search | `../sdo` API |

---

## 11. Offene Designentscheidungen (für spätere DESIGN.md)

1. **Shedding-Label:** Verworfene Punkte als `unassigned` in externen Metriken vs. explizite Klasse „dropped“ (nur intern).
2. **Budget-Metrik suchbar?** Default: nein (nur Bericht); Search erst nach Validierung an synthetischen Streams mit bekannter λ.
3. **Zeit-CMM vs. instanz-CMM:** Beide parallel reporten oder Flag schaltet um?
4. **`capacity_ratio` in Ranking:** nur bei festem Referenz-Runner oder relativ zu Baseline-Lauf desselben ARFF?
5. **Profile in Release-Eval:** aus (Binärgröße) vs. separater `sdostream-clust-eval --profile` Binär?

---

## 12. Literatur und interne Quellen

- Stream-Clustering-Benchmarks (Quality–Throughput, MOA/River/Clustream-Bench): Konzeptuelle Vorlage für Pareto- und Sweep-Evaluierung — keine 1:1-Übernahme der Micro-Cluster-Metriken.
- Kremer et al., Cluster Mapping Measure (Stream-Kontext): Inspiration für Drift- und Latenz-Ideen; Eval-CMM bleibt punktbasiert ([README.md](README.md)).
- Thesis / Methodik: [`../sdo/thesis/thesis.tex`](../sdo/thesis/thesis.tex) für Paper-Semantik vs. Code (`target_sampling_rate` entkoppelt von `T`).

**Implementierungsanker im Repo**

| Thema | Datei / Pfad |
|-------|----------------|
| Cluster- und Horizon-Scores | [src/metrics.rs](src/metrics.rs) |
| CLI, `elapsed_s`, Metrik-Enum | [src/main.rs](src/main.rs), [src/report.rs](src/report.rs) |
| Laufzeitmodell SDO vs. Baselines | [RUNTIME.md](RUNTIME.md) |
| Phase-Profile (k, rate, χ) | [../sdo-benches/README.md](../sdo-benches/README.md), `phase_profile` |
| Sampling-Semantik | [../sdo/crates/sdostream/docs/SAMPLE.md](../sdo/crates/sdostream/docs/SAMPLE.md) |
| Metrik-Dokumentation Nutzer | [README.md](README.md), [APP.md](APP.md) |
| Dashboard Runtime-Plots | [viz/js/views/searchspace.js](viz/js/views/searchspace.js), [viz/js/views/results.js](viz/js/views/results.js) |

---

## Anhang: Beispiel-Rate-Sweep (Protokoll, nicht Skript)

Ein reproduzierbares Mini-Experiment für eine Thesis-Tabelle:

1. Ein ARFF mit Zeitspalte; `n_rows`, Stream-Dauer `T_stream` notieren; λ̂ = `(n−1)/T_stream`.
2. Feste Seeds, `k`, `χ`, `x`, `t`; nur `target_sampling_rate` ∈ {0.05, 0.1, 0.2, 0.5, 1.0, 2.0}.
3. Pro Punkt: `h_ami`, `elapsed_s`, `capacity_ratio`, optional `ami_per_wall_s`.
4. Plot: x = `r` oder μ, y = `h_ami`; markiere Punkte mit `capacity_ratio < 1`.
5. Optional: gleiche Tabelle nach P4 mit **Budget-AMI** bei λ = λ̂.

Damit wird der Nutzen höherer Sampling-Rate (bessere Anpassung) gegen **Echtzeit-Kosten** und **Graph-Last** sichtbar — ohne eine einzelne AMI-Zahl ohne Kontext.