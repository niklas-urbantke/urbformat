# Entscheidungen

Neue Entscheidungen unten anfügen, mit Datum und Begründung. Erledigte offene Fragen aus dem Abschnitt
„Offen“ entfernen und als Entscheidung eintragen.

## Getroffen

### D-001: Rufus ist Funktionsvorbild, kein Code aus Rufus (2026-12-19)

Der Funktionsumfang orientiert sich an Rufus. Code aus Rufus wird nicht verwendet, auch nicht angepasst.
Damit ist die Projektlizenz nicht an Rufus (GPLv3) gebunden.

### D-002: Zielplattformen Windows, macOS und Linux (2026-12-19)

Alle drei Plattformen werden mit demselben Funktionsumfang unterstützt, soweit das Betriebssystem es zulässt.
Daraus folgt die Architektur mit plattformunabhängigem Kern und Dateisystemen im Userspace.

### D-003: Kein Download von Windows-ISOs (2026-12-18)

Die Funktion bricht häufig, weil Microsoft automatisierte Downloads blockiert. Der Pflegeaufwand steht
in keinem Verhältnis zum Nutzen.

### D-004: FreeDOS als DOS-Standard, kein MS-DOS (2026-12-18)

MS-DOS-Systemdateien stammen aus Windows und dürfen nicht weitergegeben werden. FreeDOS ist frei und
deckt Firmware-Updates, Flash-Tools und Diagnoseprogramme ab.

### D-005: Kein ReFS und kein FFU (2026-12-18)

ReFS bringt auf USB-Laufwerken keinen Nutzen und lässt sich außerhalb von Windows nicht formatieren.
FFU ist ein proprietäres Microsoft-Format ohne freie Werkzeuge.

### D-006: Rein lokale Git-Führung (2026-12-19)

Gearbeitet wird lokal mit einem Commit nach jeder Änderung. Gepusht wird erst, wenn der Nutzer den Push
auf ein bestimmtes Repository anordnet. Details in `CLAUDE.md`.

### D-007: Prüfbare Regeln per Git-Hook (2026-12-19)

Regeln, die sich maschinell prüfen lassen, prüft `scripts/check_rules.py` vor jedem Commit:
keine Gedankenstriche (U+2012 bis U+2015, beide Strichlängen ausdrücklich verboten), korrekte Umlaute,
gültiges UTF-8, keine Emoji in Markdown, keine Inline-Styles, keine KI-Kennzeichnung in Commit-Messages.

## Offen

### O-1: Tech-Stack

Empfehlung: **Kern in Rust, Oberfläche mit Tauri 2** (HTML, CSS und TypeScript in der nativen Webview
des jeweiligen Systems), privilegierter Helfer als eigenes Rust-Programm.

- Rust: sicher bei Byte- und Laufwerksarbeit, ein Code für alle drei Plattformen, gute Testbarkeit.
- Tauri: kleine Programme, auf allen drei Plattformen gut unterstützt, Styles natürlich in eigenen CSS-Dateien.
- Alternative: Qt 6 (C++ oder Rust-Anbindung), wirkt nativer, ist aber schwerer zu bauen und zu verteilen.
- GTK4 scheidet aus, weil es unter Windows und macOS schlecht integriert ist.

### O-2: Projektlizenz

Seit D-001 frei wählbar. Sie hängt davon ab, wie wir externe Bibliotheken einbinden:
wird libntfs-3g (GPLv2+) direkt gelinkt, muss das Projekt GPL-kompatibel sein (GPLv3 wäre naheliegend).
Wer eine freizügige Lizenz (MIT, Apache 2.0) will, muss NTFS selbst implementieren oder als separates
Programm aufrufen.

### O-3: Erster Meilenstein

Welche Phasen aus `PLAN.md` zuerst umgesetzt werden. Vorschlag: Phasen 0 bis 2 (DD-Modus und Linux-ISOs).

### O-4: Windows To Go

Auf einem Windows-Host machbar, weil dort `bcdboot` vorhanden ist. Unter macOS und Linux muss der
BCD-Store selbst erzeugt werden, das ist aufwendig. Microsoft hat Windows To Go offiziell eingestellt.
Entscheiden: streichen, nur unter Windows anbieten oder überall.

### O-5: Aufräumen nach Releases

Annahme: Nach jedem GitHub-Release werden die Artefakte und Caches der GitHub Actions gelöscht, die
Dateien am Release selbst bleiben erhalten. Bestätigung durch den Nutzer steht aus.

### O-6: UEFI-Boot von NTFS

Rufus nutzt dafür UEFI:NTFS, ein eigenes Projekt desselben Autors. Zu klären, ob das unter D-001 fällt.
Möglichkeiten: UEFI:NTFS als Binärdatei mitliefern, einen eigenen UEFI-Lader aus freien NTFS-Treibern
bauen, oder Windows-Medien grundsätzlich als FAT32 mit aufgeteilter `install.wim` erstellen
(dann wird kein NTFS-Lader gebraucht).

### O-7: Code-Signierung

macOS braucht für eine reibungslose Installation eine Developer-ID-Signatur mit Notarisierung
(Apple Developer Program, kostenpflichtig). Unter Windows vermeidet eine Authenticode-Signatur
SmartScreen-Warnungen. Klären, ob und wann das angeschafft wird.

### O-8: Projektname

`urbformat` ist bisher der Ordnername. Klären, ob das der endgültige Name ist.
