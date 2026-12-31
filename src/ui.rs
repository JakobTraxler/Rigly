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
            s.spacing.window_margin = Margin::same(20);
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
pub enum Sym { Haus, Hoch, Prozesse, Chip, Paket, Update, Start, Platte, Registry, Schluessel, Schild, Blitz, Netz, Test, Zahnrad, Akku, Kuchen, Info, Blatt, Waage, Foto, Video, Fenster, Wolke, Dokument, Uhr, Muell, Punkte, Ziel, Ordner, Kreuz, Haken, Drehen, Warnung, Ton, Funk, Usb, Bluetooth, Tastatur, Stift, Spalten, Raster, Schloss }
fn bogen(x: f32, y: f32, r: f32, von: f32, bis: f32) -> Vec<(f32, f32)> {
    (0..=24).map(|i| { let w = (von + (bis - von) * i as f32 / 24.0).to_radians(); (x + r * w.cos(), y + r * w.sin()) }).collect()
}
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
        Sym::Chip => { b(6., 6., 12., 12.); b(10., 10., 4., 4.); for i in [9., 15.] { l(&[(i, 6.), (i, 2.5)]); l(&[(i, 18.), (i, 21.5)]); l(&[(6., i), (2.5, i)]); l(&[(18., i), (21.5, i)]); } }
        Sym::Paket => { l(&[(12., 2.5), (21., 7.), (21., 17.), (12., 21.5), (3., 17.), (3., 7.), (12., 2.5)]); l(&[(3., 7.), (12., 11.5), (21., 7.)]); l(&[(12., 11.5), (12., 21.5)]); }
        Sym::Update => { l(&[(12., 3.), (12., 15.)]); l(&[(7., 10.), (12., 15.), (17., 10.)]); l(&[(4., 16.), (4., 21.), (20., 21.), (20., 16.)]); }
        Sym::Hoch => { l(&[(12., 3.), (12., 15.)]); l(&[(7., 8.), (12., 3.), (17., 8.)]); l(&[(4., 16.), (4., 21.), (20., 21.), (20., 16.)]); }
        Sym::Start => { k(12., 12., 9.5); l(&[(10., 8.), (16., 12.), (10., 16.), (10., 8.)]); }
        Sym::Platte => { b(3., 5., 18., 14.); l(&[(3., 14.), (21., 14.)]); k(17., 16.6, 0.7); l(&[(6., 16.6), (11., 16.6)]); }
        Sym::Registry => { b(3., 3., 7., 7.); b(14., 3., 7., 7.); b(3., 14., 7., 7.); l(&[(14., 17.5), (21., 17.5)]); l(&[(17.5, 14.), (17.5, 21.)]); }
        Sym::Schluessel => { l(&[(14., 6.5), (17.5, 3.), (20., 3.2), (17., 6.2), (17.8, 7.), (20.8, 4.), (21., 7.), (18., 10.), (15.5, 10.), (6., 20.), (4., 20.), (4., 18.), (14., 8.5), (14., 6.5)]); }
        Sym::Schild => { l(&[(12., 2.5), (20., 5.5), (20., 12.), (17., 18.), (12., 21.5), (7., 18.), (4., 12.), (4., 5.5), (12., 2.5)]); l(&[(8.5, 12.), (11., 14.5), (15.5, 9.)]); }
        Sym::Blitz => { l(&[(13., 2.5), (4., 14.), (11.5, 14.), (10.5, 21.5), (20., 10.), (12.5, 10.), (13., 2.5)]); }
        Sym::Akku => { b(2.5, 7., 16., 10.); l(&[(21.5, 10.), (21.5, 14.)]); l(&[(6., 10.), (6., 14.)]); l(&[(9.5, 10.), (9.5, 14.)]); l(&[(13., 10.), (13., 14.)]); }
        Sym::Netz => { k(12., 12., 9.5); l(&[(2.5, 12.), (21.5, 12.)]); l(&[(12., 2.5), (8.5, 7.), (8., 12.), (8.5, 17.), (12., 21.5), (15.5, 17.), (16., 12.), (15.5, 7.), (12., 2.5)]); }
        Sym::Test => { l(&[(3., 17.), (3., 14.), (5., 9.), (9., 6.), (12., 5.5), (15., 6.), (19., 9.), (21., 14.), (21., 17.)]); l(&[(12., 16.), (16.5, 10.)]); k(12., 16.5, 1.5); }
        Sym::Kuchen => { l(&bogen(11., 13., 8.5, 0.0, 270.0)); l(&[(11., 4.5), (11., 13.), (19.5, 13.)]); l(&bogen(14., 10., 7.5, 270.0, 360.0)); l(&[(14., 2.5), (14., 10.), (21.5, 10.)]); }
        Sym::Info => { k(12., 12., 9.5); l(&[(12., 11.), (12., 17.)]); k(12., 7.5, 0.6); }
        Sym::Blatt => { l(&[(5., 19.), (4.5, 12.), (8., 6.5), (14., 4.), (21., 3.5), (20., 11.), (17., 16.5), (11., 18.5), (5.5, 17.)]); l(&[(3., 21.5), (6., 16.), (11., 11.5), (15., 9.)]); }
        Sym::Waage => { l(&[(12., 3.), (12., 21.)]); l(&[(8., 21.), (16., 21.)]); l(&[(4., 6.), (20., 6.)]); for x in [5., 19.] { l(&[(x - 3.5, 14.), (x, 6.), (x + 3.5, 14.), (x + 2.0, 16.), (x - 2.0, 16.), (x - 3.5, 14.)]); } }
        Sym::Foto => { b(3., 4., 18., 16.); k(8.5, 9.5, 1.8); l(&[(3., 18.), (9., 13.5), (12., 16.), (16., 11.), (21., 16.)]); }
        Sym::Video => { b(2.5, 6., 13., 12.); l(&[(15.5, 11.), (21.5, 7.), (21.5, 17.), (15.5, 13.)]); }
        Sym::Fenster => { l(&[(3., 5.5), (10.5, 4.5), (10.5, 11.5), (3., 11.5), (3., 5.5)]); l(&[(13., 4.2), (21., 3.), (21., 11.5), (13., 11.5), (13., 4.2)]); l(&[(3., 13.5), (10.5, 13.5), (10.5, 20.), (3., 19.), (3., 13.5)]); l(&[(13., 13.5), (21., 13.5), (21., 21.5), (13., 20.4), (13., 13.5)]); }
        Sym::Wolke => { l(&[(7., 19.), (4., 18.), (2.5, 15.), (4., 12.), (6.5, 11.2), (7.5, 8.), (10.5, 5.5), (14., 5.8), (17., 8.5), (17.6, 11.2), (20.3, 12.), (21.6, 15.), (20., 18.), (17.5, 19.), (7., 19.)]); }
        Sym::Dokument => { l(&[(14., 2.5), (5., 2.5), (5., 21.5), (19., 21.5), (19., 7.5), (14., 2.5), (14., 7.5), (19., 7.5)]); l(&[(8.5, 12.5), (15.5, 12.5)]); l(&[(8.5, 16.5), (15.5, 16.5)]); }
        Sym::Uhr => { k(12., 12., 9.5); l(&[(12., 6.5), (12., 12.), (16., 14.5)]); }
        Sym::Muell => { l(&[(3.5, 6.), (20.5, 6.)]); l(&[(8.5, 6.), (8.5, 3.), (15.5, 3.), (15.5, 6.)]); l(&[(5.5, 6.), (6.5, 21.), (17.5, 21.), (18.5, 6.)]); l(&[(10., 10.), (10., 17.)]); l(&[(14., 10.), (14., 17.)]); }
        Sym::Punkte => { for x in [5., 12., 19.] { k(x, 12., 1.2); } }
        Sym::Ziel => { k(12., 12., 7.); for (x, y) in [(0., -1.), (0., 1.), (1., 0.), (-1., 0.)] { l(&[(12. + 4. * x, 12. + 4. * y), (12. + 10.5 * x, 12. + 10.5 * y)]); } }
        Sym::Ordner => { l(&[(3., 19.5), (3., 4.5), (9., 4.5), (11.5, 7.5), (21., 7.5), (21., 19.5), (3., 19.5)]); }
        Sym::Kreuz => { l(&[(5.5, 5.5), (18.5, 18.5)]); l(&[(18.5, 5.5), (5.5, 18.5)]); }
        Sym::Haken => { l(&[(4., 12.5), (9.5, 18.), (20., 6.5)]); }
        Sym::Drehen => { l(&bogen(12., 12., 8.5, 20.0, 320.0)); l(&[(20.5, 3.), (20.5, 8.5), (15., 8.5)]); }
        Sym::Warnung => { l(&[(12., 3.), (22., 20.5), (2., 20.5), (12., 3.)]); l(&[(12., 9.5), (12., 14.5)]); k(12., 17.5, 0.5); }
        Sym::Ton => { l(&[(11.5, 5.), (6.5, 9.), (3., 9.), (3., 15.), (6.5, 15.), (11.5, 19.), (11.5, 5.)]); l(&bogen(11.5, 12., 4.5, 320.0, 400.0)); l(&bogen(11.5, 12., 8.5, 315.0, 405.0)); }
        Sym::Funk => { k(12., 18.5, 1.0); for (i, w) in [(4.5, 45.0f32), (9.0, 45.0), (13.5, 45.0)] { l(&bogen(12., 18.5, i, 270.0 - w, 270.0 + w)); } }
        Sym::Usb => { l(&[(12., 21.), (12., 3.)]); l(&[(9.5, 5.5), (12., 2.5), (14.5, 5.5)]); l(&[(12., 17.), (6., 13.), (6., 9.5)]); l(&[(12., 14.), (18., 11.), (18., 8.)]); k(12., 20.5, 1.5); }
        Sym::Bluetooth => { l(&[(6., 7.), (17.5, 17.), (12., 22.), (12., 2.), (17.5, 7.), (6., 17.)]); }
        Sym::Tastatur => { b(2., 6., 20., 12.); for x in [6., 10., 14., 18.] { k(x, 10., 0.5); } l(&[(7.5, 14.5), (16.5, 14.5)]); }
        Sym::Stift => { l(&[(4., 16.), (15.5, 4.5), (19.5, 8.5), (8., 20.), (4., 20.), (4., 16.)]); l(&[(13., 7.), (17., 11.)]); l(&[(12., 21.), (21., 21.)]); }
        Sym::Spalten => { b(3., 4., 18., 16.); l(&[(9., 4.), (9., 20.)]); l(&[(15., 4.), (15., 20.)]); }
        Sym::Raster => { for x in 0..5 { for y in 0..5 { k(4. + 4. * x as f32, 4. + 4. * y as f32, 0.5); } } }
        Sym::Schloss => { b(4.5, 11., 15., 10.); l(&[(8., 11.), (8., 7.), (9.5, 4.), (12., 3.), (14.5, 4.), (16., 7.), (16., 11.)]); }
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
    let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    a.widget_info(|| WidgetInfo::selected(Role::Button, true, an, t));
    let ak = akzent(ui);
    if an {
        ui.painter().rect_filled(r, 7.0, ui.visuals().selection.bg_fill);
        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0.0, 6.0), vec2(3.0, 18.0)), 2.0, ak);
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
        if c != SCHLECHT { ui.add(Label::new(t).wrap()); return; }
        ui.horizontal(|ui| {
            let b = (ui.available_width() - 150.0).max(120.0);
            ui.vertical(|ui| { ui.set_width(b); ui.add(Label::new(t).wrap().selectable(true)); });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| kopierknopf(ui, t));
        });
    });
}
/// Fehler mit Knopf zum Kopieren
pub fn fehler(ui: &mut Ui, t: &str) {
    if t.starts_with("Abgebrochen") { return hinweis(ui, MITTEL, t); }
    hinweis(ui, SCHLECHT, t);
}
pub fn fehlertext(t: &str) -> String { format!("Rigly {} · {}\n{t}", env!("CARGO_PKG_VERSION"), crate::util::jetzt()) }
pub fn kopierknopf(ui: &mut Ui, t: &str) {
    let id = Id::unique(("kopiert", t.len(), t.chars().take(40).collect::<String>()));
    let jetzt = ui.input(|i| i.time);
    let eben = ui.data(|d| d.get_temp::<f64>(id)).is_some_and(|x| jetzt - x < 2.5);
    if ui.button(if eben { "Kopiert" } else { "Fehler kopieren" }).clicked() { ui.ctx().copy_text(fehlertext(t)); ui.data_mut(|d| d.insert_temp(id, jetzt)); }
}
/// Karte mit farbigem Rand, die sich anklicken lässt
pub fn wahlkarte(ui: &mut Ui, an: bool, rand_c: Option<Color32>, groesse: Vec2, f: impl FnOnce(&mut Ui)) -> Response {
    let (r, a) = ui.allocate_exact_size(groesse, Sense::click());
    let ak = akzent(ui);
    let d = ui.visuals().dark_mode;
    let bg = if a.hovered() { ui.visuals().widgets.inactive.weak_bg_fill } else { kartenfarbe(ui) };
    let st = if an { Stroke::new(2.0, ak) } else if a.has_focus() || a.hovered() { Stroke::new(1.0, ak) } else { Stroke::new(1.0, rand_c.unwrap_or(rand(d))) };
    ui.painter().rect(r, 11.0, bg, st, StrokeKind::Inside);
    let mut k = ui.new_child(UiBuilder::new().max_rect(r.shrink(13.0)).layout(Layout::top_down(Align::LEFT)));
    k.set_clip_rect(r.shrink(2.0).intersect(ui.clip_rect()));
    f(&mut k);
    a.on_hover_cursor(CursorIcon::PointingHand)
}
/// n gleich breite Spalten; gibt die Breite einer Kachel zurück
pub fn spaltenbreite(ui: &Ui, n: usize) -> f32 { ((ui.available_width() - ui.spacing().item_spacing.x * (n as f32 - 1.0)) / n as f32).floor() }
/// kleine Wertkachel: Bezeichnung oben, Zahl darunter
pub fn wert(ui: &mut Ui, breite: f32, t: &str, w: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(breite, 60.0), Sense::hover());
    ui.painter().rect_filled(r, 9.0, ui.visuals().widgets.inactive.weak_bg_fill);
    let p = ui.painter_at(r.shrink(4.0));
    p.text(r.left_top() + vec2(13.0, 11.0), Align2::LEFT_TOP, t, FontId::proportional(12.5), schwach(ui));
    p.text(r.left_bottom() + vec2(13.0, -9.0), Align2::LEFT_BOTTOM, w, FontId::new(18.0, FontFamily::Name("fett".into())), ui.visuals().override_text_color.unwrap());
}
/// Kopf mit Knöpfen rechts
pub fn kopf_mit(ui: &mut Ui, t: &str, u: &str, rechts: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let b = ui.available_width();
        ui.vertical(|ui| { ui.set_width(b * 0.56); ui.heading(t); let c = schwach(ui); ui.add(Label::new(RichText::new(u).color(c)).wrap()); });
        ui.with_layout(Layout::right_to_left(Align::Center), rechts);
    });
    ui.add_space(6.0);
}

