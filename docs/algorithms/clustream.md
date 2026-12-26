# CluStream

Clustering baseline. Micro-clusters summarize the stream. Macro-clusters are formed from them on a time gap. Task `cluster` only.

The stream clock matches SDOstream.

## Parameters

| Parameter | Dashboard default | Effect | Search when omitted |
|-----------|-------------------|--------|---------------------|
| `micro-cluster-r-factor` | 2 | Radius multiplier of a micro-cluster. | 1.5 … 4 |
| `halflife` | 0.5 | Half-life of the macro-clusters. | 0.1 … 0.9 |
| `sigma` | 1 | Spread of the initial centers. | 0.1 … 5 |
| `clu-mu` | 0 | Mean of the initial centers. | 0 … 1 |
| `time-gap` | 10 | Steps between macro refits. | fixed 10 |
| `time-window` | empty | Relevance horizon. Empty means a per-file quantile from 10 to `0.1 · n`. A number is absolute. | per file |
| `max-micro-clusters` | empty | Micro-cluster capacity. Empty means a per-file quantile from `5κ` to `20κ`. | per file |
| `n-macro-clusters` | empty | Number of macro-clusters. See κ below. | search uses this field |

Core search offer: `micro-cluster-r-factor`, `halflife`, `sigma`, `clu-mu`.

## Editor

ParamEditor holds the fixed values. A searched dimension is grey there and lives on the add list.

## κ and `n-macro-clusters`

κ is the number of ground-truth clusters after dropping noise. An empty `n-macro-clusters` follows κ. That is convenient for a scored evaluation and wrong for an unsupervised search, because the search would read the labels.

Target rule:

- A single evaluation may leave the field empty. The report then states that macro-clusters followed κ.
- A search sets `n-macro-clusters` as a number, a list, or a range. Empty is not a search default.
- Settings may hide the field from the add list. They cannot make an empty field the search default.

An unset field follows κ only in a single evaluation. A search requires `--n-macro-clusters`.

## Labels and protocol

Same label roles and the same named protocol as [DBSTREAM](dbstream.md).
