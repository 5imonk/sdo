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

## Was der Mehraufwand kauft

Die drei Baselines fassen Punkte in Mikroclustern zusammen (CF-Vektoren, feste Radien oder Varianzgrenzen). SDOstreamclust hält \(k\) echte Punkte und verbindet sie über lokale Cutoffs. Dafür fällt die quadratische Grapharbeit an.

- **Form.** CluStream clustert die Mikrocluster mit k-Means und bleibt bei kugelförmigen Makroclustern; \(k\) muss vorgegeben werden. DenStream, DBSTREAM und SDO bilden dichte Zusammenhangskomponenten und können nicht-konvexe Formen tragen. SDO löst das über den \(\chi\)-Cutoff und \(\zeta\), nicht über einen festen Radius.
- **Speicher.** \(k\) ist fest. DenStream und DBSTREAM können mit Rauschen oder Drift viele Mikrocluster anlegen, bevor Pruning greift. CluStream ist ebenfalls gedeckelt, speichert dafür pyramidale Snapshots.
- **Drift und Labels.** SDO vergisst über \(T\) (bzw. \(f\)) und ersetzt Beobachter mit Rate \(k/T\). Clusterlabels hängen an den Beobachtern und werden per Mehrheitsvotum über die Zeit weitergegeben, inklusive Split und Merge. Die Baselines altern Gewichte und vergeben Labels erst in der Offline-Phase neu; Identität über die Zeit ist dort kein Teil des Online-Schritts.
- **Parameter.** CluStream und DenStream brauchen mehrere Schwellen (Radius, \(\mu\), \(\beta\), \(\lambda\), Horizont, \(k\)). SDO koppelt die Anpassung im Wesentlichen an \(k\) und \(T\); \(\chi\), \(\zeta\), \(\rho\) und \(e\) steuern nur den Graphen.

Kurz: Faktor \(k\) Laufzeit gegen eine feste Modellgröße, nicht-konvexe Cluster ohne vorgegebenes \(k\), und Labelkontinuität über Drift. Mit Batch-Rebuild bleibt davon nur noch ein kleiner konstanter Faktor übrig.
