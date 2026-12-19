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

Nur **aktive** Observer. Graph-Cutoffs kommen aus dem Stream-`CutoffCache` (Active-Graph, Rang `χ`). `refresh_clusters` holt die Cutoffs batched (`model_graph_cutoffs_batch`) und die χ-Nachbarlisten batched (`active_graph_neighbors_batch`). Die Kandidatenlisten sind länger: `reach`.

```text
buffer = 0                          wenn ζ = 1
       = n                          bei ganzzahligem chi_buffer = n ≥ 0 (Default 1; 0 hält die Liste bei χ)
       = ceil(p · χ)                bei chi_buffer = p in (0, 1) (mindestens 1)
reach  = min(χ + buffer, n_active − 1)

final(o) = ζ · graph_cutoff(o)
         + (1 − ζ) · median({ graph_cutoff(n) | n ∈ χ nächste active Nachbarn von o })

Kandidat a↔b  ⇔  a steht in der reach-Liste von b  oder umgekehrt
Kante a↔b     ⇔  Kandidat ∧ d(a,b) < final(a) ∧ d(a,b) < final(b)
```

`n_active = k − ⌊ρ·k⌋`. Liegt ein Paar über beiden reach-Cutoffs, gibt es keine Kante, auch wenn beide `final` die Distanz noch decken würden. Die DFS liest nur diese Listen.

Iterative DFS über die Kanten. Eine Komponente zählt als Cluster, wenn ihre Größe ≥ `e` ist. Kleinere Komponenten fallen weg.

| Parameter | Default | Rolle |
| --- | --- | --- |
| `chi` | Pflicht | Anteil in `(0, 1]` → `max(3, ⌊chi·k⌋)`, oder absolute Ganzzahl `≥ 3` |
| `zeta` | Pflicht | Mix in `[0, 1]`: `final = ζ · graph_cutoff + (1 − ζ) · Nachbar-Median` |
| `chi_buffer` | `1.0` | Anteil in `(0, 1)` oder Ganzzahl `≥ 0` (Extra-Ränge über χ). Bei `ζ = 1` effektiv `0`; `validate` warnt, wenn der Buffer dann nicht 0 ist |
| `e` | `3` | Mindestgröße einer DFS-Komponente |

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
