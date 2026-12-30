//! Bausteine der Oberfläche: Farben, Symbole, Karten, Balken, Verlaufskurven, Dialoge.
use eframe::egui::{self, *};
use std::collections::VecDeque;

pub const GUT: Color32 = Color32::from_rgb(46, 160, 97);
pub const MITTEL: Color32 = Color32::from_rgb(217, 142, 28);
pub const SCHLECHT: Color32 = Color32::from_rgb(214, 69, 65);
pub const BLAU: Color32 = Color32::from_rgb(58, 134, 214);

pub fn akzent(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(157, 133, 240) } else { Color32::from_rgb(103, 76, 196) }
}
pub fn schwach(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(160, 163, 178) } else { Color32::from_rgb(96, 99, 115) }
}
pub fn kartenfarbe(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(35, 36, 46) } else { Color32::WHITE }
}
fn rand(dunkel: bool) -> Color32 {
    if dunkel { Color32::from_rgb(54, 56, 70) } else { Color32::from_rgb(222, 223, 232) }
}
pub fn stil(ctx: &Context) {
    let mut f = FontDefinitions::default();
    let dir = crate::util::windir().join("Fonts");
    for (n, d, fam) in [("segoe", "segoeui.ttf", FontFamily::Proportional), ("fett", "seguisb.ttf", FontFamily::Name("fett".into()))] {
        f.families.entry(fam.clone()).or_insert_with(|| vec![]);
        if let Ok(b) = std::fs::read(dir.join(d)) {
            f.font_data.insert(n.into(), std::sync::Arc::new(FontData::from_owned(b)));
            f.families.get_mut(&fam).unwrap().insert(0, n.into());
        }
    }
    let rest = f.families[&FontFamily::Proportional].clone();
    let fett = f.families.get_mut(&FontFamily::Name("fett".into())).unwrap();
    for r in rest {
        if !fett.contains(&r) {
            fett.push(r);
        }
    }
    ctx.set_fonts(f);
    for (thema, dunkel) in [(Theme::Dark, true), (Theme::Light, false)] {
        ctx.style_mut_of(thema, |s| {
            s.text_styles = [
                (TextStyle::Small, FontId::proportional(12.0)),
                (TextStyle::Body, FontId::proportional(14.0)),
                (TextStyle::Button, FontId::proportional(14.0)),
                (TextStyle::Heading, FontId::new(22.0, FontFamily::Name("fett".into()))),
                (TextStyle::Monospace, FontId::monospace(12.5)),
            ].into();
            s.spacing.item_spacing = vec2(8.0, 7.0);
            s.spacing.button_padding = vec2(12.0, 6.0);
            s.spacing.interact_size.y = 28.0;
            s.interaction.selectable_labels = false;
            let v = &mut s.visuals;
            let (bg, text, feld, hover) = if dunkel {
                (Color32::from_rgb(26, 27, 35), Color32::from_rgb(232, 233, 240), Color32::from_rgb(48, 50, 63), Color32::from_rgb(62, 64, 82))
            } else {
                (Color32::from_rgb(245, 245, 249), Color32::from_rgb(32, 33, 44), Color32::from_rgb(235, 235, 242), Color32::from_rgb(224, 223, 236))
            };
            v.panel_fill = bg;
            v.window_fill = if dunkel { Color32::from_rgb(35, 36, 46) } else { Color32::WHITE };
            v.window_stroke = Stroke::new(1.0, rand(dunkel));
            v.extreme_bg_color = if dunkel { Color32::from_rgb(20, 21, 28) } else { Color32::WHITE };
            v.faint_bg_color = if dunkel { Color32::from_rgb(40, 41, 52) } else { Color32::from_rgb(248, 248, 252) };
            v.override_text_color = Some(text);
            let ak = if dunkel { Color32::from_rgb(157, 133, 240) } else { Color32::from_rgb(103, 76, 196) };
            v.selection.bg_fill = if dunkel { Color32::from_rgb(78, 64, 135) } else { Color32::from_rgb(222, 215, 248) };
            v.selection.stroke = Stroke::new(1.0, text);
            v.hyperlink_color = ak;
            for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
                w.corner_radius = CornerRadius::same(7);
                w.expansion = 0.0;
            }
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, rand(dunkel));
            v.widgets.inactive.weak_bg_fill = feld;
            v.widgets.inactive.bg_fill = if dunkel { Color32::from_rgb(66, 69, 88) } else { Color32::from_rgb(218, 218, 230) };
            v.widgets.inactive.fg_stroke = Stroke::new(1.8, text);
            v.widgets.hovered.fg_stroke = Stroke::new(1.8, text);
            v.widgets.inactive.bg_stroke = Stroke::new(1.0, rand(dunkel));
            v.widgets.hovered.weak_bg_fill = hover;
            v.widgets.hovered.bg_fill = hover;
            v.widgets.hovered.bg_stroke = Stroke::new(1.0, ak);
            v.widgets.active.weak_bg_fill = hover;
            v.widgets.active.bg_stroke = Stroke::new(1.5, ak);
            v.window_corner_radius = CornerRadius::same(12);
        });
    }
}
pub fn fett(t: impl Into<String>, g: f32) -> RichText {
    RichText::new(t).font(FontId::new(g, FontFamily::Name("fett".into())))
}

