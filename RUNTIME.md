# Laufzeit: SDOstreamclust gegen CluStream, DenStream, DBSTREAM

Grober Vergleich der Paper- bzw. Pseudocode-Fassungen (Thesis, Kapitel Methodik; CluStream, DenStream und DBSTREAM nach den Originalpapieren). Nicht die Rust-Implementierung in `src/baselines/`.

Modellgröße gleichgesetzt: \(k\) Beobachter bei SDO, \(q\) Mikrocluster bei CluStream, \(m\) Mikrocluster bei DenStream und DBSTREAM, mit \(m \approx q \approx k\). Aktive Beobachter \(a \approx (1-\rho)k\). Dimension \(d\).

## Arbeit pro Punkt

| Verfahren | Online | Schwere Phase |
|---|---|---|
| CluStream | ein NN unter \(q\) Zentren, \(\Theta(q\,d)\); Merge nur beim Neuanlegen | k-Means auf \(q\) Zentren, periodisch |
| DenStream | ein NN unter \(m\) Mikroclustern, \(\Theta(m\,d)\) | DBSCAN auf den p-Mikroclustern, alle \(T_p\) Punkte |
| DBSTREAM | Bereichsabfrage Radius \(r\), \(\Theta(m\,d)\); Shared-Density nur unter den Treffern | Zusammenhangskomponenten, nur auf Anfrage |
| SDOstreamclust | \(x\)-NN, \(\Theta(k\,d)\), plus Cutoff-Graph | Graph sitzt auf dem Punktpfad, wenn nicht gebatcht: \(\Theta(a^2 d)\) |

Der Graph dominiert. Ohne Batch ist SDOstreamclust etwa um den Faktor \(k\) teurer, bei üblichen \(k\) von 100–500 also **grob 50- bis 200-mal** mehr Distanzarbeit pro Punkt. Mit Rebuild alle \(B\) Punkte (Thesis: Batch bzw. Input-Puffer) fällt der Graph auf \(\Theta(a^2 d / B)\). Liegt \(B\) in der Größenordnung von \(k\), bleibt ein Vorsprung der Mikrocluster-Verfahren von etwa **2- bis 5-fach**. Predict ist bei allen vieren eine weitere Nachbarschaftssuche und ändert das Verhältnis nicht.

DenStream verliert den Vorteil, wenn Rauschen \(m \gg k\) treibt. DBSTREAM zahlt bei Rauschen zusätzlich an den Shared-Density-Kanten. CluStream hat den billigsten Online-Schritt, weil \(q\) hart gedeckelt ist.

## Was die Laufzeit von SDOstreamclust treibt

In der Implementierung ist die Sampling-Rate eine feste Zielrate (`target_sampling_rate`, Samples pro Zeiteinheit), nicht die Paper-Rate \(k/T\). \(T\) steuert nur das Fading. Der Graph läuft neu, wenn eine Ersetzung die aktive Menge ändert; zwischen zwei Samples bleibt es bei der \(x\)-NN.

Unter dieser festen Rate sind \(k\), \(\chi\) und die Sampling-Rate die großen Treiber, und sie multiplizieren sich:

- **\(k\)** ist die Modellgröße. Jede Suche und die Zahl der Graph-Abfragen hängen daran (\(a \approx (1-\rho)k\)). Die Rate selbst steigt nicht mit.
- **\(\chi\)** ist die Länge der Graph-Abfrage. Pro aktivem Beobachter wird die \(\chi\)-te Distanz gezogen, die Kandidatenliste geht bis `reach` \(\approx \chi + \chi_{\text{buffer}}\). Ist \(\chi\) ein Anteil von \(k\), wird daraus \(\lfloor \chi \cdot k \rfloor\).
- **Sampling-Rate** bestimmt, wie oft der Graph läuft. Jede Ersetzung zieht \(a\) Abfragen der Länge \(\chi\) nach sich.

Die Grapharbeit pro Zeiteinheit skaliert damit grob mit \(r \cdot a \cdot c(\chi)\): feste Rate mal Zahl der Abfragen mal Kosten einer Abfrage der Länge \(\chi\). \(x\) und \(d\) verteuern jeden Punkt, bleiben aber der kleine Term, solange der Graph dominiert. \(\rho\) wirkt nur, weil es \(a\) verkleinert.

## Was der Mehraufwand kauft

