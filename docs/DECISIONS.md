# Entscheidungen

Neue Entscheidungen unten anfügen, mit Datum und Begründung. Erledigte offene Fragen aus dem Abschnitt
„Offen“ entfernen und als Entscheidung eintragen.

## Getroffen

### D-001: Rufus ist Funktionsvorbild, kein Code aus Rufus (2026-12-19, aufgehoben durch D-008)

Der Funktionsumfang orientiert sich an Rufus. Code aus Rufus sollte nicht verwendet werden.
Noch am selben Tag durch D-008 ersetzt.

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

### D-008: Code aus Rufus darf übernommen werden, Lizenz GPLv3 (2026-12-19)

Code aus Rufus darf übernommen und angepasst werden. Das Projekt übernimmt dafür die Lizenz von Rufus:
GNU GPL Version 3. Eigene Dateien stehen unter `GPL-3.0-or-later`. Übernommene Dateien behalten ihre
Copyright-Hinweise, Änderungen werden markiert, die Herkunft steht in `THIRD_PARTY.md`.
Damit sind auch GPL-Bibliotheken wie libntfs-3g direkt einbindbar. Den Namen Rufus und sein Logo
verwenden wir nicht.

### D-009: UEFI-Boot von NTFS über UEFI:NTFS (2026-12-19)

Mit D-008 ist UEFI:NTFS (GPLv2 oder später, vom Autor von Rufus) lizenzrechtlich unproblematisch und wird
als Binärdatei mitgeliefert. Windows-Medien mit großer `install.wim` können damit auf NTFS bleiben.
Das Aufteilen der WIM für FAT32 bleibt als Alternative erhalten.

### D-010: Tech-Stack Rust und Tauri 2 (2026-12-19)

Kern, Plattformschicht, Kommandozeile und später der privilegierte Helfer in Rust, als Cargo-Workspace.
Die Oberfläche nutzt Tauri 2: HTML, CSS und JavaScript in der nativen Webview des jeweiligen Systems,
Styles ausschließlich in eigenen CSS-Dateien.

- Rust: sicher bei Byte- und Laufwerksarbeit, ein Code für alle drei Plattformen, gut testbar.
- Tauri: kleine Programme, auf allen drei Plattformen unterstützt.
- Verworfen: GTK4 (unter Windows und macOS schlecht integriert), Qt 6 (aufwendiger Build und Vertrieb).
- Logik aus Rufus (C) wird nach Rust portiert. Einzelne plattformunabhängige C-Teile dürfen bei Bedarf
  direkt eingebunden werden.

### D-011: Erster Meilenstein umfasst die Phasen 0 bis 2 (2026-12-19)

Projektgerüst und CI, Laufwerkserkennung mit Schutzregeln, privilegierter Helfer, DD-Modus, Prüfsummen,
Kommandozeile, dann ISO-Modus für Linux-ISOs mit MBR/GPT, Dateisystemen, Syslinux, GRUB und Persistenz.
Windows-Installationsmedien folgen danach.

### D-012: Oberfläche mit urbDesign, Aufbau nach Rufus (2026-12-19)

Die Oberfläche nutzt das eigene Design-System urbDesign (Repo `urbdesign-basic`), unverändert unter
`app/ui/vendor/urbdesign/` eingebunden. Der Aufbau folgt Rufus: Laufwerkseigenschaften,
Formatierungsoptionen, Status, Start und Schließen. Abstände bewusst kompakt, weil es ein
Werkzeugfenster ist. Oberflächentexte vorerst auf Deutsch, Übersetzungen folgen.

### D-013: Kein eigener privilegierter Helfer (2026-12-19)

Statt eines eigenen Root-Prozesses nutzt urbformat, was das System mitbringt: unter Linux udisks2
(Aushängen und Öffnen, Freigabe über polkit), unter macOS authopen, unter Windows ein
Anwendungsmanifest mit Administratorrechten wie bei Rufus. Das spart einen eigenen Prozess mit
Root-Rechten, den man absichern und installieren müsste. Mit Root gestartet greift urbformat direkt
auf die Laufwerke zu.

### D-014: Eigener FAT32-Schreiber (2026-12-19)

