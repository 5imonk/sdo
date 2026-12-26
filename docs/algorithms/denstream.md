# DenStream

Clustering baseline. Points join potential or outlier micro-clusters. Weak micro-clusters fade and are dropped. An offline density pass forms the final clusters. Task `cluster` only.

The stream clock matches SDOstream.

## Parameters

| Parameter | Dashboard default | Effect | Search when omitted | Depends on |
|-----------|-------------------|--------|---------------------|------------|
| `decaying-factor` | 0.5 | Decay λ. Must not be 0. | 0.1 … 0.9 | — |
| `beta` | 0.5 | Outlier-to-potential ratio. | 0.1 … 0.9 | `beta · mu > 1` |
| `epsilon` | 0.1 | Neighborhood radius in the unit box. | 0.01 … 0.3 | — |
| `mu` | 20 | Weight of a dense neighborhood. | fixed 20 | `beta · mu > 1` |
| `stream-speed` | 10 | Points per time step. | fixed 10 | — |
| `n-samples-init` | 40 | Points kept before the first density pass. | fixed 40 | — |

`decaying-factor`, `beta`, and `epsilon` are the core search offer. `mu`, `stream-speed`, and `n-samples-init` can be added when Settings allow them.

A candidate with `beta · mu ≤ 1` is invalid.

## Editor

ParamEditor holds the fixed values. A searched dimension is grey there and lives on the add list.

## Labels and protocol

Same label roles and the same named protocol as [DBSTREAM](dbstream.md).
