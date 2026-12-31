//! Übersicht aus Kacheln, die man ein- und ausblenden, verschieben und in der Breite ändern kann.
use crate::live::*;
use crate::mess::Teil;
use crate::s_live::{befund, dauer, grad, rate, Punkt};
use crate::ui::*;
use crate::util::*;
use crate::{Gemeinsam, Seite};
use eframe::egui::*;
use std::collections::HashMap;

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Kachel { pub id: String, pub breite: u8 }
/// Kennung, Titel, Breite in Zwölfteln, von Anfang an sichtbar, führt zu
const ALLE: &[(&str, &str, u8, bool, Seite)] = &[
    ("aktionen", "Schnell erledigen", 12, true, Seite::Uebersicht),
    ("cpu", "Prozessor", 4, true, Seite::Pc(Teil::Cpu, 0)), ("ram", "Arbeitsspeicher", 4, true, Seite::Pc(Teil::Ram, 0)), ("strom", "Akku & Strom", 4, true, Seite::Pc(Teil::Strom, 0)),
    ("gpu0", "Grafik 1", 4, true, Seite::Pc(Teil::Gpu, 0)), ("gpu1", "Grafik 2", 4, true, Seite::Pc(Teil::Gpu, 0)), ("netz", "Netzwerk", 4, true, Seite::Netzwerk),
    ("tasks", "Taskmanager", 8, true, Seite::Prozesse), ("modus", "Energiemodus", 4, true, Seite::Pc(Teil::Strom, 0)),
    ("auffaellig", "Was fällt auf?", 12, true, Seite::Uebersicht), ("laufwerke", "Laufwerke", 6, true, Seite::Pc(Teil::Platten, 0)), ("zustand", "Zustand", 6, true, Seite::Pc(Teil::Platten, 0)),
    ("leistung", "CPU und GPU zusammen", 8, false, Seite::Pc(Teil::Alle, 0)), ("plattentempo", "Datenträger-Tempo", 4, false, Seite::Pc(Teil::Platten, 0)), ("luefter", "Lüfter", 4, false, Seite::Pc(Teil::Board, 0)),
    ("verbraucher", "Größte Verbraucher", 6, false, Seite::Prozesse), ("temperaturen", "Temperaturen", 6, false, Seite::Pc(Teil::Alle, 0)), ("updates", "Updates", 6, false, Seite::Updates)];
