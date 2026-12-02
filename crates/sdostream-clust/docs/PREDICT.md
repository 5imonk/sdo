# Predict in SDOstream-clust

Score und Punktlabel nach dem Cluster-Fit. Einordnung im Chunk: [PIPELINE.md](PIPELINE.md).

Der Outlier-Score ist `sdostream::score`: Active-Filter und `m = ⌈x/2⌉` wie im Stream, siehe [PREDICT.md](../../sdostream/docs/PREDICT.md). Zusätzlich kommt ein semantisches Cluster-Label aus der L_ω-Historie.

**Code:** `pipeline.rs` (`predict`), `model.rs` (`label_from_nearest`), `label.rs`.

Nur in `process` / `process_point`, nicht in `process_core`. Läuft nach `SdoStreamClustModel::fit` und vor `stream.age`.

---

## Pro Zeile

```text
PREDICT(nearest, flags, skip_obs):
  if fit_only: return (0, sampled, UNASSIGNED_LABEL)   # -1
  score ← sdostream::score(nearest[i], stream, point[i])
  label ← label_from_nearest(point, nearest[i], skip_obs[i])
  return (score, sampled, label)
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
        scores[c] += w
    used += 1
    if used >= x: break

label ← argmax scores                    # Gleichstand: kleineres Label
if best ≤ 0: label ← UNASSIGNED_LABEL    # -1
```

L_ω wird im Cluster-Fit gepflegt: [CLUSTER.md](CLUSTER.md). `nearest` und `sampled` kommen aus dem Stream-Sample ([SAMPLE.md](../../sdostream/docs/SAMPLE.md)).

---

## I/O

| Stufe | Inputs | Output |
| --- | --- | --- |
| Predict | nearest, flags, skip (gesampelter Observer) | `(score, sampled, label)` |

`fit_only`: kein Score, kein Label, `(0, sampled, -1)`.
