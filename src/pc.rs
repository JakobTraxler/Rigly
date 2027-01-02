//! „Mein PC“: jedes Bauteil als Kachel, dahinter Messwerte, Tests, größte Verbraucher und passende Werkzeuge.
use crate::rollen;
use crate::live::*;
use crate::mess::*;
use crate::s_live::{dauer, grad, rate};
use crate::ui::*;
use crate::util::*;
use crate::{App, Gemeinsam, Seite};
use eframe::egui::*;

/// „NVIDIA GeForce RTX 5060 Laptop GPU“ → „RTX 5060“
pub fn kurzname(n: &str) -> String { let n = n.replace("Laptop GPU", "").replace("NVIDIA GeForce ", "").replace("NVIDIA ", "").replace("(R)", "").replace("(TM)", ""); n.split_whitespace().collect::<Vec<_>>().join(" ") }
pub const TEILE: [(Teil, &str); 9] = [(Teil::Alle, "Alle"), (Teil::Cpu, "CPU"), (Teil::Gpu, "GPU"), (Teil::Ram, "RAM"), (Teil::Strom, "Strom & Akku"), (Teil::Platten, "Festplatten"), (Teil::Display, "Display"), (Teil::Luefter, "Lüfter"), (Teil::Board, "Mainboard")];
/// Reiter innerhalb eines Bauteils
pub fn reiter_von(t: Teil) -> &'static [(u8, &'static str)] {
    match t { Teil::Cpu | Teil::Gpu | Teil::Ram => &[(0, "Überblick"), (1, "Alle Werte"), (2, "Tests")], Teil::Strom => &[(0, "Überblick"), (3, "Regler"), (4, "Modi vergleichen"), (1, "Alle Werte"), (2, "Tests")], Teil::Platten => &[(0, "Zustand"), (5, "Speicher aufräumen"), (6, "Datenträgerverwaltung"), (7, "Optimieren"), (8, "Datenrettung"), (1, "Alle Werte"), (2, "Tests")], Teil::Board => &[(0, "Überblick"), (1, "Alle Werte")], _ => &[] }
}
#[derive(Default)]
pub struct SeitePc {
    schirme: Laden<Vec<Schirm>>,
    schirm_zeit: f64,
    /// Gerät und Zeitpunkt, zu dem eine neue Bildrate ohne Bestätigung zurückgestellt wird
    probe: Option<(String, u32, f64)>,
    gewaehlt: Option<String>,
    standby: Option<Job<String>>,
    pub modi: crate::vergleich::Seite,
    pub regler: Laden<crate::laptop::Regler>,
    regler_job: Option<Job<crate::laptop::Regler>>,
    pub grenze: Laden<Option<crate::laptop::Grenze>>,
    grenze_job: Option<Job<crate::laptop::Grenze>>,
    bis: u8,
}
fn wert_gross(ui: &mut Ui, b: f32, t: &str, w: &str, u: &str, c: Option<Color32>) {
    let (r, _) = ui.allocate_exact_size(vec2(b, 92.0), Sense::hover());
    ui.painter().rect(r, 11.0, kartenfarbe(ui), ui.visuals().widgets.noninteractive.bg_stroke, StrokeKind::Inside);
    let p = ui.painter_at(r.shrink(4.0));
    p.text(r.left_top() + vec2(14.0, 12.0), Align2::LEFT_TOP, t, FontId::proportional(13.0), schwach(ui));
    p.text(r.left_top() + vec2(14.0, 45.0), Align2::LEFT_CENTER, w, FontId::new(25.0, FontFamily::Name("fett".into())), c.unwrap_or(ui.visuals().override_text_color.unwrap()));
    p.text(r.left_bottom() + vec2(14.0, -10.0), Align2::LEFT_BOTTOM, u, FontId::proportional(12.0), schwach(ui));
}
fn legende(ui: &mut Ui, v: &[(Color32, &str)]) { ui.horizontal(|ui| for (c, t) in v { let (r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover()); ui.painter().circle_filled(r.center(), 4.5, *c); ui.label(RichText::new(*t).size(12.5)); ui.add_space(8.0); }); }
fn stat<'a>(d: &'a Daten, t: Teil, g: &str, n: &str) -> Option<&'a Stat> { d.werte.iter().find(|s| s.w.teil == t && s.w.gruppe == g && s.w.name == n) }
fn tempo(x: f64) -> String { rate(x) }
/// Fünf größte Verbraucher; true, wenn der Taskmanager geöffnet werden soll
pub fn verbraucher(ui: &mut Ui, g: &mut Gemeinsam, d: &Daten, titel: &str, wert: fn(&Zeile) -> f32, text: &dyn Fn(f32) -> String) -> bool {
    let mut auf = false;
    karte(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| { ui.label(fett(titel, 16.0)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.small_button("Taskmanager").clicked() { auf = true; }); });
        let mut z = gruppieren(&d.prozesse, &windir().to_string_lossy());
        z.sort_by(|a, b| wert(b).total_cmp(&wert(a)));
        let max = z.first().map(wert).unwrap_or(0.0).max(0.001);
        let c = akzent(ui);
        let mut n = 0;
        for x in z.iter().filter(|x| wert(x) > 0.04).take(5) {
            n += 1;
            ui.horizontal(|ui| {
                g.sym.zeigen(ui, &x.haupt.exe.as_ref().map(|e| e.display().to_string()).unwrap_or_default(), &x.haupt.name, 18.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.allocate_ui_with_layout(vec2(78.0, 20.0), Layout::right_to_left(Align::Center), |ui| { ui.set_min_width(78.0); ui.label(fett(text(wert(x)), 13.5)); });
                    balken(ui, wert(x) / max, 110.0, 7.0, c);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(x.haupt.name.trim_end_matches(".exe")).truncate()));
                });
            });
        }
        if n == 0 { leise(ui, "Gerade niemand."); }
    });
    auf
}
/// Hinweis samt Knopf, solange der Sensortreiber fehlt
pub fn sensortreiber(ui: &mut Ui, g: &mut Gemeinsam, d: &Daten) {
    if d.sensor_status == "ok" { return; }
    let treiber = d.sensor_status == "treiber";
    karte(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(fett(if treiber { "CPU-Sensoren freischalten" } else { "CPU-Sensoren" }, 16.0));
        if treiber {
            leise(ui, "Windows gibt CPU-Temperatur und Lüfter nur über einen Treiber heraus. Rigly nutzt dafür PawnIO, das auch LibreHardwareMonitor verwendet. Die Einrichtung läuft einmalig über winget. Ohne den Treiber bleibt die Temperatur unbekannt.");
            if haupt(ui, "Sensortreiber einrichten").clicked() {
                g.frag("Sensortreiber PawnIO installieren?", "Es wird das Paket „namazso.PawnIO“ aus der winget-Quelle geladen und installiert. Das ist ein signierter Treiber, der beim Auslesen der Sensoren im Windows-Kern läuft. Du kannst ihn später unter „Deinstallieren“ wieder entfernen.", "Installieren", false, |g| {
                    g.befehl("Sensortreiber einrichten", vec![crate::updates::winget("PawnIO installieren", &["install", "--id", "namazso.PawnIO", "-e", "--source", "winget"])]);
                });
            }
        } else { leise(ui, if d.sensor_status.is_empty() { "Sensoren starten …" } else { &d.sensor_status }); }
        if ui.button("Sensoren neu laden").clicked() { g.live.sensor_neu.store(true, std::sync::atomic::Ordering::Relaxed); }
    });
}
struct Kachel { t: Teil, b: Bild, name: &'static str, sub: String, gross: String, anteil: Option<(f32, Color32)>, klein: String, marke: (String, Color32) }
fn ok() -> (String, Color32) { ("in Ordnung".into(), GUT) }
impl App {
    fn pc_kacheln(&self, d: &Daten, ak: Color32) -> Vec<Kachel> {
        let mut v = vec![];
        let heiss = |t: Option<f32>, a: f32, b: f32| match t { Some(t) if t >= b => Some(("sehr heiß".to_string(), SCHLECHT)), Some(t) if t >= a => Some(("warm".to_string(), MITTEL)), _ => None };
        let mut k = vec![format!("{:.0} % Last", d.cpu)];
        if let Some(w) = d.cpu_watt { k.push(format!("{w:.0} W")); }
        if d.mhz > 0 { k.push(format!("{} GHz", zahl(d.mhz as f64 / 1000.0, 1))); }
        v.push(Kachel { t: Teil::Cpu, b: Bild::Cpu, name: "CPU", sub: d.cpu_name.trim().into(), gross: if d.cpu_temp.is_some() { grad(d.cpu_temp) } else { format!("{:.0} %", d.cpu) }, anteil: Some((d.cpu / 100.0, ak)), klein: k.join(", "), marke: heiss(d.cpu_temp, 88.0, 97.0).unwrap_or_else(|| if d.langsam >= 3 { ("wird gebremst".into(), MITTEL) } else { ok() }) });
        if let Some(g) = d.gpus.iter().find(|g| g.nvidia).or(d.gpus.first()) {
            let mut k = vec![format!("{:.0} % Last", g.last)];
            if let Some(w) = g.watt { k.push(format!("{w:.0} W")); }
            if let Some((b, n)) = g.vram { k.push(format!("{} von {}", gib(b), gib(n))); }
            v.push(Kachel { t: Teil::Gpu, b: Bild::Gpu, name: "GPU", sub: d.gpus.iter().rev().map(|g| kurzname(&g.name)).collect::<Vec<_>>().join(" + "), gross: if g.schlaf && g.last < 1.0 { "schläft".into() } else if g.temp.is_some() { grad(g.temp) } else { format!("{:.0} %", g.last) }, anteil: Some((g.last / 100.0, GUT)), klein: k.join(", "), marke: heiss(g.temp, 82.0, 90.0).unwrap_or_else(ok) });
        }
        let r = d.ram_belegt as f32 / d.ram_ges.max(1) as f32;
        v.push(Kachel { t: Teil::Ram, b: Bild::Ram, name: "RAM", sub: gib(d.ram_ges), gross: format!("{:.0} %", r * 100.0), anteil: Some((r, ampel(r * 100.0, 80.0, 92.0))), klein: format!("{} belegt{}", gib(d.ram_belegt), if d.ram.da { format!(", {} Standby", gib(d.ram.standby)) } else { String::new() }), marke: if r > 0.92 { ("fast voll".into(), SCHLECHT) } else if r > 0.8 { ("eher voll".into(), MITTEL) } else { ok() } });
        match &d.akku {
            Some(a) => { let b = d.bilanz; let z = if a.neu_wh > 0.0 { a.jetzt_wh / a.neu_wh * 100.0 } else { 100.0 };
                v.push(Kachel { t: Teil::Strom, b: Bild::Akku, name: "Strom & Akku", sub: if b.netz { "Netzteil angesteckt" } else { "Akkubetrieb" }.into(), gross: format!("{:.0} %", a.prozent), anteil: Some((a.prozent / 100.0, if a.prozent < 15.0 { SCHLECHT } else if a.prozent < 30.0 { MITTEL } else { GUT })), klein: format!("{}{}", if b.laden > 0.1 { format!("lädt mit {:.0} W", b.laden) } else if b.entladen > 0.1 { format!("liefert {:.0} W", b.entladen) } else { "lädt nicht".into() }, if a.neu_wh > 0.0 { format!(", Zustand {z:.0} %") } else { String::new() }), marke: if z < 60.0 { ("verbraucht".into(), SCHLECHT) } else if z < 75.0 { ("lässt nach".into(), MITTEL) } else { ok() } }); }
            None => v.push(Kachel { t: Teil::Strom, b: Bild::Akku, name: "Strom", sub: "kein Akku eingebaut".into(), gross: d.cpu_watt.map(|w| format!("{w:.0} W")).unwrap_or("–".into()), anteil: None, klein: "Energiemodi und Zeiten".into(), marke: ok() }),
        }
        let (gs, fr) = d.volumen.iter().fold((0, 0), |a, v| (a.0 + v.ges, a.1 + v.frei));
        let voll = d.volumen.iter().any(|v| v.ges > 20_000_000_000 && v.frei * 10 < v.ges);
        let warn = d.ssds.iter().any(|s| s.warnung);
        let t = d.ssds.iter().filter_map(|s| s.temp).reduce(f32::max);
        v.push(Kachel { t: Teil::Platten, b: Bild::Nvme, name: "Festplatten", sub: if d.ssds.len() == 1 { d.ssds[0].name.clone() } else { format!("{} Laufwerke", d.ssds.len()) }, gross: t.map(|t| grad(Some(t))).unwrap_or_else(|| format!("{} frei", gr(fr))), anteil: (gs > 0).then(|| (1.0 - fr as f32 / gs as f32, if voll { MITTEL } else { ak })), klein: format!("{} von {} belegt", gr(gs - fr.min(gs)), gr(gs)), marke: if warn { ("Warnung!".into(), SCHLECHT) } else if voll { ("fast voll".into(), MITTEL) } else { ok() } });
        let s = self.pc.schirme.da.clone().unwrap_or_default();
        let h = s.iter().find(|s| s.haupt).or(s.first());
        v.push(Kachel { t: Teil::Display, b: Bild::Schirm, name: "Display", sub: match (s.len(), h) { (0, _) => "wird gelesen …".into(), (1, Some(h)) => h.zoll.map(|z| format!("{} Zoll, {}", zahl(z as f64, 1), if h.innen { "eingebaut" } else { &h.name })).unwrap_or(h.name.clone()), (n, _) => format!("{n} Bildschirme") }, gross: h.map(|h| format!("{:.0} Hz", h.hz)).unwrap_or("–".into()), anteil: None, klein: h.map(|h| format!("{} × {}{}", h.b, h.h, match h.hdr { Some(true) => ", HDR an", Some(false) => ", HDR aus", None => "" })).unwrap_or_default(), marke: if s.iter().any(unter_max) { ("könnte flüssiger".into(), MITTEL) } else { ok() } });
        let f = self.usb_fehler();
        let hw = |g: &str, n: &str| self.wi.hw.da.iter().flatten().find(|x| x.g == g).and_then(|x| x.z.iter().find(|z| z.0 == n)).map(|z| z.1.clone());
        v.push(Kachel { t: Teil::Board, b: Bild::Mainboard, name: "Mainboard & Anschlüsse", sub: hw("Gerät", "Modell").unwrap_or("BIOS, Lüfter, USB".into()), gross: if let Some(l) = d.luefter.iter().copied().reduce(f32::max) { format!("{l:.0} U/min") } else { format!("{} USB-Geräte", self.usb.len()) }, anteil: None, klein: if d.luefter.is_empty() { hw("Gerät", "BIOS").map(|b| format!("BIOS {b}")).unwrap_or_default() } else { format!("{} USB-Geräte erkannt", self.usb.len()) }, marke: if f > 0 { (format!("{f} USB-Fehler"), MITTEL) } else { ok() } });
        v
    }
    fn usb_fehler(&self) -> usize { self.up.ger.da.iter().flatten().filter(|g| g.code != 0 && g.code != 45 && g.id.to_uppercase().starts_with("USB")).count() }
    pub fn mein_pc(&mut self, ui: &mut Ui, teil: Teil, sub: u8) {
        let d = sperre(&self.g.live.d).clone();
        // ---- Hintergrundarbeit dieser Seite
        self.pc.schirme.pruef();
        if !cfg!(feature = "demo") && !self.pc.schirme.laeuft() && (self.pc.schirme.nie() || self.g.zeit - self.pc.schirm_zeit > if teil == Teil::Display { 3.0 } else { 20.0 }) { self.pc.schirm_zeit = self.g.zeit; self.pc.schirme.start(|_| bildschirme()); }
        if !cfg!(feature = "demo") && (self.g.zeit - self.usb_zeit > 4.0) { self.usb_zeit = self.g.zeit; self.usb = crate::hw::usb_geraete(); }
        if let Some((ge, _, ende)) = self.pc.probe.clone() { if self.g.zeit > ende { hz_zurueck(&ge); self.pc.probe = None; self.g.sag("Die alte Bildrate ist wieder eingestellt.", true); } }
        // ---- Reiter der Bauteile
        let mut t = teil;
        Frame::new().fill(kartenfarbe(ui)).stroke(ui.visuals().widgets.noninteractive.bg_stroke).corner_radius(11).inner_margin(Margin { left: 6, right: 6, top: 6, bottom: 2 }).show(ui, |ui| { ui.set_width(ui.available_width()); reiter(ui, &mut t, &TEILE); });
        if t != teil { self.seite = Seite::Pc(t, 0); }
        ui.add_space(4.0);
        if teil == Teil::Alle { return rollen(ui, |ui| self.pc_alle(ui, &d)); }
        let hw = |g: &str| self.wi.hw.da.iter().flatten().find(|x| x.g == g).map(|x| x.z.iter().filter(|z| z.0 != "Modell").map(|z| z.1.clone()).next().unwrap_or_default()).unwrap_or_default();
        let (b, n, u) = match teil {
            Teil::Cpu => (Bild::Cpu, "CPU", format!("{}{}", d.cpu_name.trim(), { let k = hw("Prozessor"); if k.is_empty() { k } else { format!(", {k}") } })),
            Teil::Gpu => (Bild::Gpu, "GPU", d.gpus.iter().rev().map(|g| g.name.clone()).collect::<Vec<_>>().join(" und ")),
            Teil::Ram => (Bild::Ram, "RAM", format!("{} Arbeitsspeicher", gib(d.ram_ges))),
            Teil::Strom => (Bild::Akku, "Strom & Akku", "Energiemodi, Laden, Verbrauch und wer am Akku saugt.".into()),
            Teil::Platten => (Bild::Nvme, "Festplatten", format!("{} {}", d.ssds.len(), if d.ssds.len() == 1 { "Laufwerk" } else { "Laufwerke" })),
            Teil::Display => (Bild::Schirm, "Display", match self.pc.schirme.da.as_ref().map(|s| s.len()) { Some(1) => "1 Bildschirm".into(), Some(n) => format!("{n} Bildschirme"), None => String::new() }),
            Teil::Luefter => (Bild::Gpu, "Lüfter", "Drehzahlen, volle Drehzahl und eigene Kurven je Energiemodus.".into()),
            _ => (Bild::Mainboard, "Mainboard & Anschlüsse", "BIOS, Lüfter, USB-Geräte und alles, was Windows sonst über den Rechner weiß.".into()),
        };
        ui.horizontal(|ui| { bild_ui(ui, b, vec2(84.0, 50.0)); ui.add_space(4.0); ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 2.0; ui.add_space(2.0); ui.heading(n); let c = schwach(ui); ui.add(Label::new(RichText::new(u).color(c)).truncate()); }); });
        let r = reiter_von(teil);
        let mut s = sub;
        if !r.is_empty() { reiter(ui, &mut s, r); }
        if s != sub { self.seite = Seite::Pc(teil, s); self.pc.gewaehlt = None; }
        match (teil, sub) {
            (_, 1) => self.pc_werte(ui, &d, teil),
            (_, 2) => rollen(ui, |ui| self.te.zeigen(ui, &mut self.g, Some(teil))),
            (Teil::Cpu, _) => rollen(ui, |ui| self.pc_cpu(ui, &d)),
            (Teil::Gpu, _) => rollen(ui, |ui| self.pc_gpu(ui, &d)),
            (Teil::Ram, _) => rollen(ui, |ui| self.pc_ram(ui, &d)),
            (Teil::Strom, 3) => rollen(ui, |ui| self.pc_regler(ui, &d)),
            (Teil::Strom, 4) => { let frei = self.te.frei(); rollen(ui, |ui| self.pc.modi.zeigen(ui, &mut self.g, frei)) }
            (Teil::Strom, _) => rollen(ui, |ui| self.wi.energie(ui, &mut self.g)),
            (Teil::Platten, 5) => self.speicherseite(ui),
            (Teil::Platten, 6) => rollen(ui, |ui| self.pl.zeigen(ui, &mut self.g)),
            (Teil::Platten, 7) => rollen(ui, |ui| self.optim.zeigen(ui, &mut self.g)),
            (Teil::Platten, 8) => self.ret.zeigen(ui, &mut self.g),
            (Teil::Luefter, _) => rollen(ui, |ui| crate::luefter::seite(ui, &mut self.g, &d)),
            (Teil::Platten, _) => rollen(ui, |ui| self.pc_platten(ui, &d)),
            (Teil::Display, _) => rollen(ui, |ui| self.pc_display(ui)),
            _ => rollen(ui, |ui| self.pc_board(ui, &d)),
        }
    }
    /// Speicherverwaltung mit doppelten Dateien, auch vom Menü aus
    pub fn speicherseite(&mut self, ui: &mut Ui) {
        reiter(ui, &mut self.au.reiter, &[(0, "Was belegt den Platz?"), (1, "Doppelte Dateien")]);
        if self.au.reiter == 1 { self.au.doppelte(ui, &mut self.g) } else { self.au.speicher(ui, &mut self.g) }
    }
    fn pc_alle(&mut self, ui: &mut Ui, d: &Daten) {
        let mut los = false;
        kopf_mit(ui, "Mein PC", &format!("Tipp ein Bauteil an. Läuft seit {}.", dauer(d.laufzeit).trim_end_matches('.')), |ui| {
            if haupt_an(ui, self.te.frei() && self.pc.modi.lauf.is_none(), "Alles testen, etwa 10 Min.").on_hover_text("Tempo, Fehlersuche, 3 Minuten volle Last und Latenz nacheinander").clicked() { los = true; }
            if ui.button("Frühere Tests").clicked() { self.te.verlauf = !self.te.verlauf; }
        });
        if los { self.te.alles(d); }
        self.te.laufend(ui, d, &self.g);
        self.te.ergebnis(ui, None);
        if self.te.verlauf { self.te.fruehere(ui, None); }
        let ak = akzent(ui);
        let v = self.pc_kacheln(d, ak);
        let b = spaltenbreite(ui, 4);
        for z in v.chunks(4) { ui.horizontal(|ui| for k in z {
            if wahlkarte(ui, false, None, vec2(b, 224.0), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| { bild_ui(ui, k.b, vec2(80.0, 50.0)); ui.with_layout(Layout::right_to_left(Align::TOP), |ui| marke(ui, &k.marke.0, k.marke.1)); });
                ui.add(Label::new(fett(k.name, 15.5)).truncate());
                let c = schwach(ui);
                ui.add(Label::new(RichText::new(&k.sub).size(12.5).color(c)).truncate());
                ui.add(Label::new(fett(&k.gross, 23.0)).truncate());
                match k.anteil { Some((a, f)) => balken(ui, a, ui.available_width(), 6.0, f), None => ui.add_space(6.0) }
                ui.add(Label::new(RichText::new(&k.klein).size(12.5).color(c)).truncate());
                if k.t == Teil::Strom {
                    // Energiemodus gleich hier umschalten
                    ui.add_space(2.0);
                    let ist = self.g.modus.map(|m| m.windows);
                    let bb = (ui.available_width() - 12.0) / 3.0;
                    ui.horizontal(|ui| { ui.spacing_mut().item_spacing.x = 6.0; for (i, s) in [Sym::Blatt, Sym::Waage, Sym::Blitz].into_iter().enumerate() {
                        let an = ist == Some(i as u8);
                        let (r, a) = ui.allocate_exact_size(vec2(bb, 30.0), Sense::click());
                        let v = ui.visuals();
                        ui.painter().rect(r, 7.0, if an { v.selection.bg_fill } else if a.hovered() { v.widgets.hovered.weak_bg_fill } else { v.widgets.inactive.weak_bg_fill }, if an { Stroke::new(1.5, ak) } else { Stroke::NONE }, StrokeKind::Inside);
                        symbol(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(17.0)), s, ak);
                        let n = crate::vergleich::NAMEN[i];
                        a.widget_info(|| WidgetInfo::selected(Role::Button, true, an, n));
                        if a.on_hover_text(n).on_hover_cursor(CursorIcon::PointingHand).clicked() && !self.g.modus_laeuft { self.g.modus_wunsch = Some(i as u8); }
                    } });
                }
            }).clicked() { self.seite = Seite::Pc(k.t, 0); }
        }); }
        ui.add_space(4.0);
        let b = spaltenbreite(ui, 3);
        ui.horizontal(|ui| for (s, t, u, z) in [(Sym::Muell, "Speicher aufräumen", "Zwischenspeicher, große Ordner und doppelte Dateien", Seite::Pc(Teil::Platten, 5)), (Sym::Waage, "Energiemodi vergleichen", "Misst, was die drei Modi bei dir wirklich bringen", Seite::Pc(Teil::Strom, 4)), (Sym::Netz, "Netzwerk", "Speedtest und wer gerade verbunden ist", Seite::Netzwerk)] {
            if wahlkarte(ui, false, None, vec2(b, 74.0), |ui| { ui.horizontal(|ui| { let c = akzent(ui); sym_ui(ui, s, 24.0, c); ui.add_space(4.0); ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 2.0; ui.label(fett(t, 15.0)); let c = schwach(ui); ui.add(Label::new(RichText::new(u).size(12.5).color(c)).wrap()); }); }); }).clicked() { self.seite = z; }
        });
        ui.add_space(4.0);
        self.te.gesamt(ui, d);
    }
    fn auf_taskmanager(&mut self, was: usize) { self.seite = Seite::Prozesse; self.lv.tab = 1; self.lv.was = was; }
    fn letzter_test(&mut self, ui: &mut Ui, t: Teil) {
        let v = self.te.letzte(t);
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| { ui.set_width(ui.available_width() - 130.0); ui.label(fett("Letzte Tests", 16.0)); if v.is_empty() { leise(ui, "Noch nicht getestet."); } for x in &v { leise(ui, x); } });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if haupt(ui, "Testen").clicked() { self.seite = Seite::Pc(t, 2); });
            });
        });
    }
    fn pc_cpu(&mut self, ui: &mut Ui, d: &Daten) {
        let ak = akzent(ui);
        sensortreiber(ui, &mut self.g, d);
        let b = spaltenbreite(ui, 4);
        let max = |g: &str, n: &str| stat(d, Teil::Cpu, g, n);
        let tm = d.werte.iter().filter(|s| s.w.teil == Teil::Cpu && s.w.gruppe == "Temperaturen" && !s.w.name.starts_with("Abstand")).map(|s| s.max).reduce(f32::max);
        ui.horizontal(|ui| {
            wert_gross(ui, b, "Temperatur", &if d.cpu_temp.is_some() { grad(d.cpu_temp) } else { "unbekannt".into() }, &tm.map(|t| format!("höchstens {t:.0} °C seit dem Start")).unwrap_or("braucht den Sensortreiber".into()), None);
            wert_gross(ui, b, "Auslastung", &format!("{:.0} %", d.cpu), &max("Auslastung", "Alle Kerne").map(|s| format!("im Schnitt {:.0} %", s.schnitt())).unwrap_or_default(), None);
            wert_gross(ui, b, "Takt", &if d.mhz > 0 { format!("{} GHz", zahl(d.mhz as f64 / 1000.0, 2)) } else { "–".into() }, &max("Takt", "Durchschnitt aller Kerne").map(|s| format!("bisher bis {} GHz", zahl(s.max as f64 / 1000.0, 2))).unwrap_or_default(), None);
            wert_gross(ui, b, "Verbrauch", &d.cpu_watt.map(|w| format!("{} W", zahl(w as f64, 1))).unwrap_or("–".into()), &max("Verbrauch", "Gesamter Prozessor").map(|s| format!("bisher bis {:.0} W", s.max)).unwrap_or_default(), None);
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(fett("Verlauf", 16.0)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| legende(ui, &[(ak, "Auslastung"), (SCHLECHT, "Temperatur")])); });
            kurve(ui, &[(&d.v.cpu, ak), (&d.v.cpu_temp, SCHLECHT)], 100.0, vec2(ui.available_width(), 110.0));
            // Bremst er?
            let gr = bremst(d, self.g.modus.is_some_and(|m| m.windows == 0));
            if gr.is_empty() { if d.limit.is_some() || d.basis > 0 { ui.horizontal(|ui| { sym_ui(ui, Sym::Haken, 16.0, GUT); leise(ui, "Der Prozessor wird gerade nicht gebremst."); }); } } else { hinweis(ui, MITTEL, &format!("Der Prozessor wird gerade gebremst: {}.", gr.join(" und "))); }
        });
        let mut auf = false;
        ui.columns(2, |c| {
            karte(&mut c[0], |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett("Kerne", 16.0));
                let gemischt = d.kern_schnell.contains(&true) && d.kern_schnell.contains(&false);
                for (titel, art) in if gemischt { vec![("Schnelle Kerne", Some(true)), ("Sparsame Kerne", Some(false))] } else { vec![("", None)] } {
                    if !titel.is_empty() { leise(ui, titel); }
                    let k: Vec<(usize, f32)> = d.kerne.iter().copied().enumerate().filter(|(i, _)| art.is_none_or(|a| d.kern_schnell.get(*i) == Some(&a))).collect();
                    let voll = ui.available_width();
                    let sp = 8.min(k.len().max(1));
                    let b = (voll - 6.0 * (sp as f32 - 1.0)) / sp as f32;
                    for z in k.chunks(8) { ui.horizontal(|ui| { ui.spacing_mut().item_spacing.x = 6.0; for (i, w) in z {
                        let (r, a) = ui.allocate_exact_size(vec2(b, 40.0), Sense::hover());
                        ui.painter().rect_filled(r, 5.0, ui.visuals().widgets.inactive.weak_bg_fill);
                        let f = if art == Some(false) { BLAU } else { ak };
                        ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - r.height() * w / 100.0), r.max), 5.0, f.gamma_multiply(0.6));
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, format!("{w:.0}"), FontId::proportional(12.0), ui.visuals().override_text_color.unwrap());
                        a.on_hover_text(format!("Faden {}: {w:.0} %{}", i + 1, d.kern_mhz.get(*i).map(|m| format!(", {m} MHz")).unwrap_or_default()));
                    } }); }
                }
                leise(ui, "Auslastung in Prozent. Jeder Kern kann einen oder zwei Fäden rechnen.");
            });
            auf = verbraucher(&mut c[1], &mut self.g, d, "Beansprucht die CPU am meisten", |z| z.cpu, &|w| format!("{} %", zahl(w as f64, 1)));
        });
        if auf { self.auf_taskmanager(0); }
        self.letzter_test(ui, Teil::Cpu);
        self.wi.hw_karten(ui, &["Prozessor"]);
    }
    fn pc_gpu(&mut self, ui: &mut Ui, d: &Daten) {
        for (i, x) in d.gpus.iter().enumerate().rev() {
            karte(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| { ui.label(fett(&x.name, 17.0)); if !x.nvidia && d.gpus.len() > 1 { marke(ui, "sparsam, im Prozessor", BLAU); } if x.schlaf { marke(ui, if x.last < 1.0 { "schläft, spart Akku" } else { "Akkubetrieb" }, GUT); } });
                let mut w = vec![("Auslastung", format!("{:.0} %", x.last))];
                if x.temp.is_some() { w.push(("Temperatur", grad(x.temp))); }
                if let Some(t) = x.watt { w.push(("Verbrauch", format!("{} W", zahl(t as f64, 1)))); }
                if let Some(t) = x.takt { w.push(("Takt", format!("{t} MHz"))); }
                if let Some((b, n)) = x.vram { w.push(("Grafikspeicher", format!("{} / {}", gib(b), gib(n)))); }
                if let Some(b) = x.gemeinsam.filter(|_| x.vram.is_none()) { w.push(("Geliehener RAM", gib(b))); }
                let b = spaltenbreite(ui, w.len().max(4));
                ui.horizontal(|ui| for (t, v) in &w { wert(ui, b, t, v); });
                if let Some(v) = d.v.gpus.get(i) { kurve(ui, &[(&v.0, GUT), (&v.1, SCHLECHT)], 100.0, vec2(ui.available_width(), 90.0)); legende(ui, &[(GUT, "Auslastung"), (SCHLECHT, "Temperatur")]); }
                if !x.einheiten.is_empty() { ui.horizontal_wrapped(|ui| { leise(ui, "Womit beschäftigt:"); for (n, p) in x.einheiten.iter().filter(|e| e.1 >= 0.5) { marke(ui, &format!("{n} {p:.0} %"), BLAU); } if x.einheiten.iter().all(|e| e.1 < 0.5) { leise(ui, "gerade mit nichts"); } }); }
                if !x.bremst.is_empty() && x.last > 20.0 { hinweis(ui, MITTEL, &format!("Die Karte taktet gerade nicht höher: {}. Unter voller Last ist das normal.", x.bremst.join(", "))); }
                ui.add_space(2.0);
                let h = x.info.len().div_ceil(2);
                if h > 0 { ui.columns(2, |c| for (i, (n, w)) in x.info.iter().enumerate() { zeile(&mut c[i / h], n, w); }); }
                if x.schlaf { leise(ui, "Im Akkubetrieb fragt Rigly die Karte nur selten ab, damit sie schlafen kann."); }
            });
        }
        if verbraucher(ui, &mut self.g, d, "Beansprucht die Grafik am meisten", |z| z.gpu, &|w| format!("{} %", zahl(w as f64, 1))) { self.auf_taskmanager(1); }
        self.letzter_test(ui, Teil::Gpu);
        self.wi.hw_karten(ui, &["Grafik"]);
    }
    fn pc_ram(&mut self, ui: &mut Ui, d: &Daten) {
        if let Some(r) = self.pc.standby.as_ref().and_then(|j| j.fertig()) { self.pc.standby = None; match r { Ok(t) => self.g.sag(t, true), Err(e) => self.g.sag(e, false) } }
        let ak = akzent(ui);
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(fett(format!("{} von {} belegt", gib(d.ram_belegt), gib(d.ram_ges)), 18.0));
                if let Some(t) = d.ram_temp { marke(ui, &format!("{t:.0} °C"), BLAU); }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if d.ram.da && ui.add_enabled(self.pc.standby.is_none(), Button::new("Standby leeren")).on_hover_text("Nur nützlich vor einem Test oder wenn ein Spiel ruckelt. Windows muss danach alles neu von der SSD laden.").clicked() {
                    let vor = d.ram.standby;
                    self.pc.standby = Some(Job::start(move |_| standby_leeren().map(|_| format!("Standby-Speicher geleert, es waren {}. Windows füllt ihn nach und nach wieder.", gib(vor)))));
                });
            });
            let teile = if d.ram.da { vec![("Belegt", d.ram_belegt, ak), ("Geändert", d.ram.geaendert, MITTEL), ("Standby", d.ram.standby, BLAU), ("Leer", d.ram.leer, ui.visuals().widgets.inactive.bg_fill)] } else { vec![("Belegt", d.ram_belegt, ak), ("Frei", d.ram_ges.saturating_sub(d.ram_belegt), ui.visuals().widgets.inactive.bg_fill)] };
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
            let ges = teile.iter().map(|t| t.1).sum::<u64>().max(1) as f32;
            let mut x = r.left();
            for (n, w, c) in &teile { let b = r.width() * *w as f32 / ges; let q = Rect::from_min_size(pos2(x, r.top()), vec2((b - 2.0).max(1.0), r.height())); ui.painter().rect_filled(q, 5.0, *c); if b > 90.0 { ui.painter().text(q.center(), Align2::CENTER_CENTER, n, FontId::new(12.5, FontFamily::Name("fett".into())), if *n == "Leer" || *n == "Frei" { ui.visuals().override_text_color.unwrap() } else { Color32::WHITE }); } x += b; }
            ui.horizontal(|ui| for (n, w, c) in &teile { let (r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover()); ui.painter().circle_filled(r.center(), 4.5, *c); ui.label(format!("{n} {}", gib(*w))); ui.add_space(8.0); });
            if d.ram.da { leise(ui, "Standby sind Dateien, die Windows auf Vorrat hält. Dieser Teil wird sofort frei, wenn ein Programm Platz braucht."); }
            kurve(ui, &[(&d.v.ram, ak)], 100.0, vec2(ui.available_width(), 80.0));
            if d.ram.da {
                let z = d.ram.zugesagt as f32 / d.ram.zusage_max.max(1) as f32;
                if z > 0.9 { hinweis(ui, MITTEL, "Programme haben fast den ganzen Speicher samt Auslagerungsdatei angefordert. Schließ große Programme, sonst können welche abstürzen."); }
                zeile(ui, "Zugesagt", format!("{} von {}, samt Auslagerungsdatei", gib(d.ram.zugesagt), gib(d.ram.zusage_max)));
                zeile(ui, "Windows-Kern", format!("{} fest, {} auslagerbar", gib(d.ram.kern_fest), gib(d.ram.kern_lose)));
                zeile(ui, "Auslagern", if d.ram.seiten < 50.0 { "kaum, der Speicher reicht".into() } else { format!("{:.0} Seiten je Sekunde", d.ram.seiten) });
            }
        });
        if verbraucher(ui, &mut self.g, d, "Belegt am meisten", |z| z.ram as f32 / (1u64 << 30) as f32, &|w| format!("{} GB", zahl(w as f64, 1))) { self.auf_taskmanager(2); }
        self.letzter_test(ui, Teil::Ram);
        self.wi.hw_karten(ui, &["Arbeitsspeicher"]);
    }
    fn pc_platten(&mut self, ui: &mut Ui, d: &Daten) {
        let ak = akzent(ui);
        let hoch = |s: &Ssd| s.mehr.len() + 8;
        for z in d.ssds.chunks(2) { ui.columns(2, |c| for (i, s) in z.iter().enumerate() { karte(&mut c[i], |ui| {
            ui.set_width(ui.available_width());
            let _ = hoch(s);
            ui.horizontal(|ui| {
                bild_ui(ui, match s.art.as_str() { "NVMe" => Bild::Nvme, "USB" => Bild::Stick, "SD-Karte" => Bild::Sd, _ => Bild::Ssd }, vec2(74.0, 44.0));
                ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 2.0; ui.add(Label::new(fett(&s.name, 15.5)).truncate()); leise(ui, [s.art.clone(), gr_dez(s.groesse)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")); });
            });
            if s.warnung { hinweis(ui, SCHLECHT, "Das Laufwerk meldet ein Problem. Bitte Daten sichern!"); }
            match s.gesund { Some(x) => { ui.horizontal(|ui| { ui.label("Gesundheit"); ui.label(fett(format!("{x:.0} %"), 15.0)); }); balken(ui, x / 100.0, ui.available_width(), 9.0, if x < 20.0 { SCHLECHT } else if x < 50.0 { MITTEL } else { GUT }); } None => { leise(ui, "Dieses Laufwerk gibt keine Restlebensdauer aus."); } }
            if s.temp.is_some() { zeile(ui, "Temperatur", grad(s.temp)); }
            if let Some(t) = d.platten.iter().find(|p| p.nr == s.nr) { zeile(ui, "Gerade", format!("liest {}, schreibt {}, {:.0} % beschäftigt", tempo(t.lesen), tempo(t.schreiben), t.aktiv)); }
            if let Some(x) = s.geschrieben { zeile(ui, "Geschrieben", gr_dez(x)); }
            if let Some(x) = s.gelesen { zeile(ui, "Gelesen", gr_dez(x)); }
            if let Some(x) = s.stunden { zeile(ui, "Betriebsstunden", format!("{x} h")); }
            if let Some(x) = s.starts { zeile(ui, "Eingeschaltet", format!("{x}-mal")); }
            if let Some(x) = s.fehler { zeile(ui, "Datenfehler", x.to_string()); }
            for (n, w) in &s.mehr { zeile(ui, n, w); }
        }); }); }
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            let (l, s) = d.platten.iter().fold((0.0, 0.0), |a, p| (a.0 + p.lesen, a.1 + p.schreiben));
            ui.horizontal(|ui| { ui.label(fett("Gerade gelesen und geschrieben", 16.0)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| legende(ui, &[(BLAU, &format!("Schreiben {}", tempo(s))), (ak, &format!("Lesen {}", tempo(l)))])); });
            let max = d.v.lesen.iter().chain(&d.v.schreiben).copied().fold(5e6, f32::max);
            kurve(ui, &[(&d.v.lesen, ak), (&d.v.schreiben, BLAU)], max, vec2(ui.available_width(), 90.0));
        });
        let mut auf = false;
        ui.columns(2, |c| {
            karte(&mut c[0], |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett("Platz", 16.0));
                for v in &d.volumen { let b = 1.0 - v.frei as f32 / v.ges.max(1) as f32; ui.label(format!("{} {}", v.pfad.trim_end_matches('\\'), v.name)); balken(ui, b, ui.available_width(), 9.0, ampel(b * 100.0, 80.0, 92.0)); leise(ui, format!("{} frei von {}", gr(v.frei), gr(v.ges))); }
                if ui.button("Speicher aufräumen").clicked() { self.seite = Seite::Pc(Teil::Platten, 5); }
            });
            auf = verbraucher(&mut c[1], &mut self.g, d, "Liest und schreibt am meisten", |z| z.io as f32 / 1e6, &|w| format!("{} MB/s", zahl(w as f64, 1)));
        });
        if auf { self.auf_taskmanager(3); }
        self.letzter_test(ui, Teil::Platten);
        self.wi.hw_karten(ui, &["Laufwerke"]);
    }
    fn pc_display(&mut self, ui: &mut Ui) {
        if let Some((_, hz, ende)) = self.pc.probe.clone() {
            let rest = (ende - self.g.zeit).ceil().max(0.0);
            karte(ui, |ui| { ui.set_width(ui.available_width()); ui.horizontal(|ui| {
                ui.vertical(|ui| { ui.set_width(ui.available_width() - 260.0); ui.label(fett(format!("Siehst du das Bild mit {hz} Hz?"), 16.0)); leise(ui, format!("Ohne Bestätigung stellt Rigly in {rest:.0} Sekunden zurück.")); });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if haupt(ui, "Behalten").clicked() { if let Some((g, h, _)) = self.pc.probe.take() { match hz_setzen(&g, h, true) { Ok(_) => self.g.sag(format!("{h} Hz sind jetzt fest eingestellt."), true), Err(e) => self.g.sag(e, false) } self.pc.schirm_zeit = -99.0; } }
                    if ui.button("Zurück").clicked() { if let Some((g, ..)) = self.pc.probe.take() { hz_zurueck(&g); } self.pc.schirm_zeit = -99.0; }
                });
            }); });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        if let Some(f) = &self.pc.schirme.fehler { fehler(ui, f); }
        let v = self.pc.schirme.da.clone().unwrap_or_default();
        if v.is_empty() && self.pc.schirme.laeuft() { ui.spinner(); }
        for s in v.iter().filter(|s| unter_max(s)) { karte(ui, |ui| { ui.set_width(ui.available_width()); ui.horizontal(|ui| {
            ui.vertical(|ui| { ui.set_width(ui.available_width() - 190.0); ui.label(fett(format!("„{}“ könnte flüssiger laufen", s.name), 16.0)); leise(ui, format!("Eingestellt sind {:.0} Hz, möglich sind {} Hz. Im Akkubetrieb kostet das etwas mehr Strom.", s.hz, s.hz_max)); });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if haupt_an(ui, self.pc.probe.is_none(), &format!("Auf {} Hz stellen", s.hz_max)).clicked() { match hz_setzen(&s.geraet, s.hz_max, false) { Ok(_) => { self.pc.probe = Some((s.geraet.clone(), s.hz_max, self.g.zeit + 15.0)); self.pc.schirm_zeit = -99.0; } Err(e) => self.g.sag(e, false) } });
        }); }); }
        for z in v.chunks(2) { ui.columns(2, |c| for (i, s) in z.iter().enumerate() { karte(&mut c[i], |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.add(Label::new(fett(&s.name, 16.0)).truncate()); if s.haupt && v.len() > 1 { let c = akzent(ui); marke(ui, "Hauptbildschirm", c); } });
            if let Some(z) = s.zoll { zeile(ui, "Größe", format!("{} Zoll", zahl(z as f64, 1))); }
            zeile(ui, "Auflösung", format!("{} × {}{}", s.b, s.h, s.skal.map(|x| format!(", Skalierung {x} %")).unwrap_or_default()));
            if let (Some(z), true) = (s.zoll, s.b > 0) { zeile(ui, "Schärfe", format!("{:.0} Pixel je Zoll", ((s.b as f32).powi(2) + (s.h as f32).powi(2)).sqrt() / z)); }
            zeile(ui, "Bildrate", if unter_max(s) { format!("{:.0} Hz, möglich sind {} Hz", s.hz, s.hz_max) } else { format!("{:.0} Hz, das Maximum", s.hz) });
            if let Some(b) = s.bit { zeile(ui, "Farbtiefe", format!("{b} Bit je Farbe")); }
            zeile(ui, "HDR", match s.hdr { Some(true) => "an", Some(false) => "möglich, aus", None => "nicht möglich" });
            zeile(ui, "Anschluss", &s.anschluss);
            zeile(ui, "Hängt an", &s.karte);
            if let Some(j) = s.jahr { zeile(ui, "Baujahr", j.to_string()); }
            ui.horizontal(|ui| { if ui.button("Auf Pixelfehler testen").clicked() { pixeltest(s); } });
        }); }); }
        ui.horizontal(|ui| { if ui.button("Windows-Anzeigeeinstellungen").clicked() { oeffnen("ms-settings:display"); } if ui.button("Neu laden").clicked() { self.pc.schirm_zeit = -99.0; } });
        leise(ui, "Bei OLED-Bildschirmen beugen der dunkle Modus und eine kurze Abschaltzeit Einbrennen vor. Die Zeit stellst du unter „Strom & Akku“, „Regler“ ein.");
    }
    fn pc_board(&mut self, ui: &mut Ui, d: &Daten) {
        let l: Vec<&Stat> = d.werte.iter().filter(|s| s.w.teil == Teil::Board && matches!(s.w.gruppe.as_str(), "Lüfter" | "Temperaturen") && s.w.w > 0.0).collect();
        if !l.is_empty() {
            let b = spaltenbreite(ui, 4);
            for z in l.chunks(4).take(2) { ui.horizontal(|ui| for s in z { wert_gross(ui, b, &s.w.name, &s.text(s.w.w), &format!("bisher {} bis {}", s.text(s.min), s.text(s.max)), None); }); }
        } else { leise(ui, "Dieser Rechner meldet keine Lüfterdrehzahl und keine Mainboard-Temperaturen. Bei Laptops ist das üblich."); }
        let schlecht: Vec<crate::treiber::Geraet> = self.up.ger.da.iter().flatten().filter(|g| g.code != 0 && g.code != 45).cloned().collect();
        if !schlecht.is_empty() { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(fett("Geräte mit Problem", 16.0)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button("Zu den Treibern").clicked() { self.up.tab = 2; self.seite = Seite::Updates; }); });
            for g in &schlecht { ui.horizontal(|ui| { sym_ui(ui, Sym::Warnung, 16.0, MITTEL); ui.add(Label::new(format!("{}: {}", g.name(), geraetefehler(g.code))).wrap()); }); }
        }); }
        ui.columns(2, |c| {
            karte(&mut c[0], |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett(format!("USB-Geräte ({})", self.usb.len()), 16.0));
                if self.usb.is_empty() { leise(ui, "Windows sieht gerade kein USB-Gerät."); }
                for (id, n) in &self.usb { ui.horizontal(|ui| { let c = schwach(ui); sym_ui(ui, if n.to_lowercase().contains("bluetooth") { Sym::Bluetooth } else { Sym::Usb }, 16.0, c); ui.add(Label::new(if n.is_empty() { id } else { n }).truncate()).on_hover_text(id); }); }
                leise(ui, "Steckst du ein Gerät an und es taucht hier nach ein paar Sekunden nicht auf, bekommt Windows keinen Kontakt: anderes Kabel oder anderen Anschluss probieren.");
            });
            self.wi.hw_karten(&mut c[1], &["Gerät", "Windows"]);
        });
        self.wi.hw_karten(ui, &["Ton", "Netzwerk"]);
        ui.horizontal(|ui| {
            if ui.button("Neu laden").clicked() { self.wi.hw_neu(); }
            if let Some(v) = &self.wi.hw.da { if ui.button("Alles kopieren").on_hover_text("Alle Angaben über den Rechner als Text").clicked() {
                ui.ctx().copy_text(v.iter().map(|h| format!("{}\n{}", h.g, h.z.iter().map(|z| format!("  {}: {}", z.0, z.1)).collect::<Vec<_>>().join("\n"))).collect::<Vec<_>>().join("\n\n"));
                self.g.sag("Hardware-Liste kopiert.", true);
            } }
        });
    }
    /// Jeder Messwert mit jetzt, niedrigstem, höchstem und mittlerem Wert
    fn pc_werte(&mut self, ui: &mut Ui, d: &Daten, teil: Teil) {
        let v: Vec<&Stat> = d.werte.iter().filter(|s| s.w.teil == teil).collect();
        ui.horizontal(|ui| {
            leise(ui, format!("{} Messwerte seit dem Start von Rigly. Klick auf eine Zeile zeigt den Verlauf.", v.len()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Als Datei speichern").clicked() { if let Some(p) = rfd::FileDialog::new().set_file_name("Messwerte.csv").add_filter("Tabelle", &["csv"]).save_file() {
                    let z = |x: f32, s: &Stat| zahl(x as f64, s.w.nk);
                    let t = format!("\u{feff}Gruppe;Messwert;Einheit;Jetzt;Niedrigster;Höchster;Schnitt\r\n{}", v.iter().map(|s| format!("{};{};{};{};{};{};{}\r\n", s.w.gruppe.replace(';', ","), s.w.name.replace(';', ","), s.w.einheit, z(s.w.w, s), z(s.min, s), z(s.max, s), z(s.schnitt(), s))).collect::<String>());
                    match std::fs::write(&p, t) { Ok(_) => self.g.sag("Messwerte gespeichert.", true), Err(e) => self.g.sag(e.to_string(), false) }
                } }
                if ui.button("Zurücksetzen").on_hover_text("Niedrigste, höchste und mittlere Werte neu beginnen").clicked() { self.g.live.werte_neu.store(true, std::sync::atomic::Ordering::Relaxed); }
            });
        });
        if d.sensor_status == "treiber" && matches!(teil, Teil::Cpu | Teil::Board) { hinweis(ui, BLAU, "Mit dem Sensortreiber kämen hier Temperatur, Spannung und Watt je Kern dazu. Einrichten kannst du ihn bei der CPU unter „Überblick“."); }
        if v.is_empty() { leise(ui, "Dieser Rechner meldet hier nichts."); return; }
        if let Some(s) = self.pc.gewaehlt.as_ref().and_then(|k| v.iter().find(|s| &s.schluessel() == k)) { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(fett(format!("{}: {}", s.w.name, s.text(s.w.w)), 15.0)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| leise(ui, "letzte 2 Minuten")); });
            // zwischen niedrigstem und höchstem Wert spreizen, sonst sieht man bei Spannungen nur einen Strich
            let (a, b) = s.v.iter().fold((f32::MAX, f32::MIN), |x, y| (x.0.min(*y), x.1.max(*y)));
            let sp = ((b - a) * 1.2).max(0.0001);
            let k = s.v.iter().map(|x| (x - a) / sp * 100.0 + 6.0).collect();
            let c = akzent(ui);
            kurve(ui, &[(&k, c)], 112.0, vec2(ui.available_width(), 80.0));
            leise(ui, format!("Bereich {} bis {}", s.text(a), s.text(b)));
        }); }
        let mut z: Vec<(Option<&Stat>, &str)> = vec![];
        for s in &v { if z.last().is_none_or(|x| x.1 != s.w.gruppe) { z.push((None, &s.w.gruppe)); } z.push((Some(s), &s.w.gruppe)); }
        let sp = |r: Rect, i: usize| r.right() - 14.0 - (3 - i) as f32 * 118.0;
        let f = |ui: &Ui| ui.visuals().override_text_color.unwrap();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let c = schwach(ui);
        ui.painter().text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, "Messwert", FontId::proportional(12.5), c);
        for (i, t) in ["Jetzt", "Niedrigster", "Höchster", "Schnitt"].iter().enumerate() { ui.painter().text(pos2(sp(r, i), r.center().y), Align2::RIGHT_CENTER, *t, FontId::proportional(12.5), c); }
        ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 26.0, z.len(), |ui, n| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in n {
                let (s, g) = z[i];
                let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), if s.is_some() { Sense::click() } else { Sense::hover() });
                let p = ui.painter().clone();
                let Some(s) = s else { p.rect_filled(r, 4.0, ui.visuals().widgets.inactive.weak_bg_fill); p.text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, g, FontId::new(13.0, FontFamily::Name("fett".into())), f(ui)); continue };
                let k = s.schluessel();
                let an = self.pc.gewaehlt.as_ref() == Some(&k);
                if an { p.rect_filled(r, 4.0, ui.visuals().selection.bg_fill); } else if a.hovered() { p.rect_filled(r, 4.0, ui.visuals().widgets.hovered.weak_bg_fill); }
                p.with_clip_rect(Rect::from_min_max(r.min, pos2(sp(r, 0) - 84.0, r.bottom()))).text(r.left_center() + vec2(22.0, 0.0), Align2::LEFT_CENTER, &s.w.name, FontId::proportional(13.5), f(ui));
                for (j, x) in [s.w.w, s.min, s.max, s.schnitt()].into_iter().enumerate() {
                    let t = if s.w.einheit == "ja" && j == 3 { format!("{:.0} % der Zeit", x * 100.0) } else { s.text(x) };
                    p.text(pos2(sp(r, j), r.center().y), Align2::RIGHT_CENTER, t, if j == 0 { FontId::new(13.5, FontFamily::Name("fett".into())) } else { FontId::proportional(13.5) }, if j == 0 { f(ui) } else { schwach(ui) });
                }
                a.widget_info(|| WidgetInfo::labeled(Role::Button, true, &s.w.name));
                if a.clicked() { self.pc.gewaehlt = if an { None } else { Some(k) }; }
            }
        });
    }
    /// Ladegrenze, Deckel, Bildschirm- und Schlafzeiten, Herunterfahren und automatischer Moduswechsel
    fn pc_regler(&mut self, ui: &mut Ui, d: &Daten) {
        use crate::laptop::*;
        self.pc.regler.pruef();
        if self.pc.regler.nie() { self.pc.regler.start(|_| regler()); }
        self.pc.grenze.pruef();
        if self.pc.grenze.nie() { self.pc.grenze.start(|_| Ok(grenze())); }
        if let Some(r) = self.pc.regler_job.as_ref().and_then(|j| j.fertig()) { self.pc.regler_job = None; match r { Ok(x) => self.pc.regler.da = Some(x), Err(e) => { self.g.sag(e, false); self.pc.regler.start(|_| regler()); } } }
        if let Some(r) = self.pc.grenze_job.as_ref().and_then(|j| j.fertig()) { self.pc.grenze_job = None; match r { Ok(x) => { self.pc.grenze.da = Some(Some(x)); self.g.sag("Ladegrenze übernommen.", true); } Err(e) => { self.g.sag(e, false); self.pc.grenze.start(|_| Ok(grenze())); } } }
        let mut gespeichert = false;
        // ---- Ladegrenze
        if d.akku.is_some() { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(fett("Akku schonen", 16.0)); if self.pc.grenze_job.is_some() || self.pc.grenze.laeuft() { ui.spinner(); } });
            let frei = self.pc.grenze_job.is_none();
            let mut neu = None;
            match self.pc.grenze.da {
                Some(Some(Grenze::Fest { an })) => {
                    let mut x = an;
                    if ui.add_enabled(frei, Checkbox::new(&mut x, "Nicht ganz voll laden")).changed() { neu = Some(Grenze::Fest { an: x }); }
                    leise(ui, "Der Laptop hört dann je nach Modell bei etwa 60 oder 80 % auf zu laden und läuft am Netzteil vom Netzstrom. Das schont den Akku, wenn er meist angesteckt ist. Die Grenze gibt Lenovo fest vor.");
                }
                Some(Some(Grenze::Frei { bis })) => {
                    if self.pc.bis == 0 { self.pc.bis = bis.unwrap_or(80); }
                    ui.horizontal(|ui| {
                        ui.label("Laden bis");
                        ui.add(Slider::new(&mut self.pc.bis, 50..=95).suffix(" %"));
                        if haupt_an(ui, frei && bis != Some(self.pc.bis), "Übernehmen").clicked() { neu = Some(Grenze::Frei { bis: Some(self.pc.bis) }); }
                        if ui.add_enabled(frei && bis.is_some(), Button::new("Aus, ganz voll laden")).clicked() { neu = Some(Grenze::Frei { bis: None }); }
                    });
                    leise(ui, match bis { Some(b) => format!("Aktiv: Der Laptop lädt bis {b} % und fängt erst wieder an, wenn der Akku etwa 10 % darunter liegt. Am Netzteil läuft er vom Netzstrom."), None => "Gerade lädt der Laptop bis 100 %.".into() });
                }
                Some(None) => { leise(ui, if thinkpad() { "Bei ThinkPads stellst du die Ladegrenze in Lenovo Vantage unter „Gerät“, „Energie“ ein. Rigly kann sie hier noch nicht umschalten." } else { "Dieser Laptop bietet Rigly keine Ladegrenze an. Oft gibt es sie im Programm des Herstellers oder im BIOS. Die Erinnerung unten geht trotzdem." }); }
                None => { leise(ui, "wird gelesen …"); }
            }
            if let Some(n) = neu { self.pc.grenze_job = Some(Job::start(move |_| grenze_setzen(n))); }
            ui.add_space(4.0);
            let o = &mut self.g.opt;
            gespeichert |= ui.checkbox(&mut o.lade_melden, "Erinnern, wann ich an- und abstecken soll").changed();
            if o.lade_melden { ui.horizontal(|ui| { ui.label("Anstecken bei"); gespeichert |= ui.add(Slider::new(&mut o.lade_unten, 10..=60).suffix(" %")).changed(); ui.add_space(10.0); ui.label("abstecken bei"); gespeichert |= ui.add(Slider::new(&mut o.lade_oben, 65..=100).suffix(" %")).changed(); }); leise(ui, "Die Meldung kommt unten rechts in Windows. Rigly muss dafür laufen, minimiert reicht."); }
        }); }
        // ---- Zeiten
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(fett("Bildschirm, Energiesparen und Deckel", 16.0)); if self.pc.regler_job.is_some() || self.pc.regler.laeuft() { ui.spinner(); } });
            if let Some(f) = &self.pc.regler.fehler { fehler(ui, f); }
            let Some(alt) = self.pc.regler.da else { return };
            let mut r = alt;
            const MIN: [u32; 13] = [1, 2, 3, 5, 10, 15, 20, 30, 45, 60, 120, 180, 300];
            let zeit = |s: u32| match s { 0 => "nie".to_string(), s if s < 60 => format!("{s} s"), s if s % 3600 == 0 => format!("{} Std.", s / 3600), s => format!("{} Min.", s / 60) };
            let ab = self.pc.regler_job.is_none();
            let akku = d.akku.is_some();
            Grid::new("zeiten").num_columns(3).spacing([30.0, 9.0]).show(ui, |ui| {
                ui.label(""); ui.label(fett("Am Netzteil", 13.5)); if akku { ui.label(fett("Im Akkubetrieb", 13.5)); } ui.end_row();
                let wahl = |ui: &mut Ui, id: &str, x: &mut u32| { ui.add_enabled_ui(ab, |ui| { ComboBox::from_id_salt(id).selected_text(zeit(*x)).width(120.0).show_ui(ui, |ui| { for m in MIN { ui.selectable_value(x, m * 60, zeit(m * 60)); } ui.selectable_value(x, 0, "nie"); }); }); };
                ui.label("Bildschirm aus nach"); wahl(ui, "bn", &mut r.netz.schirm); if akku { wahl(ui, "ba", &mut r.akku.schirm); } ui.end_row();
                ui.label("Energie sparen nach"); wahl(ui, "sn", &mut r.netz.schlaf); if akku { wahl(ui, "sa", &mut r.akku.schlaf); } ui.end_row();
                const D: [&str; 4] = ["nichts tun", "Energie sparen", "Ruhezustand", "herunterfahren"];
                if let (Some(_), Some(_), true) = (r.netz.deckel, r.akku.deckel, akku) {
                    ui.label("Beim Zuklappen");
                    for (id, x) in [("dn", &mut r.netz.deckel), ("da", &mut r.akku.deckel)] { let w = x.as_mut().unwrap(); ui.add_enabled_ui(ab, |ui| { ComboBox::from_id_salt(id).selected_text(D.get(*w as usize).copied().unwrap_or("?")).width(120.0).show_ui(ui, |ui| for (i, t) in D.iter().enumerate() { ui.selectable_value(w, i as u32, *t); }); }); }
                    ui.end_row();
                }
            });
            leise(ui, "Das sind Einstellungen von Windows. Sie gelten sofort und auch ohne Rigly.");
            if r != alt { self.pc.regler.da = Some(r); self.pc.regler_job = Some(Job::start(move |_| regler_setzen(r))); }
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Automatisch herunterfahren", 16.0));
            let o = &mut self.g.opt;
            let mut an = o.aus_nach > 0;
            ui.horizontal(|ui| {
                if ui.checkbox(&mut an, "Herunterfahren, wenn niemand den PC benutzt").changed() { o.aus_nach = if an { 20 } else { 0 }; gespeichert = true; }
                if an { gespeichert |= ui.add(Slider::new(&mut o.aus_nach, 5..=240).logarithmic(true).suffix(" Min.")).changed(); }
            });
            leise(ui, "Rigly warnt eine Minute vorher und wartet bei Downloads, Videos, Kopiervorgängen und viel Rechenlast. Programme mit ungespeicherter Arbeit halten das Herunterfahren an. Rigly muss dafür laufen.");
        });
        if d.akku.is_some() { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Modus automatisch wechseln", 16.0));
            let o = &mut self.g.opt;
            gespeichert |= ui.checkbox(&mut o.auto_modus, "Energiemodus beim An- und Abstecken umschalten").changed();
            if o.auto_modus { ui.horizontal(|ui| for (t, id, x) in [("Am Netzteil", "mn", &mut o.modus_netz), ("Im Akkubetrieb", "ma", &mut o.modus_akku)] { ui.label(t); ComboBox::from_id_salt(id).selected_text(crate::vergleich::NAMEN[*x as usize % 3]).width(140.0).show_ui(ui, |ui| for (i, n) in crate::vergleich::NAMEN.iter().enumerate() { gespeichert |= ui.selectable_value(x, i as u8, *n).changed(); }); ui.add_space(10.0); }); leise(ui, "Rigly muss dafür laufen, minimiert reicht."); }
        }); }
        if gespeichert { self.g.opt.speichern(); }
    }
    #[cfg(feature = "demo")]
    pub fn pc_demo(&mut self) {
        use crate::laptop::*;
        let s = |g: &str, n: &str, z: f32, b, h, hz: f32, m, bit, hdr, a: &str, innen, k: &str, sk| Schirm { geraet: g.into(), name: n.into(), zoll: Some(z), b, h, hz, hz_max: m, bit: Some(bit), hdr, anschluss: a.into(), innen, karte: k.into(), skal: Some(sk), haupt: innen, ort: (0, 0), jahr: Some(2024) };
        self.pc.schirme.da = Some(vec![s("a", "Eingebauter Bildschirm", 15.6, 1920, 1080, 144.0, 144, 8, None, "eingebaut", true, "Intel UHD Graphics", 125), s("b", "Beispiel 27 Zoll", 27.0, 2560, 1440, 60.0, 144, 10, Some(false), "DisplayPort (auch über USB-C)", false, "NVIDIA GeForce RTX 5060 Laptop GPU", 100)]);
        self.pc.regler.da = Some(Regler { netz: Zeiten { deckel: Some(0), schirm: 600, schlaf: 1800 }, akku: Zeiten { deckel: Some(1), schirm: 300, schlaf: 900 } });
        self.pc.grenze.da = Some(Some(Grenze::Frei { bis: Some(80) }));
        self.pc.modi.demo();
        self.usb = ["USB-Eingabegerät", "Beispiel Webcam", "Beispiel Maus", "Bluetooth-Adapter"].iter().map(|n| (r"USB\VID".to_string(), n.to_string())).collect();
        self.pc.gewaehlt = sperre(&self.g.live.d).werte.iter().find(|s| s.w.teil == Teil::Cpu && s.w.gruppe == "Verbrauch").map(|s| s.schluessel());
    }
}
fn unter_max(s: &Schirm) -> bool { s.hz_max as f32 > s.hz + 5.0 }
/// Fehlernummern des Geräte-Managers in Worten
fn geraetefehler(c: u32) -> String { match c { 10 => "startet nicht (Code 10)".into(), 22 => "ist deaktiviert (Code 22)".into(), 28 => "der Treiber fehlt (Code 28)".into(), 31 | 39 => format!("der Treiber lässt sich nicht laden (Code {c})"), 43 => "meldet einen Fehler (Code 43). Oft hilft neu anstecken oder ein anderes Kabel".into(), 14 => "braucht einen Neustart (Code 14)".into(), _ => format!("Problem mit Code {c}") } }
#[cfg(test)]
mod tests {
    #[test]
    fn namen() {
        assert_eq!(super::kurzname("NVIDIA GeForce RTX 5060 Laptop GPU"), "RTX 5060");
        assert_eq!(super::kurzname("Intel(R) Arc(TM) Graphics"), "Intel Arc Graphics");
        for (t, _) in super::TEILE { let r = super::reiter_von(t); assert!(r.is_empty() || r[0].0 == 0); }
    }
}
