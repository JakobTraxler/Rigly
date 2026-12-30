//! Installierte Treiber nach Gruppen, mit Neuinstallieren, Ersetzen und Zurückholen. Vor jedem Eingriff wird der alte Treiber gesichert.
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use egui_extras::Column;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Geraet { pub id: String, pub name: Option<String>, pub klasse: Option<String>, pub firma: Option<String>, pub version: Option<String>, pub datum: Option<String>, pub inf: Option<String>, pub code: u32 }
impl Geraet {
    pub fn name(&self) -> &str { self.name.as_deref().filter(|n| !n.is_empty()).unwrap_or(&self.id) }
    /// Treiber, die mit Windows kommen
    pub fn standard(&self) -> bool { self.code == 0 && self.firma.as_deref().is_none_or(|f| f.is_empty() || f.starts_with("Microsoft")) }
    fn oem(&self) -> Option<&str> { self.inf.as_deref().filter(|i| oem_ok(i)) }
}
/// Nur nachträglich installierte Treiberpakete (oem12.inf) lassen sich sichern und entfernen
fn oem_ok(i: &str) -> bool { let l = i.to_lowercase(); l.strip_prefix("oem").and_then(|x| x.strip_suffix(".inf")).is_some_and(|z| !z.is_empty() && z.bytes().all(|c| c.is_ascii_digit())) }
pub fn geraete_laden() -> Erg<Vec<Geraet>> {
    let mut v: Vec<Geraet> = ps_json("$t=@{};Get-CimInstance Win32_PnPSignedDriver|%{if($_.DeviceID){$t[$_.DeviceID]=$_}};\
        @(Get-CimInstance Win32_PnPEntity|?{$_.ConfigManagerErrorCode -ne 45}|%{$d=$t[$_.DeviceID];[pscustomobject]@{id=$_.DeviceID;name=$_.Name;klasse=$_.PNPClass;firma=$(if($d){$d.DriverProviderName}else{$_.Manufacturer});version=$d.DriverVersion;inf=$d.InfName;datum=$(if($d.DriverDate){$d.DriverDate.ToString('yyyy-MM-dd')});code=[int]$_.ConfigManagerErrorCode}})|ConvertTo-Json -Compress")?;
    v.sort_by(|a, b| b.code.cmp(&a.code).then_with(|| a.name().to_lowercase().cmp(&b.name().to_lowercase())));
    Ok(v)
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Gr { Probleme, Grafik, Audio, Netz, Bluetooth, Usb, Eingabe, Kamera, Speicher, System, Sonstiges }
pub const GRUPPEN: &[(Gr, Sym, &str, &str)] = &[
    (Gr::Probleme, Sym::Warnung, "Braucht Aufmerksamkeit", "Hier meldet Windows ein Problem"),
    (Gr::Grafik, Sym::Chip, "Grafik", "Bildausgabe, Spiele, CAD"),
    (Gr::Audio, Sym::Ton, "Audio", "Lautsprecher, Mikrofon, Kopfhörer"),
    (Gr::Netz, Sym::Funk, "Netzwerk & WLAN", "Internet über Funk oder Kabel"),
    (Gr::Bluetooth, Sym::Bluetooth, "Bluetooth", "Kopfhörer, Maus und Handy ohne Kabel"),
    (Gr::Usb, Sym::Usb, "USB", "Anschlüsse und angesteckte Geräte"),
    (Gr::Eingabe, Sym::Tastatur, "Eingabe", "Tastatur, Maus, Touchpad"),
    (Gr::Kamera, Sym::Foto, "Kamera & Drucker", "Webcam, Scanner, Drucker"),
    (Gr::Speicher, Sym::Schloss, "Speicher", "SSD und Controller. Nur ansehen, damit Windows sicher startet"),
    (Gr::System, Sym::Schloss, "System & Chipsatz", "Prozessor, Mainboard, Energie. Nur ansehen, damit Windows sicher startet"),
    (Gr::Sonstiges, Sym::Punkte, "Sonstiges", "Alles, was in keine Gruppe passt"),
];
pub fn gruppe(klasse: &str) -> Gr {
    match klasse.to_uppercase().as_str() {
        "DISPLAY" | "MONITOR" => Gr::Grafik,
        "MEDIA" | "AUDIOENDPOINT" | "AUDIOPROCESSINGOBJECT" => Gr::Audio,
        "NET" | "NETTRANS" | "NETSERVICE" | "NETCLIENT" => Gr::Netz,
        "BLUETOOTH" => Gr::Bluetooth,
        "USB" | "USBDEVICE" | "WPD" | "UCM" | "PORTS" => Gr::Usb,
        "KEYBOARD" | "MOUSE" | "HIDCLASS" => Gr::Eingabe,
        "CAMERA" | "IMAGE" | "PRINTER" | "PRINTQUEUE" => Gr::Kamera,
        "DISKDRIVE" | "HDC" | "SCSIADAPTER" | "VOLUME" | "VOLUMESNAPSHOT" | "CDROM" | "SDHOST" | "MTD" => Gr::Speicher,
        "SYSTEM" | "PROCESSOR" | "COMPUTER" | "FIRMWARE" | "SECURITYDEVICES" | "BATTERY" | "SOFTWARECOMPONENT" | "SOFTWAREDEVICE" | "EXTENSION" | "COMPUTEACCELERATOR" => Gr::System,
        _ => Gr::Sonstiges,
    }
}
/// Kurze Notiz zum Gerät; leer, wenn Rigly es nicht kennt
pub fn notiz(n: &str, g: Gr) -> &'static str {
    let n = n.to_lowercase();
    let h = |v: &[&str]| v.iter().any(|x| n.contains(x));
    match g {
        Gr::Grafik if h(&["geforce", "rtx", "radeon rx", "quadro"]) => "Starke Karte für Spiele, CAD und Bildbearbeitung",
        Gr::Grafik if h(&["uhd", "iris", "arc", "radeon", "graphics"]) => "Sparsame Grafik für den Alltag",
        Gr::Grafik if h(&["monitor", "display"]) => "Bildschirm",
        Gr::Audio if h(&["nvidia", "display audio", "hd audio driver"]) => "Ton über HDMI oder DisplayPort",
        Gr::Audio if h(&["realtek", "conexant", "cirrus", "senary"]) => "Eingebaute Lautsprecher und Klinkenbuchse",
        Gr::Audio if h(&["smart sound", "sst"]) => "Verarbeitet Mikrofon und Sprache",
        Gr::Netz if h(&["wi-fi", "wifi", "wireless", "wlan", "802.11"]) => "Dein WLAN",
        Gr::Netz if h(&["ethernet", "gbe", "gigabit", "2.5g", "realtek pcie"]) => "Netzwerkkabel",
        Gr::Netz if h(&["tailscale", "wireguard", "vpn", "tap-"]) => "Virtuelle Karte eines VPN-Programms",
        Gr::Netz if h(&["virtual", "hyper-v", "vmware", "virtualbox"]) => "Virtuelle Karte für virtuelle Maschinen",
        Gr::Bluetooth => "Verbindet Kopfhörer, Maus und Handy",
        Gr::Eingabe if h(&["touchpad", "precision"]) => "Touchpad",
        Gr::Eingabe if h(&["tastatur", "keyboard"]) => "Tastatur",
        Gr::Eingabe if h(&["maus", "mouse"]) => "Maus",
        Gr::Kamera if h(&["cam"]) => "Webcam",
        Gr::Usb if h(&["ch340", "cp210", "ftdi", "serial", "seriell"]) => "Serieller Anschluss, zum Beispiel für Arduino und CNC-Steuerungen",
        Gr::Usb if h(&["hub"]) => "Verteilt USB-Anschlüsse",
        Gr::Usb if h(&["host", "controller"]) => "Steuert die USB-Buchsen",
        _ => "",
    }
}
pub fn gesperrt(g: Gr) -> bool { matches!(g, Gr::Speicher | Gr::System) }
/// Zur Gruppe eines Geräts aus der Treiber-Updateliste (dort fehlt die Geräteklasse)
pub fn gruppe_von_titel(t: &str) -> Gr {
    let l = t.to_lowercase();
    for (w, g) in [("bluetooth", Gr::Bluetooth), ("display", Gr::Grafik), ("graphics", Gr::Grafik), ("audio", Gr::Audio), ("media", Gr::Audio), (" net ", Gr::Netz), ("wi-fi", Gr::Netz), ("wireless", Gr::Netz), ("ethernet", Gr::Netz), ("usb", Gr::Usb), ("camera", Gr::Kamera), ("printer", Gr::Kamera), ("hidclass", Gr::Eingabe), ("mouse", Gr::Eingabe), ("keyboard", Gr::Eingabe), ("touchpad", Gr::Eingabe), ("storage", Gr::Speicher), ("scsi", Gr::Speicher), ("hdc", Gr::Speicher), ("firmware", Gr::System), ("system", Gr::System), ("softwarecomponent", Gr::System), ("extension", Gr::System)] { if l.contains(w) { return g; } }
    Gr::Sonstiges
}

