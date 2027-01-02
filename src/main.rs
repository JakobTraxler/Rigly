#![windows_subsystem = "windows"]
mod assistent;
mod aufraeumen;
#[cfg(feature = "demo")]
mod demo;
mod frost;
mod gesund;
mod gpu;
mod grafiktreiber;
mod hw;
mod icons;
mod jagd;
mod laptop;
mod leistung;
mod live;
mod luefter;
mod mess;
mod modus;
mod optimieren;
mod pc;
mod platten;
mod programme;
mod reg;
mod rettung;
mod rettung_fs;
mod s_live;
mod speed;
mod start;
mod strom;
mod selbst;
mod sicherheit;
mod tests_hw;
mod treiber;
mod uebersicht;
mod ui;
mod updates;
mod util;
mod vergleich;
mod wache;
mod windows_seite;

use eframe::egui::{self, *};
use ui::*;
use util::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seite { Uebersicht, /// Bauteil und Reiter
    Pc(mess::Teil, u8), Prozesse, Programme, Updates, Autostart, Speicher, Registry, Reparatur, Entruempeln, Netzwerk, Gesund, Sicherheit, Einstellungen }
/// Was die Schnellknöpfe der Übersicht auslösen
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Aktion { Updates, Treiber, Aufraeumen, Speedtest, Jagd, Testen }
use Seite::*;
const MENUE: &[(&str, &[(Seite, Sym, &str, &str)])] = &[
    ("", &[(Uebersicht, Sym::Haus, "Übersicht", "uebersicht"), (Pc(mess::Teil::Alle, 0), Sym::Chip, "Mein PC", "pc"), (Gesund, Sym::Test, "Gerätegesundheit", "gesund"), (Prozesse, Sym::Prozesse, "Taskmanager", "prozesse"), (Netzwerk, Sym::Netz, "Netzwerk", "netzwerk")]),
    ("PROGRAMME", &[(Programme, Sym::Paket, "Deinstallieren", "programme"), (Updates, Sym::Update, "Updates & Treiber", "updates"), (Autostart, Sym::Start, "Autostart", "autostart")]),
    ("AUFRÄUMEN", &[(Speicher, Sym::Kuchen, "Speicherverwaltung", "speicher"), (Registry, Sym::Registry, "Registry", "registry"), (Entruempeln, Sym::Muell, "Entrümpeln", "entruempeln")]),
    ("WINDOWS", &[(Sicherheit, Sym::Schild, "Sicherheit", "sicherheit"), (Reparatur, Sym::Schluessel, "Reparatur & Abstürze", "reparatur")]),
];

