//! Deinstallieren Schritt für Schritt: vorbereiten, suchen, Registry, Dateien, fertig.
use crate::programme::*;
use crate::reg::{self, Ziel};
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use egui_extras::Column;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

const SCHRITTE: [&str; 5] = ["Vorbereiten", "Suchen", "Registry", "Dateien", "Fertig"];
#[derive(Default)]
pub struct Assistent {
    pub prg: Vec<Prg>,
    nur_reste: bool,
    pub schritt: usize,
    tiefe: u8,
    lauf: Option<Job<Ausgang>>,
    pub ausgang: Option<Ausgang>,
    schiefgegangen: Option<String>,
    such: Option<Job<Vec<Rest>>>,
    pub stand: Stand,
    pub reste: Vec<Rest>,
    pub gesucht: bool,
    zu: HashSet<String>,
    weg_reg: Option<Job<(usize, Vec<String>)>>,
    weg_dat: Option<Job<()>>,
    fehler: Option<String>,
    /// gelöscht, übersprungen
    erg_reg: (usize, usize),
    erg_dat: (usize, usize, u64),
    /// Programmliste neu laden
    pub neu: bool,
}
impl Assistent {
    pub fn deinstallieren(v: Vec<Prg>, punkt: bool) -> Self {
        let w = v.clone();
        Self { prg: v, tiefe: 1, lauf: Some(Job::start(move |f| alle_deinstallieren(&w, punkt, f))), ..Default::default() }
    }
    pub fn nur_reste(v: Vec<Prg>) -> Self {
        let mut a = Self { prg: v, nur_reste: true, tiefe: 1, ..Default::default() };
        a.suchen();
        a
    }
    #[cfg(feature = "demo")]
    pub fn demo(v: Vec<Prg>, schritt: usize, reste: Vec<Rest>) -> Self {
        Self { prg: v.clone(), tiefe: 1, schritt, reste, gesucht: true, ausgang: Some(Ausgang { weg: v, offen: vec![] }), erg_reg: (13, 1), erg_dat: (2, 1, 1_200_000_000), ..Default::default() }
    }
    fn ziel(&self) -> Vec<Prg> {
        match &self.ausgang { Some(a) if !a.weg.is_empty() => a.weg.clone(), _ => self.prg.clone() }
    }
    fn suchen(&mut self) {
        self.schritt = 1;
        self.gesucht = false;
        self.fehler = None;
        self.reste.clear();
        self.stand = Default::default();
        let (v, t, s) = (self.ziel(), self.tiefe, self.stand.clone());
        self.such = Some(Job::start(move |f| reste_mehrere(&v, &liste(), t, &s, f)));
    }
    fn name(&self) -> String { if self.prg.len() == 1 { self.prg[0].name.clone() } else { format!("{} Programme", self.prg.len()) } }
    fn pruef(&mut self, g: &mut Gemeinsam) {
        if let Some(r) = self.lauf.as_ref().and_then(|j| j.fertig()) {
            self.lauf = None;
            self.neu = true;
            match r { Ok(a) => self.ausgang = Some(a), Err(e) => self.schiefgegangen = Some(e) }
        }
        if let Some(r) = self.such.as_ref().and_then(|j| j.fertig()) {
            self.such = None;
            match r { Ok(v) => { self.reste = v; self.gesucht = true; } Err(e) => self.fehler = Some(e) }
        }
        if let Some(r) = self.weg_reg.as_ref().and_then(|j| j.fertig()) {
            self.weg_reg = None;
            self.neu = true;
            match r {
                Ok((n, f)) => { self.erg_reg.0 += n; if f.is_empty() { self.fehler = None; } else { g.sag(format!("Nicht alles ließ sich löschen:\n{}", f.join("\n")), false); } self.weiter(3); }
                Err(e) => self.fehler = Some(e),
            }
        }
        if let Some(r) = self.weg_dat.as_ref().and_then(|j| j.fertig()) {
            self.weg_dat = None;
            let weg: Vec<&Rest> = self.reste.iter().filter(|r| r.an && matches!(&r.was, Was::Datei(p) if p.symlink_metadata().is_err())).collect();
            self.erg_dat.0 += weg.len();
            self.erg_dat.2 += weg.iter().map(|r| r.groesse).sum::<u64>();
            self.reste.retain(|r| !matches!(&r.was, Was::Datei(p) if p.symlink_metadata().is_err()));
            match r { Ok(_) => { self.fehler = None; self.weiter(4); } Err(e) => self.fehler = Some(e) }
        }
    }
    /// Zum nächsten Schritt; was offen geblieben ist, zählt als übersprungen
    fn weiter(&mut self, s: usize) {
        self.fehler = None;
        self.schritt = s;
        if s == 3 { self.erg_reg.1 = self.reste.iter().filter(|r| matches!(r.was, Was::Reg(_)) && !r.an).count(); if !self.reste.iter().any(|r| matches!(r.was, Was::Datei(_))) { self.schritt = 4; } }
        if self.schritt == 4 { self.erg_dat.1 = self.reste.iter().filter(|r| matches!(r.was, Was::Datei(_))).count(); }
    }
    /// true = schließen
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) -> bool {
        self.pruef(g);
        let mut zu = false;
        let p0 = self.prg[0].clone();
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(ui.available_height());
            ui.horizontal(|ui| {
                g.sym.zeigen(ui, &p0.icon, &p0.name, 36.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(fett(if self.nur_reste { format!("Reste von {}", self.name()) } else { format!("{} deinstallieren", self.name()) }, 20.0));
                    leise(ui, format!("Schritt {} von 5", self.schritt + 1));
                });
            });
            ui.add_space(6.0);
            self.leiste(ui);
            ui.add_space(8.0);
            let fuss = 48.0;
            let h = ui.available_height() - fuss;
            ui.allocate_ui_with_layout(vec2(ui.available_width(), h), Layout::top_down(Align::LEFT), |ui| {
                ui.set_min_height(h);
                match self.schritt { 0 => self.vorbereiten(ui), 1 => self.suche_zeigen(ui), 2 => self.registry(ui), 3 => self.dateien(ui), _ => self.fertig(ui) }
            });
            ui.add_space(4.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), Layout::right_to_left(Align::Center), |ui| zu = self.knoepfe(ui, g));
        });
        if self.lauf.is_some() || self.such.is_some() || self.weg_reg.is_some() || self.weg_dat.is_some() { ui.ctx().request_repaint_after(std::time::Duration::from_millis(120)); }
        zu
    }
    fn leiste(&self, ui: &mut Ui) {
        let b = spaltenbreite(ui, 5);
        ui.horizontal(|ui| for (i, t) in SCHRITTE.iter().enumerate() {
            let (r, a) = ui.allocate_exact_size(vec2(b, 38.0), Sense::hover());
            a.widget_info(|| WidgetInfo::labeled(Role::Label, true, *t));
            let (an, durch) = (i == self.schritt, i < self.schritt);
            let text = ui.visuals().override_text_color.unwrap();
            ui.painter().rect_filled(r, 7.0, if an { ui.visuals().selection.bg_fill } else { ui.visuals().widgets.inactive.weak_bg_fill });
            let m = r.left_center() + vec2(21.0, 0.0);
            ui.painter().circle_filled(m, 11.0, if durch { GUT } else if an { Color32::from_rgb(103, 76, 196) } else { Color32::from_rgb(116, 119, 138) });
            if durch { symbol(ui.painter(), Rect::from_center_size(m, Vec2::splat(13.0)), Sym::Haken, Color32::WHITE); }
            else { ui.painter().text(m, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::new(12.5, FontFamily::Name("fett".into())), Color32::WHITE); }
            ui.painter().text(m + vec2(20.0, 0.0), Align2::LEFT_CENTER, *t, FontId::new(14.0, if an { FontFamily::Name("fett".into()) } else { FontFamily::Proportional }), if an { text } else { schwach(ui) });
        });
    }
    fn vorbereiten(&mut self, ui: &mut Ui) {
        let punkt = |ui: &mut Ui, s: Sym, c: Color32, t: &str, u: &str| {
            ui.separator();
            ui.horizontal(|ui| { sym_ui(ui, s, 20.0, c); ui.add_space(4.0); ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 2.0; ui.label(fett(t, 14.5)); leise(ui, u); }); });
        };
        let ak = akzent(ui);
        if let Some(j) = &self.lauf {
            let t = sperre(&j.p.text).clone();
            if t.starts_with("Wiederherstellungspunkt") {
                punkt(ui, Sym::Drehen, ak, "Wiederherstellungspunkt wird angelegt …", "Dauert etwa eine Minute. Du kannst ihn überspringen.");
                punkt(ui, Sym::Start, schwach(ui), &format!("Deinstaller von {}", self.name()), "Startet danach von selbst. Folge einfach seinem Fenster.");
            } else {
                punkt(ui, Sym::Start, ak, "Der Deinstaller läuft", &t);
            }
            ui.add_space(4.0);
            // laufender Balken ohne Prozent, weil fremde Deinstaller keinen Stand melden
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            ui.painter().rect_filled(r, 4.0, ui.visuals().widgets.inactive.bg_fill);
            let x = ((ui.input(|i| i.time) * 0.45).fract() as f32) * 1.3 - 0.3;
            ui.painter_at(r).rect_filled(Rect::from_min_size(r.left_top() + vec2(x * r.width(), 0.0), vec2(r.width() * 0.3, 8.0)), 4.0, ak);
        }
        if let Some(e) = &self.schiefgegangen { fehler(ui, e); }
        if let Some(a) = &self.ausgang {
            if !a.weg.is_empty() { hinweis(ui, GUT, &if a.weg.len() == 1 { format!("{} ist deinstalliert. Jetzt noch nach Resten suchen.", a.weg[0].name) } else { format!("{} Programme sind deinstalliert. Jetzt noch nach Resten suchen.", a.weg.len()) }); }
            for (n, w) in &a.offen { fehler(ui, &format!("{n}: {w}")); }
            if a.weg.is_empty() { leise(ui, "Du kannst trotzdem nach Resten suchen. Lösche sie nur, wenn der normale Weg nicht funktioniert."); }
        }
        ui.add_space(8.0);
        ui.label(fett("Danach nach Resten suchen", 15.0));
        let b = spaltenbreite(ui, 3);
        ui.horizontal(|ui| for (i, (t, u)) in [("Sicher", "Nur eindeutige Reste, sehr schnell"), ("Mittel", "Zusätzlich übliche Orte, empfohlen"), ("Gründlich", "Alles absuchen, bitte Funde prüfen")].into_iter().enumerate() {
            let an = self.tiefe == i as u8;
            if wahlkarte(ui, an, None, vec2(b, 76.0), |ui| { ui.horizontal(|ui| { let mut x = an; ui.add_enabled_ui(true, |ui| ui.radio_value(&mut x, true, fett(t, 14.5))); }); leise(ui, u); }).clicked() { self.tiefe = i as u8; }
        });
    }
    fn suche_zeigen(&mut self, ui: &mut Ui) {
        let laeuft = self.such.is_some();
        ui.label(fett(if laeuft { "Rigly durchsucht deinen PC …" } else if self.fehler.is_some() { "Suche beendet" } else { "Suche fertig" }, 16.0));
        let s = sperre(&self.stand);
        ui.add(Label::new(RichText::new(if laeuft { s.ort.as_str() } else { "" }).color(schwach(ui))).truncate());
        let a = self.such.as_ref().and_then(|j| *sperre(&j.p.anteil)).unwrap_or(if laeuft { 0.02 } else { 1.0 });
        let c = akzent(ui);
        balken(ui, a, ui.available_width(), 9.0, c);
        ui.add_space(6.0);
        let b = spaltenbreite(ui, 4);
        ui.horizontal(|ui| for (t, w) in [("Registry-Einträge", s.reg.to_string()), ("Ordner", s.ordner.to_string()), ("Dateien", s.dateien.to_string()), ("Größe", gr(s.groesse))] { wert(ui, b, t, &w); });
        ui.add_space(8.0);
        if let Some(f) = &self.fehler { fehler(ui, f); }
        if !laeuft && self.gesucht && self.reste.is_empty() { return hinweis(ui, GUT, "Keine Reste gefunden. Das Programm hat sauber aufgeräumt."); }
        if s.zuletzt.is_empty() { return; }
        ui.label(fett("Zuletzt gefunden", 15.0));
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| for (r, o, z) in s.zuletzt.iter().rev().take(40) {
            ui.horizontal(|ui| {
                sym_ui(ui, if *r { Sym::Registry } else { Sym::Ordner }, 16.0, c);
                let b = ui.available_width() - 110.0;
                ui.allocate_ui_with_layout(vec2(b, 20.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(b); ui.add(Label::new(o).truncate()); });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| leise(ui, z));
            });
        });
    }
    fn kopfzeile(&mut self, ui: &mut Ui, reg: bool, t: String, u: &str) {
        let gehoert = |r: &Rest| matches!(r.was, Was::Reg(_)) == reg;
        ui.horizontal(|ui| {
            let b = ui.available_width() - 250.0;
            ui.vertical(|ui| { ui.set_width(b); ui.spacing_mut().item_spacing.y = 2.0; ui.label(fett(t, 16.0)); leise(ui, u); });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Keine").clicked() { self.reste.iter_mut().filter(|r| gehoert(r)).for_each(|r| r.an = false); }
                if ui.button("Alle auswählen").clicked() { self.reste.iter_mut().filter(|r| gehoert(r)).for_each(|r| r.an = true); }
            });
        });
        if let Some(f) = &self.fehler { fehler(ui, f); }
        if self.nur_reste || self.ausgang.as_ref().is_some_and(|a| a.weg.is_empty()) { hinweis(ui, MITTEL, "Das Programm ist vielleicht noch installiert. Entferne Reste nur, wenn der normale Deinstaller nicht funktioniert."); }
    }
    fn registry(&mut self, ui: &mut Ui) {
        let n = self.reste.iter().filter(|r| matches!(r.was, Was::Reg(_))).count();
        self.kopfzeile(ui, true, format!("{n} Registry-Einträge gefunden"), "Angehakt ist, was sicher dazugehört. Vor dem Löschen wird alles gesichert.");
        // Baum: Wurzel → Bereich → Eintrag
        let mut baum: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
        for (i, r) in self.reste.iter().enumerate() {
            if let Was::Reg(z) = &r.was { let (a, _) = z.pfad.split_once('\\').unwrap_or((&z.pfad, "")); baum.entry((z.w.name().to_string(), a.to_string())).or_default().push(i); }
        }
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mut letzte = String::new();
            for ((w, a), v) in baum {
                let lang = match w.as_str() { "HKLM" => "HKEY_LOCAL_MACHINE", "HKCU" => "HKEY_CURRENT_USER", x => x }.to_string();
                if letzte != w { self.ast(ui, &w, &lang, 0.0); letzte = w.clone(); }
                if self.zu.contains(&w) { continue; }
                let k = format!(r"{w}\{a}");
                self.ast(ui, &k, &a, 24.0);
                if self.zu.contains(&k) { continue; }
                for i in v {
                    let r = &mut self.reste[i];
                    let Was::Reg(z) = &r.was else { continue };
                    let t = z.pfad.split_once('\\').map(|x| x.1).unwrap_or(&z.pfad);
                    let t = match &z.wert { Some(x) => format!("{t} : {x}"), None => t.to_string() };
                    zeile_rest(ui, r.an, r.sicher, &t, &r.grund, &format!("{} Einträge", r.zahl), Sym::Registry, 48.0).then(|| r.an = !r.an);
                }
            }
        });
    }
    fn ast(&mut self, ui: &mut Ui, k: &str, t: &str, x: f32) {
        ui.horizontal(|ui| {
            ui.add_space(x);
            let auf = !self.zu.contains(k);
            let a = pfeil(ui, auf).clicked() | ui.add(Label::new(RichText::new(t).color(schwach(ui))).sense(Sense::click())).clicked();
            if a { if auf { self.zu.insert(k.into()); } else { self.zu.remove(k); } }
        });
    }
    fn dateien(&mut self, ui: &mut Ui) {
        let idx: Vec<usize> = self.reste.iter().enumerate().filter(|(_, r)| matches!(r.was, Was::Datei(_))).map(|x| x.0).collect();
        let g: u64 = idx.iter().map(|i| self.reste[*i].groesse).sum();
        self.kopfzeile(ui, false, format!("{} Ordner und Dateien gefunden, {}", idx.len(), gr(g)), "Angehakt ist, was sicher dazugehört. Gelöschtes kommt in den Papierkorb.");
        egui_tabelle(ui, "ass_dat", &[Column::exact(34.0), Column::remainder().at_least(260.0).clip(true), Column::initial(210.0).clip(true), Column::initial(80.0), Column::initial(80.0), Column::initial(100.0)])
            .header(26.0, |mut h| for t in ["", "Ort", "Warum", "Dateien", "Größe", ""] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
            .body(|b| b.rows(30.0, idx.len(), |mut r| {
                let x = &mut self.reste[idx[r.index()]];
                let Was::Datei(p) = &x.was else { return };
                r.col(|ui| { ui.checkbox(&mut x.an, ""); });
                r.col(|ui| { if ui.add(Label::new(p.display().to_string()).truncate().sense(Sense::click())).on_hover_text("Klick zeigt den Ort im Explorer").clicked() { zeigen(p); } });
                r.col(|ui| { let c = schwach(ui); ui.add(Label::new(RichText::new(&x.grund).color(c)).truncate()); });
                r.col(|ui| { ui.label(x.zahl.to_string()); });
                r.col(|ui| { ui.label(gr(x.groesse)); });
                r.col(|ui| if x.sicher { marke(ui, "sicher", GUT) } else { marke(ui, "bitte prüfen", MITTEL) });
            }));
    }
    fn fertig(&mut self, ui: &mut Ui) {
        let weg = !self.nur_reste && self.ausgang.as_ref().is_some_and(|a| !a.weg.is_empty());
        let prg: u64 = self.ausgang.iter().flat_map(|a| &a.weg).map(|p| p.groesse).sum();
        ui.vertical_centered(|ui| {
            ui.add_space(14.0);
            let (r, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 32.0, GUT.gamma_multiply(0.18));
            symbol(ui.painter(), r.shrink(17.0), Sym::Haken, GUT);
            ui.label(fett(if weg { let n = self.ausgang.as_ref().map(|a| a.weg.len()).unwrap_or(0); if n == 1 { format!("{} ist entfernt", self.ausgang.as_ref().unwrap().weg[0].name) } else { format!("{n} Programme sind entfernt") } } else { "Reste sind aufgeräumt".into() }, 20.0));
            let ges = if weg { prg } else { 0 } + self.erg_dat.2;
            if ges > 0 { leise(ui, if self.erg_dat.2 > 0 { format!("Etwa {} werden frei, davon {} erst mit dem Leeren des Papierkorbs", gr(ges), gr(self.erg_dat.2)) } else { format!("Etwa {} frei geworden", gr(ges)) }); }
        });
        ui.add_space(10.0);
        let mut z: Vec<(String, String)> = vec![];
        if weg { z.push(("Programm entfernt".into(), if prg > 0 { gr(prg) } else { String::new() })); }
        let mehr = |n: usize| if n > 0 { format!(", {n} übersprungen") } else { String::new() };
        z.push((format!("{} Registry-Einträge gelöscht", self.erg_reg.0), if self.erg_reg.0 > 0 { format!("Sicherung liegt bereit{}", mehr(self.erg_reg.1)) } else { mehr(self.erg_reg.1).trim_start_matches(", ").into() }));
        z.push((format!("{} Ordner und Dateien im Papierkorb", self.erg_dat.0), if self.erg_dat.0 > 0 { format!("{}{}", gr(self.erg_dat.2), mehr(self.erg_dat.1)) } else { mehr(self.erg_dat.1).trim_start_matches(", ").into() }));
        for (t, u) in z { ui.separator(); ui.horizontal(|ui| { sym_ui(ui, Sym::Haken, 18.0, GUT); ui.add_space(4.0); ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 2.0; ui.label(fett(t, 14.5)); if !u.is_empty() { leise(ui, u); } }); }); }
    }
    /// Knopfleiste unten, von rechts nach links; true = schließen
    fn knoepfe(&mut self, ui: &mut Ui, g: &mut Gemeinsam) -> bool {
        match self.schritt {
            0 => {
                let laeuft = self.lauf.is_some();
                if haupt_an(ui, !laeuft, "Durchsuchen").clicked() { self.suchen(); }
                if let Some(j) = &self.lauf { if let Some((t, an)) = sperre(&j.p.knopf).as_mut() { if ui.add_enabled(!*an, Button::new(t.as_str())).clicked() { *an = true; } } }
                if ui.button(if laeuft { "Abbrechen" } else { "Schließen" }).clicked() { match &self.lauf { Some(j) => j.p.stopp.store(true, Relaxed), None => return true } }
            }
            1 => {
                if self.such.is_some() { haupt_an(ui, false, "Weiter"); if ui.button("Abbrechen").clicked() { self.such.as_ref().unwrap().p.stopp.store(true, Relaxed); } }
                else if self.gesucht {
                    if haupt(ui, "Weiter").clicked() { if self.reste.iter().any(|r| matches!(r.was, Was::Reg(_))) { self.weiter(2); } else { self.weiter(3); } }
                    if ui.button("Schließen").clicked() { return true; }
                } else { if haupt(ui, "Nochmal suchen").clicked() { self.suchen(); } if ui.button("Schließen").clicked() { return true; } }
            }
            2 | 3 => {
                let reg_ = self.schritt == 2;
                let an: Vec<Rest> = self.reste.iter().filter(|r| r.an && matches!(r.was, Was::Reg(_)) == reg_).cloned().collect();
                let frei = self.weg_reg.is_none() && self.weg_dat.is_none();
                if haupt_an(ui, frei && !an.is_empty(), &format!("{} löschen und weiter", an.len())).clicked() {
                    if reg_ {
                        let z: Vec<Ziel> = an.iter().filter_map(|r| match &r.was { Was::Reg(z) => Some(z.clone()), _ => None }).collect();
                        let n = format!("Reste {}", self.name());
                        self.weg_reg = Some(Job::start(move |_| reg::sichern_und_loeschen(&z, &n).map(|(_, n, f)| (n, f))));
                    } else {
                        let p: Vec<PathBuf> = an.iter().filter_map(|r| match &r.was { Was::Datei(p) => Some(p.clone()), _ => None }).collect();
                        self.weg_dat = Some(Job::start(move |_| papierkorb(&p)));
                    }
                }
                if ui.add_enabled(frei, Button::new("Überspringen")).clicked() { if reg_ { self.reste.iter_mut().filter(|r| matches!(r.was, Was::Reg(_))).for_each(|r| r.an = false); } let s = self.schritt + 1; self.weiter(s); }
                if !frei { ui.spinner(); }
            }
            _ => {
                if haupt(ui, "Fertig").clicked() { return true; }
                if ui.button("Papierkorb leeren").clicked() {
                    g.frag("Papierkorb leeren?", "Damit wird der ganze Papierkorb endgültig geleert, auch das, was schon vorher darin lag.", "Leeren", true, |g| match crate::aufraeumen::korb_leeren() { Ok(_) => g.sag("Papierkorb ist leer.", true), Err(e) => g.sag(e, false) });
                }
                if ui.button("Nochmal durchsuchen").clicked() { self.erg_reg = (0, 0); self.erg_dat = (0, 0, 0); self.suchen(); }
            }
        }
        false
    }
}
/// Zeile im Registry-Baum; true, wenn das Häkchen umgeschaltet wurde
fn zeile_rest(ui: &mut Ui, an: bool, sicher: bool, t: &str, grund: &str, zahl: &str, s: Sym, x: f32) -> bool {
    ui.horizontal(|ui| {
        ui.add_space(x);
        let mut w = an;
        let r = ui.add(Checkbox::without_text(&mut w)).changed();
        let c = akzent(ui);
        sym_ui(ui, s, 16.0, c);
        let b = ui.available_width() - 200.0;
        ui.allocate_ui_with_layout(vec2(b, 22.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(b); ui.add(Label::new(t).truncate()).on_hover_text(grund); });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| { if sicher { marke(ui, "sicher", GUT) } else { marke(ui, "bitte prüfen", MITTEL) } leise(ui, zahl); });
        r
    }).inner
}
