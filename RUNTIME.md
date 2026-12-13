# Runtime: SDOstreamclust against CluStream, DenStream, DBSTREAM

A rough comparison of the paper and pseudocode versions (thesis, methodology chapter; CluStream, DenStream, and DBSTREAM from the original papers). Not the Rust implementation in `src/baselines/`.

Model size is matched: \(k\) observers for SDO, \(q\) micro-clusters for CluStream, \(m\) micro-clusters for DenStream and DBSTREAM, with \(m \approx q \approx k\). Active observers \(a \approx (1-\rho)k\). Dimension \(d\).

## Work per point

| Method | Online | Heavy phase |
|---|---|---|
| CluStream | one NN among \(q\) centers, \(\Theta(q\,d)\); merge only when creating a new one | k-means on \(q\) centers, periodically |
| DenStream | one NN among \(m\) micro-clusters, \(\Theta(m\,d)\) | DBSCAN on the p-micro-clusters, every \(T_p\) points |
| DBSTREAM | range query of radius \(r\), \(\Theta(m\,d)\); shared density only among the hits | connected components, only on request |
| SDOstreamclust | \(x\)-NN, \(\Theta(k\,d)\), plus the cutoff graph | the graph sits on the point path when not batched: \(\Theta(a^2 d)\) |

The graph dominates. Without a batch, SDOstreamclust is about a factor \(k\) more expensive, so for typical \(k\) of 100–500 roughly **50 to 200 times** more distance work per point. With a rebuild every \(B\) points (thesis: batch or input buffer) the graph drops to \(\Theta(a^2 d / B)\). When \(B\) is on the order of \(k\), the micro-cluster methods keep an advantage of about **2 to 5 times**. Predict is another neighborhood search for all four and does not change the ratio.

DenStream loses the advantage when noise drives \(m \gg k\). DBSTREAM pays extra for shared-density edges under noise. CluStream has the cheapest online step because \(q\) is hard-capped.

## What drives SDOstreamclust runtime

In the implementation the sampling rate is a fixed target rate (`target_sampling_rate`, samples per time unit), not the paper rate \(k/T\). \(T\) only controls fading. The graph runs again when a replacement changes the active set; between two samples only the \(x\)-NN remains.

Under that fixed rate, \(k\), \(\chi\), and the sampling rate are the large drivers, and they multiply:

- **\(k\)** is the model size. Every search and the number of graph queries depend on it (\(a \approx (1-\rho)k\)). The rate itself does not grow with it.
- **\(\chi\)** is the length of the graph query. For each active observer the \(\chi\)-th distance is drawn; the candidate list goes up to `reach` \(\approx \chi + \chi_{\text{buffer}}\). When \(\chi\) is a fraction of \(k\), it becomes \(\lfloor \chi \cdot k \rfloor\).
- **Sampling rate** decides how often the graph runs. Each replacement causes \(a\) queries of length \(\chi\).

Graph work per time unit therefore scales roughly with \(r \cdot a \cdot c(\chi)\): fixed rate times number of queries times the cost of one query of length \(\chi\). \(x\) and \(d\) make every point more expensive, but stay the small term while the graph dominates. \(\rho\) matters only because it shrinks \(a\).

## What the extra work buys

The three baselines fold points into micro-clusters (CF vectors, fixed radii, or variance bounds). SDOstreamclust keeps \(k\) real points and connects them through local cutoffs. That is why the quadratic graph work appears.

- **Shape.** CluStream clusters the micro-clusters with k-means and stays with spherical macro-clusters; \(k\) must be given. DenStream, DBSTREAM, and SDO form dense connected components and can carry non-convex shapes. SDO does that through the \(\chi\) cutoff and \(\zeta\), not through a fixed radius.
- **Memory.** \(k\) is fixed. DenStream and DBSTREAM can create many micro-clusters under noise or drift before pruning kicks in. CluStream is capped too, and stores pyramidal snapshots for that.
- **Drift and labels.** SDO forgets through \(T\) (or \(f\)). In the paper the replacement rate is \(k/T\); in the implementation it is the fixed target rate and therefore decoupled from \(k\). Cluster labels hang on the observers and are passed on over time by majority vote, including split and merge. The baselines age weights and assign labels again only in the offline phase; identity over time is not part of their online step.
- **Parameters.** CluStream and DenStream need several thresholds (radius, \(\mu\), \(\beta\), \(\lambda\), horizon, \(k\)). SDO couples adaptation mainly to \(k\) and \(T\); \(\chi\), \(\zeta\), \(\rho\), and \(e\) only steer the graph.

In short: a factor \(k\) of runtime against a fixed model size, non-convex clusters without a prescribed \(k\), and label continuity across drift. With a batch rebuild only a small constant factor of that remains.

## Measuring: instructions next to the wall clock

Reports from `cargo run` count `elapsed_s` (wall clock). For the algorithmic comparison above that is noisy: cache, scheduler, parallel load. Wall clock stays the number for real datasets and for the search grid. On a fixed runner it is comparable; that note lives in `IDEAS.md`.

Beside it there is a bench path that uses [iai-callgrind](https://github.com/iai-callgrind/iai-callgrind) (Valgrind Callgrind). It counts `Ir`: machine instructions in the learn step, not wall time and not the distance operations from the table above. The count includes the whole step: neighborhood search, graph or micro-cluster maintenance, sampling, and allocations. ARFF parsing, model construction, and building the prefix happen before that and are not counted. Callgrind is roughly 20 to 50 times slower than a native run, so it is not a trial in the grid and not a replacement for `elapsed_s` in `summary.csv`.

```bash
cargo bench --bench instructions
```

`valgrind` must be installed. The bench prints `Ir` per method. The same 1000 rows, 2 features, seed 1:

| Method | What runs | Model size |
|---|---|---|
| SDOstreamclust | `learn`, incremental, `k = 40`, `x = 8`, `χ = 0.2`, `ζ = 1`, rate `2` | 40 observers |
| CluStream | prequential (`predict_one`, then `learn_one`) | 40 micro-clusters, 4 macro-clusters |
| DenStream | prequential | no hard cap (`ε = 0.15`, `μ = 20`) |
| DBSTREAM | prequential | no hard cap (threshold `0.3`) |

`k`, \(\chi\), and the sampling rate stay the large drivers from the section above. This bench holds them fixed so the four methods are comparable on the same prefix. It is not a grid over those three axes.