// ------------------------------------------------------------------ Symbole (selbst gezeichnet, 24er-Raster)
#[derive(Clone, Copy, PartialEq)]
pub enum Sym { Haus, Prozesse, Sensor, Chip, Paket, Update, Start, Platte, Doppelt, Registry, Schluessel, Schild, Blitz, Netz, Test, Zahnrad, Akku }
pub fn symbol(p: &Painter, r: Rect, s: Sym, c: Color32) {
    let st = Stroke::new(1.6 * r.width() / 20.0, c);
    let q = |x: f32, y: f32| pos2(r.left() + x / 24.0 * r.width(), r.top() + y / 24.0 * r.height());
    let l = |pts: &[(f32, f32)]| {
        p.line(pts.iter().map(|a| q(a.0, a.1)).collect(), st);
    };
    let k = |x: f32, y: f32, rr: f32| {
        p.circle_stroke(q(x, y), rr / 24.0 * r.width(), st);
    };
    let b = |x: f32, y: f32, w: f32, h: f32| {
        p.rect_stroke(Rect::from_min_max(q(x, y), q(x + w, y + h)), 2.0, st, StrokeKind::Middle);
    };
    match s {
        Sym::Haus => { l(&[(3., 11.), (12., 3.), (21., 11.)]); l(&[(5., 9.5), (5., 21.), (19., 21.), (19., 9.5)]); l(&[(10., 21.), (10., 14.), (14., 14.), (14., 21.)]); }
        Sym::Prozesse => { l(&[(2., 13.), (7., 13.), (10., 4.), (14., 20.), (17., 13.), (22., 13.)]); }
        Sym::Sensor => { l(&[(9., 14.), (9., 5.), (10., 3.), (12., 2.5), (14., 3.), (15., 5.), (15., 14.)]); k(12., 17.5, 4.5); l(&[(12., 9.), (12., 16.)]); }
        Sym::Chip => { b(6., 6., 12., 12.); b(10., 10., 4., 4.); for i in [9., 15.] { l(&[(i, 6.), (i, 2.5)]); l(&[(i, 18.), (i, 21.5)]); l(&[(6., i), (2.5, i)]); l(&[(18., i), (21.5, i)]); } }
        Sym::Paket => { l(&[(12., 2.5), (21., 7.), (21., 17.), (12., 21.5), (3., 17.), (3., 7.), (12., 2.5)]); l(&[(3., 7.), (12., 11.5), (21., 7.)]); l(&[(12., 11.5), (12., 21.5)]); }
        Sym::Update => { l(&[(12., 3.), (12., 15.)]); l(&[(7., 10.), (12., 15.), (17., 10.)]); l(&[(4., 16.), (4., 21.), (20., 21.), (20., 16.)]); }
        Sym::Start => { k(12., 12., 9.5); l(&[(10., 8.), (16., 12.), (10., 16.), (10., 8.)]); }
        Sym::Platte => { b(3., 5., 18., 14.); l(&[(3., 14.), (21., 14.)]); k(17., 16.6, 0.7); l(&[(6., 16.6), (11., 16.6)]); }
        Sym::Doppelt => { b(8., 8., 13., 13.); l(&[(5., 16.), (3., 16.), (3., 3.), (16., 3.), (16., 5.)]); }
        Sym::Registry => { b(3., 3., 7., 7.); b(14., 3., 7., 7.); b(3., 14., 7., 7.); l(&[(14., 17.5), (21., 17.5)]); l(&[(17.5, 14.), (17.5, 21.)]); }
        Sym::Schluessel => { l(&[(14., 6.5), (17.5, 3.), (20., 3.2), (17., 6.2), (17.8, 7.), (20.8, 4.), (21., 7.), (18., 10.), (15.5, 10.), (6., 20.), (4., 20.), (4., 18.), (14., 8.5), (14., 6.5)]); }
        Sym::Schild => { l(&[(12., 2.5), (20., 5.5), (20., 12.), (17., 18.), (12., 21.5), (7., 18.), (4., 12.), (4., 5.5), (12., 2.5)]); l(&[(8.5, 12.), (11., 14.5), (15.5, 9.)]); }
        Sym::Blitz => { l(&[(13., 2.5), (4., 14.), (11.5, 14.), (10.5, 21.5), (20., 10.), (12.5, 10.), (13., 2.5)]); }
        Sym::Akku => { b(2.5, 7., 16., 10.); l(&[(21.5, 10.), (21.5, 14.)]); l(&[(6., 10.), (6., 14.)]); l(&[(9.5, 10.), (9.5, 14.)]); l(&[(13., 10.), (13., 14.)]); }
        Sym::Netz => { k(12., 12., 9.5); l(&[(2.5, 12.), (21.5, 12.)]); l(&[(12., 2.5), (8.5, 7.), (8., 12.), (8.5, 17.), (12., 21.5), (15.5, 17.), (16., 12.), (15.5, 7.), (12., 2.5)]); }
        Sym::Test => { l(&[(3., 17.), (3., 14.), (5., 9.), (9., 6.), (12., 5.5), (15., 6.), (19., 9.), (21., 14.), (21., 17.)]); l(&[(12., 16.), (16.5, 10.)]); k(12., 16.5, 1.5); }
        Sym::Zahnrad => { k(12., 12., 3.5); k(12., 12., 7.5); for i in 0..8 { let a = i as f32 * std::f32::consts::FRAC_PI_4; l(&[(12. + 7.5 * a.cos(), 12. + 7.5 * a.sin()), (12. + 10.5 * a.cos(), 12. + 10.5 * a.sin())]); } }
    }
}
pub fn buchstabe(p: &Painter, r: Rect, n: &str) {
    let h = n.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let f = [(103, 76, 196), (58, 134, 214), (46, 160, 97), (217, 142, 28), (190, 80, 140), (70, 150, 160), (150, 110, 80)][h as usize % 7];
    p.rect_filled(r, r.width() * 0.27, Color32::from_rgb(f.0, f.1, f.2).gamma_multiply(0.85));
    p.text(r.center(), Align2::CENTER_CENTER, n.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().to_string(), FontId::new(r.width() * 0.57, FontFamily::Name("fett".into())), Color32::WHITE);
}
pub fn sym_ui(ui: &mut Ui, s: Sym, g: f32, c: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(g), Sense::hover());
    symbol(ui.painter(), r, s, c);
}
pub fn menuepunkt(ui: &mut Ui, s: Sym, t: &str, an: bool, zahl: usize) -> bool {
    let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    a.widget_info(|| WidgetInfo::selected(Role::Button, true, an, t));
    let ak = akzent(ui);
    if an {
        ui.painter().rect_filled(r, 7.0, ui.visuals().selection.bg_fill);
        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0.0, 7.0), vec2(3.0, 18.0)), 2.0, ak);
    } else if a.hovered() || a.has_focus() {
        ui.painter().rect_filled(r, 7.0, ui.visuals().widgets.inactive.bg_fill);
    }
    let c = if an { ui.visuals().override_text_color.unwrap() } else { schwach(ui) };
    symbol(ui.painter(), Rect::from_center_size(pos2(r.left() + 21.0, r.center().y), Vec2::splat(18.0)), s, if an { ak } else { c });
    let fam = if an { FontFamily::Name("fett".into()) } else { FontFamily::Proportional };
    ui.painter().text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, t, FontId::new(14.0, fam), if an { ui.visuals().override_text_color.unwrap() } else { ui.visuals().override_text_color.unwrap().gamma_multiply(0.85) });
    if zahl > 0 {
        let m = pos2(r.right() - 18.0, r.center().y);
        ui.painter().rect_filled(Rect::from_center_size(m, vec2(24.0, 18.0)), 9.0, ak);
        ui.painter().text(m, Align2::CENTER_CENTER, zahl.to_string(), FontId::proportional(11.5), if ui.visuals().dark_mode { Color32::BLACK } else { Color32::WHITE });
    }
    a.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

