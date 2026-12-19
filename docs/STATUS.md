# Status

Stand: 2026-12-19

## Wo das Projekt steht

Phase 1 ist abgeschlossen, Phase 2 (ISO-Modus) läuft, aus Phase 4 sind Blockprüfung, Sichern,
FreeDOS und Secure-Boot-Prüfung schon da (siehe `PLAN.md`).

Vorhanden und am echten USB-Stick (Linux) getestet:

- **DD-Modus** aus Roh-Images und gz, xz, bz2, zstd, mit Verifizierung
- **ISO-Modus** für Linux-ISOs: ISO 9660 mit Rock Ridge und Joliet lesen, MBR oder GPT anlegen,
  eigenes FAT32 schreiben, Dateien kopieren, Bezeichnung in Bootloader-Konfigurationen anpassen,
  Ergebnis zurücklesen und vergleichen. Startet per UEFI und, wenn das ISO ISOLINUX 6 nutzt,
  auch per BIOS über SYSLINUX 6.04-pre1 (D-015), mit MBR und mit GPT.
- **FreeDOS-Sticks** (`urbformat format --freedos --keyboard de`), Tastaturlayout nach Sprache (D-016)
- **Secure-Boot-Prüfung**: alle .efi-Dateien eines ISOs gegen DBX und SBAT, Warnung in
  `urbformat inspect` und in der Oberfläche (D-017)
- **Formatieren** ohne Bootfähigkeit (eine FAT32-Partition)
- **Blockprüfung**: Kapazitätsprobe gegen gefälschte Sticks, danach 1 bis 4 Durchgänge mit Testmuster
- **Sichern** eines Laufwerks als Roh-Image (`urbformat backup`)
- **Prüfsummen** MD5, SHA-1, SHA-256, SHA-512
- **Ohne Root unter Linux**: Aushängen und Öffnen über udisks2, polkit fragt nach dem Passwort
- **Kommandozeile** `list`, `inspect`, `hash`, `write`, `format`, `check`, `backup`
- **Oberfläche** (Tauri 2, urbDesign, Aufbau nach Rufus): Laufwerksliste, Startart Image,
  FreeDOS oder „Nicht bootfähig“, ISO- oder DD-Modus, Zielsystem BIOS oder UEFI, Partitionsschema, Bezeichnung, Blockprüfung, Prüfen nach
  dem Schreiben, Fortschritt mit Geschwindigkeit, Abbruch, Bestätigungsdialog
- **Windows und macOS**: Laufwerkszugriff geschrieben (DeviceIoControl mit Sperren der Volumes bzw.
  diskutil und authopen), lokal nur für diese Ziele kompiliert. Der Workflow
  `.github/workflows/drive-tests.yml` testet ihn auf einer VHD bzw. RAM-Disk. Der erste Lauf
  ergab Fehler beim Synchronisieren (Windows im DD-Modus, macOS). Die Korrektur ist committet,
  der zweite Lauf steht nach dem nächsten Push aus.
- Boot-Test in QEMU für BIOS, UEFI und FreeDOS (`tests/boot/boot_test.py`)

Tests: 73 im Kern, 10 in den Jobs, 20 in der Plattformschicht, 4 in der Kommandozeile, 1 in der
Oberfläche, dazu die Tests der Regelprüfung.

## Bekannte Lücken

- BIOS-Start im ISO-Modus nur für ISOs mit ISOLINUX 6. ISOs mit älterem ISOLINUX oder nur GRUB
  (etwa Ubuntu) starten im ISO-Modus nur per UEFI, im DD-Modus aber auch per BIOS.
- ISOs mit Dateien über 4 GB (Windows) werden abgelehnt: NTFS, UEFI:NTFS und Windows-Sticks fehlen.
- Weitere Dateisysteme (exFAT, NTFS, ext) sind in der Oberfläche gesperrt.
- Persistenz, Sichern als VHD/VHDX, Grub4DOS und UEFI-Shell fehlen.
- Secure-Boot-Prüfung ohne SVN- und Zertifikatsprüfung für Windows-Bootmanager.
- Windows und macOS sind auf echter Hardware ungetestet. Die Titelleiste dort ebenfalls.
- Ein echter Klick in der Oberfläche bis zum Schreiben auf den Stick ist nicht automatisiert
  getestet. Der Ablauf ist im Browser mit nachgebildetem Backend geprüft, die Jobs über die
  Kommandozeile am Stick.
- Oberflächentexte fest auf Deutsch, Kommandozeile auf Englisch. Übersetzungen fehlen.
- Abbruch per Strg+C in der Kommandozeile bricht hart ab.
- Platzhalter-Icon, kein echtes Logo. Unter Linux fehlen dem rahmenlosen Fenster Schatten und
  Ziehkanten.
- ZIP-Archive als Image werden nicht unterstützt.

## Nächster Schritt

1. `drive-tests.yml` nach dem nächsten Push starten und Windows und macOS nachbessern
2. BIOS-Start für ISOs mit GRUB 2: GRUB-Bootcode und core.img mitliefern
3. Phase 3: NTFS schreiben, UEFI:NTFS, Windows-Installationssticks
4. Persistenz für Linux-Live-Sticks