FAT32 wird selbst geschrieben, zusammenhängend und in einem Durchgang. Die Bibliothek fatfs legte
für „.“ und „..“ lange Dateinamen an, was fsck.fat als Fehler meldet. fatfs dient nur noch als
unabhängiger Leser zum Prüfen.

### D-015: BIOS-Start im ISO-Modus über SYSLINUX 6.04-pre1 (2026-12-19)

urbformat liefert SYSLINUX 6.04-pre1 mit, wie Rufus. Startet ein ISO per ISOLINUX 6, bekommt der
Stick SYSLINUX und eine `/syslinux.cfg`, die auf die ISOLINUX-Konfiguration weiterleitet. Die
Module des ISOs (menu.c32 und andere) passen dann zur mitgelieferten ldlinux.c32. ISOs mit anderer
ISOLINUX-Version oder nur mit GRUB starten im ISO-Modus nur per UEFI, der Grund wird angezeigt.
Rufus lädt in diesen Fällen passende Dateien nach. Das fehlt noch.

### D-016: FreeDOS-Dateien aus Rufus, Bootcode aus ms-sys (2026-12-19)

Kernel, COMMAND.COM und die Dateien für Tastatur und Codepage kommen in der Fassung aus Rufus
(FreeDOS 1.4, Kernel mit FORCELBA). Der FAT32-Bootcode für FreeDOS stammt aus ms-sys. FreeDOS
gibt es nur mit MBR, weil DOS keine GPT kennt. Das Tastaturlayout folgt der Sprache, mitgeliefert
sind nur die Layouts aus KEYBOARD.SYS (westeuropäische Sprachen), wie bei Rufus der Standardfall.

### D-017: Secure-Boot-Prüfung mit mitgelieferten Sperrlisten (2026-12-19)

DBX von Microsoft und SBAT-Stand von shim liegen im Programm, es wird nichts nachgeladen. Geprüft
werden alle .efi-Dateien eines ISOs. Wie Rufus prüft urbformat zusätzlich die Sicherheitsversion
(SVN) von Windows-Bootmanagern gegen den Mindeststand aus Rufus (11.0, Stand 2025-05-10). Die Prüfung
widerrufener Zertifikate (PCA 2011) schaltet Rufus nur im Expertenmodus ein, weil Microsoft den
Widerruf noch nicht erzwingt; urbformat lässt sie bis dahin weg. Die SSP-Liste von Rufus stammt aus
dem laufenden Windows und fehlt auf den anderen Systemen, sie entfällt ebenfalls.

### D-018: Eigener NTFS-Schreiber (2026-12-19)

NTFS wird wie FAT32 selbst geschrieben, in einem Durchgang: Dateien liegen am Stück hintereinander,
MFT, Indexe und Systemdateien folgen am Ende. Der Aufbau folgt mkntfs aus ntfs-3g, die festen
Inhalte ($AttrDef, $UpCase, Sicherheitsbeschreibungen, kleine Indexwurzeln) stammen aus einem
Volume, das mkntfs angelegt hat. libntfs-3g als Bibliothek scheidet aus, weil sie unter Windows und
macOS schwer zu bauen ist und das Volume über ein eingehängtes Gerät erwartet. Geprüft wird mit dem
ntfs-Crate als unabhängigem Leser, in den Tests zusätzlich mit ntfsresize, ntfscat und ntfssecaudit.
Unterstützt sind 512-Byte-Sektoren, 4-KiB-Cluster und NTFS 3.1.

### D-019: Windows-Sticks mit NTFS ohne Aufteilen von install.wim (2026-12-19)

Windows-ISOs und ISOs mit Dateien über 4 GB kommen im ISO-Modus auf NTFS, alle anderen wie bisher
auf FAT32. Hinter der NTFS-Partition liegt eine 1 MiB große FAT-Partition mit UEFI:NTFS aus Rufus
(D-009), die per UEFI das NTFS-Volume startet, auch mit Secure Boot. Per BIOS lädt der NTFS-Bootcode
aus ms-sys BOOTMGR, der MBR-Code von SYSLINUX startet dafür die erste Partition. install.wim wird
nicht geteilt. Getestet mit einem Windows-11-ISO in QEMU per BIOS und per UEFI.

### D-020: Windows-Anpassungen als autounattend.xml (2026-12-19)

