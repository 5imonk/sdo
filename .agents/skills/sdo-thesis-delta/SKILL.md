---
name: sdo-thesis-delta
description: Compares sdo implementation semantics against the thesis and the original Python code without silently rewriting either side. Use when implementing or explaining algorithm formulas, sampling, IPW, cutoffs, clustering, labels, or when code and thesis disagree.
when-to-use: thesis, pysdoclust-stream, Formel, Semantik, IPW, Cluster, Abweichung
---

# sdo-thesis-delta

Die Thesis ist die fachliche Quelle, der Code ist der Ist-Zustand. Beides darf auseinanderlaufen.

## Quellen

1. `thesis/thesis.tex` (lokal; der Ordner ist gitignored). Formeln und Begründungen dort nachschlagen, bevor Annahmen über die Implementierung getroffen werden.
2. Original-Implementierung: `../../Master_thesis/pysdoclust-stream`. Dieser Workspace ist keine vollständige Kopie, folgt vielen Ideen aber nah.
3. Aktueller Code und Docs in diesem Repo, besonders `ARCHITECTURE.md` und `crates/*/docs/`.

Fehlt eine Quelle, das sagen und mit dem vorhandenen Stand weiterarbeiten. Keine Semantik erfinden.

## Ablauf

1. Die konkrete Frage oder Änderung benennen (z. B. IPW-Gewicht, Active-Menge, Cluster-Kante).
2. Thesis, Python-Original und aktuellen Code getrennt lesen.
3. Übereinstimmung oder Abweichung **explizit** berichten: was Thesis/Python sagt, was der Code tut, wo die Stellen liegen.
4. Bei Widerspruch den **Ist-Zustand im Code** als Implementierungsstand nehmen. Weder Code noch Thesis stillschweigend an den anderen Stand angleichen.
5. Eine Angleichung nur machen, wenn der Nutzer das ausdrücklich will.

## Nicht tun

- Abweichungen als Bug behandeln, nur weil Thesis und Code verschieden sind.
- Python-Verhalten 1:1 nachbauen, ohne die Abweichung zu nennen.