/// Rückfrage vor allem, was etwas verändert
pub struct Frage {
    pub titel: String,
    pub text: String,
    pub knopf: String,
    pub gefahr: bool,
    pub ja: Box<dyn FnOnce(&mut Gemeinsam)>,
}
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
pub struct Optionen {
    pub thema: u8,
    pub wiederherstellung: bool,
    pub temp_limit: f32,
    pub updates: bool,
    pub kacheln: Vec<uebersicht::Kachel>,
    pub limit_gpu: f32,
    /// Programme, die bei der Update-Suche ausgeblendet sind (Kennung, Name)
    pub ausgeblendet: Vec<(String, String)>,
    /// Strg + Umschalt + J friert den Bildschirm für den Jagdmodus ein
    pub jagdtaste: bool,
    /// Erinnerung zum An- und Abstecken
    pub lade_melden: bool,
    pub lade_unten: u8,
    pub lade_oben: u8,
    /// Minuten ohne Eingabe bis zum Herunterfahren, 0 = aus
    pub aus_nach: u32,
    pub auto_modus: bool,
    pub modus_netz: u8,
    pub modus_akku: u8,
    /// Bis zu welcher Version neue Kacheln schon in die Übersicht gelegt wurden
    pub kacheln_stand: u8,
    /// eigene Lüfterkurve je Energiemodus
    pub kurven: [luefter::Kurve; 3],
    /// Sekunden, nach denen die Programmliste der Übersicht neu sortiert wird
    pub tasks_takt: u32,
}
impl Default for Optionen {
    fn default() -> Self {
        Self { thema: 0, wiederherstellung: true, temp_limit: 95.0, updates: true, kacheln: uebersicht::standard(), limit_gpu: 87.0, ausgeblendet: vec![], jagdtaste: true, lade_melden: false, lade_unten: 40, lade_oben: 80, aus_nach: 0, auto_modus: false, modus_netz: 2, modus_akku: 0, kacheln_stand: 2, kurven: Default::default(), tasks_takt: 5 }
    }
}
impl Optionen {
    fn laden() -> Self {
        std::fs::read(daten().join("einstellungen.json")).ok().and_then(|b| serde_json::from_slice::<Self>(&b).ok()).map(|mut o| { o.kacheln = uebersicht::pruefen(&o.kacheln); if o.kacheln_stand == 0 { uebersicht::neue(&mut o.kacheln); } if o.kacheln_stand < 2 { uebersicht::neue_07(&mut o.kacheln); } o.kacheln_stand = 2; o }).unwrap_or_default()
    }
    pub fn speichern(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(daten().join("einstellungen.json"), b);
        }
    }
}
/// Was alle Seiten brauchen
pub struct Gemeinsam {
    pub modus: Option<modus::Stand>,
    pub modus_laeuft: bool,
    /// Modus, den eine Seite einstellen möchte
    pub modus_wunsch: Option<u8>,
    pub aktion: Option<Aktion>,
    pub frost: std::sync::Arc<frost::Frost>,
    pub live: live::Live,
    pub kon: Konsole,
    pub kon_offen: bool,
    pub frage: Option<Frage>,
    pub meldung: Option<(String, bool, f64)>,
    pub opt: Optionen,
    pub gehe: Option<Seite>,
    /// vom Jagdmodus bestätigt: dieses Programm deinstallieren
    pub weg: Option<programme::Prg>,
    pub zeit: f64,
    pub lief: bool,
    pub nach_groesse: bool,
    pub sym: icons::Symbole,
    /// gefundene Programm-Updates, None = noch nicht gesucht
    pub zahl_updates: Option<usize>,
    pub luefter: luefter::Steuerung,
    /// Reihenfolge der Programme in den Kacheln „Taskmanager“ und „Größte Verbraucher“
    pub ruhe: (uebersicht::Ruhe, uebersicht::Ruhe),
    /// bestätigt: Steam-Spiel ohne Steam entfernen
    pub steam_ja: bool,
}
impl Gemeinsam {
    pub fn sag(&mut self, t: impl Into<String>, gut: bool) {
        let t = t.into();
        log(&t);
        self.meldung = Some((t, gut, self.zeit));
    }
    pub fn frag(&mut self, titel: &str, text: impl Into<String>, knopf: &str, gefahr: bool, ja: impl FnOnce(&mut Gemeinsam) + 'static) {
        self.frage = Some(Frage { titel: titel.into(), text: text.into(), knopf: knopf.into(), gefahr, ja: Box::new(ja) });
    }
    pub fn befehl(&mut self, titel: &str, s: Vec<Schritt>) -> bool {
        self.kon_offen = true;
        let ok = self.kon.start(titel, s);
        if !ok {
            self.sag("Es läuft noch eine Aufgabe. Bitte warten, bis sie fertig ist.", false);
        }
        ok
    }
}
struct App {
    seite: Seite,
    g: Gemeinsam,
    ub: uebersicht::Uebersicht,
    lv: s_live::SeiteLive,
    pr: programme::SeiteProgramme,
    up: updates::SeiteUpdates,
    au: aufraeumen::SeiteAufraeumen,
    wi: windows_seite::SeiteWindows,
    te: tests_hw::SeiteTests,
    pl: platten::SeitePlatten,
    pc: pc::SeitePc,
    ges: gesund::Gesund,
    sich: sicherheit::Sicherheit,
    optim: optimieren::Optimieren,
    ret: rettung::Rettung,
    usb: Vec<(String, String)>,
    usb_zeit: f64,
    wache: wache::Wache,
    neu: Laden<selbst::Ergebnis>,
    neu_spaeter: bool,
    neu_von_hand: bool,
    jagd: Option<jagd::Jagd>,
    jagd_aus: Option<Job<()>>,
    frost_zeit: f64,
    opengl: bool,
    opengl_lief: bool,
    /// 0 automatisch, 1 OpenGL, 2 DirectX
    weg: usize,
    ohne: Option<Job<()>>,
    ohne_an: bool,
    bilder: u32,
    #[cfg(feature = "demo")]
    foto: demo::Foto,
}
impl App {
    fn neu(cc: &eframe::CreationContext) -> Self {
        stil(&cc.egui_ctx);
        let opt = Optionen::laden();
        thema(&cc.egui_ctx, opt.thema);
        #[allow(unused_mut)]
        let mut a = Self {
            seite: Uebersicht,
            g: Gemeinsam { modus: None, modus_laeuft: false, modus_wunsch: None, aktion: None, frost: frost::Frost::start(cc.egui_ctx.clone(), opt.jagdtaste), live: live::Live::start(cc.egui_ctx.clone()), kon: Default::default(), kon_offen: false, frage: None, meldung: None, opt, gehe: None, weg: None, zeit: 0.0, lief: false, nach_groesse: false, sym: icons::Symbole::neu(cc.egui_ctx.clone()), zahl_updates: None, luefter: Default::default(), ruhe: Default::default(), steam_ja: false },
            ub: Default::default(), lv: Default::default(), pr: Default::default(), up: Default::default(), au: Default::default(), wi: Default::default(), te: Default::default(), pl: Default::default(), pc: Default::default(), ges: Default::default(), sich: Default::default(), optim: Default::default(), ret: Default::default(), usb: vec![], usb_zeit: -9.0, wache: Default::default(),
            neu: Default::default(), neu_spaeter: false, neu_von_hand: false, jagd: None, jagd_aus: None, frost_zeit: -9.0, opengl: mit_opengl(weg_gewaehlt()), opengl_lief: mit_opengl(weg_gewaehlt()), weg: weg_gewaehlt(), ohne: None, ohne_an: start::an(), bilder: 0,
            #[cfg(feature = "demo")]
            foto: Default::default(),
        };
        #[cfg(not(feature = "demo"))]
        {
            selbst::aufraeumen();
            a.wi.hw.merken("hardware");
            a.wi.erg.merken("ereignisse");
            a.up.upd.merken("updates");
            a.up.ger.merken("treiber");
            a.pr.apps.merken("apps");
            if a.g.opt.updates { a.neu.start(selbst::holen); }
        }
        #[cfg(feature = "demo")]
        demo::fuellen(&mut a);
        a
    }
    fn menue(&mut self, ui: &mut Ui) {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.add(egui::Image::new(egui::ImageSource::Texture(egui::load::SizedTexture::new(logo(ui.ctx()), vec2(38.0, 38.0)))));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(fett("Rig", 21.0));
                    let c = akzent(ui);
                    ui.label(fett("ly", 21.0).color(c));
                });
                let c = schwach(ui);
                ui.label(RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION"))).size(11.5).color(c));
            });
        });
        ui.add_space(8.0);
        let haenger = sperre(&self.g.live.d).prozesse.iter().filter(|p| p.haengt).count();
        ScrollArea::vertical().max_height(ui.available_height() - 44.0).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (gr, p) in MENUE {
                if !gr.is_empty() {
                    ui.add_space(5.0);
                    let c = schwach(ui);
                    ui.horizontal(|ui| { ui.add_space(10.0); ui.label(RichText::new(*gr).size(11.0).color(c)); });
                }
                for (s, y, t, _) in *p {
                    let n = if *s == Prozesse { haenger } else { 0 };
                    if menuepunkt(ui, *y, t, self.seite == *s || matches!((self.seite, s), (Pc(..), Pc(..))), n) {
                        self.seite = *s;
                    }
                }
            }
        });
        ui.add_space(4.0);
        if menuepunkt(ui, Sym::Zahnrad, "Einstellungen", self.seite == Einstellungen, 0) {
            self.seite = Einstellungen;
        }
    }
    fn einstellungen(&mut self, ui: &mut Ui) {
        kopf(ui, "Einstellungen", "Darstellung, Sicherheit und Ablage.");
        let mut neu = false;
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Darstellung", 16.0));
            if reiter(ui, &mut self.g.opt.thema, &[(0, "Wie Windows"), (1, "Hell"), (2, "Dunkel")]) {
                thema(ui.ctx(), self.g.opt.thema);
                neu = true;
            }
            ui.label("Zeichenweg, falls das Fenster flackert");
            let vor = self.weg;
            if reiter(ui, &mut self.weg, &[(0, "Automatisch"), (1, "OpenGL"), (2, "DirectX")]) && self.weg != vor {
                for (n, i) in [(1, "opengl.txt"), (2, "directx.txt")] { let p = daten().join(i); let _ = if self.weg == n { std::fs::write(p, "In den Einstellungen gewählt") } else { std::fs::remove_file(p) }; }
                self.opengl = mit_opengl(self.weg);
            }
            if self.opengl != self.opengl_lief { ui.horizontal(|ui| {
                leise(ui, "Gilt ab dem nächsten Start von Rigly.");
                if ui.add_enabled(!self.g.kon.laeuft(), Button::new("Jetzt neu starten")).clicked() { if let Ok(p) = std::env::current_exe() { let _ = std::process::Command::new(p).spawn(); } ui.ctx().send_viewport_cmd(ViewportCommand::Close); }
            }); }
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Sicherheit", 16.0));
            neu |= ui.checkbox(&mut self.g.opt.wiederherstellung, "Vor dem Deinstallieren einen Wiederherstellungspunkt anlegen").changed();
            leise(ui, "Dauert jeweils etwa eine Minute. Registry-Einträge werden unabhängig davon immer gesichert, Dateien landen im Papierkorb.");
            ui.horizontal(|ui| {
                ui.label("Dauerlast abbrechen: Prozessor ab");
                neu |= ui.add(Slider::new(&mut self.g.opt.temp_limit, 70.0..=105.0).step_by(1.0).suffix(" °C")).changed();
                ui.add_space(12.0);
                ui.label("Grafikkarte ab");
                neu |= ui.add(Slider::new(&mut self.g.opt.limit_gpu, 70.0..=95.0).step_by(1.0).suffix(" °C")).changed();
            });
        });
        if let Some(r) = self.ohne.as_ref().and_then(|j| j.fertig()) {
            self.ohne = None;
            self.ohne_an = start::an();
            match r { Ok(_) => self.g.sag(if self.ohne_an { "Fertig. Rigly startet ab jetzt über Startmenü und Desktop ohne Nachfrage." } else { "Rigly fragt beim Start wieder nach." }, true), Err(e) => self.g.sag(e, false) }
        }
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Starten", 16.0));
            ui.horizontal(|ui| {
                let mut an = self.ohne_an;
                if ui.add_enabled(self.ohne.is_none(), Checkbox::new(&mut an, "Ohne Nachfrage von Windows starten")).changed() { self.ohne = Some(Job::start(move |_| start::setzen(an))); }
                if self.ohne.is_some() { ui.spinner(); }
            });
            leise(ui, "Rigly legt dafür eine Windows-Aufgabe an, die nur Rigly mit Administratorrechten startet. Das gilt für die Symbole auf dem Desktop und im Startmenü. Die Nachfrage bei anderen Programmen bleibt. Ein an die Taskleiste geheftetes Rigly danach bitte neu aus dem Startmenü anheften.");
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Jagdmodus", 16.0));
            if ui.checkbox(&mut self.g.opt.jagdtaste, "Bildschirm mit Strg + Umschalt + J einfrieren").changed() { neu = true; self.g.frost.kuerzel(self.g.opt.jagdtaste); }
            leise(ui, "Klick danach das Programm an, das du suchst, auch wenn sein Fenster inzwischen zu ist. Rigly muss dafür laufen, minimiert reicht. Andere Programme reagieren dann nicht mehr auf diese Tasten, zum Beispiel Chrome, das damit sonst seine Entwicklertools öffnet.");
            if self.g.opt.jagdtaste && self.g.frost.belegt.load(std::sync::atomic::Ordering::Relaxed) { ui.colored_label(MITTEL, "Ein anderes Programm benutzt diese Tasten bereits. Der Knopf „Einfrieren“ im Jagdmodus geht trotzdem."); }
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Updates", 16.0));
            neu |= ui.checkbox(&mut self.g.opt.updates, "Beim Start nach Updates suchen und sie gleich laden").changed();
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.neu.laeuft(), Button::new("Jetzt suchen")).clicked() { self.neu_von_hand = true; self.neu_spaeter = false; self.neu.start(selbst::holen); }
                if ui.button("Alle Versionen auf GitHub").clicked() { oeffnen(selbst::SEITE); }
                if self.neu.laeuft() { ui.spinner(); }
                let t = match &self.neu.da { Some(selbst::Ergebnis::Aktuell) => "Rigly ist aktuell.".to_string(), Some(selbst::Ergebnis::Bereit(n, _)) => format!("Version {} ist geladen.", n.version), None => self.neu.fehler.clone().unwrap_or_default() };
                leise(ui, format!("Installiert: {}. {t}", selbst::VERSION));
            });
            leise(ui, "Jedes Update wird vor dem Installieren mit seiner Prüfsumme verglichen.");
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Ablage", 16.0));
            ui.horizontal(|ui| {
                if ui.button("Registry-Sicherungen öffnen").clicked() { oeffnen(sicherungen()); }
                if ui.button("Protokoll öffnen").clicked() { log("Protokoll geöffnet"); oeffnen(daten().join("rigly.log")); }
            });
            leise(ui, "Das Protokoll enthält alles, was Rigly gelöscht oder geändert hat. Von selbst geht Rigly nur für die Suche nach Updates ins Internet und fragt dabei bei GitHub und Microsoft nach. Speedtest und NVIDIA-Treiber startest immer du.");
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Verwendete Fremdteile", 16.0));
            leise(ui, "LibreHardwareMonitorLib 0.9.6 (MPL 2.0) für CPU-, RAM- und Lüftersensoren, samt HidSharp, RAMSPDToolkit, DiskInfoToolkit und BlackSharp.Core. Lizenztext im Ordner „Sensoren“.");
        });
        if neu {
            self.g.opt.speichern();
        }
    }
    /// Schnellknöpfe der Übersicht
    fn aktionen(&mut self) {
        match self.g.aktion.take() {
            Some(Aktion::Updates) => { self.up.tab = 0; self.seite = Updates; self.up.neu_suchen(); }
            Some(Aktion::Treiber) => { self.up.tab = 1; self.seite = Updates; self.up.treiber_suchen(); }
            Some(Aktion::Aufraeumen) => { self.au.reiter = 0; self.au.ansicht = 0; self.seite = Speicher; }
            Some(Aktion::Speedtest) => { self.seite = Netzwerk; self.lv.speed.los.store(true, std::sync::atomic::Ordering::Relaxed); }
            Some(Aktion::Jagd) => self.pr.jagen = true,
            Some(Aktion::Testen) => { self.seite = Pc(mess::Teil::Alle, 0); let d = sperre(&self.g.live.d).clone(); self.te.alles(&d); }
            None => {}
        }
    }
    /// Lädt alle Seiten nach dem Start nacheinander im Hintergrund, höchstens zwei gleichzeitig. Eine geöffnete Seite startet ihre Daten selbst sofort.
    fn vorladen(&mut self) {
        let mut n = 0;
        macro_rules! v { ($l:expr, $f:expr) => { $l.pruef(); if $l.laeuft() { n += 1; } else if $l.nie() && n < 2 { $l.start($f); n += 1; } } }
        v!(self.pr.liste, |_| Ok(programme::liste()));
        v!(self.up.auto, |_| updates::autostart_laden());
        v!(self.wi.modus, |_| modus::stand());
        v!(self.wi.hw, |_| windows_seite::hardware_laden());
        v!(self.up.upd, |_| updates::updates_laden());
        v!(self.pr.apps, |_| programme::apps_laden());
        v!(self.wi.erg, |_| windows_seite::ereignisse());
        v!(self.up.ger, |_| treiber::geraete_laden());
        v!(self.au.kat, aufraeumen::messen);
        v!(self.au.down, aufraeumen::downloads_laden);
        v!(self.wi.pkt, |_| windows_seite::punkte());
        let _ = n;
        self.pr.nachmessen();
        // Programmnamen für das Standbild; das läuft auch, wenn Rigly minimiert ist
        if self.g.zeit - self.frost_zeit > 5.0 { self.frost_zeit = self.g.zeit; *sperre(&self.g.frost.listen) = (self.pr.liste.da.clone().unwrap_or_default(), self.pr.apps.da.clone().unwrap_or_default()); }
        self.g.zahl_updates = if self.up.upd.frisch { self.up.upd.da.as_ref().map(|v| v.iter().filter(|u| !updates::versteckt(u, &self.g.opt.ausgeblendet)).count()) } else { None };
    }
    /// Jagdmodus: Rigly ist währenddessen nur eine kleine Leiste. true = nichts anderes zeichnen
    fn jagen(&mut self, ui: &mut Ui) -> bool {
        if self.pr.jagen { self.pr.jagen = false; self.jagd = Some(Default::default()); }
        let fund = sperre(&self.g.frost.fund).take();
        if let Some(f) = fund { self.jagd.get_or_insert_with(Default::default).fund(ui.ctx(), f); }
        self.g.frost.leiste.store(self.jagd.is_some(), std::sync::atomic::Ordering::Relaxed);
        if self.jagd_aus.as_ref().is_some_and(|j| j.fertig().is_some()) { self.jagd_aus = None; self.up.auto.start(|_| updates::autostart_laden()); }
        let Some(j) = &mut self.jagd else { return false };
        let mut prg = self.pr.liste.da.clone().unwrap_or_default();
        for p in &mut prg { p.groesse = self.pr.groesse(p); }
        let (apps, auto) = (self.pr.apps.da.clone().unwrap_or_default(), self.up.auto.da.clone().unwrap_or_default());
        let g = &self.g;
        let t = CentralPanel::default().frame(Frame::new().fill(kartenfarbe(ui)).inner_margin(Margin::same(14))).show(ui, |ui| j.zeigen(ui, g, &prg, &apps, &auto)).inner;
        use jagd::Tat;
        if matches!(t, Tat::Nichts) { return true; }
        j.zurueck(ui.ctx());
        let klein = j.wieder_klein();
        self.jagd = None;
        if matches!(t, Tat::Ende) { if klein { ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)); } return true; }
        // Das Kürzel geht jederzeit, auch mitten in einer Deinstallation. Die darf nicht verloren gehen.
        if matches!(t, Tat::Weg(_) | Tat::AppWeg(_)) && (self.pr.ass.is_some() || self.g.kon.laeuft()) { self.g.sag("Es läuft gerade noch eine Deinstallation oder eine andere Aufgabe. Bitte danach noch einmal versuchen.", false); return true; }
        self.seite = Programme;
        match t {
            Tat::Weg(p) => {
                self.pr.gewaehlt = Some(p.schluessel.clone());
                self.pr.ass = None;
                self.g.frag(&format!("{} deinstallieren?", p.name), "Es öffnet sich der eigene Deinstaller des Programms. Danach sucht Rigly nach Resten.", "Deinstallieren", true, move |g| g.weg = Some(p));
            }
            Tat::AppWeg(n) => { self.pr.tab = 1; self.pr.ass = None; self.pr.app_markieren(&n); }
            Tat::Beenden(e) => {
                let v: Vec<live::Proz> = sperre(&self.g.live.d).prozesse.iter().filter(|p| p.exe.as_deref().is_some_and(|x| std::path::Path::new(x) == e)).cloned().collect();
                match live::beenden(&v) { Ok(n) => self.g.sag(format!("{} beendet ({n} Prozesse).", e.file_name().unwrap_or_default().to_string_lossy()), true), Err(e) => self.g.sag(e, false) }
            }
            Tat::Autostart(a) => { self.g.sag(format!("„{}“ startet nicht mehr mit Windows. Zurückholen kannst du es unter „Autostart“.", a.name), true); self.jagd_aus = Some(Job::start(move |_| updates::schalten(&a, false))); }
            _ => {}
        }
        true
    }
    fn update_leiste(&mut self, ui: &mut Ui) {
        if self.neu.pruef() {
            if let Some(f) = self.neu.fehler.clone() { if self.neu_von_hand { self.g.sag(f, false); } }
            self.neu_von_hand = false;
        }
        let Some(selbst::Ergebnis::Bereit(n, p)) = self.neu.da.clone() else { return };
        if self.neu_spaeter { return; }
        Panel::top("update").frame(Frame::new().fill(ui.visuals().selection.bg_fill).inner_margin(Margin::symmetric(20, 8))).show_separator_line(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(fett(format!("Rigly {} ist da und schon geladen.", n.version), 14.0)).on_hover_text(&n.text);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if haupt_an(ui, !self.g.kon.laeuft(), "Installieren und neu starten").on_disabled_hover_text("Es läuft noch eine Aufgabe").clicked() {
                        match selbst::installieren(&n, &p) { Ok(_) => ui.ctx().send_viewport_cmd(ViewportCommand::Close), Err(e) => self.g.sag(e, false) }
                    }
                    if ui.button("Später").clicked() { self.neu_spaeter = true; }
                    if ui.button("Was ist neu?").clicked() { oeffnen(format!("{}/tag/v{}", selbst::SEITE, n.version)); }
                });
            });
        });
    }
    fn konsole(&mut self, ui: &mut Ui) {
        let (titel, zeilen, laeuft, fehler) = { let s = sperre(&self.g.kon.s); (s.titel.clone(), s.zeilen.clone(), s.laeuft, s.fehler) };
        ui.horizontal(|ui| {
            if laeuft { ui.spinner(); }
            ui.label(fett(&titel, 14.0));
            if !laeuft && fehler > 0 { marke(ui, "mit Fehlern", SCHLECHT); } else if !laeuft { marke(ui, "fertig", GUT); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Ausblenden").clicked() { self.g.kon_offen = false; }
                if laeuft && ui.button("Abbrechen").clicked() { self.g.kon.abbrechen(); }
                if fehler > 0 { if rot(ui, true, "Fehler kopieren").clicked() { ui.ctx().copy_text(fehlertext(&format!("{titel}\n{}", zeilen.join("\n")))); self.g.sag("Fehler kopiert.", true); } } else if ui.button("Kopieren").clicked() { ui.ctx().copy_text(zeilen.join("\n")); }
            });
        });
        ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for z in zeilen.iter().rev().take(400).rev() {
                let c = if z.starts_with("Fehler") { Some(SCHLECHT) } else if z == "Fertig." { Some(GUT) } else { None };
                let mut t = RichText::new(z).size(13.0);
                if let Some(c) = c { t = t.color(c); }
                ui.add(Label::new(t).wrap().selectable(true));
            }
        });
        if laeuft { ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)); }
    }
    fn dialog(&mut self, ctx: &Context) {
        let Some(f) = self.g.frage.take() else { return };
        let mut wahl = None;
        fenster("frage").frame(rahmen(ctx)).show(ctx, |ui| {
            ui.set_width(470.0);
            ui.label(fett(&f.titel, 18.0));
            ui.add_space(4.0);
            ScrollArea::vertical().max_height(320.0).show(ui, |ui| { ui.add(Label::new(&f.text).wrap()); });
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let j = if f.gefahr { rot(ui, true, &f.knopf) } else { haupt(ui, &f.knopf) };
                if j.clicked() { wahl = Some(true); }
                if ui.button("Abbrechen").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) { wahl = Some(false); }
            });
        });
        match wahl {
            Some(true) => (f.ja)(&mut self.g),
            Some(false) => {}
            None => self.g.frage = Some(f),
        }
    }
}
fn thema(ctx: &Context, t: u8) {
    ctx.set_theme(match t { 1 => ThemePreference::Light, 2 => ThemePreference::Dark, _ => ThemePreference::System });
}
fn logo(ctx: &Context) -> TextureId {
    let id = Id::unique("logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t.id();
    }
    let b = include_bytes!("../assets/logo128.rgba");
    let t = ctx.load_texture("logo", ColorImage::from_rgba_unmultiplied([128, 128], b), TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t.id()
}
impl eframe::App for App {
    /// Wird auch aufgerufen, wenn das Fenster minimiert ist
    fn logic(&mut self, ctx: &Context, _f: &mut eframe::Frame) {
        self.te.takt(&mut self.g);
        self.pc.modi.takt();
        self.wi.modus_takt(&mut self.g);
        luefter::takt(&mut self.g);
        if std::mem::take(&mut self.g.luefter.stand_neu) { self.wi.modus.start(|_| modus::stand()); }
        self.wachen(ctx);
    }
    fn ui(&mut self, ui: &mut Ui, _f: &mut eframe::Frame) {
        self.bilder += 1;
        // dritter Durchlauf: das Fenster hat wirklich schon gezeichnet
        if self.bilder == 3 { log(&format!("Fenster offen ({})", match _f.wgpu_render_state() { Some(s) => { let i = s.adapter.get_info(); format!("{:?}, {}, Treiber {}", i.backend, i.name, i.driver_info) } None => "OpenGL".into() })); }
        let ctx = ui.ctx().clone();
        self.g.zeit = ctx.input(|i| i.time);
        #[cfg(feature = "demo")]
        demo::foto(self, &ctx);
        if let Some(s) = self.g.gehe.take() {
            if self.seite == Entruempeln && s == Programme { self.pr.tab = 1; }
            if std::mem::take(&mut self.g.nach_groesse) { self.pr.tab = 0; self.pr.sort = (2, true); }
            self.seite = s;
        }
        // Nach jeder fertigen Aufgabe (z. B. Sensortreiber) fehlende Sensoren noch einmal versuchen
        let laeuft = self.g.kon.laeuft();
        if self.g.lief && !laeuft && sperre(&self.g.live.d).sensor_status != "ok" { self.g.live.sensor_neu.store(true, std::sync::atomic::Ordering::Relaxed); }
        self.g.lief = laeuft;
        #[cfg(not(feature = "demo"))]
        self.vorladen();
        if self.jagen(ui) { return; }
        if let Some(p) = self.g.weg.take() { self.pr.start(vec![p], &mut self.g); }
        let dunkel = ui.visuals().dark_mode;
        let seite_bg = if dunkel { Color32::from_rgb(31, 32, 41) } else { Color32::WHITE };
        Panel::left("menue").exact_size(228.0).resizable(false).frame(Frame::new().fill(seite_bg).inner_margin(Margin::symmetric(10, 4))).show(ui, |ui| self.menue(ui));
        self.aktionen();
        self.wache_zeigen(&ctx);
        self.update_leiste(ui);
        if self.g.kon_offen {
            Panel::bottom("konsole").resizable(true).default_size(190.0).frame(Frame::new().fill(seite_bg).inner_margin(Margin::same(12))).show(ui, |ui| self.konsole(ui));
        }
        let mut meldung_weg = false;
        if let Some((t, gut, seit)) = self.g.meldung.clone() {
            Panel::bottom("meldung").frame(Frame::new().fill(ui.visuals().panel_fill).inner_margin(Margin::symmetric(20, 8))).show_separator_line(false).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() { meldung_weg = true; }
                    hinweis(ui, if gut { GUT } else { SCHLECHT }, &t);
                });
            });
            if gut && self.g.zeit - seit > 9.0 { meldung_weg = true; }
        }
        if meldung_weg { self.g.meldung = None; }
        hw::GPU_ANSEHEN.store(matches!(self.seite, Pc(mess::Teil::Alle | mess::Teil::Gpu | mess::Teil::Strom, _)), std::sync::atomic::Ordering::Relaxed);
        CentralPanel::default().frame(Frame::new().fill(ui.visuals().panel_fill).inner_margin(Margin { left: 22, right: 22, top: 18, bottom: 14 })).show(ui, |ui| {
            let seite = self.seite;
            ui.push_id(format!("{seite:?}"), |ui| {
                let g = &mut self.g;
                match seite {
                    Uebersicht => rollen(ui, |ui| self.ub.zeigen(ui, g)),
                    Pc(t, r) => self.mein_pc(ui, t, r),
                    Prozesse => self.lv.prozesse(ui, g),
                    Netzwerk => self.lv.netzwerk(ui, g),
                    Programme => self.pr.zeigen(ui, g),
                    Updates => self.up.zeigen(ui, g),
                    Autostart => self.up.autostart(ui, g),
                    Speicher => self.speicherseite(ui),
                    Registry => self.au.registry(ui, g),
                    Gesund => { let f = self.te.frei() && self.pc.modi.lauf.is_none(); rollen(ui, |ui| self.ges.zeigen(ui, g, f)) }
                    Sicherheit => rollen(ui, |ui| self.sich.zeigen(ui, g)),
                    Reparatur => self.wi.reparatur(ui, g),
                    Entruempeln => self.wi.entruempeln(ui, g),
                    Einstellungen => {}
                }
            });
            if self.seite == Einstellungen {
                rollen(ui, |ui| self.einstellungen(ui));
            }
        });
        self.dialog(&ctx);
        // Hintergrundaufgaben auch ohne Mausbewegung anzeigen
        ctx.request_repaint_after(std::time::Duration::from_millis(400));
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.te.stopp();
        self.ges.stopp();
        self.ret.stopp();
        luefter::ende(&mut self.g);
        self.pc.modi.stopp();
        self.pl.stopp();
        self.lv.speed.stopp();
        log("Rigly beendet");
    }
}
pub fn rollen(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, f);
}

