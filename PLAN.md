# Plan: TIU Red-Eye Fixer

## Ziel
Rote Augen in ganzen JPG-Ordnern lokal entfernen (macOS, CachyOS/Linux), mit Vorschau.

## Stand Phase 1 (0.1.0)
- [x] Gesichtssuche (YuNet), Korrektur nur an der Pupille, Metadaten erhalten
- [x] Oberfläche EN/DE mit Vorher/Nachher, Werte für alle und je Bild, Pfeiltasten, letzte Ordner
- [x] Kommandozeile
- [x] Umbau nach Framework
- [ ] Sichtprüfung der neuen Oberfläche im Fenster
- [ ] Repository auf GitHub (nach Zustimmung des Inhabers)
- [ ] Bauen und Prüfen unter CachyOS/Linux und Windows
- [ ] Screenshots-Beispiel (Phase 2)

## Bekannte Grenzen
- Einzelne Fehlfunde an Augenwinkel, Lid oder Braue; blasse rötliche Pupillen ohne Reflex bleiben.
- Ein Iris-Modell könnte Flecken außerhalb der Iris ausschließen (offen).