Wie bei Rufus: Hardwareprüfung von Windows 11 überspringen, Einrichtung ohne Microsoft-Konto,
lokales Konto, Sprache und Region, keine Datenerfassung, keine automatische Geräteverschlüsselung.
Die Auswahl landet als `autounattend.xml` im Wurzelverzeichnis des Sticks, eine Datei des ISOs wird
ersetzt. Das lokale Konto entsteht ohne Passwort, Windows verlangt beim ersten Anmelden ein neues.
In der Oberfläche fragt ein Dialog nach dem Klick auf Start, wie bei Rufus.

### D-021: Eigener exFAT-Schreiber (2026-12-19)

exFAT wird wie FAT32 und NTFS selbst geschrieben, nach der exFAT-Spezifikation, die Microsoft 2019
veröffentlicht hat. Dateien liegen am Stück, die FAT führt trotzdem alle Ketten, damit jede
Implementierung sie lesen kann. Clustergrößen wie bei Windows (4 KiB bis 256 MiB, 32 KiB bis 32 GiB,
darüber 128 KiB). Die Großschreibungstabelle stammt aus der NTFS-Tabelle von mkntfs und wird wie in
der Spezifikation beschrieben komprimiert. Geprüft wird beim Schreiben mit einem eigenen Leser, der
alle Prüfsummen kontrolliert, in den Tests zusätzlich mit fsck.exfat. Im ISO-Modus startet exFAT
wie NTFS über UEFI:NTFS, einen BIOS-Bootcode gibt es nicht. Automatisch gewählt wird exFAT nie.

### D-022: Persistenz für Linux-Live-Sticks wie bei Rufus (2026-12-19)

Für ISOs mit casper (Ubuntu, Linux Mint) oder Debian live gibt es im ISO-Modus auf FAT32 eine
persistente Partition hinter der Datenpartition. Sie bekommt ein eigenes ext3 (wie Rufus, ext3 ist
die Vorgabe dort) mit der Bezeichnung casper-rw bzw. persistence, für Debian zusätzlich
persistence.conf mit „/ union“. In den Bootmenüs (grub.cfg, loopback.cfg, SYSLINUX-Konfiguration)
kommt die Kernel-Option persistent bzw. persistence dazu, in derselben Reihenfolge der Muster wie in
Rufus `fix_config`. Mindestgröße 256 MB. Die Label-Anpassung in den Bootmenüs betrifft wie bei Rufus
nur noch Kernel- und Suchzeilen, Menütitel bleiben unverändert.

### D-023: BIOS-Start für GRUB-ISOs mit mitgelieferten core.img (2026-12-19)

ISOs ohne passendes ISOLINUX, aber mit GRUB-BIOS-Modulen (`/boot/grub/i386-pc`), bekommen wie bei
Rufus GRUBs `boot.img` in den MBR und ein `core.img` direkt dahinter. SYSLINUX hat Vorrang. Das
`core.img` muss zur GRUB-Version des ISOs passen; mitgeliefert werden die von Rufus signierten
upstream-Builds 2.12, 2.14 und 2.16. Rufus lädt fehlende Versionen zur Laufzeit von seinem Server,
urbformat nicht: Es soll ohne fremde Server auskommen. Weil GRUB auch NTFS und exFAT liest, starten
solche ISOs damit auch auf NTFS und exFAT per BIOS. Nur mit MBR, bei GPT liegt dort die
Partitionstabelle.

Distributions-Builds (Ubuntu 24.04: „2.12-1ubuntu7.3“) sind ausgeschlossen: In QEMU setzt das
upstream-`core.img` 2.12 den PC zurück, sobald es Ubuntus `normal.mod` lädt. Erkannt werden sie an
der Paketversion im Modul. Ubuntu startet per BIOS weiter im DD-Modus.

### D-024: UEFI-Shell mitgeliefert statt als ISO geladen (2026-12-19)

Rufus lädt die UEFI-Shell als ISO aus dem Netz. urbformat bringt die vorgebauten Shells für x64,
ARM64 und IA32 (zusammen gut 3 MB) mit und legt sie beim Formatieren als
`/EFI/BOOT/BOOT<arch>.EFI` auf FAT32, so wie bei FreeDOS (D-023: keine fremden Server zur
Laufzeit). Mit GPT wird die Partition als EFI-Systempartition markiert, mit MBR bleibt sie FAT32
(0x0c), beides startet in OVMF. Die Shell ist nicht für Secure Boot signiert.

