# Versionen

## 0.7.0

**Neu**
- Gerätegesundheit: Ein Knopf prüft Prozessor, Grafikkarte, Arbeitsspeicher, Laufwerke, Akku und Windows und sagt, was zu tun ist. Dauert etwa 5 Minuten
- Lüfter: eigener Reiter unter „Mein PC“ mit allen Drehzahlen. Auf dem Huawei MateBook 14 (2024) und auf Lenovo Legion und LOQ, soweit das Modell es zulässt, auch „Volle Drehzahl“ und eine eigene Kurve je Energiemodus. Die Lüfter-Kachel der Übersicht hat den Knopf ebenfalls
- Datenrettung unter „Festplatten“: findet gelöschte Dateien und solche auf formatierten oder beschädigten Laufwerken (NTFS, FAT32, exFAT, sonst nach Dateityp). Für kaputte Platten lässt sich zuerst ein Abbild anlegen. Das Laufwerk wird nur gelesen
- Sicherheit: Virensuche, Ausnahmen und Einstellungen des Windows Defender an einem Ort
- Grafiktreiber: Treiber für NVIDIA-Karten direkt vom Hersteller, auch für ältere wie die GTX 750 Ti. AMD und Intel über Windows Update
- Optimieren unter „Festplatten“: alte Festplatten defragmentieren, SSDs bekommen stattdessen TRIM

**Verbessert**
- Steam-Spiele lassen sich ohne Steam-Anmeldung entfernen
- Die Programmliste in der Übersicht springt nicht mehr ständig. Wie oft sie neu sortiert wird, ist einstellbar
- CPU-Temperatur: Ohne Sensortreiber steht dort „unbekannt“ statt eines falschen Werts vom Mainboard
- Der Hinweis, dass der Prozessor gebremst wird, erscheint jetzt auch, wenn er unter Last unter seinen Grundtakt fällt
- Der Grafikspeicher-Test läuft auch auf Karten mit 2 GB

## 0.6.0

**Mein PC**
- Neue Seite „Mein PC“: jedes Bauteil als Kachel mit eigener Seite für CPU, GPU, RAM, Strom & Akku, Festplatten, Display und Mainboard. Sensoren, Akku, Tests, Geräteinformationen und Datenträgerverwaltung stecken jetzt hier
- „Alle Werte“ zeigt jeden Messwert mit niedrigstem, höchstem und mittlerem Wert. Ein Klick zeigt den Verlauf, alles lässt sich als Datei speichern
- Arbeitsspeicher aufgeteilt in belegt, Standby und leer, auf Wunsch mit „Standby leeren“
- Display: Bildrate, HDR, Anschluss und ein Test auf Pixelfehler. Rigly meldet, wenn der Bildschirm mehr Hertz könnte
- USB-Geräte und Geräte mit Problemen auf einen Blick

**Strom & Akku**
- Energiemodi vergleichen: misst alle drei Modi nacheinander und sagt klar, was sie bringen
- Ladegrenze bei Lenovo Legion und LOQ und bei Huawei, dazu eine Erinnerung zum An- und Abstecken
- Regler für Bildschirm, Energiesparen und Deckel. Der PC kann sich nach einer Zeit ohne Nutzung selbst herunterfahren und wartet dabei auf Downloads, Videos und Kopiervorgänge
- Der Energiemodus kann beim An- und Abstecken von selbst wechseln
- Huawei MateBook: Der Leistungsmodus schaltet auch die Stufe von Huawei um

**Übersicht**
- Neue Kacheln: kleiner Taskmanager mit Beenden, Energiemodus, Schnellknöpfe, CPU und GPU zusammen, Datenträger-Tempo, Lüfter

**Sonstiges**
- Doppelte Dateien: alle auswählen, Strg + A, Umschalt + Klick und Suche. Ein Exemplar bleibt immer übrig
- Gegen flackernde Fenster: Laptops nur mit Intel-Grafik zeichnen jetzt über OpenGL. In den Einstellungen umstellbar

## 0.5.0

- Speedtest auf der Seite „Netzwerk“: Download, Upload und Ping, auch unter Last und bis zum Router. Frühere Ergebnisse bleiben gespeichert. Der Test startet nie von selbst und misst gegen die nächste Cloudflare-Messstelle
- Jagdmodus mit Standbild: Strg + Umschalt + J friert den Bildschirm ein, auch wenn Rigly minimiert ist. Danach reicht ein Klick auf das gesuchte Programm, selbst wenn sein Fenster schon wieder zu ist. Das Tastenkürzel lässt sich in den Einstellungen abschalten
- Lenovo Legion und LOQ: Die drei Leistungsmodi schalten jetzt auch die Lüfterstufe von Lenovo mit um

