//! Seiten mit laufenden Werten: Übersicht, Taskmanager, Sensoren, Netzwerk.
use crate::live::*;
use crate::ui::*;
use crate::util::*;
use crate::{Gemeinsam, Seite};
use eframe::egui::{self, *};
use egui_extras::Column;

#[derive(Default)]
pub struct SeiteLive {
    suche: String,
    sort: Option<(usize, bool)>,
    pub gewaehlt: Option<(u32, u64)>,
    zu: std::collections::HashSet<Art>,
    offen: std::collections::HashSet<u32>,
    verb: Laden<Vec<crate::windows_seite::Verbindung>>,
    netz_suche: String,
}
fn grad(t: Option<f32>) -> String {
    t.map(|t| format!("{t:.0} °C")).unwrap_or("–".into())
}
fn dauer(s: u64) -> String {
    let (t, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    if t > 0 { format!("{t} Tage {h} Std.") } else { format!("{h} Std. {m} Min.") }
}
fn rate(b: f64) -> String {
    format!("{}/s", gr(b as u64))
}
struct Punkt(Color32, String, Option<(Seite, &'static str)>);
fn befund(d: &Daten) -> Vec<Punkt> {
    let mut v = vec![];
    for p in d.prozesse.iter().filter(|p| p.haengt) {
        v.push(Punkt(SCHLECHT, format!("{} reagiert nicht mehr", if p.titel.is_empty() { &p.name } else { &p.titel }), Some((Seite::Prozesse, "Ansehen"))));
    }
    for s in &d.ssds {
        if s.warnung { v.push(Punkt(SCHLECHT, format!("{} meldet ein Problem. Daten sichern!", s.name), Some((Seite::Sensoren, "Ansehen")))); }
        else if s.gesund.is_some_and(|g| g < 20.0) { v.push(Punkt(MITTEL, format!("{} ist fast abgenutzt ({:.0} % übrig)", s.name, s.gesund.unwrap()), Some((Seite::Sensoren, "Ansehen")))); }
        if s.temp.is_some_and(|t| t >= 70.0) { v.push(Punkt(MITTEL, format!("{} ist heiß ({})", s.name, grad(s.temp)), Some((Seite::Sensoren, "Ansehen")))); }
    }
    for x in &d.volumen {
        if x.ges > 20_000_000_000 && (x.frei as f64) < x.ges as f64 * 0.1 {
            v.push(Punkt(MITTEL, format!("Laufwerk {} ist fast voll ({} frei)", x.pfad.trim_end_matches('\\'), gr(x.frei)), Some((Seite::Speicher, "Aufräumen"))));
        }
    }
    if let Some(a) = &d.akku {
        if a.neu_wh > 0.0 && a.jetzt_wh > 0.0 && a.jetzt_wh / a.neu_wh < 0.7 {
            v.push(Punkt(MITTEL, format!("Der Akku fasst nur noch {:.0} % vom Neuzustand", a.jetzt_wh / a.neu_wh * 100.0), Some((Seite::Energie, "Ansehen"))));
        }
    }
    if d.laufzeit > 7 * 86400 {
        v.push(Punkt(BLAU, format!("Windows läuft seit {}. Ein Neustart räumt oft auf.", dauer(d.laufzeit)), None));
    }
    if d.sensor_status == "treiber" {
        v.push(Punkt(BLAU, "Für die genaue CPU-Temperatur fehlt der Sensortreiber".into(), Some((Seite::Sensoren, "Einrichten"))));
    }
    if v.is_empty() {
        v.push(Punkt(GUT, "Alles in Ordnung. Rigly hat nichts Auffälliges gefunden.".into(), None));
    }
    v
}
impl SeiteLive {
    pub fn uebersicht(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        let d = sperre(&g.live.d).clone();
        let pc = std::env::var("COMPUTERNAME").unwrap_or_default();
        kopf(ui, "Übersicht", &format!("{pc} · {} · läuft seit {}", d.cpu_name, dauer(d.laufzeit)));
        if d.takt == 0 {
            ui.spinner();
            return;
        }
        let ak = akzent(ui);
        let gpu = d.gpus.iter().max_by(|a, b| a.temp.is_some().cmp(&b.temp.is_some()).then(a.last.total_cmp(&b.last))).cloned().unwrap_or_default();
        let ram = d.ram_belegt as f32 / d.ram_ges.max(1) as f32 * 100.0;
        ui.columns(3, |c| {
            let kachel = |ui: &mut Ui, t: &str, w: f32, z1: String, z2: String, v: &std::collections::VecDeque<f32>, f: Color32| {
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ring(ui, w / 100.0, 78.0, f, &format!("{w:.0} %"));
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.add_space(6.0);
                            ui.label(fett(t, 15.0));
                            ui.label(z1);
                            let s = schwach(ui);
                            ui.add(Label::new(RichText::new(z2).size(12.5).color(s)).truncate());
                        });
                    });
                    kurve(ui, &[(v, f)], 100.0, vec2(ui.available_width(), 54.0));
                });
            };
            kachel(&mut c[0], "Prozessor", d.cpu, format!("{}{}", if d.temp_grob && d.cpu_temp.is_some() { "ca. " } else { "" }, grad(d.cpu_temp)),
                format!("{}{}", if d.mhz > 0 { format!("{} GHz", zahl(d.mhz as f64 / 1000.0, 2)) } else { String::new() }, d.cpu_watt.map(|w| format!(" · {w:.0} W")).unwrap_or_default()), &d.v.cpu, ak);
            kachel(&mut c[1], "Arbeitsspeicher", ram, format!("{} von {}", gib(d.ram_belegt), gib(d.ram_ges)), d.ram_temp.map(|t| format!("{t:.0} °C")).unwrap_or(format!("{} frei", gib(d.ram_ges.saturating_sub(d.ram_belegt)))), &d.v.ram, BLAU);
            kachel(&mut c[2], "Grafik", gpu.last, grad(gpu.temp), gpu.name.clone(), &d.v.gpu, GUT);
        });
        ui.add_space(4.0);
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Was fällt auf?", 16.0));
            for Punkt(c, t, z) in befund(&d) {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 24.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 5.0, c);
                    ui.label(t);
                    if let Some((s, k)) = z {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button(k).clicked() { g.gehe = Some(s); });
                    }
                });
            }
        });
        ui.columns(2, |c| {
            karte(&mut c[0], |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett("Laufwerke", 16.0));
                for v in &d.volumen {
                    let b = 1.0 - v.frei as f32 / v.ges.max(1) as f32;
                    ui.horizontal(|ui| {
                        ui.label(format!("{} {}", v.pfad.trim_end_matches('\\'), v.name));
                        let s = schwach(ui);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(format!("{} von {} frei", gr(v.frei), gr(v.ges))).color(s)));
                    });
                    balken(ui, b, ui.available_width(), 8.0, ampel(b * 100.0, 80.0, 92.0));
                }
            });
            karte(&mut c[1], |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett("Zustand", 16.0));
                for s in d.ssds.iter().filter(|s| s.gesund.is_some() || s.temp.is_some()) {
                    ui.horizontal(|ui| {
                        ui.add(Label::new(&s.name).truncate());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let Some(x) = s.gesund { marke(ui, &format!("{x:.0} % gesund"), if x < 20.0 { SCHLECHT } else if x < 50.0 { MITTEL } else { GUT }); }
                            ui.label(grad(s.temp));
                        });
                    });
                }
                match &d.akku {
                    Some(a) => {
                        let h = if a.neu_wh > 0.0 { a.jetzt_wh / a.neu_wh * 100.0 } else { 0.0 };
                        ui.horizontal(|ui| {
                            ui.label(format!("Akku {:.0} %", a.prozent));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if h > 0.0 { marke(ui, &format!("{h:.0} % Kapazität"), if h < 60.0 { SCHLECHT } else if h < 75.0 { MITTEL } else { GUT }); }
                                ui.label(match a.watt { Some(w) if w > 0.1 => format!("lädt mit {} W", zahl(w as f64, 1)), Some(w) if w < -0.1 => format!("braucht {} W", zahl(-w as f64, 1)), _ => if a.netz { "am Netz".into() } else { String::new() } });
                            });
                        });
                    }
                    None => { leise(ui, "Kein Akku gefunden."); }
                }
            });
        });
    }

    pub fn prozesse(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        let d = sperre(&g.live.d).clone();
        kopf(ui, "Taskmanager", &format!("{} Prozesse · CPU {:.0} % · {} RAM belegt · CPU {} · GPU {}", d.prozesse.len(), d.cpu, gib(d.ram_belegt), grad(d.cpu_temp), grad(d.gpus.iter().filter_map(|g| g.temp).reduce(f32::max))));
        for p in d.prozesse.iter().filter(|p| p.haengt).take(3) {
            let c = SCHLECHT;
            Frame::new().fill(c.gamma_multiply(0.14)).stroke(Stroke::new(1.0, c.gamma_multiply(0.5))).corner_radius(8).inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(Label::new(format!("{} reagiert nicht mehr", if p.titel.is_empty() { &p.name } else { &p.titel })).truncate());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| if rot(ui, true, "Sofort beenden").clicked() { self.ende(g, &d, p, true); });
                });
            });
        }
        ui.horizontal(|ui| {
            suchfeld(ui, &mut self.suche, "Prozess suchen");
            let sel = self.gewaehlt.and_then(|(p, s)| d.prozesse.iter().find(|x| x.pid == p && x.start == s)).cloned();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let an = sel.as_ref().is_some_and(|p| !kritisch(p));
                if rot(ui, an, "Beenden").clicked() { self.ende(g, &d, sel.as_ref().unwrap(), false); }
                if ui.add_enabled(an, Button::new("Mit Unterprozessen beenden")).clicked() { self.ende(g, &d, sel.as_ref().unwrap(), true); }
                if ui.add_enabled(sel.as_ref().is_some_and(|p| p.exe.is_some()), Button::new("Dateipfad öffnen")).clicked() { zeigen(sel.unwrap().exe.as_ref().unwrap()); }
            });
        });
        let q = self.suche.to_lowercase();
        let mut sort = self.sort.unwrap_or((2, true));
        let mut z = gruppieren(&d.prozesse, &windir().to_string_lossy());
        z.retain(|z| q.is_empty() || z.haupt.titel.to_lowercase().contains(&q) || z.teile.iter().any(|p| p.name.to_lowercase().contains(&q) || p.pid.to_string() == q));
        z.sort_by(|a, b| {
            let o = match sort.0 {
                0 => a.haupt.name.to_lowercase().cmp(&b.haupt.name.to_lowercase()),
                1 => a.haupt.pid.cmp(&b.haupt.pid),
                2 => a.cpu.total_cmp(&b.cpu),
                3 => a.ram.cmp(&b.ram),
                4 => a.io.cmp(&b.io),
                _ => a.gpu.total_cmp(&b.gpu),
            }.then(a.ram.cmp(&b.ram)).then(b.haupt.pid.cmp(&a.haupt.pid));
            if sort.1 { o.reverse() } else { o }
        });
        enum R<'a> { Kopf(Art, usize), Prog(&'a Zeile), Teil(&'a Proz) }
        let mut v = vec![];
        for art in [Art::App, Art::Hintergrund, Art::Windows] {
            let m: Vec<&Zeile> = z.iter().filter(|z| z.art == art).collect();
            if m.is_empty() { continue; }
            v.push(R::Kopf(art, m.len()));
            if self.zu.contains(&art) && q.is_empty() { continue; }
            for x in m {
                v.push(R::Prog(x));
                if x.teile.len() > 1 && self.offen.contains(&x.haupt.pid) { v.extend(x.teile.iter().map(R::Teil)); }
            }
        }
        let ak = akzent(ui);
        let mut ende = None;
        egui_tabelle(ui, "proz", &[Column::remainder().at_least(240.0).clip(true), Column::initial(70.0), Column::initial(90.0), Column::initial(100.0), Column::initial(110.0), Column::initial(80.0)])
            .sense(Sense::click())
            .header(28.0, |mut h| for (i, t) in ["Name", "PID", "CPU", "RAM", "Datenträger", "GPU"].iter().enumerate() { h.col(|ui| sortkopf(ui, t, i, &mut sort, i > 1)); })
            .body(|b| b.rows(28.0, v.len(), |mut r| {
                let (p, teil, anz, w) = match &v[r.index()] {
                    R::Kopf(art, n) => {
                        let auf = !self.zu.contains(art);
                        r.col(|ui| { pfeil(ui, auf); ui.label(fett(format!("{} ({n})", match art { Art::App => "Apps", Art::Hintergrund => "Hintergrundprozesse", Art::Windows => "Windows-Prozesse" }), 14.5).color(ak)); });
                        for _ in 0..5 { r.col(|_| {}); }
                        if r.response().on_hover_cursor(CursorIcon::PointingHand).clicked() { if auf { self.zu.insert(*art); } else { self.zu.remove(art); } }
                        return;
                    }
                    R::Prog(z) => (&z.haupt, false, z.teile.len(), (z.cpu, z.ram, z.io, z.gpu)),
                    R::Teil(p) => (*p, true, 1, (p.cpu, p.ram, p.lesen + p.schreiben, p.gpu)),
                };
                r.set_selected(self.gewaehlt == Some((p.pid, p.start)));
                let heiss = |ui: &mut Ui, a: f32, t: String| {
                    if a > 0.01 { ui.painter().rect_filled(ui.max_rect().expand2(vec2(4.0, 3.0)), 0.0, ak.gamma_multiply((a * 0.5).min(0.45))); }
                    ui.label(t);
                };
                r.col(|ui| {
                    ui.add_space(if teil { 38.0 } else { 14.0 });
                    if anz > 1 {
                        let auf = self.offen.contains(&p.pid);
                        if pfeil(ui, auf).clicked() { if auf { self.offen.remove(&p.pid); } else { self.offen.insert(p.pid); } }
                    } else if !teil { ui.add_space(20.0); }
                    if p.haengt { marke(ui, "reagiert nicht", SCHLECHT); }
                    ui.label(if anz > 1 { format!("{} ({anz})", p.name) } else { p.name.clone() });
                    if !p.titel.is_empty() && !teil { let c = schwach(ui); ui.add(Label::new(RichText::new(&p.titel).size(12.5).color(c)).truncate()); }
                });
                r.col(|ui| { leise(ui, p.pid.to_string()); });
                r.col(|ui| heiss(ui, w.0 / 40.0, format!("{} %", zahl(w.0 as f64, 1))));
                r.col(|ui| heiss(ui, w.1 as f32 / d.ram_ges.max(1) as f32 * 4.0, gib(w.1)));
                r.col(|ui| heiss(ui, w.2 as f32 / 1e8, if w.2 == 0 { "0".into() } else { rate(w.2 as f64) }));
                r.col(|ui| heiss(ui, w.3 / 100.0, format!("{:.0} %", w.3)));
                let a = r.response();
                if a.clicked() || a.secondary_clicked() { self.gewaehlt = Some((p.pid, p.start)); }
                a.context_menu(|ui| {
                    ui.set_min_width(210.0);
                    if ui.add_enabled(!kritisch(p), Button::new("Beenden")).clicked() { ende = Some((p.clone(), !teil && anz > 1)); ui.close(); }
                    if ui.add_enabled(!kritisch(p), Button::new("Mit Unterprozessen beenden")).clicked() { ende = Some((p.clone(), true)); ui.close(); }
                    if let Some(e) = &p.exe {
                        if ui.button("Dateipfad öffnen").clicked() { zeigen(e); ui.close(); }
                        if ui.button("Pfad kopieren").clicked() { ui.ctx().copy_text(e.display().to_string()); ui.close(); }
                    }
                });
            }));
        self.sort = Some(sort);
        if let Some((p, b)) = ende { self.ende(g, &d, &p, b); }
    }
    fn ende(&mut self, g: &mut Gemeinsam, d: &Daten, p: &Proz, mit: bool) {
        let v = if mit { baum(&d.prozesse, p.pid) } else { vec![p.clone()] };
        let n = v.len();
        let t = format!("{} wird sofort beendet{}. Nicht gespeicherte Änderungen gehen verloren.", p.name, if n > 1 { format!(", samt {} Unterprozessen", n - 1) } else { String::new() });
        g.frag("Prozess beenden?", t, "Beenden", true, move |g| match beenden(&v) {
            Ok(n) => g.sag(if n == 1 { "Prozess beendet.".to_string() } else { format!("{n} Prozesse beendet.") }, true),
            Err(e) => g.sag(e, false),
        });
    }

    pub fn sensoren(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        let d = sperre(&g.live.d).clone();
        kopf(ui, "Sensoren & Zustand", "Temperaturen, Takt, Lüfter und SSD-Gesundheit.");
        if d.sensor_status != "ok" {
            let treiber = d.sensor_status == "treiber";
            karte(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett(if treiber { "CPU-Sensoren freischalten" } else { "CPU-Sensoren" }, 16.0));
                if treiber {
                    leise(ui, "Windows gibt CPU-Temperatur und Lüfter nur über einen Treiber heraus. Rigly nutzt dafür PawnIO, das auch LibreHardwareMonitor verwendet. Die Einrichtung läuft einmalig über winget. Ohne den Treiber zeigt Rigly, falls vorhanden, nur einen groben Wert vom Mainboard.");
                    if haupt(ui, "Sensortreiber einrichten").clicked() {
                        g.frag("Sensortreiber PawnIO installieren?", "Es wird das Paket „namazso.PawnIO“ aus der winget-Quelle geladen und installiert. Das ist ein signierter Treiber, der beim Auslesen der Sensoren im Windows-Kern läuft. Du kannst ihn später unter „Deinstallieren“ wieder entfernen.", "Installieren", false, |g| {
                            g.befehl("Sensortreiber einrichten", vec![crate::updates::winget("PawnIO installieren", &["install", "--id", "namazso.PawnIO", "-e", "--source", "winget"])]);
                        });
                    }
                } else {
                    leise(ui, if d.sensor_status.is_empty() { "Sensoren starten …" } else { &d.sensor_status });
                }
                if ui.button("Sensoren neu laden").clicked() { g.live.sensor_neu.store(true, std::sync::atomic::Ordering::Relaxed); }
            });
        }
        ui.columns(2, |c| {
            let ak = akzent(&c[0]);
            karte(&mut c[0], |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| { ui.label(fett("Prozessor", 16.0)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(fett(format!("{}{}", if d.temp_grob && d.cpu_temp.is_some() { "ca. " } else { "" }, grad(d.cpu_temp)), 18.0))); });
                kurve(ui, &[(&d.v.cpu, ak), (&d.v.cpu_temp, SCHLECHT)], 100.0, vec2(ui.available_width(), 90.0));
                let s = schwach(ui);
                ui.label(RichText::new("violett: Last in %   rot: Temperatur in °C, letzte 2 Minuten").size(12.0).color(s));
                zeile(ui, "Modell", &d.cpu_name);
                if d.mhz > 0 { zeile(ui, "Takt", format!("{} GHz", zahl(d.mhz as f64 / 1000.0, 2))); }
                if let Some(w) = d.cpu_watt { zeile(ui, "Verbrauch", format!("{} W", zahl(w as f64, 1))); }
                ui.add_space(4.0);
                let n = d.kerne.len().max(1);
                let sp = 8.min(n);
                egui::Grid::new("kerne").spacing([6.0, 5.0]).show(ui, |ui| {
                    let b = (ui.available_width() - 6.0 * sp as f32) / sp as f32;
                    for (i, k) in d.kerne.iter().enumerate() {
                        let (r, a) = ui.allocate_exact_size(vec2(b.max(18.0), 24.0), Sense::hover());
                        ui.painter().rect_filled(r, 4.0, ui.visuals().widgets.inactive.bg_fill);
                        let h = r.height() * k / 100.0;
                        ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - h), r.max), 4.0, ak.gamma_multiply(0.7));
                        a.on_hover_text(format!("Kern {}: {k:.0} %", i + 1));
                        if i % sp == sp - 1 { ui.end_row(); }
                    }
                });
            });
            let ui = &mut c[1];
            for (i, x) in d.gpus.iter().enumerate() {
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| { ui.add(Label::new(fett(&x.name, 16.0)).truncate()); ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(fett(grad(x.temp), 18.0))); });
                    if i == 0 { kurve(ui, &[(&d.v.gpu, GUT), (&d.v.gpu_temp, SCHLECHT)], 100.0, vec2(ui.available_width(), 90.0)); }
                    zeile(ui, "Auslastung", format!("{:.0} %", x.last));
                    if let Some(t) = x.takt { zeile(ui, "Takt", format!("{t} MHz")); }
                    if let Some(w) = x.watt { zeile(ui, "Verbrauch", format!("{} W", zahl(w as f64, 1))); }
                    if let Some((b, t)) = x.vram { zeile(ui, "Grafikspeicher", format!("{} von {}", gib(b), gib(t))); }
                    if let Some(l) = x.luefter { zeile(ui, "Lüfter", format!("{l} %")); }
                });
            }
        });
        ui.columns(2, |c| {
            for (i, s) in d.ssds.iter().enumerate() {
                karte(&mut c[i % 2], |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(Label::new(fett(&s.name, 16.0)).truncate());
                    });
                    ui.horizontal(|ui| {
                        if !s.art.is_empty() { marke(ui, &s.art, BLAU); }
                        marke(ui, &gr(s.groesse), BLAU);
                        if s.warnung { marke(ui, "Warnung vom Laufwerk", SCHLECHT); }
                    });
                    if let Some(x) = s.gesund {
                        ui.horizontal(|ui| { ui.label("Gesundheit"); ui.label(fett(format!("{x:.0} %"), 15.0)); });
                        balken(ui, x / 100.0, ui.available_width(), 9.0, if x < 20.0 { SCHLECHT } else if x < 50.0 { MITTEL } else { GUT });
                    } else {
                        leise(ui, "Dieses Laufwerk gibt keine Restlebensdauer aus.");
                    }
                    if s.temp.is_some() { zeile(ui, "Temperatur", grad(s.temp)); }
                    if let Some(x) = s.geschrieben { zeile(ui, "Geschrieben", gr(x)); }
                    if let Some(x) = s.gelesen { zeile(ui, "Gelesen", gr(x)); }
                    if let Some(x) = s.stunden { zeile(ui, "Betriebsstunden", format!("{x} h")); }
                    if let Some(x) = s.starts { zeile(ui, "Einschaltvorgänge", x.to_string()); }
                    if let Some(x) = s.fehler { zeile(ui, "Datenfehler", x.to_string()); }
                });
            }
        });
        if !d.sensoren.is_empty() {
            karte(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.collapsing(fett(format!("Alle Sensorwerte ({})", d.sensoren.len()), 15.0), |ui| {
                    egui::Grid::new("alle").num_columns(4).striped(true).spacing([24.0, 5.0]).show(ui, |ui| {
                        for s in &d.sensoren {
                            let (art, e, n) = match s.t.as_str() { "Temperature" => ("Temperatur", "°C", 1), "Fan" => ("Lüfter", "U/min", 0), "Power" => ("Leistung", "W", 1), "Clock" => ("Takt", "MHz", 0), "Voltage" => ("Spannung", "V", 3), "Load" => ("Last", "%", 0), "Control" => ("Regelung", "%", 0), "Data" => ("Daten", "GB", 1), "SmallData" => ("Daten", "MB", 0), x => (x, "", 1) };
                            ui.label(&s.g);
                            ui.label(&s.n);
                            leise(ui, art);
                            ui.label(format!("{} {e}", zahl(s.w as f64, n)));
                            ui.end_row();
                        }
                    });
                });
            });
        }
    }

    pub fn netzwerk(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        let d = sperre(&g.live.d).clone();
        kopf(ui, "Netzwerk", "Datenverkehr und welche Programme gerade verbunden sind.");
        let max = d.v.rein.iter().chain(&d.v.raus).copied().fold(10_000.0, f32::max);
        let ak = akzent(ui);
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            let (r, s) = d.netze.iter().fold((0.0, 0.0), |a, n| (a.0 + n.rein, a.1 + n.raus));
            ui.horizontal(|ui| {
                ui.label(fett(format!("Empfangen {}", rate(r)), 15.0).color(ak));
                ui.add_space(16.0);
                ui.label(fett(format!("Gesendet {}", rate(s)), 15.0).color(GUT));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("DNS-Speicher leeren").clicked() { g.befehl("DNS-Speicher leeren", vec![schritt("DNS-Speicher leeren", sys32("ipconfig.exe"), &["/flushdns"])]); }
                    if ui.button("Verbindung prüfen").clicked() {
                        g.befehl("Verbindung prüfen", vec![schritt("Internet (1.1.1.1)", sys32("ping.exe"), &["-n", "8", "1.1.1.1"]), schritt("Namensauflösung", sys32("nslookup.exe"), &["www.microsoft.com"])]);
                    }
                });
            });
            kurve(ui, &[(&d.v.rein, ak), (&d.v.raus, GUT)], max, vec2(ui.available_width(), 80.0));
            for n in d.netze.iter().take(4) {
                ui.horizontal(|ui| {
                    ui.label(&n.name);
                    let c = schwach(ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(format!("seit dem Start {} empfangen, {} gesendet", gr(n.summe_rein), gr(n.summe_raus))).color(c)));
                });
            }
        });
        self.verb.pruef();
        if self.verb.nie() { self.verb.start(|_| crate::windows_seite::verbindungen()); }
        ui.horizontal(|ui| {
            ui.label(fett("Verbindungen", 16.0));
            suchfeld(ui, &mut self.netz_suche, "Programm oder Adresse");
            if ui.button("Neu laden").clicked() { self.verb.start(|_| crate::windows_seite::verbindungen()); }
        });
        if let Some(f) = &self.verb.fehler { hinweis(ui, SCHLECHT, f); }
        let q = self.netz_suche.to_lowercase();
        let v: Vec<_> = self.verb.da.iter().flatten().map(|v| (v, d.prozesse.iter().find(|p| p.pid == v.pid).map(|p| p.name.as_str()).unwrap_or("–"))).filter(|(v, n)| q.is_empty() || n.to_lowercase().contains(&q) || v.fern.contains(&q)).collect();
        egui_tabelle(ui, "verb", &[Column::remainder().at_least(180.0).clip(true), Column::initial(70.0), Column::initial(230.0).clip(true), Column::initial(260.0).clip(true), Column::initial(120.0)])
            .header(26.0, |mut h| for t in ["Programm", "PID", "Hier", "Gegenstelle", "Zustand"] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
            .body(|b| b.rows(24.0, v.len(), |mut r| {
                let (x, n) = v[r.index()];
                r.col(|ui| { ui.label(n); });
                r.col(|ui| { leise(ui, x.pid.to_string()); });
                r.col(|ui| { ui.label(&x.hier); });
                r.col(|ui| { ui.label(&x.fern); });
                r.col(|ui| { ui.label(&x.zustand); });
            }));
    }
}
