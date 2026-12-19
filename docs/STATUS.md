# Status

Stand: 2026-12-19

## Wo das Projekt steht

Erstes Release: `2026.12.19` (CalVer, D-028), gebaut vom Workflow `release.yml` für Linux, Windows
und macOS.

Phase 1 ist abgeschlossen, Phase 2 (ISO-Modus) läuft, aus Phase 3 sind NTFS, UEFI:NTFS und
Windows-Installationssticks da, aus Phase 4 Blockprüfung, Sichern, FreeDOS und Secure-Boot-Prüfung
(siehe `PLAN.md`).

Vorhanden und am echten USB-Stick (Linux) getestet:

- **DD-Modus** aus Roh-Images und gz, xz, bz2, zstd, ZIP (eine Datei im Archiv), VHD und VHDX
  (fest und dynamisch, ohne differenzierende Platten), mit Verifizierung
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
- **Grub4DOS-Sticks** (`urbformat format --grub4dos`, FAT32 oder NTFS, D-027), in QEMU per BIOS bis
  zur Grub4DOS-Eingabe geprüft; im ISO-Modus für ISOs mit `/grldr`
- **UEFI-Shell-Sticks** (`urbformat format --uefi-shell`): Shell 2.2 für x64, ARM64 und IA32 (D-024),
  in QEMU mit OVMF bis zur Eingabeaufforderung geprüft, mit GPT und MBR
- **Secure-Boot-Prüfung**: alle .efi-Dateien eines ISOs gegen DBX und SBAT, Windows-Bootmanager
  zusätzlich nach ihrer Sicherheitsversion (SVN), Warnung in `urbformat inspect` und in der
  Oberfläche (D-017)
- **Formatieren** ohne Bootfähigkeit (eine Partition mit FAT32, NTFS, exFAT, ext2, ext3 oder ext4)
- **Blockprüfung**: Kapazitätsprobe gegen gefälschte Sticks, danach 1 bis 4 Durchgänge mit Testmuster
- **Sichern** eines Laufwerks als Roh-Image, festes VHD oder dynamisches VHDX ohne leere Blöcke
  (D-025; `urbformat backup`, Format nach Endung; in der Oberfläche über den Knopf neben der
  Laufwerksauswahl). VHDX gegen `qemu-img check` und am echten Stick geprüft
- **Prüfsummen** MD5, SHA-1, SHA-256, SHA-512
- **Ohne Root unter Linux**: Aushängen und Öffnen über udisks2, polkit fragt nach dem Passwort
- **Kommandozeile** `list`, `inspect`, `hash`, `write`, `format`, `check`, `backup`
- **Oberfläche** (Tauri 2, urbDesign, Aufbau nach Rufus), auf Deutsch und Englisch nach
  Systemsprache (D-026): Laufwerksliste, Startart Image, FreeDOS, UEFI-Shell, Grub4DOS oder
  „Nicht bootfähig“, ISO- oder DD-Modus, Zielsystem BIOS oder UEFI, Partitionsschema,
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

- BIOS-Start im ISO-Modus für ISOs mit ISOLINUX 6 und für ISOs mit upstream-GRUB 2.12, 2.14 oder
  2.16 (D-023). ISOs mit älterem ISOLINUX oder einem GRUB-Build ihrer Distribution (etwa Ubuntu)
  starten im ISO-Modus nur per UEFI, im DD-Modus aber auch per BIOS. Mit einem echten GRUB-ISO
  passender Version ist der ganze Ablauf noch nicht getestet; geprüft ist, dass `core.img` per BIOS
  startet, die Partition liest und `normal.mod` unter `/boot/grub/i386-pc` sucht.
- exFAT startet im ISO-Modus per BIOS nur über GRUB, sonst nur per UEFI (kein eigener Bootcode).
- NTFS und FAT32 nur auf Laufwerken mit 512-Byte-Sektoren.
- Windows To Go fehlt (offene Frage O-4).
- Sichern als ISO (wie Rufus bei optischen Laufwerken) fehlt. ISO-Modus mit Grub4DOS ist mit einem
  selbst gebauten ISO (grldr und menu.lst) in QEMU bis zum Menü geprüft, nicht mit einem echten
  Grub4DOS-ISO einer Distribution.
- Secure-Boot-Prüfung ohne Widerruf von Zertifikaten (PCA 2011), wie Rufus außerhalb des
  Expertenmodus (D-017).
- Windows und macOS sind auf echter Hardware ungetestet. Die Titelleiste dort ebenfalls.
- Windows-, exFAT- und Persistenz-Sticks sind nur als Image in QEMU geprüft (Windows 11 bis zum
  Desktop, Linux Mint mit Persistenz), noch nicht auf dem echten Stick und an einem echten PC.
- Ein echter Klick in der Oberfläche bis zum Schreiben auf den Stick ist nicht automatisiert
  getestet. Der Ablauf ist im Browser mit nachgebildetem Backend geprüft (`tests/ui/serve.py`),
  die Jobs über die Kommandozeile am Stick.
- Oberfläche auf Deutsch und Englisch, weitere Sprachen fehlen. Die Kommandozeile ist englisch.
  Meldungen des Kerns erscheinen in der deutschen Oberfläche nur teilweise übersetzt.
- Platzhalter-Icon, kein echtes Logo. Unter Linux fehlt dem rahmenlosen Fenster der Schatten;
  die Ziehkanten sind eigene, unsichtbare Griffe (im Testaufbau geprüft, Ziehen im echten Fenster
  noch nicht).

## Nächster Schritt

1. Echte Sticks: Der Intenso-Teststick (64 GB) ist defekt, siehe unten. Mit einem anderen Stick
   Windows-, exFAT- und Persistenz-Stick schreiben und an einem PC starten.
2. BIOS-Start mit GRUB an einem ISO mit upstream-GRUB testen
3. Andere Persistenz-Varianten (z. B. Fedora), weitere Sprachen

## Test am echten Stick (2026-12-19)

Windows 11 (12.2026) im ISO-Modus auf den Intenso Jet Line 64 GB geschrieben: Schreiben in 10 min
ohne Fehler, die Prüfung danach schlug in `sources/install.wim` fehl. Gegenprobe mit dem
Kernel-Treiber (ntfs3) und `cmp`: An zwei Stellen (physisch um 6,1 GiB und 7,5 GiB) ist jeder zweite
16-KiB-Block betroffen, mit einzelnen gekippten Bits, deren Zahl sich bei jedem Lesen ändert. Der
Stick ist defekt, urbformats Prüfung hat das richtig erkannt. Die Blockprüfung über die ersten
8,6 GB fand danach keine Fehler, vermutlich legte der Controller die Testdaten auf andere
Flash-Blöcke.
