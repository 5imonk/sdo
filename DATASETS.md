# Datasets

A collection of possible sources. Cuts that are already built live in the sibling data tree (`../data`, remote `sdo-data`): committed streams under `synthetic/`, `real/`, and `example/`, and fetched cuts under `external/`. New, very long streams with real cluster labels are rare. For clustering the classics and plain GPS movement data remain the better choice. The TU Wien SDOstreamclust evaluation tests are not listed here; they are already available.

## Long streams with timestamps

- [CESNET-TimeSeries26](https://zenodo.org/records/21945629), 2026. Traffic of the Czech research network over 996 days, plus a subnet over 4.5 years. 278,466 IP time series (5.46 billion rows) with about 12 features at 10-minute, hourly, and daily resolution. No anomaly labels, license CC BY 4.0. Very long streams with seasonal patterns and drift, for clustering and for anomalies without ground truth.
- [APEX-IDS2026](https://zenodo.org/records/22013914), 2026. 141.6 million real NetFlow records from 44 days, with start time and labels in 5 confidence levels, CC BY 4.0. Good for anomalies in a stream. Known problems: duplicate flows, and some features appear almost only on attacks.
- [Munich Shared Mobility 2023–2025](https://zenodo.org/records/16947276). About 14.3 million dwells and trips of car sharing, bike sharing, and e-scooters over 2 years, with Unix timestamps and GPS coordinates, no labels, ODbL. Spatial stream clustering.
- [NYC TLC Trip Records](https://www.nyc.gov/site/tlc/about/tlc-trip-record-data.page) (taxis since 2009) and [Citi Bike NYC](https://citibikenyc.com/system-data) (since 2013). Even longer spatial-temporal alternatives, also without labels.
- [StreamArena](https://github.com/TechyNilesh/StreamArena), 2026. 26 real streams over several years (weather, rivers, power, crypto, Wikipedia) with UTC timestamps, thinned to 1 million rows. Built for classification with drift, usable as a long stream source.

## Benchmarks for anomalies

- [StrAD / TSB-drift](https://github.com/magaliparrino/StrAD), KDD 2026. Streaming benchmark for anomalies with 17 real multivariate datasets, plus 75 series with clear concept drift. The authors found that static methods often beat streaming methods.
- [TSB-AD](https://github.com/thedatumorg/TSB-AD), NeurIPS 2024. 1,070 cleaned time series, the densest selection for anomaly detection. Real timestamps are often missing.
- [mTSBench](https://huggingface.co/datasets/PLAN-Lab/mTSBench), 2025. 344 labeled multivariate series with a `timestamp` column, non-commercial use only (CC BY-NC).

Be careful with the classic anomaly sets (NAB, Yahoo, KDD-99): [Wu & Keogh](https://arxiv.org/abs/2009.13807) showed trivial cases and wrong labels.

## Classics for stream clustering with ground truth

- [Sesame](https://github.com/DataSysResearch/Sesame), the reference benchmark, [data on Zenodo](https://zenodo.org/records/8210331): CoverType (581,000 points, 7 clusters), KDD-99 (4.9 million points, 23 clusters), Insects, and Sensor. No real timestamps; row order is the stream.

## What fits

- Clustering with real timestamps: Munich Shared Mobility or CESNET-TimeSeries26. Ground truth for comparison with DBSTREAM, DenStream, and CluStream: Sesame.
- Anomalies in a stream: APEX-IDS2026 to try, StrAD and TSB-AD to compare.