// ------------------------------------------------------------------ Eingriffe
fn ordner(g: &Geraet) -> PathBuf {
    let n: String = g.name().chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).take(50).collect();
    daten().join("Treiber-Sicherungen").join(format!("{} {:08x}", n.trim(), g.id.bytes().fold(5381u32, |a, b| a.wrapping_mul(33) ^ b.to_ascii_lowercase() as u32)))
}
/// Gesicherte ältere Treiber dieses Geräts, neueste zuerst: (Ordner, Beschriftung)
pub fn sicherungen_von(g: &Geraet) -> Vec<(PathBuf, String)> {
    let mut v: Vec<(PathBuf, String)> = std::fs::read_dir(ordner(g)).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| std::fs::read_dir(p).into_iter().flatten().flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("inf"))))
        .map(|p| { let n = p.file_name().unwrap_or_default().to_string_lossy().to_string(); (p, n) }).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}
/// Gemeinsamer Anfang: Gerät noch da? Dann alten Treiber sichern. Danach stehen $id, $alt (Ordner) und $gut bereit.
fn anfang(g: &Geraet, ziel: &Path) -> String {
    let sichern = match g.oem() {
        Some(i) => format!("[void](New-Item -ItemType Directory -Force $alt);$o=pnputil.exe /export-driver {i} $alt;if(@(Get-ChildItem $alt -Filter *.inf).Count -eq 0){{$o;throw 'Der alte Treiber ließ sich nicht sichern. Es wurde nichts verändert.'}};'Alter Treiber ist gesichert.';"),
        None => "'Dieser Treiber kommt mit Windows und muss nicht gesichert werden.';".into(),
    };
    format!("function Code{{$d=Get-CimInstance Win32_PnPEntity -Filter \"DeviceID='$($id.Replace('\\','\\\\').Replace(\"'\",\"\\'\"))'\";if($d){{[int]$d.ConfigManagerErrorCode}}else{{-1}}}};\
        function Warte{{for($k=0;$k -lt 40;$k++){{$c=Code;if($c -eq 0){{return 0}};if($c -eq 14){{return 14}};Start-Sleep -Milliseconds 500}};return (Code)}};\
        $id={};$alt={};$vor=Code;if($vor -eq -1){{throw 'Das Gerät ist nicht mehr da.'}};{sichern}", ps_text(&g.id), ps_text(&ziel.display().to_string()))
}
/// Gemeinsames Ende: läuft das Gerät? Wenn nicht und es vorher lief, kommt der alte Treiber zurück.
fn ende(g: &Geraet) -> String {
    let zurueck = if g.oem().is_some() { "if($vor -eq 0){'Das Gerät läuft damit nicht. Der alte Treiber wird zurückgeholt …';pnputil.exe /add-driver \"$alt\\*.inf\" /subdirs /install;pnputil.exe /scan-devices;if((Warte) -eq 0){throw 'Der neue Treiber lief nicht. Der alte ist wieder aktiv.'}};" } else { "" };
    format!("$c=Warte;if($c -eq 14){{'Fertig, sobald du Windows neu startest.'}}elseif($c -ne 0){{{zurueck}throw \"Das Gerät meldet Code $c. Ein Neustart von Windows hilft oft.\"}}else{{'Das Gerät läuft.'}}")
}
fn neu_skript(g: &Geraet, ziel: &Path) -> String {
    format!("{}'Gerät wird entfernt …';pnputil.exe /remove-device $id;Start-Sleep 1;'Windows sucht das Gerät neu …';pnputil.exe /scan-devices;{}", anfang(g, ziel), ende(g))
}
fn ersetzen_skript(g: &Geraet, ziel: &Path, von: &Path, alt_weg: bool) -> String {
    let weg = match (alt_weg, g.oem()) { (true, Some(i)) => format!("'Alter Treiber wird entfernt …';pnputil.exe /delete-driver {i} /uninstall /force;"), _ => String::new() };
    format!("{}$q={};if(@(Get-ChildItem $q -Recurse -Filter *.inf).Count -eq 0){{throw 'In diesem Ordner liegt kein Treiber (keine INF-Datei).'}};{weg}'Neuer Treiber wird installiert …';pnputil.exe /add-driver \"$q\\*.inf\" /subdirs /install;pnputil.exe /scan-devices;{}", anfang(g, ziel), ps_text(&von.display().to_string()), ende(g))
}
fn schritte(t: &str, s: String) -> Vec<Schritt> { vec![ps_schritt("Wiederherstellungspunkt", &crate::windows_seite::punkt_skript("Rigly: vor Treiberwechsel")), ps_schritt(t, &s)] }

