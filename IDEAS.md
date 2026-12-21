# Ideen

Ablage für noch nicht umgesetzte Ideen.

## KPIs: Qualität × Sampling-Rate × Durchsatz

[KPI_QUALITY_THROUGHPUT.md](KPI_QUALITY_THROUGHPUT.md) — Konzept und Roadmap, um Laufzeit, Ankunftsrate λ, `target_sampling_rate` und AMI/CMM/Outlier-KPIs zu koppeln (Kapazität μ/λ, Budget-/Pareto-Evaluierung, zeitbasierte Horizonte). Umsetzung noch offen; Prioritäten P1–P5 im Dokument.

## Alle Features im Scatter

x- und y-Achse im Player wählbar machen, ohne den Lauf neu zu starten.

Die Strompunkte liegen beim Lauf schon als volle Matrix vor. Sie mitzuschreiben ist günstig: der Player liest danach nur andere Spalten.

Observer speichern heute nur die zwei projizierten Koordinaten (`ObserverScatterPoint` in der Bibliothek). Für einen Achsenwechsel müsste der Snapshot den ganzen Feature-Vektor behalten. Dateigröße und Ladezeit wachsen mit `n × Observer × d`. Der Modelllauf selbst wird nicht teurer.

## DBSTREAM, DenStream, CluStream

Drei Stream-Clustering-Verfahren, jedes in ein bis zwei Abenden portierbar, Testen eingerechnet. Öffentlicher Referenzcode existiert für alle drei, die Verfahren sind überschaubar.

**Referenzcode**

- [River](https://github.com/online-ml/river) (Python, BSD-3), alle drei in `river/cluster/`. Kompakt und gut lesbar, beste Vorlage.
- [MOA](https://github.com/Waikato/moa) (Java, GPL-3), CluStream und DenStream, nah an den Originalpapern.
- R-Paket [stream](https://github.com/mhahsler/stream) (GPL-3) von Hahsler, einem der DBSTREAM-Autoren, DBSTREAM als C++-Kern.

Eine direkte Übersetzung von GPL-Code wäre selbst GPL. Für eine freiere Lizenz River als Vorlage nehmen oder nach den Papern implementieren.

**Umfang**

- **DBSTREAM** ist der einfachste und der empfohlene Start. Micro-Cluster mit Gewicht und Zerfall, plus ein Graph, der die gemeinsame Dichte benachbarter Micro-Cluster speichert. Offline-Clustering ist das Finden von Zusammenhangskomponenten. In Rust etwa 300 bis 500 Zeilen.
- **DenStream** ist mittel. Potenzielle Micro-Cluster und Ausreißer-Micro-Cluster, exponentieller Zerfall, periodisches Ausdünnen, am Ende DBSCAN auf den Micro-Clustern. Die Parameter ε, μ, β, λ sind heikel.
- **CluStream** ist im Kern einfach: Clustering-Feature-Vektoren mit Zeitstempeln, Zusammenlegen der ältesten Micro-Cluster, K-Means offline. Das pyramidale Snapshot-System für Abfragen über Zeithorizonte ist der aufwendige Teil, den viele Implementierungen weglassen.

**Hinweise für eine spätere Portierung**

- Testdaten von River erzeugen lassen (Eingaben und erwartete Micro-Cluster, fester Seed) und die Rust-Ausgabe dagegen vergleichen. DBSTREAM und DenStream sind deterministisch, CluStream nur bis zur K-Means-Initialisierung.
- Nachbarsuche über die Micro-Cluster ist der Engpass. Linear reicht am Anfang, bei vielen Micro-Clustern hilft ein k-d-Baum, zum Beispiel das Crate `kiddo`.
- River wich bei DenStream in der Vergangenheit vom Paper ab. Bei Unklarheiten das Paper neben den Code legen.

## Experimente auf GitHub Actions

`elapsed_s` hängt an der Maschine. Ein Workflow auf einem festen Runner (gleiche CPU-Klasse, wenig Nebenlast) macht Läufe vergleichbar, die lokal auf verschiedenen Rechnern entstehen.

- Ein Workflow startet `cargo run --release` für einen festen Datensatz und lädt `out/` als Artifact hoch. Der Datensatz liegt nicht im Repo (`--data-dir` außerhalb); entweder ein kleines synthetisches Fixture im Workflow erzeugen oder den ARFF aus einem Release/Cache holen.
- Hosted Runner haben ein Zeitlimit (Größenordnung Stunden) und geteilte Hardware. Geeignet für einen Referenzlauf oder eine kleine Wiederholungsserie, nicht für ein volles Grid oder TPE.
