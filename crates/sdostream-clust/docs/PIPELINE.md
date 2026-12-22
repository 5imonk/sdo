# Pipeline in SDOstream-clust

Chunk-Pfad. Sample, Query, live Requery (`Candidate`/`Frozen`), Observe und Age sind dieselben wie im Stream: [PIPELINE.md](../../sdostream/docs/PIPELINE.md). Learn ruft `process_core` mit `fit_only = false` auf; Observe-`nearest` bleibt trotzdem live. Active-Filter sitzt in Predict/Label nach dem Cluster-Fit.

Eigen sind Cluster-Fit und Predict.

**Code:** `pipeline.rs` (`process` / `process_point`), `model.rs` (`fit`).

---

## Gesamtfluss

```text
process_core (sdostream) → model.fit(batch_end, timestamps) → predict → stream.age
```

`sdostream::process_core` endet nach Observe, vor dem Stream-Predict. Danach:

1. **`SdoStreamClustModel::fit`** — Stream-`fit`, Graph-Refresh, Label-Update. Details: [CLUSTER.md](CLUSTER.md).
2. **Predict** — Score plus Cluster-Label. Details: [PREDICT.md](PREDICT.md). Nicht der Stream-Predict.
3. **`stream.age`** — wie im Stream, siehe [OBSERVE.md](../../sdostream/docs/OBSERVE.md).

Outcome pro Zeile: `(score, sampled, label)`.

**Incremental** = `process_point` → `process` mit `n = 1`.
