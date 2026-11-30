# Ideen

Ablage für noch nicht umgesetzte Ideen.

## Alle Features im Scatter

x- und y-Achse im Player wählbar machen, ohne den Lauf neu zu starten.

Die Strompunkte liegen beim Lauf schon als volle Matrix vor. Sie mitzuschreiben ist günstig: der Player liest danach nur andere Spalten.

Observer speichern heute nur die zwei projizierten Koordinaten (`ObserverScatterPoint` in der Bibliothek). Für einen Achsenwechsel müsste der Snapshot den ganzen Feature-Vektor behalten. Dateigröße und Ladezeit wachsen mit `n × Observer × d`. Der Modelllauf selbst wird nicht teurer.