### D-025: VHD und VHDX mit eigenem Leser und Schreiber (2026-12-19)

Rufus liest und schreibt VHD/VHDX über die Windows-API. Die gibt es unter Linux und macOS nicht,
darum hat urbformat einen eigenen Leser für feste und dynamische VHD und VHDX und schreibt
Sicherungen als dynamisches VHDX mit 32-MiB-Blöcken (wie Hyper-V). Blöcke voller Nullen werden
nicht gespeichert, die Sicherung eines halb leeren Sticks bleibt klein. Differenzierende Platten
werden abgelehnt, ebenso ein VHDX mit nicht eingespieltem Protokoll. Geprüft gegen Dateien von
`qemu-img` und mit `qemu-img check`.

### D-026: Oberfläche auf Deutsch und Englisch (2026-12-19)

Die Texte stehen je Sprache in `app/ui/locales/<sprache>.js`, das HTML verweist mit `data-i18n`
darauf und enthält selbst die deutschen Texte. Deutsch gilt für deutschsprachige Systeme, sonst
Englisch; der Eintrag `urbformat-language` im localStorage legt die Sprache fest. Meldungen des
Kerns bleiben englisch, die häufigen gibt es auf Deutsch. Ein Test (`scripts/tests/test_locales.py`)
hält beide Sprachen gleich und findet fehlende Schlüssel. Eine weitere Sprache braucht nur eine
neue Datei und einen Eintrag in `scripts/i18n.js`.

### D-027: Grub4DOS wie bei Rufus (2026-12-19)

Startart Grub4DOS: Der Lader aus `grldr.mbr` kommt in den MBR und die 15 Sektoren dahinter, `grldr`
ins Hauptverzeichnis einer FAT32- oder NTFS-Partition, nur mit MBR. Ein `menu.lst` legt
urbformat wie Rufus nicht an, ohne startet Grub4DOS in seine Kommandozeile. Im ISO-Modus bekommen
ISOs mit `/grldr` (ohne passendes ISOLINUX oder GRUB) denselben Lader und nutzen ihr eigenes
`grldr`. Die Dateien sind mitgeliefert (Version 0.4.6a wie Rufus), nicht zur Laufzeit geladen.

### D-028: Releases nach CalVer (2026-12-19)

Versionen folgen dem Datum des Releases: `JAHR.MONAT.TAG` ohne führende Nullen (etwa `2026.12.19`
oder `2027.1.5`), der Tag dazu heißt `v2026.12.19`. Ohne führende Nullen bleibt die Version gültiges
SemVer, das Cargo und Tauri verlangen. Mehr als ein Release am Tag sieht das Schema nicht vor.
`scripts/release.py version` setzt die Version, der Workflow `release.yml` baut beim Push des Tags
die Dateien für alle drei Plattformen und prüft vorher, dass Tag, Versionen und Release-Notizen
(`docs/releases/<Version>.md`) zusammenpassen. Unter Windows gibt es einen NSIS-Installer und eine
portable EXE, kein MSI: WiX erlaubt höchstens 255 als erste Versionsstelle. Die macOS-App ist nur
ad hoc signiert (siehe O-7).

## Offen

### O-4: Windows To Go

Auf einem Windows-Host machbar, weil dort `bcdboot` vorhanden ist. Unter macOS und Linux muss der
BCD-Store selbst erzeugt werden, das ist aufwendig. Microsoft hat Windows To Go offiziell eingestellt.
Entscheiden: streichen, nur unter Windows anbieten oder überall.

### O-5: Aufräumen nach Releases

Annahme: Nach jedem GitHub-Release werden die Artefakte und Caches der GitHub Actions gelöscht, die
Dateien am Release selbst bleiben erhalten. Bestätigung durch den Nutzer steht aus.

### O-7: Code-Signierung

macOS braucht für eine reibungslose Installation eine Developer-ID-Signatur mit Notarisierung
(Apple Developer Program, kostenpflichtig). Unter Windows vermeidet eine Authenticode-Signatur
SmartScreen-Warnungen. Klären, ob und wann das angeschafft wird.

### O-8: Projektname

`urbformat` ist bisher der Ordnername. Klären, ob das der endgültige Name ist.
Der Name darf nicht an Rufus angelehnt sein (siehe D-008).
