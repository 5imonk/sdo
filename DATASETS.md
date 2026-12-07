# Datensätze

Sammlung möglicher Quellen, noch nicht angebunden. Neue, sehr lange Streams mit echten Cluster-Labels sind selten. Für Clustering bleiben die Klassiker und reine GPS-Bewegungsdaten die bessere Wahl. Die SDOstreamclust-Evaluationstests der TU Wien sind hier nicht aufgeführt; die liegen schon vor.

## Lange Streams mit Zeitstempeln

- [CESNET-TimeSeries26](https://zenodo.org/records/21945629), 2026. Netzverkehr des tschechischen Wissenschaftsnetzes über 996 Tage, dazu ein Teilnetz über 4,5 Jahre. 278.466 IP-Zeitreihen (5,46 Mrd. Zeilen) mit rund 12 Merkmalen in 10-Minuten-, Stunden- und Tagesauflösung. Keine Anomalie-Labels, Lizenz CC BY 4.0. Sehr lange Streams mit Jahreszeiten-Mustern und Drift, für Clustering und für Anomalien ohne Ground Truth.
- [APEX-IDS2026](https://zenodo.org/records/22013914), 2026. 141,6 Mio. echte NetFlow-Datensätze aus 44 Tagen, mit Startzeit und Labels in 5 Vertrauensstufen, CC BY 4.0. Gut für Anomalien im Stream. Bekannte Probleme: doppelte Flows, und manche Merkmale gibt es fast nur bei Angriffen.
- [München Shared Mobility 2023–2025](https://zenodo.org/records/16947276). Rund 14,3 Mio. Standzeiten und Fahrten von Car-Sharing, Bike-Sharing und E-Scootern über 2 Jahre, mit Unix-Zeitstempeln und GPS-Koordinaten, ohne Labels, ODbL. Räumliches Stream Clustering.
- [NYC TLC Trip Records](https://www.nyc.gov/site/tlc/about/tlc-trip-record-data.page) (Taxis seit 2009) und [Citi Bike NYC](https://citibikenyc.com/system-data) (seit 2013). Noch längere räumlich-zeitliche Alternativen, ebenfalls ohne Labels.
- [StreamArena](https://github.com/TechyNilesh/StreamArena), 2026. 26 echte Streams über mehrere Jahre (Wetter, Flüsse, Strom, Krypto, Wikipedia) mit UTC-Zeitstempeln, gedünnt auf 1 Mio. Zeilen. Ausgelegt auf Klassifikation mit Drift, als lange Stream-Quelle brauchbar.

## Benchmarks für Anomalien

- [StrAD / TSB-drift](https://github.com/magaliparrino/StrAD), KDD 2026. Streaming-Benchmark für Anomalien mit 17 echten multivariaten Datensätzen, dazu 75 Reihen mit deutlichem Concept Drift. Die Autoren fanden, dass statische Verfahren Streaming-Verfahren oft schlagen.
- [TSB-AD](https://github.com/thedatumorg/TSB-AD), NeurIPS 2024. 1.070 bereinigte Zeitreihen, die dichteste Auswahl für Anomalieerkennung. Echte Zeitstempel fehlen oft.
- [mTSBench](https://huggingface.co/datasets/PLAN-Lab/mTSBench), 2025. 344 gelabelte multivariate Reihen mit `timestamp`-Spalte, nur für nicht-kommerzielle Nutzung (CC BY-NC).

Bei den Klassikern für Anomalien (NAB, Yahoo, KDD-99) vorsichtig sein: [Wu & Keogh](https://arxiv.org/abs/2009.13807) haben triviale Fälle und falsche Labels nachgewiesen.

## Klassiker für Stream Clustering mit Ground Truth

- [Sesame](https://github.com/DataSysResearch/Sesame), der Referenz-Benchmark, [Daten auf Zenodo](https://zenodo.org/records/8210331): CoverType (581.000 Punkte, 7 Cluster), KDD-99 (4,9 Mio. Punkte, 23 Cluster), Insects und Sensor. Keine echten Zeitstempel, die Zeilenreihenfolge ist der Stream.

## Was sich anbietet

- Clustering mit echten Zeitstempeln: München Shared Mobility oder CESNET-TimeSeries26. Ground Truth für den Vergleich mit DBSTREAM, DenStream und CluStream: Sesame.
- Anomalien im Stream: APEX-IDS2026 zum Testen, StrAD und TSB-AD zum Vergleich.
