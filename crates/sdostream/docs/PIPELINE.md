# Pipeline in SDOstream

Reihenfolge eines Chunks / Mini-Batches. Phasen-Details:

- Sample/Replace: [SAMPLE.md](SAMPLE.md)
- Observe/Fit-Hits und Age: [OBSERVE.md](OBSERVE.md)
- Predict: [PREDICT.md](PREDICT.md)

Kurzüberblick auch in [ARCHITECTURE.md](../../../ARCHITECTURE.md) (§ Pipeline-Phasen).

**Code:** `pipeline.rs` (`process` / `process_core` / `process_point`).

`sdostream-clust` ruft `process_core` und hängt Cluster-Fit, eigenes Predict und Age danach an. Siehe [PIPELINE.md](../../sdostream-clust/docs/PIPELINE.md).

---

## Gesamtfluss

```text
fit(last_batch_end) → query → sample → [requery] → observe → predict → age
```

```text
PIPELINE process(points, timestamps):
  0. model.fit(last_batch_end_time)     # ActiveCutoff-Snapshot
  1. nearest ← live QUERY(points, x)    # Rayon wenn n > 1
  2. SAMPLE → (flags, replaces, nearest)
  3. wenn Repair ≠ Full: live REQUERY(nearest)  # wie Query; unabhängig von fit_only
  4. OBSERVE(nearest)                   # Hits; Active noch nicht neu
  5. scores ← PREDICT(nearest)          # ein fit(t_end), dann Score
  6. AGE(timestamps)
  7. session.last_batch_end_time ← t_chunk_end
```

- **`process_core`**: Schritte 0–4 (endet nach Observe). Liefert `ProcessCore { nearest, sampled_flags, sampled, replaces }`.
- **`process`**: `process_core` + Predict + Age. Outcome pro Zeile: `StepOutcome { score, sampled }`.
- **Incremental** = `n = 1` (`process_point` → `process`).
- **Parallel `{ chunk_size }`**: dieselbe Folge auf Chunks. Query, Requery und Predict lesend mit Rayon bei `n > 1`. Sample, Observe und Age sequentiell.

---

## I/O der Stufen

| Stufe | Funktion | Detail |
| --- | --- | --- |
| Query | `query` | [OBSERVE.md](OBSERVE.md) |
| Sample / Requery | `sample`, `requery` | [SAMPLE.md](SAMPLE.md) |
| Observe | `observe` | [OBSERVE.md](OBSERVE.md) |
| Predict | `predict` | [PREDICT.md](PREDICT.md) |
| Age | `model.age` | [OBSERVE.md](OBSERVE.md) |
| Core | `process_core` | nach Observe |
| Full | `process` | Outcomes + Age |
