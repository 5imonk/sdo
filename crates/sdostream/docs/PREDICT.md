# Predict in SDOstream

Scoring nach Observe: ein `fit(t_end)` für den Chunk, dann Outlier-Score.
Gesamtfluss: [PIPELINE.md](PIPELINE.md). Observe/Age: [OBSERVE.md](OBSERVE.md). `nearest` und Flags: [SAMPLE.md](SAMPLE.md).
Kurzüberblick auch in [ARCHITECTURE.md](../../../ARCHITECTURE.md) (§ Pipeline-Phasen).

**Code:** `pipeline.rs` (`predict` / `process` / `fit_predict`), `model.rs` (`fit`), `search.rs` (`score`).

Nur in `process` / `fit_predict`, nicht in `process_core`. `process_core` endet nach Observe und liefert `nearest` plus Sample-Flags; Predict hängt danach an.

---

## Einordnung im Chunk

```text
  … OBSERVE(nearest)                    # Hits; ActiveCutoff noch invalid
  scores ← PREDICT(nearest, flags, t_end)
  AGE(timestamps)                       # siehe OBSERVE.md
```

Hier passiert der **eine** Active-Recompute nach dem gesamten Observe-Batch. `obs_count` / `obs_at` müssen vorher stehen (Observe).

---

## Phase 4: Predict

```text
PREDICT(nearest, flags, t_end):
  if fit_only: return (0, sampled) pro Zeile
  model.fit(t_end)                                # jetzt: ActiveCutoff + Active-Graph
                                                  # aus allen gesammelten obs_count
  for each row (Rayon wenn n > 1):
      scores ← score(nearest[i], model, point[i])
        # need = ⌈x/2⌉ nur bei Modus Absolute und absolute_outlier_agg = Median
        # sonst need = x (relativer Score oder anderer Absolut-Aggregator)
        # Actives aus nearest, wenn ≥ need; sonst seeded knn_active(need)
```

`OutlierScores` hat `absolute` und `relative`. Der Ausgabemodus `outlier_score_mode` (`Both` default, `Absolute`, `Relative`) blendet die nicht verlangte Komponente aus. Beide werden berechnet, wenn der Modus sie verlangt.

| | |
| --- | --- |
| absolut | Aggregation der Abstände aktiver Nachbarn. Median = Distanz des `m`-ten, `m = ⌈x/2⌉`. Eigener Aggregator `absolute_outlier_agg` (Default Median) |
| relativ | Wahrscheinlichkeit `score = tanh(γ · agg(d / cutoff_x_active))` in `(0, 1)`, nahe 1 = hohe Outlier-Wahrscheinlichkeit. Cutoff = Distanz zum `x`-ten **aktiven** Nachbarn. `γ = artanh(outlier_ref_prob) / outlier_ref_ratio`. Defaults `outlier_ref_prob = 0.5`, `outlier_ref_ratio = 5` (Score 0,5 beim Fünffachen des Cutoffs). Aggregator `relative_outlier_agg` (Default GeometricMean). Nicht die Sampling-IPW-Felder. `outlier_ref_prob` und `outlier_ref_ratio` legen gemeinsam nur `γ` fest: Paare mit gleichem `artanh(p) / ratio` sind dieselbe Kurve. In einer Hyperparameter-Suche `outlier_ref_prob` fest lassen (üblich `0.5`) und nur `outlier_ref_ratio` variieren. |
| `need` | `⌈x/2⌉` nur für absoluten Median ohne relativen Score, sonst `x` |
| Active-Filter | Actives aus `nearest`, wenn mindestens `need` davon active sind |
| Fallback | seeded `knn_active(need)` |
| `fit_only` | Score-Pfad aus; beide Scores `None` |
| Parallel | `fit` einmal, Active-x-Cutoffs füllen wenn relativ an, danach Rayon |

---

## Incremental vs Parallel

| | Incremental | Parallel `{ chunk_size }` |
| --- | --- | --- |
| Predict | 1 Zeile nach `fit` | `fit` dann Rayon-Score |

`fit` selbst ist nie parallelisiert (ein Cutoff für den Chunk).

---

## I/O

| Stufe | Funktion | Inputs | Outputs / Side-effects |
| --- | --- | --- | --- |
| Predict | `predict` → `fit` + `score` | nearest, flags, t_end | ActiveCutoff neu; Active-x-Cutoffs wenn relativ; `(OutlierScores, sampled)[]` |

`flags` kommen aus Sample (`sampled` im Outcome). `nearest` ist die Observe-Liste (Full aus Sample, sonst Requery).

---

## Dateikarte

| Pfad | Relevanz |
| --- | --- |
| `src/pipeline.rs` | `predict`, `process`, `fit_predict` |
| `src/model.rs` | `fit` (ActiveCutoff + Active-Graph) |
| `src/search.rs` | `score`, Active-Filter / `knn_active`-Fallback |
| `docs/OBSERVE.md` | Hits vor dem Score |
| `docs/SAMPLE.md` | `nearest` und Flags |
