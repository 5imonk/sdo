# Cluster-Graph und Label-Historie

Zusammenhängende Komponenten über aktive Observer und die semantische Label-Historie `L_ω`.
Einordnung im Chunk: [PIPELINE.md](PIPELINE.md). Punktlabel einer Zeile: [PREDICT.md](PREDICT.md).

**Code:** `model.rs` (`fit`), `cutoff.rs` (`ClusterGraph`), `label.rs` (`ClusterLabelState`).

---

## Fit eines Chunks

```text
FIT(now, timestamps):
  stream.fit(now)                         # ActiveCutoff
  graph.refresh_clusters(stream, now)     # DFS-Komponenten
  contrib ← batch_age(fading, timestamps, now)
  labels.assign_and_update(components, live, fading, contrib, now)
```

`refresh_clusters` überspringt die DFS, wenn `active_epoch` seit dem letzten erfolgreichen Refresh gleich ist.

---

## Graph (`cutoff.rs`)

Nur **aktive** Observer. Graph-Cutoffs kommen aus dem Stream-`CutoffCache` (Active-Graph, Rang `χ`).

```text
final(o) = ζ · graph_cutoff(o)
         + (1 − ζ) · median({ graph_cutoff(n) | n ∈ χ nächste active Nachbarn von o })

Kante a↔b  ⇔  d(a,b) < final(a)  ∧  d(a,b) < final(b)
```

DFS über diese Kanten. Eine Komponente zählt als Cluster, wenn ihre Größe ≥ `e` ist. Kleinere Komponenten fallen weg.

| Parameter | Bedeutung |
| --- | --- |
| `chi` | Anteil in `(0, 1]` → `max(3, ⌊chi·k⌋)`, oder absolute Ganzzahl `≥ 3` |
| `zeta` | Mix in `[0, 1]` |
| `e` | Mindestgröße, Konstruktor setzt `3` |

`chi` und `zeta` sind Konstruktor-Argumente, kein stiller Default im Typ.

---

## Label-Historie (`label.rs`)

`assign_and_update` nach der DFS:

1. History von Observern löschen, die nicht mehr live sind.
2. `last_label` mindestens auf das höchste schon gesehene Label heben (keine Kollision mit der Historie).
3. Pro Komponente die Summe der **normalisierten** L_ω ihrer Mitglieder.
4. Heap: höherer Score, dann größere Komponente, dann kleinerer minimaler Observer-Index.
5. Freies historisches Label mit bestem Rest-Score zuweisen. Ist der Score ≤ 0 oder das Label schon vergeben und kein anderes frei: `last_label + 1`.
6. Jedes Mitglied beobachtet das zugewiesene Label:

```text
OBSERVE(obs, label, fading, batch_age, now):
  weights *= fading^(now − touched_at)    # wenn dt ≠ 0 und fading ≠ 1
  weights[label] += batch_age
  touched_at ← now
```

`batch_age` ist dieselbe Chunk-Exposition wie das Stream-Age (`Σ f^(t_end − t)`), hier als Gewicht auf das Cluster-Label.

Hartes Observer-Label (API `hard_label`): Argmax der rohen L_ω, Gleichstand kleineres Label, nur wenn das Gewicht > 0.

Das Punktlabel einer Datenzeile liest diese Historie und steht in [PREDICT.md](PREDICT.md).