// ------------------------------------------------------------------ Seite
#[derive(Default)]
pub struct Ansicht { suche: String, alle: bool, pub auf: HashSet<Gr>, ersetzen: Option<(Geraet, Option<PathBuf>, bool)>, pub lief: bool, pub zu_updates: bool }
impl Ansicht {
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam, v: &[Geraet]) {
        ui.horizontal(|ui| { suchfeld(ui, &mut self.suche, "Gerät oder Treiber suchen"); ui.checkbox(&mut self.alle, "Standardtreiber von Windows zeigen"); });
        let q = self.suche.to_lowercase();
        let v: Vec<&Geraet> = v.iter().filter(|x| (self.alle || !q.is_empty() || !x.standard()) && (q.is_empty() || x.name().to_lowercase().contains(&q) || x.firma.as_deref().unwrap_or("").to_lowercase().contains(&q))).collect();
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| for (gr_, s, t, u) in GRUPPEN {
            let m: Vec<&Geraet> = v.iter().copied().filter(|x| if *gr_ == Gr::Probleme { x.code != 0 } else { x.code == 0 && gruppe(x.klasse.as_deref().unwrap_or("")) == *gr_ }).collect();
            if m.is_empty() { continue; }
            // Probleme sind von selbst offen
            let auf = !q.is_empty() || self.auf.contains(gr_) != (*gr_ == Gr::Probleme);
            if gruppenkopf(ui, *s, t, u, &format!("{} {}", m.len(), if m.len() == 1 { "Gerät" } else { "Geräte" }), auf, *gr_ == Gr::Probleme) { if !self.auf.remove(gr_) { self.auf.insert(*gr_); } }
            if auf { self.tabelle(ui, g, *gr_, &m); }
        });
        self.dialog(ui, g);
    }
    fn tabelle(&mut self, ui: &mut Ui, g: &mut Gemeinsam, gr_: Gr, m: &[&Geraet]) {
        let frei = !g.kon.laeuft();
        ui.push_id(gr_, |ui| {
            egui_extras::TableBuilder::new(ui).striped(true).vscroll(false).cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::remainder().at_least(220.0).clip(true)).column(Column::exact(130.0).clip(true)).column(Column::exact(110.0)).column(Column::exact(320.0))
                .header(26.0, |mut h| for t in ["Gerät", "Version", "Zustand", "Aktion"] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
                .body(|b| b.rows(44.0, m.len(), |mut r| {
                    let x = m[r.index()];
                    let art = gruppe(x.klasse.as_deref().unwrap_or(""));
                    let zwei = |ui: &mut Ui, a: &str, b: &str| { ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 1.0; ui.add_space(3.0); ui.add(Label::new(a).truncate()).on_hover_text(&x.id); let c = schwach(ui); ui.add(Label::new(RichText::new(b).size(12.5).color(c)).truncate()); }); };
                    r.col(|ui| { let n = notiz(x.name(), art); zwei(ui, x.name(), if n.is_empty() { x.firma.as_deref().unwrap_or("") } else { n }); });
                    r.col(|ui| zwei(ui, x.version.as_deref().unwrap_or("–"), x.datum.as_deref().unwrap_or("")));
                    r.col(|ui| match x.code { 0 => marke(ui, "in Ordnung", GUT), 22 => marke(ui, "deaktiviert", MITTEL), 28 => marke(ui, "Treiber fehlt", SCHLECHT), 14 => marke(ui, "Neustart nötig", MITTEL), c => marke(ui, &format!("Fehlercode {c}"), SCHLECHT) });
                    r.col(|ui| {
                        if gesperrt(art) { leise(ui, "gesperrt").on_hover_text("Ohne diesen Treiber startet Windows vielleicht nicht mehr."); return; }
                        if ui.add_enabled(frei, Button::new("Neu installieren")).clicked() { self.neu(g, x, art); }
                        if ui.add_enabled(frei, Button::new("Ersetzen …")).clicked() { self.ersetzen = Some((x.clone(), None, false)); }
                        let s = sicherungen_von(x);
                        if !s.is_empty() { ui.add_enabled_ui(frei, |ui| ui.menu_button("Vorheriger", |ui| { ui.set_min_width(220.0); leise(ui, "Gesichert am"); for (p, n) in s { if ui.button(n).clicked() { ui.close(); self.zurueck(g, x, art, p); } } })); }
                    });
                }));
        });
    }
    fn warnung(x: &Geraet, art: Gr) -> String {
        let mut t = String::from("Vorher legt Rigly einen Wiederherstellungspunkt an und sichert den alten Treiber.");
        match art { Gr::Eingabe => t += "\n\nAchtung: Tastatur, Maus oder Touchpad können dabei kurz ausfallen. Steck zur Sicherheit eine zweite Maus an.", Gr::Netz => t += "\n\nAchtung: Das Netzwerk fällt dabei kurz aus.", Gr::Grafik => t += "\n\nDer Bildschirm kann kurz schwarz werden. Speichere vorher offene Arbeiten.", Gr::Audio => t += "\n\nDer Ton fällt dabei kurz aus.", _ => {} }
        if x.name().to_lowercase().contains("nvidia") { t += "\n\nFür NVIDIA-Karten ist die NVIDIA App der bessere Weg. Dort gibt es bei „Benutzerdefinierte Installation“ auch die Neuinstallation."; }
        t
    }
    fn ziel(x: &Geraet) -> PathBuf { ordner(x).join(format!("{} Version {}", jetzt(), x.version.as_deref().unwrap_or("unbekannt"))) }
    fn neu(&mut self, g: &mut Gemeinsam, x: &Geraet, art: Gr) {
        let y = x.clone();
        self.lief = true;
        g.frag(&format!("{} neu installieren?", x.name()), format!("Windows entfernt das Gerät und richtet es mit demselben Treiber neu ein.\n\n{}", Self::warnung(x, art)), "Neu installieren", false, move |g| { let s = neu_skript(&y, &Self::ziel(&y)); g.befehl(&format!("{} neu installieren", y.name()), schritte("Treiber neu installieren", s)); });
    }
    fn zurueck(&mut self, g: &mut Gemeinsam, x: &Geraet, art: Gr, p: PathBuf) {
        let y = x.clone();
        self.lief = true;
        g.frag(&format!("Alten Treiber für {} zurückholen?", x.name()), Self::warnung(x, art), "Zurückholen", false, move |g| { let s = ersetzen_skript(&y, &Self::ziel(&y), &p, true); g.befehl(&format!("{}: alter Treiber", y.name()), schritte("Alten Treiber zurückholen", s)); });
    }
    fn dialog(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        let Some((x, mut von, mut weg)) = self.ersetzen.take() else { return };
        let art = gruppe(x.klasse.as_deref().unwrap_or(""));
        let (mut zu, mut los) = (false, false);
        fenster("ersetzen").frame(rahmen(ui.ctx())).show(ui.ctx(), |ui| {
            ui.set_width(520.0);
            ui.label(fett(format!("Treiber für {} ersetzen", x.name()), 18.0));
            ui.add_space(4.0);
            ui.label(fett("Über Windows Update", 14.5));
            leise(ui, "Rigly sucht dort nach einem neueren Treiber. Das ist der sichere Weg.");
            if ui.button("Bei Windows Update suchen").clicked() { self.zu_updates = true; zu = true; }
            ui.separator();
            ui.label(fett("Aus einem Ordner", 14.5));
            leise(ui, "Den Treiber lädst du vorher selbst vom Hersteller und entpackst ihn. Im Ordner muss eine INF-Datei liegen.");
            ui.horizontal(|ui| { if ui.button("Ordner wählen …").clicked() { if let Some(p) = rfd::FileDialog::new().pick_folder() { von = Some(p); } } if let Some(p) = &von { ui.add(Label::new(p.display().to_string()).truncate()); } });
            ui.add_enabled(x.oem().is_some(), Checkbox::new(&mut weg, "Alten Treiber vorher ganz entfernen")).on_hover_text("Nötig, wenn der neue Treiber eine ältere Version ist. Windows nimmt sonst den neueren.");
            ui.add_space(4.0);
            leise(ui, Self::warnung(&x, art));
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| { if haupt_an(ui, von.is_some(), "Ersetzen").clicked() { los = true; } if ui.button("Abbrechen").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) { zu = true; } });
        });
        if los { let s = ersetzen_skript(&x, &Self::ziel(&x), von.as_ref().unwrap(), weg); self.lief = true; g.befehl(&format!("{}: Treiber ersetzen", x.name()), schritte("Treiber ersetzen", s)); }
        else if !zu { self.ersetzen = Some((x, von, weg)); }
    }
}
/// Auf- und zuklappbare Zeile einer Gruppe; true bei Klick
pub fn gruppenkopf(ui: &mut Ui, s: Sym, t: &str, u: &str, zahl: &str, auf: bool, rot_: bool) -> bool {
    let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let st = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().rect(r, 9.0, if a.hovered() { ui.visuals().widgets.inactive.weak_bg_fill } else { kartenfarbe(ui) }, st, StrokeKind::Inside);
    let c = if rot_ { SCHLECHT } else { akzent(ui) };
    let text = ui.visuals().override_text_color.unwrap();
    symbol(ui.painter(), Rect::from_center_size(r.left_center() + vec2(24.0, 0.0), Vec2::splat(20.0)), s, c);
    let k = ui.painter().text(r.left_center() + vec2(46.0, 0.0), Align2::LEFT_CENTER, t, FontId::new(14.5, FontFamily::Name("fett".into())), text);
    ui.painter().text(pos2(k.right() + 12.0, r.center().y), Align2::LEFT_CENTER, u, FontId::proportional(13.0), schwach(ui));
    ui.painter().text(r.right_center() - vec2(36.0, 0.0), Align2::RIGHT_CENTER, zahl, FontId::proportional(13.0), schwach(ui));
    let m = r.right_center() - vec2(20.0, 0.0);
    let p = if auf { vec![m + vec2(-4.0, -2.0), m + vec2(0.0, 2.5), m + vec2(4.0, -2.0)] } else { vec![m + vec2(-2.0, -4.0), m + vec2(2.5, 0.0), m + vec2(-2.0, 4.0)] };
    ui.painter().line(p, Stroke::new(1.8, schwach(ui)));
    a.widget_info(|| WidgetInfo::labeled(Role::Button, true, t));
    a.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
#[cfg(test)]
pub fn skripte() {
    let g = Geraet { id: r"USB\VID_1&PID_2\O'x".into(), name: Some("Foo's".into()), inf: Some("oem12.inf".into()), ..Default::default() };
    for s in [neu_skript(&g, Path::new(r"C:\a b")), neu_skript(&Geraet { inf: None, ..g.clone() }, Path::new(r"C:\a")), ersetzen_skript(&g, Path::new(r"C:\a"), Path::new(r"D:\t"), true)] { ps_schritt("t", &s); }
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let v = match geraete_laden() { Ok(v) => v, Err(e) => return vec![("Geräte", Err(e))] };
    let mut z: Vec<String> = GRUPPEN.iter().map(|g| format!("{} {}", g.2, v.iter().filter(|x| gruppe(x.klasse.as_deref().unwrap_or("")) == g.0).count())).collect();
    z.push(format!("{} mit Problem, {} nicht von Microsoft", v.iter().filter(|x| x.code != 0).count(), v.iter().filter(|x| !x.standard()).count()));
    let mut aus = vec![("Geräte", if v.len() > 20 { Ok(z.join(", ")) } else { Err(format!("nur {}", v.len())) })];
    // Ein harmloses Gerät wirklich neu installieren
    let laufen = |s: String| -> Erg<String> { let x = ps_schritt("t", &s); let o = still(&x.prog).args(&x.args).output().map_err(txt)?; let t = entziffern(&o.stdout).split_whitespace().collect::<Vec<_>>().join(" "); if o.status.success() { Ok(t) } else { Err(t) } };
    if let Some(g) = v.iter().find(|x| x.code == 0 && matches!(x.klasse.as_deref(), Some("Mouse") | Some("HIDClass") | Some("Monitor"))) { aus.push(("Treiber neu installieren", laufen(neu_skript(g, &daten().join("t1"))).map(|t| format!("{}: {t}", g.name())))); }
    // und einen nachträglich installierten sichern (ohne ihn anzufassen)
    if let Some(g) = v.iter().find(|x| x.oem().is_some()) { let z = daten().join("t2"); aus.push(("Treiber sichern", laufen(anfang(g, &z)).map(|t| format!("{}: {t}", g.name())))); }
    aus
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn einteilung() {
        assert_eq!((gruppe("Net"), gruppe("DISKDRIVE"), gruppe("System"), gruppe("x")), (Gr::Netz, Gr::Speicher, Gr::System, Gr::Sonstiges));
        assert!(gesperrt(gruppe("SCSIAdapter")) && gesperrt(gruppe("Processor")) && !gesperrt(gruppe("Display")));
        for (i, ok) in [("oem12.inf", true), ("OEM3.INF", true), ("oem.inf", false), ("oem1.inf & del x", false), ("usbport.inf", false), ("", false)] { assert_eq!(oem_ok(i), ok, "{i}"); }
        assert_eq!(notiz("Intel(R) Wi-Fi 6E AX211 160MHz", Gr::Netz), "Dein WLAN");
        assert_eq!(notiz("Irgendwas", Gr::Netz), "");
        assert_eq!(gruppe_von_titel("Intel Corporation - Bluetooth - 23.1"), Gr::Bluetooth);
    }
}
