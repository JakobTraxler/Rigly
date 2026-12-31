//! Seiten mit laufenden Werten: Übersicht, Taskmanager, Sensoren, Netzwerk.
use crate::live::*;
use crate::ui::*;
use crate::util::*;
use crate::{Gemeinsam, Seite};
use eframe::egui::{self, *};
use egui_extras::Column;
use std::collections::VecDeque;

#[derive(Default)]
pub struct SeiteLive {
    suche: String,
    sort: Option<(usize, bool)>,
    pub gewaehlt: Option<(u32, u64)>,
    zu: std::collections::HashSet<Art>,
    offen: std::collections::HashSet<u32>,
    verb: Laden<Vec<crate::windows_seite::Verbindung>>,
    netz_suche: String,
    pub speed: crate::speed::Speed,
    pub tab: usize,
    pub was: usize,
    takt: u64,
    verlauf: std::collections::HashMap<u32, [std::collections::VecDeque<f32>; 5]>,
}
pub fn grad(t: Option<f32>) -> String {
    t.map(|t| format!("{t:.0} °C")).unwrap_or("–".into())
}
pub fn dauer(s: u64) -> String {
    let (t, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    if t > 0 { format!("{t} Tage {h} Std.") } else { format!("{h} Std. {m} Min.") }
}
pub fn rate(b: f64) -> String {
    format!("{}/s", gr(b as u64))
}
pub struct Punkt(pub Color32, pub String, pub Option<(Seite, &'static str)>);
pub fn befund(d: &Daten) -> Vec<Punkt> {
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
/// Wer braucht wie viel Strom, und was macht ein angestecktes Gerät aus?
pub fn strom_zeile(ui: &mut Ui, d: &Daten) {
    if let Some(p) = d.strom.programme {
        let z = |w: f32| format!("{} W", zahl(w as f64, 0));
        leise(ui, match (d.bilanz.verbrauch, d.strom.rest) {
            (Some(v), Some(r)) => format!("Strom: Laptop {}{}, davon Programme etwa {}, Rest {} (Bildschirm, WLAN, USB, Leerlauf)", if d.bilanz.genau { "" } else { "etwa " }, z(v), z(p), z(r)),
            _ => format!("Strom: Programme zusammen etwa {}", z(p)),
        }).on_hover_text("Rigly teilt die gemessene Leistung von CPU und NVIDIA-Karte nach Auslastung auf die Programme auf. Es sind Schätzwerte.");
    }
    for (_, n, w) in &d.usb {
        use crate::strom::UsbWatt::*;
        match w {
            Misst => leise(ui, format!("USB: {n} angesteckt, Rigly misst …")),
            Watt(w) => ui.label(fett(format!("USB: {n} zieht etwa {} W", zahl(*w as f64, 0)), 14.0)).on_hover_text("So viel mehr braucht der Laptop, seit das Gerät angesteckt ist."),
            Kaum => leise(ui, format!("USB: {n} braucht unter 1 W")),
        };
    }
}
impl SeiteLive {
    pub fn prozesse(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        let d = sperre(&g.live.d).clone();
        kopf(ui, "Taskmanager", &format!("{} Prozesse · CPU {:.0} % · {} RAM belegt · CPU {} · GPU {}", d.prozesse.len(), d.cpu, gib(d.ram_belegt), grad(d.cpu_temp), grad(d.gpus.iter().filter_map(|g| g.temp).reduce(f32::max))));
        reiter(ui, &mut self.tab, &[(0, "Programme"), (1, "Leistung")]);
        if self.tab == 1 { return self.leistung(ui, g, &d); }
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
        strom_zeile(ui, &d);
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
                5 => a.gpu.total_cmp(&b.gpu),
                _ => a.watt.unwrap_or(0.0).total_cmp(&b.watt.unwrap_or(0.0)),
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
        egui_tabelle(ui, "proz", &[Column::remainder().at_least(240.0).clip(true), Column::initial(70.0), Column::initial(90.0), Column::initial(100.0), Column::initial(110.0), Column::initial(70.0), Column::initial(80.0)])
            .sense(Sense::click())
            .header(28.0, |mut h| for (i, t) in ["Name", "PID", "CPU", "RAM", "Datenträger", "GPU", "Strom"].iter().enumerate() { h.col(|ui| sortkopf(ui, t, i, &mut sort, i > 1)); })
            .body(|b| b.rows(28.0, v.len(), |mut r| {
                let (p, teil, anz, w) = match &v[r.index()] {
                    R::Kopf(art, n) => {
                        let auf = !self.zu.contains(art);
                        r.col(|ui| { pfeil(ui, auf); ui.label(fett(format!("{} ({n})", match art { Art::App => "Apps", Art::Hintergrund => "Hintergrundprozesse", Art::Windows => "Windows-Prozesse" }), 14.5).color(ak)); });
                        for _ in 0..6 { r.col(|_| {}); }
                        if r.response().on_hover_cursor(CursorIcon::PointingHand).clicked() { if auf { self.zu.insert(*art); } else { self.zu.remove(art); } }
                        return;
                    }
                    R::Prog(z) => (&z.haupt, false, z.teile.len(), (z.cpu, z.ram, z.io, z.gpu, z.watt)),
                    R::Teil(p) => (*p, true, 1, (p.cpu, p.ram, p.lesen + p.schreiben, p.gpu, p.watt)),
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
                    g.sym.zeigen(ui, &p.exe.as_ref().map(|e| e.display().to_string()).unwrap_or_default(), &p.name, 18.0);
                    if p.haengt { marke(ui, "reagiert nicht", SCHLECHT); }
                    ui.label(if anz > 1 { format!("{} ({anz})", p.name) } else { p.name.clone() });
                    if !p.titel.is_empty() && !teil { let c = schwach(ui); ui.add(Label::new(RichText::new(&p.titel).size(12.5).color(c)).truncate()); }
                });
                r.col(|ui| { leise(ui, p.pid.to_string()); });
                r.col(|ui| heiss(ui, w.0 / 40.0, format!("{} %", zahl(w.0 as f64, 1))));
                r.col(|ui| heiss(ui, w.1 as f32 / d.ram_ges.max(1) as f32 * 4.0, gib(w.1)));
                r.col(|ui| heiss(ui, w.2 as f32 / 1e8, if w.2 == 0 { "0".into() } else { rate(w.2 as f64) }));
                r.col(|ui| heiss(ui, w.3 / 100.0, format!("{:.0} %", w.3)));
                r.col(|ui| match w.4 {
                    Some(x) => heiss(ui, x / 30.0, if x < 0.05 { "0 W".into() } else { format!("{} W", zahl(x as f64, 1)) }),
                    None => { leise(ui, "–").on_hover_text("Rigly kennt die CPU-Leistung noch nicht. Dafür unter „Sensoren & Zustand“ den Sensortreiber einrichten."); }
                });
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
    /// Wer nutzt gerade wie viel? Oben die Bauteile, darunter die Programme als Balken
    fn leistung(&mut self, ui: &mut Ui, g: &mut Gemeinsam, d: &Daten) {
        let z = gruppieren(&d.prozesse, &windir().to_string_lossy());
        // eigener kurzer Verlauf je Programm
        if d.takt != self.takt {
            self.takt = d.takt;
            for x in &z { let v = self.verlauf.entry(x.haupt.pid).or_default(); for (i, w) in [x.cpu, x.gpu, x.ram as f32, x.io as f32, x.watt.unwrap_or(0.0)].into_iter().enumerate() { dazu(&mut v[i], w); } }
            self.verlauf.retain(|p, _| z.iter().any(|x| x.haupt.pid == *p));
        }
        let ak = akzent(ui);
        let io: u64 = d.prozesse.iter().map(|p| p.lesen + p.schreiben).sum();
        let gi = d.gpus.iter().position(|g| g.nvidia).unwrap_or(0);
        let leer = Default::default();
        let gv = d.v.gpus.get(gi).map(|x| &x.0).unwrap_or(&leer);
        let gl = d.gpus.iter().map(|g| g.last).fold(0.0, f32::max);
        let max_io = d.v.io.iter().copied().fold(20e6, f32::max);
        let max_w = d.v.prog_watt.iter().copied().fold(20.0, f32::max);
        const TUERKIS: Color32 = Color32::from_rgb(30, 150, 160);
        let t: [(&str, String, String, &VecDeque<f32>, f32, Color32); 5] = [
            ("Prozessor", format!("{:.0} %", d.cpu), d.cpu_temp.map(|t| format!("{t:.0} °C")).unwrap_or_default(), &d.v.cpu, 100.0, ak),
            ("Grafikkarte", format!("{gl:.0} %"), d.gpus.get(gi).and_then(|g| g.temp).map(|t| format!("{t:.0} °C")).unwrap_or_default(), gv, 100.0, BLAU),
            ("Arbeitsspeicher", gib(d.ram_belegt), format!("von {}", gib(d.ram_ges)), &d.v.ram, 100.0, GUT),
            ("Datenträger", rate(io as f64), "gesamt".into(), &d.v.io, max_io, MITTEL),
            ("Strom", d.strom.programme.map(|w| format!("{} W", zahl(w as f64, 0))).unwrap_or("–".into()), "geschätzt".into(), &d.v.prog_watt, max_w, TUERKIS),
        ];
        let b = spaltenbreite(ui, 5);
        ui.horizontal(|ui| for (i, (n, w, u, v, m, c)) in t.iter().enumerate() {
            if wahlkarte(ui, self.was == i, None, vec2(b, 128.0), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let s = schwach(ui);
                ui.label(RichText::new(*n).size(13.0).color(s));
                ui.horizontal(|ui| { ui.label(fett(w, 18.0)); ui.label(RichText::new(u).size(12.0).color(s)); });
                kurve(ui, &[(v, *c)], *m, vec2(ui.available_width(), 50.0));
            }).clicked() { self.was = i; }
        });
        ui.add_space(6.0);
        let wert = |x: &Zeile| match self.was { 0 => x.cpu, 1 => x.gpu, 2 => x.ram as f32, 3 => x.io as f32, _ => x.watt.unwrap_or(0.0) };
        let text = |w: f32| match self.was { 0 | 1 => format!("{} %", zahl(w as f64, 1)), 2 => gib(w as u64), 3 => rate(w as f64), _ => format!("{} W", zahl(w as f64, 1)) };
        let mut v: Vec<&Zeile> = z.iter().filter(|x| wert(x) > [0.05, 0.05, 1e7, 1.0, 0.05][self.was]).collect();
        v.sort_by(|a, b| wert(b).total_cmp(&wert(a)));
        ui.horizontal(|ui| {
            ui.label(fett(["Wer nutzt den Prozessor?", "Wer nutzt die Grafikkarte?", "Wer belegt den Arbeitsspeicher?", "Wer liest und schreibt?", "Wer braucht Strom?"][self.was], 16.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| leise(ui, "letzte 2 Minuten"));
        });
        if v.is_empty() { leise(ui, if self.was == 4 && d.strom.programme.is_none() { "Rigly kennt die CPU-Leistung noch nicht. Dafür unter „Sensoren & Zustand“ den Sensortreiber einrichten." } else { "Gerade nutzt kein Programm etwas davon." }); }
        let max = v.first().map(|x| wert(x)).unwrap_or(1.0).max(0.001);
        let farbe = t[self.was].5;
        let mut ende = None;
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for x in v.iter().take(40) {
                let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                ui.painter().rect_filled(r, 8.0, if a.hovered() { ui.visuals().widgets.hovered.weak_bg_fill } else { kartenfarbe(ui) });
                let mut k = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 4.0))).layout(Layout::left_to_right(Align::Center)));
                let b = k.available_width();
                g.sym.zeigen(&mut k, &x.haupt.exe.as_ref().map(|e| e.display().to_string()).unwrap_or_default(), &x.haupt.name, 22.0);
                let n = b * 0.27;
                k.allocate_ui_with_layout(vec2(n, 36.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(n); ui.add(Label::new(if x.teile.len() > 1 { format!("{} ({})", x.haupt.name, x.teile.len()) } else { x.haupt.name.clone() }).truncate()).on_hover_text(&x.haupt.titel); });
                balken(&mut k, wert(x) / max, b * 0.34, 10.0, farbe);
                k.allocate_ui_with_layout(vec2(94.0, 36.0), Layout::right_to_left(Align::Center), |ui| { ui.set_min_width(94.0); ui.label(fett(text(wert(x)), 14.5)); });
                if let Some(h) = self.verlauf.get(&x.haupt.pid) { let w = k.available_width(); kurve(&mut k, &[(&h[self.was], farbe)], h[self.was].iter().copied().fold(max * 0.5, f32::max), vec2(w, 32.0)); }
                a.context_menu(|ui| {
                    ui.set_min_width(190.0);
                    if ui.add_enabled(!kritisch(&x.haupt), Button::new("Beenden")).clicked() { ende = Some(x.haupt.clone()); ui.close(); }
                    if let Some(e) = &x.haupt.exe { if ui.button("Dateipfad öffnen").clicked() { zeigen(e); ui.close(); } }
                });
            }
        });
        if let Some(p) = ende { self.ende(g, d, &p, true); }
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
                let voll = ui.available_width();
                egui::Grid::new("kerne").spacing([6.0, 5.0]).show(ui, |ui| {
                    let b = (voll - 6.0 * (sp as f32 - 1.0)) / sp as f32;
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
                    if let Some(v) = d.v.gpus.get(i) { kurve(ui, &[(&v.0, GUT), (&v.1, SCHLECHT)], 100.0, vec2(ui.available_width(), 90.0)); }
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
                        marke(ui, &gr_dez(s.groesse), BLAU);
                        if s.warnung { marke(ui, "Warnung vom Laufwerk", SCHLECHT); }
                    });
                    if let Some(x) = s.gesund {
                        ui.horizontal(|ui| { ui.label("Gesundheit"); ui.label(fett(format!("{x:.0} %"), 15.0)); });
                        balken(ui, x / 100.0, ui.available_width(), 9.0, if x < 20.0 { SCHLECHT } else if x < 50.0 { MITTEL } else { GUT });
                    } else {
                        leise(ui, "Dieses Laufwerk gibt keine Restlebensdauer aus.");
                    }
                    if s.temp.is_some() { zeile(ui, "Temperatur", grad(s.temp)); }
                    if let Some(x) = s.geschrieben { zeile(ui, "Geschrieben", gr_dez(x)); }
                    if let Some(x) = s.gelesen { zeile(ui, "Gelesen", gr_dez(x)); }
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
        kopf(ui, "Netzwerk", "Wie schnell deine Leitung ist und wer sie gerade benutzt.");
        self.speed.zeigen(ui, g);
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
        if let Some(f) = &self.verb.fehler { fehler(ui, f); }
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