/// Liegt diese Datei da, zeichnet Rigly mit OpenGL
fn opengl_merker() -> std::path::PathBuf { daten().join("opengl.txt") }
fn weg_gewaehlt() -> usize { if opengl_merker().exists() { 1 } else if daten().join("directx.txt").exists() { 2 } else { 0 } }
/// Auf Laptops nur mit Intel-Grafik wechselt Windows bei DirectX und Vulkan zwischen zwei Anzeigewegen, und das Fenster wird kurz dunkler.
/// OpenGL geht dort immer über denselben Weg.
fn mit_opengl(weg: usize) -> bool {
    static INTEL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    match weg { 1 => true, 2 => false, _ => *INTEL.get_or_init(|| { let k = hw::karten(); !k.is_empty() && k.iter().all(|k| k.intel) }) }
}
fn main() {
    // für Prüfung und Fehlersuche: --ohne-nachfrage=an | aus
    if let Some(a) = std::env::args().find_map(|a| a.strip_prefix("--ohne-nachfrage=").map(|x| x == "an")) {
        std::process::exit(match start::setzen(a) { Ok(_) => 0, Err(e) => { log(&format!("Start ohne Nachfrage: {e}")); 1 } });
    }
    let vorher = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        log(&format!("ABSTURZ: {i}"));
        if std::thread::current().name() == Some("main") {
            rfd::MessageDialog::new().set_title("Rigly").set_description(format!("Rigly musste beendet werden.\n\n{i}\n\nDetails stehen im Protokoll:\n{}", daten().join("rigly.log").display())).show();
        }
        vorher(i);
    }));
    log(concat!("Rigly ", env!("CARGO_PKG_VERSION"), " startet"));
    // Zeichenweg: DirectX 12 / Vulkan; scheitert der Start, nimmt der nächste OpenGL.
    let merker = opengl_merker();
    let weg = weg_gewaehlt();
    let gl = !std::env::args().any(|a| a == "--directx") && mit_opengl(weg) || std::env::args().any(|a| a == "--opengl") || cfg!(feature = "demo");
    let icon = egui::IconData { rgba: include_bytes!("../assets/logo128.rgba").to_vec(), width: 128, height: 128 };
    let mut o = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_title("Rigly").with_inner_size([1240.0, if cfg!(feature = "demo") && std::env::var("RIGLY_EDIT").is_ok_and(|x| !x.is_empty()) { 1400.0 } else { 840.0 }]).with_min_inner_size([980.0, 620.0]).with_icon(icon),
        renderer: if gl { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu },
        centered: true,
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(s) = &mut o.wgpu_options.wgpu_setup {
        // sparsame Karte: Rigly soll die große Grafikkarte nicht wecken
        s.power_preference = wgpu::PowerPreference::LowPower;
        // nur DirectX 12: Über Vulkan flackert das Fenster mit manchen Intel-Treibern
        s.instance_descriptor.backends = wgpu::Backends::DX12;
    }
    if let Err(e) = eframe::run_native("Rigly", o, Box::new(|cc| Ok(Box::new(App::neu(cc))))) {
        log(&format!("Fenster startet nicht: {e}"));
        if !gl {
            let _ = std::fs::write(&merker, "Rigly zeichnet mit OpenGL, weil DirectX nicht startete. Datei löschen, um es wieder zu versuchen.");
            if let Ok(p) = std::env::current_exe() {
                let _ = std::process::Command::new(p).arg("--opengl").spawn();
            }
        } else {
            let _ = std::fs::remove_file(&merker);
            // automatisch gewähltes OpenGL geht nicht: dauerhaft DirectX nehmen
            if weg == 0 && !std::env::args().any(|a| a == "--opengl") {
                let _ = std::fs::write(daten().join("directx.txt"), "OpenGL startete nicht");
                if let Ok(p) = std::env::current_exe() { let _ = std::process::Command::new(p).arg("--directx").spawn(); }
                return;
            }
            rfd::MessageDialog::new().set_title("Rigly").set_description(format!("Das Fenster konnte nicht geöffnet werden.\n{e}")).show();
        }
    }
}