// ------------------------------------------------------------------ Bausteine
pub fn karte<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    let c = kartenfarbe(ui);
    let r = rand(ui.visuals().dark_mode);
    Frame::new().fill(c).stroke(Stroke::new(1.0, r)).corner_radius(11).inner_margin(Margin::same(14)).show(ui, |ui| f(ui)).inner
}
pub fn kopf(ui: &mut Ui, t: &str, u: &str) {
    ui.heading(t);
    ui.add(Label::new(RichText::new(u).color(schwach(ui))).wrap());
    ui.add_space(6.0);
}
pub fn haupt(ui: &mut Ui, t: &str) -> Response {
    haupt_an(ui, true, t)
}
pub fn haupt_an(ui: &mut Ui, an: bool, t: &str) -> Response {
    let d = ui.visuals().dark_mode;
    let c = if d { Color32::from_rgb(122, 98, 214) } else { Color32::from_rgb(103, 76, 196) };
    ui.add_enabled(an, Button::new(fett(t, 14.0).color(Color32::WHITE)).fill(c))
}
pub fn rot(ui: &mut Ui, an: bool, t: &str) -> Response {
    ui.add_enabled(an, Button::new(fett(t, 14.0).color(Color32::WHITE)).fill(Color32::from_rgb(196, 58, 54)))
}
pub fn leise(ui: &mut Ui, t: impl Into<String>) -> Response {
    let c = schwach(ui);
    ui.add(Label::new(RichText::new(t).color(c)).wrap())
}
pub fn hinweis(ui: &mut Ui, c: Color32, t: &str) {
    Frame::new().fill(c.gamma_multiply(0.14)).stroke(Stroke::new(1.0, c.gamma_multiply(0.55))).corner_radius(8).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(Label::new(t).wrap());
    });
}
pub fn reiter<T: PartialEq + Copy>(ui: &mut Ui, w: &mut T, v: &[(T, &str)]) -> bool {
    let mut neu = false;
    ui.horizontal_wrapped(|ui| {
        for (x, t) in v {
            let an = *w == *x;
            let b = Button::selectable(an, if an { fett(*t, 14.0) } else { RichText::new(*t) }).min_size(vec2(0.0, 30.0));
            if ui.add(b).clicked() && !an {
                *w = *x;
                neu = true;
            }
        }
    });
    ui.add_space(4.0);
    neu
}
pub fn balken(ui: &mut Ui, anteil: f32, breite: f32, hoehe: f32, c: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(breite, hoehe), Sense::hover());
    ui.painter().rect_filled(r, hoehe / 2.0, ui.visuals().widgets.inactive.bg_fill);
    let b = r.width() * anteil.clamp(0.0, 1.0);
    if b > 0.5 {
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(b.max(hoehe.min(r.width())), hoehe)), hoehe / 2.0, c);
    }
}
pub fn ampel(w: f32, gelb: f32, rot: f32) -> Color32 {
    if w >= rot { SCHLECHT } else if w >= gelb { MITTEL } else { GUT }
}
pub fn kurve(ui: &mut Ui, reihen: &[(&VecDeque<f32>, Color32)], max: f32, groesse: Vec2) {
    let (r, _) = ui.allocate_exact_size(groesse, Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 6.0, ui.visuals().extreme_bg_color);
    for i in 1..4 {
        let y = r.top() + r.height() * i as f32 / 4.0;
        p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(0.5, ui.visuals().widgets.noninteractive.bg_stroke.color));
    }
    for (v, c) in reihen {
        if v.len() < 2 {
            continue;
        }
        let n = crate::live::VERLAUF as f32 - 1.0;
        let vers = n - (v.len() as f32 - 1.0);
        let pts: Vec<Pos2> = v.iter().enumerate().map(|(i, x)| pos2(r.left() + (i as f32 + vers) / n * r.width(), r.bottom() - 1.5 - (x / max.max(0.001)).clamp(0.0, 1.0) * (r.height() - 4.0))).collect();
        let mut m = Mesh::default();
        for (i, q) in pts.iter().enumerate() {
            m.colored_vertex(*q, c.gamma_multiply(0.28));
            m.colored_vertex(pos2(q.x, r.bottom()), c.gamma_multiply(0.04));
            if i > 0 {
                let b = (i as u32 - 1) * 2;
                m.add_triangle(b, b + 1, b + 2);
                m.add_triangle(b + 1, b + 2, b + 3);
            }
        }
        p.add(m);
        p.line(pts, Stroke::new(1.8, *c));
    }
}
pub fn ring(ui: &mut Ui, anteil: f32, g: f32, c: Color32, mitte: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(g), Sense::hover());
    let rad = g / 2.0 - 5.0;
    let bogen = |a: f32| -> Vec<Pos2> { (0..=64).map(|i| { let w = -std::f32::consts::FRAC_PI_2 + a * std::f32::consts::TAU * i as f32 / 64.0; r.center() + rad * vec2(w.cos(), w.sin()) }).collect() };
    ui.painter().line(bogen(1.0), Stroke::new(7.0, ui.visuals().widgets.inactive.bg_fill));
    if anteil > 0.0 {
        ui.painter().line(bogen(anteil.clamp(0.0, 1.0)), Stroke::new(7.0, c));
    }
    ui.painter().text(r.center(), Align2::CENTER_CENTER, mitte, FontId::new(g * 0.22, FontFamily::Name("fett".into())), ui.visuals().override_text_color.unwrap());
}
pub fn marke(ui: &mut Ui, t: &str, c: Color32) {
    let d = ui.visuals().dark_mode;
    let tc = if d { c.lerp_to_gamma(Color32::WHITE, 0.35) } else { c.lerp_to_gamma(Color32::BLACK, 0.35) };
    Frame::new().fill(c.gamma_multiply(0.16)).corner_radius(6).inner_margin(Margin::symmetric(7, 2)).show(ui, |ui| ui.label(RichText::new(t).size(12.0).color(tc)));
}
pub fn suchfeld(ui: &mut Ui, s: &mut String, h: &str) -> Response {
    ui.add(TextEdit::singleline(s).hint_text(h).desired_width(265.0).margin(Margin::symmetric(10, 6)))
}
pub fn warten(ui: &mut Ui, p: &crate::util::Fortschritt) {
    ui.horizontal(|ui| {
        ui.spinner();
        let t = crate::util::sperre(&p.text).clone();
        ui.label(if t.is_empty() { "Einen Moment …".to_string() } else { t });
        if ui.button("Abbrechen").clicked() {
            p.stopp.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some((t, an)) = crate::util::sperre(&p.knopf).as_mut() { if ui.add_enabled(!*an, Button::new(fett(t.as_str(), 14.0))).clicked() { *an = true; } }
    });
    let a = *crate::util::sperre(&p.anteil);
    if let Some(a) = a {
        let c = akzent(ui);
        balken(ui, a, ui.available_width().min(520.0), 8.0, c);
    }
}
pub fn zeile(ui: &mut Ui, n: &str, w: impl Into<String>) {
    let w = w.into();
    if w.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        let c = schwach(ui);
        ui.allocate_ui_with_layout(vec2(150.0, 20.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(150.0); ui.add(Label::new(RichText::new(n).color(c)).truncate()); });
        ui.add(Label::new(w).wrap().selectable(true));
    });
}
pub fn pfeil(ui: &mut Ui, auf: bool) -> Response {
    let (r, a) = ui.allocate_exact_size(vec2(12.0, 20.0), Sense::click());
    let c = r.center();
    let p = if auf { vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 2.5), c + vec2(4.0, -2.0)] } else { vec![c + vec2(-2.0, -4.0), c + vec2(2.5, 0.0), c + vec2(-2.0, 4.0)] };
    ui.painter().line(p, Stroke::new(1.8, schwach(ui)));
    a.on_hover_cursor(CursorIcon::PointingHand)
}
/// Spaltenkopf mit Sortierung
pub fn sortkopf(ui: &mut Ui, t: &str, i: usize, sort: &mut (usize, bool), absteigend: bool) {
    let an = sort.0 == i;
    let r = ui.add(Button::new(if an { fett(t, 13.0) } else { RichText::new(t).size(13.0) }).frame(false));
    if an {
        let c = pos2(r.rect.right() + 5.0, r.rect.center().y);
        let d = if sort.1 { 3.0 } else { -3.0 };
        ui.painter().add(Shape::convex_polygon(vec![c + vec2(-3.5, -d / 2.0), c + vec2(3.5, -d / 2.0), c + vec2(0.0, d)], akzent(ui), Stroke::NONE));
    }
    if r.on_hover_text("Sortieren").clicked() {
        *sort = if an { (i, !sort.1) } else { (i, absteigend) };
    }
}
pub fn egui_tabelle<'a>(ui: &'a mut Ui, id: &str, spalten: &[egui_extras::Column]) -> egui_extras::TableBuilder<'a> {
    let mut t = egui_extras::TableBuilder::new(ui).id_salt(id).striped(true).resizable(true).auto_shrink([false, false]).cell_layout(Layout::left_to_right(Align::Center));
    for s in spalten {
        t = t.column(*s);
    }
    t
}
#[allow(unused_imports)]
use egui as _;
