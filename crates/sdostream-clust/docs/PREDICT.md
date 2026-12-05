# Predict in SDOstream-clust

Score und Punktlabel nach dem Cluster-Fit. Einordnung im Chunk: [PIPELINE.md](PIPELINE.md).

Die Outlier-Scores sind dieselben wie im Stream (`OutlierScores`), siehe [PREDICT.md](../../sdostream/docs/PREDICT.md). Zusätzlich kommt ein semantisches Cluster-Label aus der L_ω-Historie.

Zwei Flags auf `SdoStreamClustConfig`:

- `label_outliers` (Default `true`): wenn der relative Score `> 0.5`, wird das Label `OUTLIER_LABEL` (`-1`). Der relative Score wird dafür auch im Modus `Absolute` berechnet, aber nicht ausgegeben.
- `weight_labels_by_fit` (Default `true`): Label-Masse jedes Beobachters mal Fit `1 - p_ω`, wobei `p_ω` die relative Outlier-Wahrscheinlichkeit dieses Beobachters ist. Im Modus `Absolute` ist das nicht möglich; `validate` warnt und die Gewichte bleiben aus.

Active-Cutoffs für Rang `x` (relativer Score) und `χ` (Graph) kommen aus einer Active-Nachbarschaft der Länge `max(x, χ)`.

**Code:** `pipeline.rs` (`predict`), `model.rs` (`label_from_nearest`), `label.rs`.

Nur in `process` / `process_point`, nicht in `process_core`. Läuft nach `SdoStreamClustModel::fit` und vor `stream.age`.

---

## Pro Zeile

```text
PREDICT(nearest, flags, skip_obs):
  if fit_only: return (0, sampled, UNASSIGNED_LABEL)   # -2
  scores ← sdostream::score_for(nearest[i], stream, point[i], label_outliers)
  label ← label_from_nearest(...)   # optional mit Fit-Gewichten
  if label_outliers and relative > 0.5: label ← OUTLIER_LABEL
  return (scores masked by mode, sampled, label)
```

`skip_obs[i]` ist der Observer, den diese Zeile gerade ersetzt hat (`None`, wenn kein Replace). Er zählt nicht als Nachbar für das eigene Label.

### `label_from_nearest`

```text
scores ← leer
used ← 0
for (obs, _) in nearest:                 # Distanzordnung
    if obs == skip: continue
    if obs nicht active: continue
    for (c, w) in normalized L_ω(obs):   # Anteile, Summe 1
        scores[c] += w * fit(obs)        # fit = 1, wenn Gewichtung aus ist
    used += 1
    if used >= x: break

label ← argmax scores                    # Gleichstand: kleineres Label
if best ≤ 0: label ← UNASSIGNED_LABEL    # -2
```

L_ω wird im Cluster-Fit gepflegt: [CLUSTER.md](CLUSTER.md). `nearest` und `sampled` kommen aus dem Stream-Sample ([SAMPLE.md](../../sdostream/docs/SAMPLE.md)).

---

## I/O

| Stufe | Inputs | Output |
| --- | --- | --- |
| Predict | nearest, flags, skip (gesampelter Observer) | `(score, sampled, label)` |

`fit_only`: kein Score, kein Label, `(0, sampled, -2)`.