## 0.4.0

**Programme**
- Deinstallieren läuft jetzt Schritt für Schritt: vorbereiten, suchen, Registry, Dateien, fertig. Die Suche gibt es in drei Stufen, danach lässt sich nochmal durchsuchen
- Jagdmodus: Fadenkreuz auf ein Fenster oder Desktop-Symbol ziehen, und Rigly findet das Programm dazu
- Windows-Apps zeigen ihre Größe samt eigenen Daten. Entfernen klappt auch, wenn der Store die App inzwischen aktualisiert hat
- Installierte Treiber sind nach Gruppen sortiert und lassen sich neu installieren, ersetzen und zurückholen. Speicher- und Systemtreiber sind gesperrt
- Autostart zeigt, wie stark jedes Programm das Hochfahren bremst

**Speicher und Laufwerke**
- Neue Speicherverwaltung mit Laufwerken, Kategorien und großen Ordnern als Flächen
- Neue Datenträgerverwaltung: überprüfen, einteilen, formatieren (FAT32 auch über 32 GB), leeren, Low-Level-Format (sicher löschen). Das Laufwerk mit Windows ist gesperrt

**Leistung**
- Taskmanager mit neuem Reiter „Leistung“: Wer nutzt Prozessor, Grafikkarte, Arbeitsspeicher, Datenträger und Strom?
- Drei Modi: Energie sparen, Ausbalanciert, Volle Leistung
- Tests & Benchmarks: die ganze Hardware auf einen Blick, mit Tempo-Tests, „Alles testen“ und früheren Ergebnissen

**Allgemein**
- Fehlermeldungen lassen sich mit einem Klick kopieren
- Menü neu geordnet, Geräteinformationen mit Bildern

## 0.3.0

- Neues Icon
- Taskmanager zeigt, wie viel Watt jedes Programm etwa braucht
- Steckst du im Akkubetrieb ein Handy an, zeigt Rigly, wie viel es zieht
- Akkufresser: Welche Programme halten die NVIDIA-Karte wach, wer verhindert den Standby? Programme lassen sich auf die sparsame Grafik umstellen
- Rigly weckt die NVIDIA-Karte im Akkubetrieb nicht mehr selbst auf
- Mehrere Programme auf einmal deinstallieren, mit einem Wiederherstellungspunkt und gemeinsamer Restesuche
- Der Wiederherstellungspunkt lässt sich beim Anlegen überspringen, ohne die Deinstallation abzubrechen
- Dauerlast auch für die Grafikkarte, einzeln oder zusammen mit dem Prozessor, mit eigener Temperaturgrenze
- Test für den Grafikspeicher
- Einzelne Programme bei der Update-Suche ausblenden
- Auf Wunsch startet Rigly ohne die Nachfrage von Windows (Einstellungen, „Starten“)

## 0.2.0

- Akku & Energie zeigt, mit wie viel Watt der Akku lädt, wie viel der Laptop braucht und wie viel vom Netzteil hereinkommt. Für den Verbrauch am Netzteil lernt Rigly im Akkubetrieb mit
- Übersicht zum Selbermachen: Kacheln verschieben, ein- und ausblenden, Breite wählen. Neu sind Akku & Strom, Netzwerk, größte Verbraucher, Temperaturen und Updates
- Echte Programmsymbole im Taskmanager und beim Deinstallieren
- Fehlende Programmgrößen werden nachgemessen
- Alle Seiten laden nach dem Start im Hintergrund und zeigen sofort den Stand vom letzten Mal
- Jede Grafikkarte hat ihre eigene Anzeige, Temperaturen kommen auch im Akkubetrieb
- Speichergrößen stimmen jetzt mit dem Explorer überein

## 0.1.1

- Rigly sucht beim Start nach Updates, lädt sie im Hintergrund, prüft sie und installiert sie auf Klick
- Behoben: Rigly startete unter Windows nicht
- Neue Versionen werden vor dem Veröffentlichen auf einem echten Windows installiert, gestartet und getestet

## 0.1.0

- Erste Version