// ------------------------------------------------------------------ Hardware-Bilder (selbst gezeichnet)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Bild { Nvme, Ssd, Hdd, Stick, Sd, Cpu, Gpu, Ram, Akku, Laptop, Mainboard, Schirm }
/// Zeichnet ein Bild in die Mitte von `r`. Raster 120 x 72.
pub fn bild(p: &Painter, r: Rect, b: Bild) {
    let s = (r.width() / 120.0).min(r.height() / 72.0);
    let o = r.center() - vec2(60.0, 36.0) * s;
    let k = |x: f32, y: f32, w: f32, h: f32, rr: f32, c: (u8, u8, u8)| { p.rect_filled(Rect::from_min_size(o + vec2(x, y) * s, vec2(w, h) * s), rr * s, Color32::from_rgb(c.0, c.1, c.2)); };
    let kr = |x: f32, y: f32, rr: f32, c: (u8, u8, u8)| { p.circle_filled(o + vec2(x, y) * s, rr * s, Color32::from_rgb(c.0, c.1, c.2)); };
    let li = |a: (f32, f32), b: (f32, f32), w: f32, c: (u8, u8, u8)| { p.line_segment([o + vec2(a.0, a.1) * s, o + vec2(b.0, b.1) * s], Stroke::new(w * s, Color32::from_rgb(c.0, c.1, c.2))); };
    const GRUEN: (u8, u8, u8) = (22, 110, 84);
    const DUNKEL: (u8, u8, u8) = (38, 40, 54);
    const GOLD: (u8, u8, u8) = (214, 164, 60);
    const VIO: (u8, u8, u8) = (103, 76, 196);
    const HELL: (u8, u8, u8) = (196, 199, 212);
    match b {
        Bild::Nvme => { k(4., 20., 112., 32., 3., GRUEN); for i in 0..6 { k(3., 22. + i as f32 * 4.8, 6., 2.8, 0.5, GOLD); } k(18., 26., 26., 20., 2., DUNKEL); k(48., 26., 26., 20., 2., DUNKEL); k(80., 28., 16., 16., 2., (70, 73, 90)); kr(115., 36., 4.5, (120, 124, 140)); }
        Bild::Ssd => { k(24., 8., 72., 56., 5., (62, 65, 82)); k(30., 14., 60., 32., 3., (84, 88, 108)); k(36., 21., 34., 5., 2., HELL); k(36., 31., 22., 4., 2., (140, 144, 162)); k(38., 59., 26., 5., 1., GOLD); }
        Bild::Hdd => { k(26., 2., 68., 68., 6., (120, 124, 142)); kr(58., 34., 26., (214, 216, 226)); kr(58., 34., 8., (150, 154, 170)); kr(58., 34., 3., (90, 93, 110)); li((85., 62.), (64., 40.), 6., DUNKEL); kr(85., 61., 6., DUNKEL); }
        Bild::Stick => { k(12., 20., 72., 32., 7., VIO); k(84., 26., 26., 20., 2., HELL); k(92., 30., 6., 4., 0.5, DUNKEL); k(92., 38., 6., 4., 0.5, DUNKEL); kr(22., 36., 4., (255, 255, 255)); k(34., 32., 34., 8., 3., (150, 126, 232)); }
        Bild::Sd => { p.add(Shape::convex_polygon([(36., 4.), (72., 4.), (86., 18.), (86., 68.), (36., 68.)].iter().map(|q| o + vec2(q.0, q.1) * s).collect(), Color32::from_rgb(62, 65, 82), Stroke::NONE)); for i in 0..5 { k(41. + i as f32 * 7., 9., 4.5, 12., 1., GOLD); } k(42., 32., 38., 26., 3., VIO); }
        Bild::Cpu => { for i in 0..7 { let a = 32. + i as f32 * 9.; k(a, 2., 4., 68., 1., GOLD); k(26., 8. + i as f32 * 9. - 4., 68., 4., 1., GOLD); } k(30., 6., 60., 60., 4., GRUEN); k(40., 16., 40., 40., 4., HELL); k(46., 23., 18., 3., 1., (130, 134, 152)); k(46., 30., 26., 3., 1., (130, 134, 152)); }
        Bild::Gpu => { k(4., 8., 5., 60., 1., (150, 154, 170)); k(9., 14., 104., 42., 6., (62, 65, 84)); k(26., 56., 50., 6., 1., GOLD); for x in [38., 82.] { kr(x, 35., 17., (92, 96, 120)); for i in 0..6 { let w = i as f32 * std::f32::consts::PI / 3.0; li((x, 35.), (x + 14. * w.cos(), 35. + 14. * w.sin()), 3., (150, 126, 232)); } kr(x, 35., 4.5, DUNKEL); } }
        Bild::Ram => { k(4., 18., 112., 34., 3., GRUEN); for i in 0..4 { k(12. + i as f32 * 26., 24., 18., 18., 2., DUNKEL); } for i in 0..20 { if i != 11 { k(8. + i as f32 * 5.2, 50., 3.4, 7., 0.5, GOLD); } } }
        Bild::Akku => { k(14., 16., 84., 40., 7., DUNKEL); k(98., 28., 7., 16., 2., (120, 124, 142)); k(21., 23., 70., 26., 4., (46, 160, 97)); p.add(Shape::convex_polygon([(60., 24.), (47., 38.), (56., 38.)].iter().map(|q| o + vec2(q.0, q.1) * s).collect(), Color32::WHITE, Stroke::NONE)); p.add(Shape::convex_polygon([(52., 48.), (65., 34.), (56., 34.)].iter().map(|q| o + vec2(q.0, q.1) * s).collect(), Color32::WHITE, Stroke::NONE)); }
        Bild::Laptop => { k(24., 6., 72., 48., 4., DUNKEL); k(29., 11., 62., 38., 2., (232, 226, 252)); let q = [(33., 32.), (46., 32.), (52., 18.), (60., 43.), (67., 27.), (72., 32.), (87., 32.)]; for w in q.windows(2) { li(w[0], w[1], 2.5, VIO); } p.add(Shape::convex_polygon([(20., 56.), (100., 56.), (112., 66.), (8., 66.)].iter().map(|q| o + vec2(q.0, q.1) * s).collect(), Color32::from_rgb(130, 134, 152), Stroke::NONE)); }
        Bild::Schirm => { k(16., 4., 88., 54., 5., DUNKEL); k(21., 9., 78., 44., 2., (127, 180, 234)); p.add(Shape::convex_polygon([(21., 53.), (21., 44.), (43., 26.), (62., 44.), (62., 53.)].iter().map(|q| o + vec2(q.0, q.1) * s).collect(), Color32::from_rgb(75, 47, 168), Stroke::NONE)); p.add(Shape::convex_polygon([(52., 53.), (72., 30.), (99., 50.), (99., 53.)].iter().map(|q| o + vec2(q.0, q.1) * s).collect(), Color32::from_rgb(103, 76, 196), Stroke::NONE)); k(52., 58., 16., 7., 0., (120, 124, 142)); k(42., 64., 36., 4., 2., (120, 124, 142)); }
        Bild::Mainboard => { k(26., 2., 68., 68., 4., GRUEN); k(34., 12., 24., 24., 2., HELL); for i in 0..3 { k(66. + i as f32 * 8., 8., 4., 34., 1., DUNKEL); } k(32., 46., 46., 5., 1., DUNKEL); k(32., 56., 34., 5., 1., DUNKEL); kr(84., 58., 5., (196, 199, 212)); }
    }
}
pub fn bild_ui(ui: &mut Ui, b: Bild, g: Vec2) { let (r, _) = ui.allocate_exact_size(g, Sense::hover()); bild(ui.painter(), r, b); }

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
    let g = ui.painter().layout_no_wrap(t.into(), FontId::proportional(12.0), tc);
    let (r, a) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 21.0), Sense::hover());
    a.widget_info(|| WidgetInfo::labeled(Role::Label, true, t));
    ui.painter().rect_filled(r, 6.0, c.gamma_multiply(0.16));
    ui.painter().galley(r.center() - g.size() / 2.0, g, tc);
}
/// Marke in der Mitte einer Kachel
pub fn marke_mitte(ui: &mut Ui, t: &str, c: Color32) {
    let b = ui.painter().layout_no_wrap(t.into(), FontId::proportional(12.0), c).size().x + 14.0;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::hover());
    let mut k = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(r.center(), vec2(b.min(r.width()), 21.0))).layout(Layout::left_to_right(Align::Center)));
    marke(&mut k, t, c);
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
pub fn rahmen(ctx: &Context) -> Frame { Frame::popup(&ctx.global_style()).inner_margin(Margin::same(20)).corner_radius(12) }
/// Dialogfenster mit genug Rand
pub fn fenster(id: &'static str) -> Modal { Modal::new(Id::unique(id)) }
pub fn eintraege(n: usize) -> String { if n == 1 { "1 Eintrag".into() } else { format!("{n} Einträge") } }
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
