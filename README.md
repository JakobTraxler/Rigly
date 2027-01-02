<img src="assets/logo.png" width="96" alt="">

# Rigly

Wartungswerkzeug für Windows 10/11 (64 Bit): Taskmanager mit Temperaturen, Deinstaller mit Restesuche, Updates und Treiber, Autostart, Speicher- und Datenträgerverwaltung, doppelte Dateien, Registry, Reparatur, Absturz-Analyse und Tests.

**[Rigly-Setup.exe herunterladen](https://github.com/JakobTraxler/Rigly/releases/latest)**

Windows warnt beim ersten Start, weil das Programm nicht signiert ist: „Weitere Informationen“, dann „Trotzdem ausführen“. Neue Versionen holt sich Rigly danach selbst.

Benutzung auf eigene Gefahr. Registry-Einträge werden vor dem Löschen gesichert, Dateien kommen in den Papierkorb. Nur Zwischenspeicher werden endgültig gelöscht. In der Datenträgerverwaltung gibt es keinen Papierkorb: Formatieren, Leeren und sicher Löschen sind endgültig.

## Neue Version veröffentlichen

`version` in `Cargo.toml` erhöhen, Abschnitt in `CHANGELOG.md` ergänzen, auf `main` pushen. GitHub baut, installiert und startet Rigly auf einem echten Windows und veröffentlicht die Version nur, wenn alles klappt.

## Bauen

Unter Windows genügt `cargo build --release`.
`./bauen.sh` baut unter Linux `dist/Rigly.exe`, den Sensor-Helfer und `Rigly-Setup.exe`.
Nötig sind Rust mit dem Ziel `x86_64-pc-windows-gnu`, mingw-w64, mono-mcs und nsis.
Tests: `cargo test --target x86_64-pc-windows-gnu` (unter Windows oder mit Wine).

## Aufbau

| Datei | Inhalt |
|---|---|
| `src/util.rs` | Löschschutz, Papierkorb, Hintergrundaufgaben, Konsole, PowerShell |
| `src/reg.rs` | Registry: erst sichern, dann löschen |
| `src/live.rs`, `src/hw.rs` | laufende Messwerte, Prozesse, SSD, Akku, NVIDIA |
| `src/programme.rs`, `src/assistent.rs` | Deinstallieren Schritt für Schritt, Reste, Windows-Apps |
| `src/jagd.rs` | Jagdmodus |
| `src/frost.rs` | Standbild für den Jagdmodus und Tastenkürzel |
| `src/speed.rs` | Speedtest |
| `src/platten.rs` | Datenträgerverwaltung mit Schutzregeln |
| `src/modus.rs` | Leistungsmodi |
| `src/updates.rs`, `src/treiber.rs` | winget, Treiber, Autostart |
| `src/aufraeumen.rs` | Speicher, doppelte Dateien, Registry-Bereinigung |
| `src/pc.rs` | „Mein PC“ mit allen Bauteil-Seiten |
| `src/mess.rs` | alle Messwerte mit Höchst- und Tiefstwert, Arbeitsspeicher, Bildschirme |
| `src/laptop.rs` | Huawei-Modi, Ladegrenze, Windows-Energieregler |
| `src/vergleich.rs` | Energiemodi vergleichen |
| `src/luefter.rs` | Lüfter: Drehzahlen, volle Drehzahl, Kurven für Huawei und Lenovo |
| `src/gesund.rs` | Gerätegesundheit |
| `src/rettung_fs.rs`, `src/rettung.rs` | Datenrettung: Dateisysteme lesen, Abbild, Oberfläche |
| `src/optimieren.rs` | Defragmentieren und TRIM |
| `src/sicherheit.rs` | Windows Defender |
| `src/grafiktreiber.rs` | Grafiktreiber vom Hersteller |
| `src/wache.rs` | Lade-Erinnerung, Moduswechsel und Herunterfahren im Hintergrund |
| `src/windows_seite.rs` | Reparatur, Abstürze, Entrümpeln, Akku & Energie |
| `src/tests_hw.rs` | Tests & Benchmarks |
| `src/gpu.rs` | Dauerlast und Speichertest auf der Grafikkarte (wgpu) |
| `src/strom.rs` | Watt je Programm, Akkufresser, USB-Messung |
| `src/start.rs` | Start ohne Nachfrage |
| `sensor/` | Helfer für CPU-, RAM- und Lüftersensoren, regelt die Huawei-Lüfter samt Wächter |

## Daten

Einstellungen, Protokoll und Registry-Sicherungen liegen in `%LOCALAPPDATA%\Rigly` und bleiben beim Deinstallieren erhalten.

## Fremdteile

`sensor/lib` enthält LibreHardwareMonitorLib 0.9.6 (MPL 2.0, Text in `sensor/lib/LICENSE`) samt HidSharp, RAMSPDToolkit, DiskInfoToolkit, BlackSharp.Core und Bibliotheken von Microsoft. Quelle: PyPI-Paket HardwareMonitor 1.2.1. `assets/nvidia.json` stammt aus [nvidia-data](https://github.com/ZenitH-AT/nvidia-data) (gemeinfrei).