Die drei Baselines fassen Punkte in Mikroclustern zusammen (CF-Vektoren, feste Radien oder Varianzgrenzen). SDOstreamclust hält \(k\) echte Punkte und verbindet sie über lokale Cutoffs. Dafür fällt die quadratische Grapharbeit an.

- **Form.** CluStream clustert die Mikrocluster mit k-Means und bleibt bei kugelförmigen Makroclustern; \(k\) muss vorgegeben werden. DenStream, DBSTREAM und SDO bilden dichte Zusammenhangskomponenten und können nicht-konvexe Formen tragen. SDO löst das über den \(\chi\)-Cutoff und \(\zeta\), nicht über einen festen Radius.
- **Speicher.** \(k\) ist fest. DenStream und DBSTREAM können mit Rauschen oder Drift viele Mikrocluster anlegen, bevor Pruning greift. CluStream ist ebenfalls gedeckelt, speichert dafür pyramidale Snapshots.
- **Drift und Labels.** SDO vergisst über \(T\) (bzw. \(f\)). Im Paper ist die Ersetzungsrate \(k/T\); in der Implementierung ist sie die feste Zielrate und damit von \(k\) entkoppelt. Clusterlabels hängen an den Beobachtern und werden per Mehrheitsvotum über die Zeit weitergegeben, inklusive Split und Merge. Die Baselines altern Gewichte und vergeben Labels erst in der Offline-Phase neu; Identität über die Zeit ist dort kein Teil des Online-Schritts.
- **Parameter.** CluStream und DenStream brauchen mehrere Schwellen (Radius, \(\mu\), \(\beta\), \(\lambda\), Horizont, \(k\)). SDO koppelt die Anpassung im Wesentlichen an \(k\) und \(T\); \(\chi\), \(\zeta\), \(\rho\) und \(e\) steuern nur den Graphen.

Kurz: Faktor \(k\) Laufzeit gegen eine feste Modellgröße, nicht-konvexe Cluster ohne vorgegebenes \(k\), und Labelkontinuität über Drift. Mit Batch-Rebuild bleibt davon nur noch ein kleiner konstanter Faktor übrig.

## Messen: Instructions neben der Wanduhr

Die Reports von `cargo run` zählen `elapsed_s` (Wanduhr). Für den algorithmischen Vergleich oben ist das rauschig: Cache, Scheduler, parallele Last. Die Wanduhr bleibt die Zahl für echte Datensätze und fürs Such-Grid. Auf einem festen Runner wird sie vergleichbar; das steht in `IDEAS.md`.

Daneben gibt es einen Bench-Pfad, der [iai-callgrind](https://github.com/iai-callgrind/iai-callgrind) (Valgrind Callgrind) nutzt. Gezählt wird `Ir`: die Maschineninstruktionen im Lernschritt, nicht die Wandzeit und nicht die Distanzoperationen aus der Tabelle oben. Im Count steckt der ganze Schritt, also Nachbarschaftssuche, Graph oder Mikrocluster-Pflege, Sampling und Allokationen. ARFF-Parse, Modellbau und der Prefix-Aufbau liegen davor und zählen nicht. Callgrind ist grob 20- bis 50-mal langsamer als ein nativer Lauf, deshalb kein Trial im Grid und kein Ersatz für `elapsed_s` in `summary.csv`.

```bash
cargo bench --bench instructions
```

Dafür muss `valgrind` installiert sein. Die Bench druckt `Ir` pro Verfahren. Dieselben 1000 Zeilen, 2 Features, Seed 1:

| Verfahren | Was läuft | Modellgröße |
|---|---|---|
| SDOstreamclust | `learn`, inkrementell, `k = 40`, `x = 8`, `χ = 0.2`, `ζ = 1`, Rate `2` | 40 Beobachter |
| CluStream | prequential (`predict_one`, dann `learn_one`) | 40 Mikrocluster, 4 Makrocluster |
| DenStream | prequential | kein hartes Cap (`ε = 0.15`, `μ = 20`) |
| DBSTREAM | prequential | kein hartes Cap (Schwelle `0.3`) |

`k`, `χ` und die Sampling-Rate bleiben die großen Treiber aus dem Abschnitt davor. Diese Bench hält sie fest, damit die vier Verfahren auf demselben Prefix vergleichbar sind. Ein Gitter über diese drei Achsen ist sie nicht.