/// Kacheln, die es vor 0.6.0 nicht gab, einmal in eine schon vorhandene Übersicht legen
pub fn neue(v: &mut Vec<Kachel>) {
    for (id, b, ganz_vorn) in [("aktionen", 12, true), ("tasks", 8, false), ("modus", 4, false)] { if !v.iter().any(|k| k.id == id) { let k = Kachel { id: id.into(), breite: b }; if ganz_vorn { v.insert(0, k); } else { v.push(k); } } }
}
pub fn standard() -> Vec<Kachel> {
    ALLE.iter().filter(|a| a.3).map(|a| Kachel { id: a.0.into(), breite: a.2 }).collect()
}
/// Gespeicherte Anordnung prüfen: nur bekannte Kacheln, jede einmal, erlaubte Breiten
pub fn pruefen(v: &[Kachel]) -> Vec<Kachel> {
    let mut aus: Vec<Kachel> = vec![];
    for k in v {
        if ALLE.iter().any(|a| a.0 == k.id) && !aus.iter().any(|a| a.id == k.id) { aus.push(Kachel { id: k.id.clone(), breite: if [4, 6, 8, 12].contains(&k.breite) { k.breite } else { 4 } }); }
    }
    aus
}
/// Kacheln der Reihe nach in Zeilen zu je zwölf Teilen packen
pub fn zeilen(b: &[u8]) -> Vec<Vec<usize>> {
    let mut v: Vec<Vec<usize>> = vec![];
    let mut voll = 99;
    for (i, x) in b.iter().enumerate() {
        if voll + x > 12 { v.push(vec![]); voll = 0; }
        v.last_mut().unwrap().push(i);
        voll += x;
    }
    v
}
pub fn verschieben(v: &mut Vec<Kachel>, von: usize, vor: usize) {
    if von >= v.len() || vor > v.len() { return; }
    let k = v.remove(von);
    v.insert(if vor > von { vor - 1 } else { vor }, k);
}
#[derive(Default)]
pub struct Uebersicht { pub bearbeiten: bool, hoehen: HashMap<String, f32> }
impl Uebersicht {
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        let d = sperre(&g.live.d).clone();
        ui.horizontal(|ui| {
            ui.heading("Übersicht");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.bearbeiten {
                    if haupt(ui, "Fertig").clicked() { self.bearbeiten = false; }
                    if ui.button("Zurücksetzen").clicked() { g.opt.kacheln = standard(); g.opt.speichern(); }
                } else if ui.button("Bearbeiten").clicked() { self.bearbeiten = true; }
            });
        });
        leise(ui, if self.bearbeiten { "Kacheln am Griff ziehen, Breite wählen oder ausblenden.".to_string() } else { format!("{} · {} · läuft seit {}", std::env::var("COMPUTERNAME").unwrap_or_default(), d.cpu_name, dauer(d.laufzeit)) });
        ui.add_space(4.0);
        if d.takt == 0 { ui.horizontal(|ui| { ui.spinner(); ui.label("Messwerte kommen gleich …"); }); ui.ctx().request_repaint_after(std::time::Duration::from_millis(100)); return; }
        let alt = g.opt.kacheln.clone();
        if self.bearbeiten {
            let weg: Vec<_> = ALLE.iter().filter(|a| !g.opt.kacheln.iter().any(|k| k.id == a.0)).collect();
            if !weg.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    leise(ui, "Hinzufügen:");
                    for a in weg { if ui.button(format!("+ {}", titel(a.0, &d))).clicked() { g.opt.kacheln.push(Kachel { id: a.0.into(), breite: a.2 }); } }
                });
            }
        }
        // Kacheln ohne Inhalt (kein Akku, keine zweite Grafikkarte) nur beim Bearbeiten zeigen
        let da: Vec<(usize, Kachel)> = g.opt.kacheln.iter().cloned().enumerate().filter(|(_, k)| self.bearbeiten || match k.id.as_str() { "gpu1" => d.gpus.len() > 1, "strom" => d.akku.is_some(), _ => true }).collect();
        let abst = 10.0;
        let ges = ui.available_width();
        let (mut ziehen, mut raus) = (None, None);
        for z in zeilen(&da.iter().map(|k| k.1.breite).collect::<Vec<_>>()) {
            let hoch = z.iter().map(|i| self.hoehen.get(&da[*i].1.id).copied().unwrap_or(150.0)).fold(60.0, f32::max);
            let (zr, _) = ui.allocate_exact_size(vec2(ges, hoch), Sense::hover());
            let mut x = zr.left();
            for i in z {
                let (nr, k) = &da[i];
                let b = (ges + abst) * k.breite as f32 / 12.0 - abst;
                let r = Rect::from_min_size(pos2(x, zr.top()), vec2(b, hoch));
                x += b + abst;
                let ziel = ALLE.iter().find(|a| a.0 == k.id).unwrap().4;
                let klick = ui.interact(r, ui.scope_id().with(("kachel", &k.id)), if self.bearbeiten { Sense::hover() } else { Sense::click() });
                let heiss = !self.bearbeiten && klick.hovered() && ziel != Seite::Uebersicht;
                ui.painter().rect(r, 11.0, kartenfarbe(ui), if heiss { Stroke::new(1.0, akzent(ui)) } else { ui.visuals().widgets.noninteractive.bg_stroke }, StrokeKind::Inside);
                if heiss { ui.ctx().set_cursor_icon(CursorIcon::PointingHand); }
                if klick.clicked() && ziel != Seite::Uebersicht { g.gehe = Some(ziel); }
                let mut c = ui.new_child(UiBuilder::new().max_rect(r.shrink(14.0)).id_salt(&k.id).layout(Layout::top_down(Align::Min)));
                c.set_clip_rect(r.intersect(ui.clip_rect()));
                if self.bearbeiten {
                    c.horizontal(|ui| {
                        let (gr, a) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::drag());
                        for (dx, dy) in [(5., 6.), (5., 12.), (5., 18.), (12., 6.), (12., 12.), (12., 18.)] { ui.painter().circle_filled(gr.min + vec2(dx, dy), 1.8, schwach(ui)); }
                        a.on_hover_cursor(CursorIcon::Grab).dnd_set_drag_payload(*nr);
                        if k.breite >= 6 { ui.add(Label::new(fett(titel(&k.id, &d), 14.0)).truncate()); }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Ausblenden").clicked() { raus = Some(*nr); }
                            let t = |b: u8| match b { 4 => "schmal", 6 => "mittel", 8 => "breit", _ => "ganz breit" };
                            ComboBox::from_id_salt(("breite", &k.id)).selected_text(t(k.breite)).width(80.0).show_ui(ui, |ui| for b in [4u8, 6, 8, 12] { ui.selectable_value(&mut g.opt.kacheln[*nr].breite, b, t(b)); });
                        });
                    });
                    c.separator();
                    c.disable();
                }
                inhalt(&mut c, &k.id, g, &d);
                self.hoehen.insert(k.id.clone(), c.min_rect().height() + 28.0);
                if self.bearbeiten {
                    if let Some(p) = klick.dnd_hover_payload::<usize>() {
                        let links = ui.input(|i| i.pointer.hover_pos()).is_some_and(|q| q.x < r.center().x);
                        if *p != *nr {
                            let lx = if links { r.left() - abst / 2.0 } else { r.right() + abst / 2.0 };
                            ui.painter().line_segment([pos2(lx, r.top()), pos2(lx, r.bottom())], Stroke::new(3.0, akzent(ui)));
                        }
                        if klick.dnd_release_payload::<usize>().is_some() { ziehen = Some((*p, if links { *nr } else { *nr + 1 })); }
                    }
                }
            }
            ui.add_space(2.0);
        }
        if let Some((von, vor)) = ziehen { verschieben(&mut g.opt.kacheln, von, vor); }
        if let Some(i) = raus { g.opt.kacheln.remove(i); }
        if g.opt.kacheln != alt { g.opt.speichern(); ui.ctx().request_repaint(); }
    }
}
fn titel(id: &str, d: &Daten) -> String {
    let gpu = |i: usize| d.gpus.get(i).map(|g| g.name.clone());
    match id { "gpu0" => gpu(0), "gpu1" => gpu(1), _ => None }.unwrap_or_else(|| ALLE.iter().find(|a| a.0 == id).map(|a| a.1.to_string()).unwrap_or_default())
}
fn mit_ring(ui: &mut Ui, t: &str, w: f32, z1: String, z2: String, v: &[(&std::collections::VecDeque<f32>, Color32)], f: Color32) {
    ui.horizontal(|ui| {
        ring(ui, w / 100.0, 78.0, f, &format!("{w:.0} %"));
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.add_space(6.0);
            ui.add(Label::new(fett(t, 15.0)).truncate());
            ui.add(Label::new(z1).truncate());
            let s = schwach(ui);
            ui.add(Label::new(RichText::new(z2).size(12.5).color(s)).truncate());
        });
    });
    kurve(ui, v, 100.0, vec2(ui.available_width(), 54.0));
}
pub fn gpu_zeile(g: &Gpu) -> String {
    let mut t = vec![];
    if let Some(w) = g.watt { t.push(format!("{} W", zahl(w as f64, 1))); }
    if let Some((b, n)) = g.vram { t.push(format!("{} von {}", gib(b), gib(n))); }
    if t.is_empty() { if g.schlaf && g.last < 1.0 { "schläft (Akkubetrieb)".into() } else if g.nvidia { "Akkubetrieb".into() } else { "eingebaut im Prozessor".into() } } else { t.join(" · ") }
}
fn rechts(ui: &mut Ui, l: impl Into<WidgetText>, r: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            r(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(l).truncate()));
        });
    });
}
fn inhalt(ui: &mut Ui, id: &str, g: &mut Gemeinsam, d: &Daten) {
    let ak = akzent(ui);
    match id {
        "cpu" => {
            let mut z = vec![];
            if d.mhz > 0 { z.push(format!("{} GHz", zahl(d.mhz as f64 / 1000.0, 2))); }
            if let Some(w) = d.cpu_watt { z.push(format!("{w:.0} W")); }
            mit_ring(ui, "Prozessor", d.cpu, format!("{}{}", if d.temp_grob && d.cpu_temp.is_some() { "ca. " } else { "" }, grad(d.cpu_temp)), z.join(" · "), &[(&d.v.cpu, ak)], ak);
        }
        "ram" => {
            let w = d.ram_belegt as f32 / d.ram_ges.max(1) as f32 * 100.0;
            mit_ring(ui, "Arbeitsspeicher", w, format!("{} von {}", gib(d.ram_belegt), gib(d.ram_ges)), format!("{} frei{}", gib(d.ram_ges.saturating_sub(d.ram_belegt)), d.ram_temp.map(|t| format!(" · {t:.0} °C")).unwrap_or_default()), &[(&d.v.ram, BLAU)], BLAU);
        }
        "gpu0" | "gpu1" => {
            let i = (id == "gpu1") as usize;
            match (d.gpus.get(i), d.v.gpus.get(i)) {
                (Some(x), Some(v)) => mit_ring(ui, &x.name, x.last, grad(x.temp), gpu_zeile(x), &[(&v.0, GUT)], GUT),
                _ => { leise(ui, "Diese Grafikkarte gibt es hier nicht."); }
            }
        }
        "strom" => match &d.akku {
            Some(a) => {
                let b = d.bilanz;
                ui.horizontal(|ui| {
                    ring(ui, a.prozent / 100.0, 78.0, if a.prozent < 15.0 { SCHLECHT } else if a.prozent < 30.0 { MITTEL } else { GUT }, &format!("{:.0} %", a.prozent));
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(fett(if !b.netz { "Akkubetrieb" } else if b.laden > 0.1 { "Akku lädt" } else if b.entladen > 0.1 { "Netzteil und Akku" } else { "Am Netzteil" }, 15.0));
                        rechts(ui, "Akku", |ui| { ui.label(fett(if b.laden > 0.1 { format!("+{}", watt(b.laden)) } else if b.entladen > 0.1 { format!("-{}", watt(b.entladen)) } else { "0 W".into() }, 14.0)); });
                        rechts(ui, "Laptop", |ui| { ui.label(fett(ca(b.verbrauch, b.genau), 14.0)); });
                        rechts(ui, "Eingang", |ui| { ui.label(fett(if b.netz { ca(b.eingang, false) } else { "0 W".into() }, 14.0)); });
                    });
                });
                let max = d.v.eingang.iter().chain(&d.v.verbrauch).chain(&d.v.laden).copied().fold(20.0, f32::max);
                kurve(ui, &[(&d.v.eingang, BLAU), (&d.v.verbrauch, ak), (&d.v.laden, GUT)], max, vec2(ui.available_width(), 50.0));
            }
            None => { leise(ui, "In diesem Rechner steckt kein Akku."); }
        },
        "netz" => {
            let (r, s) = d.netze.iter().fold((0.0, 0.0), |a, n| (a.0 + n.rein, a.1 + n.raus));
            ui.label(fett("Netzwerk", 15.0));
            rechts(ui, "Empfangen", |ui| { ui.label(fett(rate(r), 14.0).color(ak)); });
            rechts(ui, "Gesendet", |ui| { ui.label(fett(rate(s), 14.0).color(GUT)); });
            let max = d.v.rein.iter().chain(&d.v.raus).copied().fold(10_000.0, f32::max);
            kurve(ui, &[(&d.v.rein, ak), (&d.v.raus, GUT)], max, vec2(ui.available_width(), 54.0));
        }
        "aktionen" => {
            use crate::Aktion::*;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for (s, t, a) in [(Sym::Update, "Updates suchen", Updates), (Sym::Chip, "Treiber suchen", Treiber), (Sym::Muell, "Speicher aufräumen", Aufraeumen), (Sym::Netz, "Speedtest", Speedtest), (Sym::Ziel, "Jagdmodus", Jagd), (Sym::Test, "Alles testen", Testen)] {
                    let b = ui.painter().layout_no_wrap(t.into(), FontId::proportional(14.0), Color32::WHITE).size().x + 58.0;
                    let (r, k) = ui.allocate_exact_size(vec2(b, 40.0), Sense::click());
                    let v = ui.style().interact(&k).clone();
                    ui.painter().rect(r, 8.0, v.weak_bg_fill, v.bg_stroke, StrokeKind::Inside);
                    symbol(ui.painter(), Rect::from_center_size(r.left_center() + vec2(22.0, 0.0), Vec2::splat(18.0)), s, ak);
                    ui.painter().text(r.left_center() + vec2(42.0, 0.0), Align2::LEFT_CENTER, t, FontId::proportional(14.0), ui.visuals().override_text_color.unwrap());
                    k.widget_info(|| WidgetInfo::labeled(Role::Button, true, t));
                    if k.on_hover_cursor(CursorIcon::PointingHand).clicked() { g.aktion = Some(a); }
                }
            });
        }
        "tasks" => {
            let sid = Id::unique("tasks_sort");
            let mut sort = ui.data(|x| x.get_temp::<u8>(sid)).unwrap_or(0);
            ui.horizontal(|ui| {
                ui.label(fett("Taskmanager", 15.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| for (i, t) in [(2u8, "Strom"), (1, "RAM"), (0, "CPU")] { if ui.add(Button::selectable(sort == i, t).small()).clicked() { sort = i; } });
            });
            ui.data_mut(|x| x.insert_temp(sid, sort));
            let mut z = gruppieren(&d.prozesse, &windir().to_string_lossy());
            let w = |x: &Zeile| match sort { 0 => x.cpu, 1 => x.ram as f32, _ => x.watt.unwrap_or(0.0) };
            // hängende Programme immer zuerst
            z.sort_by(|a, b| b.haupt.haengt.cmp(&a.haupt.haengt).then(w(b).total_cmp(&w(a))));
            let kid = Id::unique("tasks_weg");
            let sicher = ui.data(|x| x.get_temp::<(u32, f64)>(kid)).filter(|x| g.zeit - x.1 < 4.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            for x in z.iter().filter(|x| x.art != Art::Windows).take(6) {
                ui.horizontal(|ui| {
                    g.sym.zeigen(ui, &x.haupt.exe.as_ref().map(|e| e.display().to_string()).unwrap_or_default(), &x.haupt.name, 18.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let fragt = sicher.is_some_and(|s| s.0 == x.haupt.pid);
                        let k = ui.allocate_ui_with_layout(vec2(82.0, 24.0), Layout::right_to_left(Align::Center), |ui| { ui.set_min_width(82.0); if fragt { rot(ui, true, "Sicher?") } else { ui.add_enabled(!kritisch(&x.haupt), Button::new("Beenden").small()) } }).inner.on_hover_text("Ungespeichertes geht verloren");
                        if k.clicked() {
                            if fragt { ui.data_mut(|m| m.remove::<(u32, f64)>(kid)); match beenden(&x.teile) { Ok(n) => g.sag(format!("{} beendet{}.", x.haupt.name, if n > 1 { format!(" ({n} Prozesse)") } else { String::new() }), true), Err(e) => g.sag(e, false) } }
                            else { ui.data_mut(|m| m.insert_temp(kid, (x.haupt.pid, g.zeit))); }
                        }
                        for (t, b) in [(x.watt.map(|w| format!("{} W", zahl(w as f64, 1))).unwrap_or_default(), 56.0), (gib(x.ram), 64.0), (format!("{} %", zahl(x.cpu as f64, 1)), 58.0)] { ui.allocate_ui_with_layout(vec2(b, 20.0), Layout::right_to_left(Align::Center), |ui| { ui.set_min_width(b); ui.label(RichText::new(t).size(13.0)); }); }
                        if x.haupt.haengt { marke(ui, "hängt", SCHLECHT); }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(x.haupt.name.trim_end_matches(".exe")).truncate()));
                    });
                });
            }
        }
        "modus" => {
            ui.horizontal(|ui| { ui.label(fett("Energiemodus", 15.0)); if g.modus_laeuft { ui.spinner(); } });
            let ist = g.modus.map(|m| m.windows);
            for (i, (s, t)) in [(Sym::Blatt, "Energie sparen"), (Sym::Waage, "Ausbalanciert"), (Sym::Blitz, "Volle Leistung")].iter().enumerate() {
                let an = ist == Some(i as u8);
                let (r, k) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                let v = ui.visuals();
                let (bg, st) = if an { (v.selection.bg_fill, Stroke::new(1.5, ak)) } else if k.hovered() { (v.widgets.hovered.weak_bg_fill, Stroke::NONE) } else { (v.widgets.inactive.weak_bg_fill, Stroke::NONE) };
                ui.painter().rect(r, 8.0, bg, st, StrokeKind::Inside);
                symbol(ui.painter(), Rect::from_center_size(r.left_center() + vec2(22.0, 0.0), Vec2::splat(18.0)), *s, ak);
                ui.painter().text(r.left_center() + vec2(42.0, 0.0), Align2::LEFT_CENTER, *t, FontId::new(14.0, if an { FontFamily::Name("fett".into()) } else { FontFamily::Proportional }), v.override_text_color.unwrap());
                k.widget_info(|| WidgetInfo::selected(Role::Button, true, an, *t));
                if k.on_hover_cursor(CursorIcon::PointingHand).clicked() && !g.modus_laeuft && (!an || g.modus.is_some_and(|m| m.anders(i as u8))) { g.modus_wunsch = Some(i as u8); }
            }
        }
        "leistung" => {
            let gi = d.gpus.iter().position(|x| x.nvidia).unwrap_or(0);
            let leer = Default::default();
            let gv = d.v.gpus.get(gi).map(|x| &x.0).unwrap_or(&leer);
            ui.horizontal(|ui| {
                ui.label(fett("CPU und GPU", 15.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(x) = d.gpus.get(gi) { ui.label(fett(format!("GPU {:.0} %{}{}", x.last, x.temp.map(|t| format!(", {t:.0} °C")).unwrap_or_default(), x.watt.map(|w| format!(", {w:.0} W")).unwrap_or_default()), 13.5).color(GUT)); ui.add_space(10.0); }
                    ui.label(fett(format!("CPU {:.0} %{}{}", d.cpu, d.cpu_temp.map(|t| format!(", {t:.0} °C")).unwrap_or_default(), d.cpu_watt.map(|w| format!(", {w:.0} W")).unwrap_or_default()), 13.5).color(ak));
                });
            });
            kurve(ui, &[(&d.v.cpu, ak), (gv, GUT)], 100.0, vec2(ui.available_width(), 100.0));
        }
        "plattentempo" => {
            let (l, s) = d.platten.iter().fold((0.0, 0.0), |a, p| (a.0 + p.lesen, a.1 + p.schreiben));
            ui.label(fett("Datenträger-Tempo", 15.0));
            rechts(ui, "Lesen", |ui| { ui.label(fett(rate(l), 14.0).color(ak)); });
            rechts(ui, "Schreiben", |ui| { ui.label(fett(rate(s), 14.0).color(BLAU)); });
            let max = d.v.lesen.iter().chain(&d.v.schreiben).copied().fold(5e6, f32::max);
            kurve(ui, &[(&d.v.lesen, ak), (&d.v.schreiben, BLAU)], max, vec2(ui.available_width(), 54.0));
        }
        "luefter" => {
            ui.label(fett("Lüfter", 15.0));
            let v: Vec<_> = d.werte.iter().filter(|s| s.w.gruppe.ends_with("Lüfter") && s.w.w > 0.0).collect();
            if v.is_empty() { leise(ui, "Dieser Rechner meldet keine Lüfterdrehzahl."); }
            for s in v.iter().take(4) { rechts(ui, &s.w.name, |ui| { ui.label(fett(s.text(s.w.w), 14.0)); }); }
        }
        "auffaellig" => {
            ui.label(fett("Was fällt auf?", 16.0));
            for Punkt(c, t, z) in befund(d) {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 24.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 5.0, c);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some((s, k)) = z { if ui.button(k).clicked() { g.gehe = Some(s); } }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(t).truncate()));
                    });
                });
            }
        }
        "laufwerke" => {
            ui.label(fett("Laufwerke", 16.0));
            for v in &d.volumen {
                let b = 1.0 - v.frei as f32 / v.ges.max(1) as f32;
                rechts(ui, format!("{} {}", v.pfad.trim_end_matches('\\'), v.name), |ui| { leise(ui, format!("{} frei von {}", gr(v.frei), gr(v.ges))); });
                balken(ui, b, ui.available_width(), 8.0, ampel(b * 100.0, 80.0, 92.0));
            }
        }
        "zustand" => {
            ui.label(fett("Zustand", 16.0));
            for s in d.ssds.iter().filter(|s| s.gesund.is_some() || s.temp.is_some()) {
                rechts(ui, &s.name, |ui| {
                    if let Some(x) = s.gesund { marke(ui, &format!("{x:.0} % gesund"), if x < 20.0 { SCHLECHT } else if x < 50.0 { MITTEL } else { GUT }); }
                    ui.label(grad(s.temp));
                });
            }
            if let Some(a) = &d.akku {
                let h = if a.neu_wh > 0.0 { a.jetzt_wh / a.neu_wh * 100.0 } else { 0.0 };
                rechts(ui, "Akku", |ui| {
                    if h > 0.0 { marke(ui, &format!("{h:.0} % Kapazität"), if h < 60.0 { SCHLECHT } else if h < 75.0 { MITTEL } else { GUT }); }
                    if let Some(z) = a.zyklen { ui.label(format!("{z} Zyklen")); }
                });
            }
        }
        "verbraucher" => {
            ui.label(fett("Größte Verbraucher", 16.0));
            let mut z = gruppieren(&d.prozesse, &windir().to_string_lossy());
            z.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.ram.cmp(&a.ram)));
            for x in z.iter().take(5) {
                ui.horizontal(|ui| {
                    g.sym.zeigen(ui, &x.haupt.exe.as_ref().map(|e| e.display().to_string()).unwrap_or_default(), &x.haupt.name, 18.0);
                    rechts(ui, &x.haupt.name, |ui| { ui.label(gib(x.ram)); ui.add_space(8.0); ui.label(fett(format!("{} %", zahl(x.cpu as f64, 1)), 14.0)); });
                });
            }
        }
        "temperaturen" => {
            ui.label(fett("Temperaturen", 16.0));
            let mut v = vec![(format!("Prozessor{}", if d.temp_grob { " (ca.)" } else { "" }), d.cpu_temp)];
            v.extend(d.gpus.iter().map(|g| (g.name.clone(), g.temp)));
            v.push(("Arbeitsspeicher".into(), d.ram_temp));
            v.extend(d.ssds.iter().map(|s| (s.name.clone(), s.temp)));
            for (n, t) in v { if let Some(x) = t { rechts(ui, n, |ui| { ui.label(fett(grad(t), 14.0)); balken(ui, x / 100.0, 90.0, 7.0, ampel(x, 75.0, 90.0)); }); } }
        }
        "updates" => {
            ui.label(fett("Updates", 16.0));
            rechts(ui, "Programme", |ui| match g.zahl_updates { Some(0) => marke(ui, "alles aktuell", GUT), Some(n) => marke(ui, &format!("{n} verfügbar"), MITTEL), None => { leise(ui, "wird gesucht …"); } });
        }
        _ => {}
    }
}
pub fn watt(w: f32) -> String { format!("{} W", zahl(w as f64, 1)) }
pub fn ca(w: Option<f32>, genau: bool) -> String {
    match w { None => "–".into(), Some(w) if genau => watt(w), Some(w) => format!("ca. {w:.0} W") }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packen() {
        assert_eq!(zeilen(&[4, 4, 4, 12, 6, 6, 8, 6]), vec![vec![0, 1, 2], vec![3], vec![4, 5], vec![6], vec![7]]);
        assert!(zeilen(&[]).is_empty());
    }
    #[test]
    fn schieben_und_pruefen() {
        let f = |v: &[Kachel]| v.iter().map(|k| k.id.clone()).collect::<Vec<_>>().join(",");
        let v: Vec<Kachel> = ["cpu", "ram", "netz"].iter().map(|i| Kachel { id: i.to_string(), breite: 4 }).collect();
        for (von, vor, soll) in [(0, 3, "ram,netz,cpu"), (2, 0, "netz,cpu,ram"), (0, 1, "cpu,ram,netz"), (1, 1, "cpu,ram,netz"), (9, 0, "cpu,ram,netz")] { let mut w = v.clone(); verschieben(&mut w, von, vor); assert_eq!(f(&w), soll); }
        let kaputt = [Kachel { id: "cpu".into(), breite: 77 }, Kachel { id: "gibtsnicht".into(), breite: 4 }, Kachel { id: "cpu".into(), breite: 4 }];
        assert_eq!(pruefen(&kaputt), [Kachel { id: "cpu".into(), breite: 4 }]);
    }
}
