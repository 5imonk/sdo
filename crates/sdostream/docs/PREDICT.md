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
      score ← score(nearest[i], model, point[i])
        # Actives aus live-nearest filtern wenn ≥ m = ⌈x/2⌉
        # sonst seeded knn_active(m); geometrisch äquivalent wenn genug Actives in live-x
```

Score = Distanz des `m`-ten aktiven Nachbarn (Outlier-Score).

| | |
| --- | --- |
| `m` | `⌈x/2⌉` |
| Active-Filter | Actives aus der live-`nearest`-Liste, wenn mindestens `m` davon active sind |
| Fallback | seeded `knn_active(m)`, wenn weniger als `m` Actives in der live-Liste |
| `fit_only` | Score-Pfad aus; Rückgabe `(0, sampled)` pro Zeile |
| Parallel | `fit` einmal, danach Rayon-Score bei `n > 1` |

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
| Predict | `predict` → `fit` + `score` | nearest, flags, t_end | ActiveCutoff neu; `(score, sampled)[]` |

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
