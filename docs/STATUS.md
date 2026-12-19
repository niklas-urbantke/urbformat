# Status

Stand: 2026-12-19

## Wo das Projekt steht

Phase 1 ist abgeschlossen, Phase 2 (ISO-Modus) läuft, aus Phase 3 sind NTFS, UEFI:NTFS und
Windows-Installationssticks da, aus Phase 4 Blockprüfung, Sichern, FreeDOS und Secure-Boot-Prüfung
(siehe `PLAN.md`).

Vorhanden und am echten USB-Stick (Linux) getestet:

- **DD-Modus** aus Roh-Images und gz, xz, bz2, zstd, mit Verifizierung
- **ISO-Modus** für Linux-ISOs: ISO 9660 mit Rock Ridge und Joliet lesen, MBR oder GPT anlegen,
  eigenes FAT32 schreiben, Dateien kopieren, Bezeichnung in Bootloader-Konfigurationen anpassen,
  Ergebnis zurücklesen und vergleichen. Startet per UEFI und, wenn das ISO ISOLINUX 6 nutzt,
  auch per BIOS über SYSLINUX 6.04-pre1 (D-015), mit MBR und mit GPT.
- **Windows-Installationssticks** (D-019): Windows-ISOs (UDF) kommen auf ein eigenes NTFS (D-018),
  install.wim bleibt ganz. BIOS-Start über den NTFS-Bootcode und BOOTMGR, UEFI-Start über
  UEFI:NTFS auf einer kleinen Partition dahinter. Mit einem Windows-11-ISO (9 GB) als Image-Datei
  geschrieben und geprüft. In QEMU per BIOS und UEFI bis Windows Setup gestartet, per UEFI mit
  Antwortdatei unbeaufsichtigt bis zum Desktop installiert. Auf exFAT startet derselbe Stick per
  UEFI ebenfalls, Setup liest install.wim. Am echten Stick noch nicht geschrieben.
- **Windows-Anpassungen** (D-020) als `autounattend.xml`: Hardwareprüfung überspringen, ohne
  Microsoft-Konto, lokales Konto, Sprache und Region, keine Datenerfassung, kein BitLocker.
  Dialog in der Oberfläche nach dem Klick auf Start, Schalter `--win-…` in der Kommandozeile.
- **Persistenz** für Ubuntu, Linux Mint und Debian live (D-022): eigene ext3-Partition, Kernel-Option
  in den Bootmenüs. Mit Linux Mint 22 in QEMU geprüft: Dateien aus dem Live-System landen auf der
  Partition casper-rw.
- **FreeDOS-Sticks** (`urbformat format --freedos --keyboard de`), Tastaturlayout nach Sprache (D-016)
- **Secure-Boot-Prüfung**: alle .efi-Dateien eines ISOs gegen DBX und SBAT, Windows-Bootmanager
  zusätzlich nach ihrer Sicherheitsversion (SVN), Warnung in `urbformat inspect` und in der
  Oberfläche (D-017)
- **Formatieren** ohne Bootfähigkeit (eine Partition mit FAT32, NTFS oder exFAT)
- **Blockprüfung**: Kapazitätsprobe gegen gefälschte Sticks, danach 1 bis 4 Durchgänge mit Testmuster
- **Sichern** eines Laufwerks als Roh-Image oder festes VHD (`urbformat backup`, Endung .vhd; in der Oberfläche über den Knopf neben der Laufwerksauswahl)
- **Prüfsummen** MD5, SHA-1, SHA-256, SHA-512
- **Ohne Root unter Linux**: Aushängen und Öffnen über udisks2, polkit fragt nach dem Passwort
- **Kommandozeile** `list`, `inspect`, `hash`, `write`, `format`, `check`, `backup`
- **Oberfläche** (Tauri 2, urbDesign, Aufbau nach Rufus): Laufwerksliste, Startart Image,
  FreeDOS oder „Nicht bootfähig“, ISO- oder DD-Modus, Zielsystem BIOS oder UEFI, Partitionsschema,
  Dateisystem FAT32, NTFS oder exFAT, Bezeichnung, Größe der Persistenz-Partition, Blockprüfung,
  Prüfen nach dem Schreiben, Fortschritt mit Geschwindigkeit, Abbruch, Bestätigungsdialog, Dialog
  für die Windows-Anpassungen, Sichern des Laufwerks
- **Windows und macOS**: Laufwerkszugriff geschrieben (DeviceIoControl mit Sperren der Volumes bzw.
  diskutil und authopen). Der Workflow `.github/workflows/drive-tests.yml` testet ihn auf einer VHD
  bzw. RAM-Disk, der letzte Lauf war auf beiden Systemen erfolgreich.
- Boot-Test in QEMU für BIOS, UEFI und FreeDOS (`tests/boot/boot_test.py`)

Tests: 115 im Kern, 15 in den Jobs, 20 in der Plattformschicht, 4 in der Kommandozeile, 1 in der
Oberfläche, dazu die Tests der Regelprüfung.

## Bekannte Lücken

- BIOS-Start im ISO-Modus nur für ISOs mit ISOLINUX 6. ISOs mit älterem ISOLINUX oder nur GRUB
  (etwa Ubuntu) starten im ISO-Modus nur per UEFI, im DD-Modus aber auch per BIOS.
- ext gibt es nur als leeres ext3 für die Persistenz, nicht zum Formatieren. exFAT startet im
  ISO-Modus nur per UEFI (kein BIOS-Bootcode).
- NTFS und FAT32 nur auf Laufwerken mit 512-Byte-Sektoren.
- Windows To Go fehlt (offene Frage O-4).
- Sichern als VHDX, Grub4DOS und UEFI-Shell fehlen.
- Secure-Boot-Prüfung ohne Widerruf von Zertifikaten (PCA 2011), wie Rufus außerhalb des
  Expertenmodus (D-017).
- Windows und macOS sind auf echter Hardware ungetestet. Die Titelleiste dort ebenfalls.
- Windows-, exFAT- und Persistenz-Sticks sind nur als Image in QEMU geprüft (Windows 11 bis zum
  Desktop, Linux Mint mit Persistenz), noch nicht auf dem echten Stick und an einem echten PC.
- Ein echter Klick in der Oberfläche bis zum Schreiben auf den Stick ist nicht automatisiert
  getestet. Der Ablauf ist im Browser mit nachgebildetem Backend geprüft (`tests/ui/serve.py`),
  die Jobs über die Kommandozeile am Stick.
- Oberflächentexte fest auf Deutsch, Kommandozeile auf Englisch. Übersetzungen fehlen.
- Platzhalter-Icon, kein echtes Logo. Unter Linux fehlt dem rahmenlosen Fenster der Schatten;
  die Ziehkanten sind eigene, unsichtbare Griffe (im Testaufbau geprüft, Ziehen im echten Fenster
  noch nicht).
- ZIP-Archive als Image werden nicht unterstützt.

## Nächster Schritt

1. Windows-Stick am echten USB-Stick schreiben und an einem PC starten (braucht die Bestätigung
   im Passwortdialog)
2. BIOS-Start für ISOs mit GRUB 2: GRUB-Bootcode und core.img mitliefern
3. ext4 auch zum Formatieren und für andere Persistenz-Varianten (z. B. Fedora)
4. Grub4DOS, UEFI-Shell, Übersetzungen
