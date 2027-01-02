//! Lüfter: Drehzahlen, volle Drehzahl und eigene Kurven je Energiemodus.
//! Huawei MateBook 14 (FLMH): der Sensor-Helfer regelt, solange Rigly läuft. Lenovo Legion und LOQ: der Laptop speichert die Kurve selbst und
//! nimmt sie nur auf der Stufe „Benutzerdefiniert“ an. Andere Geräte werden nur angezeigt.
use crate::live::Daten;
use crate::mess::{Stat, Teil};
use crate::reg::{self, Wurzel};
use crate::ui::*;
use crate::util::*;
use crate::vergleich::NAMEN;
use crate::Gemeinsam;
use eframe::egui::*;
use std::time::Instant;

pub const ZAHL: usize = 10;
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Kurve { pub an: bool, pub stufen: Vec<u8> }
impl Default for Kurve { fn default() -> Self { Self { an: false, stufen: vec![] } } }

// Huawei: feste Temperaturstufen und die Drehzahlen, die die Firmware kennt
const H_TEMP: [u32; 7] = [0, 50, 58, 64, 70, 76, 82];
const H_UPM: [u32; 7] = [3200, 3800, 5100, 6300, 7400, 9300, 12000];
const H_MIN: [u8; 7] = [0, 0, 0, 1, 2, 3, 4];
// Lenovo: zehn Stufen, so viel verlangt auch das Lenovo Legion Toolkit mindestens
const L_MIN: [u8; 10] = [1, 1, 1, 1, 1, 1, 1, 1, 3, 5];

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Lenovo { pub weg: String, pub voll: i32, pub upm: Vec<u32>, pub temp: Vec<u32> }
#[derive(Clone, Debug, PartialEq)]
pub enum Art { Huawei, Lenovo(Lenovo) }
/// Was der Editor über die Kurve eines Geräts wissen muss
pub struct Form { pub temp: Vec<u32>, pub upm: Vec<u32>, pub min: Vec<u8> }
impl Art {
    pub fn form(&self) -> Option<Form> {
        match self {
            Art::Huawei => Some(Form { temp: H_TEMP.to_vec(), upm: H_UPM.to_vec(), min: H_MIN.to_vec() }),
            Art::Lenovo(l) => {
                let steigt = |v: &[u32]| v.len() == ZAHL && v.windows(2).all(|w| w[0] <= w[1]) && v[9] > 0;
                (steigt(&l.upm) && steigt(&l.temp)).then(|| { let f = if l.upm[9] < 200 { 100 } else { 1 }; Form { temp: l.temp.clone(), upm: std::iter::once(0).chain(l.upm.iter().map(|x| x * f)).collect(), min: L_MIN.to_vec() } })
            }
        }
    }
    pub fn kann_voll(&self) -> bool { match self { Art::Huawei => true, Art::Lenovo(l) => !l.weg.is_empty() } }
}
/// Vorschlag je Modus: leise, mittel, kräftig
fn vorgabe(f: &Form, modus: usize) -> Vec<u8> {
    let max = f.upm.len() as u8 - 1;
    let n = f.temp.len();
    (0..n).map(|i| { let grund = if n == 7 { [0, 0, 1, 2, 3, 4, 5][i] } else { i as u8 + 1 }; (grund + if modus == 2 { 1 } else { 0 }).saturating_sub((modus == 0 && i < n - 3) as u8).clamp(f.min[i], max) }).collect()
}
/// Erlaubte Werte, und nie leiser bei höherer Temperatur
fn richten(s: &mut [u8], f: &Form) {
    let max = f.upm.len() as u8 - 1;
    let mut vor = 0;
    for (x, m) in s.iter_mut().zip(&f.min) { *x = (*x).clamp(*m, max).max(vor); vor = *x; }
}
fn gueltig(k: &Kurve, f: &Form, modus: usize) -> Vec<u8> { let mut s = if k.stufen.len() == f.temp.len() { k.stufen.clone() } else { vorgabe(f, modus) }; richten(&mut s, f); s }

// ------------------------------------------------------------------ Lenovo
const L_FN: &str = "$f=Get-CimInstance -Namespace root/WMI -ClassName LENOVO_FAN_METHOD -EA SilentlyContinue|Select-Object -First 1;$x=Get-CimInstance -Namespace root/WMI -ClassName LENOVO_OTHER_METHOD -EA SilentlyContinue|Select-Object -First 1;\
    function Voll{if($x){try{$r=Invoke-CimMethod -InputObject $x -MethodName GetFeatureValue -Arguments @{IDs=[uint32]67239936};if([int]$r.Value -in 0,1){return ,@('neu',[int]$r.Value)}}catch{}};if($f){try{$r=Invoke-CimMethod -InputObject $f -MethodName Fan_Get_FullSpeed;return ,@('alt',[int][bool]$r.Status)}catch{}};return ,@('',-1)};";
const L_AUS: &str = "$v=Voll;$t=@(Get-CimInstance -Namespace root/WMI -ClassName LENOVO_FAN_TABLE_DATA -EA SilentlyContinue|?{[int]$_.Fan_Id -eq 1 -and [int]$_.Sensor_ID -in 1,4 -and ($null -eq $_.Mode -or [int]$_.Mode -eq 255)}|Sort-Object Sensor_ID -Descending)|Select-Object -First 1;\
    [pscustomobject]@{weg=$v[0];voll=$v[1];upm=@($t.FanTable_Data|?{$null -ne $_}|%{[int]$_});temp=@($t.SensorTable_Data|?{$null -ne $_}|%{[int]$_})}|ConvertTo-Json -Compress";
fn voll_skript(an: bool) -> String {
    format!("$v=Voll;if($v[0] -eq 'neu'){{$null=Invoke-CimMethod -InputObject $x -MethodName SetFeatureValue -Arguments @{{IDs=[uint32]67239936;value=[uint32]{0}}}}}elseif($v[0] -eq 'alt'){{$null=Invoke-CimMethod -InputObject $f -MethodName Fan_Set_FullSpeed -Arguments @{{Status={1}}}}}else{{throw 'keine volle Drehzahl'}};Start-Sleep -Milliseconds 500;", an as u8, if an { "$true" } else { "$false" })
}
fn kurve_skript(s: &[u8]) -> String {
    format!("$k=@({});$b=New-Object 'byte[]' 64;$b[0]=1;$b[2]=10;for($i=0;$i -lt 10;$i++){{$b[6+2*$i]=[byte]$k[$i]}};if((W 'GetSmartFanMode') -ne 255){{$null=Invoke-CimMethod -InputObject $o -MethodName SetSmartFanMode -Arguments @{{Data=[uint32]255}};Start-Sleep -Milliseconds 800}};if((W 'GetSmartFanMode') -ne 255){{throw 'Der Laptop nimmt die Stufe Benutzerdefiniert nicht an.'}};\
        $ok=$false;for($n=0;$n -lt 3 -and -not $ok;$n++){{$null=Invoke-CimMethod -InputObject $f -MethodName Fan_Set_Table -Arguments @{{FanTable=[byte[]]$b}};Start-Sleep -Milliseconds 300;$r=@((Invoke-CimMethod -InputObject $f -MethodName Fan_Get_Table -Arguments @{{FanID=[byte]1;SensorID=[byte]1}}).FanTable|Select-Object -First 10|%{{[int]$_}});$ok=($r -join ',') -eq ($k -join ',')}};if(-not $ok){{throw 'Der Laptop hat die Kurve nicht gespeichert.'}};", s.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
}
fn lenovo_lesen() -> Erg<Lenovo> { ps_json::<Lenovo>(&format!("$ErrorActionPreference='Stop';{L_FN}{L_AUS}"))?.into_iter().next().ok_or("keine Antwort".into()) }
fn lenovo_tun(s: &str) -> Erg<Lenovo> {
    let t = powershell_bis(&format!("{}{L_FN}{s}{L_AUS}", crate::modus::LENOVO_LESEN), || false).map_err(|e| e.trim_start_matches("Fehler: ").to_string())?.unwrap_or_default();
    serde_json::from_str(t.trim()).map_err(|_| "Die Antwort des Laptops ist nicht lesbar.".to_string())
}
fn erkennen() -> Option<Art> {
    let k = reg::auf(Wurzel::Hklm, r"HARDWARE\DESCRIPTION\System\BIOS")?;
    let (h, m) = (reg::text(&k, "SystemManufacturer").to_lowercase(), reg::text(&k, "SystemProductName").to_uppercase());
    if h.starts_with("huawei") && m.starts_with("FLMH") { return Some(Art::Huawei); }
    if !h.starts_with("lenovo") || crate::laptop::thinkpad() { return None; }
    match lenovo_lesen() { Ok(l) => { log(&format!("Lüfter Lenovo: {l:?}")); let a = Art::Lenovo(l); (a.kann_voll() || a.form().is_some()).then_some(a) } Err(e) => { log(&format!("Lüfter Lenovo: {e}")); None } }
}

// ------------------------------------------------------------------ Steuerung
#[derive(Default)]
pub struct Steuerung {
    pub kann: Laden<Option<Art>>,
    pub voll: bool,
    job: Option<Job<Lenovo>>,
    /// zuletzt erfolgreich eingestellt (Befehl, Lauf des Helfers)
    gesetzt: Option<(String, u32)>,
    zuletzt: Option<Instant>,
    pub meldung: String,
    /// Der Stand der Lenovo-Stufe muss neu gelesen werden
    pub stand_neu: bool,
    /// Die Kurve wird gerade gezogen, erst danach einstellen
    zieht: bool,
    reiter: usize,
}
impl Steuerung {
    pub fn art(&self) -> Option<&Art> { self.kann.da.as_ref().and_then(|a| a.as_ref()) }
    fn soll(&self, kurven: &[Kurve; 3], m: Option<u8>) -> String {
        if self.voll { return "voll".into(); }
        let (Some(a), Some(m)) = (self.art(), m) else { return "auto".into() };
        let m = m as usize % 3;
        match a.form() { Some(f) if kurven[m].an => { let s = gueltig(&kurven[m], &f, m); if *a == Art::Huawei { format!("kurve {}", s.iter().zip(&f.temp).map(|(s, t)| format!("{t}:{}", f.upm[*s as usize])).collect::<Vec<_>>().join(" ")) } else { format!("kurve {m} {}", s.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")) } } _ => "auto".into() }
    }
}
/// Läuft ständig mit, auch bei minimiertem Fenster
pub fn takt(g: &mut Gemeinsam) {
    if g.luefter.kann.pruef() { if let Some(Art::Lenovo(l)) = g.luefter.art() { let v = l.voll == 1; g.luefter.voll = v; if v { g.luefter.gesetzt = Some(("voll".into(), 0)); } } }
    if cfg!(feature = "demo") || g.luefter.zieht { return; }
    if g.luefter.kann.nie() { g.luefter.kann.start(|_| Ok(erkennen())); }
    crate::modus::KURVEN.store(if g.luefter.art().and_then(|a| a.form()).is_some() { (0..3).filter(|i| g.opt.kurven[*i].an).fold(0, |a, i| a | 1 << i) } else { 0 }, std::sync::atomic::Ordering::Relaxed);
    let Some(art) = g.luefter.art().cloned() else { return };
    let m = g.modus.map(|m| m.windows);
    let soll = g.luefter.soll(&g.opt.kurven, m);
    let wartet = g.luefter.zuletzt.is_some_and(|z| z.elapsed().as_secs() < 5);
    if art == Art::Huawei {
        let (lauf, sagt) = g.live.helfer.regelung();
        if sagt != g.luefter.meldung {
            g.luefter.meldung = sagt.clone();
            if let Some(f) = sagt.strip_prefix("fehler ") {
                g.luefter.voll = false;
                if let Some(m) = m { g.opt.kurven[m as usize % 3].an = false; g.opt.speichern(); }
                g.luefter.gesetzt = Some(("auto".into(), lauf));
                return g.sag(format!("Lüfter: {f}"), false);
            }
        }
        let neu = (soll, lauf);
        if g.luefter.gesetzt.is_none() && neu.0 == "auto" || g.luefter.gesetzt.as_ref() == Some(&neu) || wartet { return; }
        g.luefter.zuletzt = Some(Instant::now());
        if g.live.helfer.befehl(&neu.0) { g.luefter.gesetzt = Some(neu); g.luefter.zuletzt = None; }
        return;
    }
    if let Some(r) = g.luefter.job.as_ref().and_then(|j| j.fertig()) {
        g.luefter.job = None;
        g.luefter.stand_neu = true;
        match r {
            Ok(l) => { let v = l.voll == 1; if v != g.luefter.voll { g.luefter.voll = v; g.sag("Der Laptop hat die volle Drehzahl nicht übernommen.", false); } g.luefter.kann.da = Some(Some(Art::Lenovo(l))); if g.luefter.gesetzt.as_ref().is_some_and(|x| x.0 == "auto") && g.modus.and_then(|m| m.lenovo).is_some_and(|l| l.stufe == 255) { g.modus_wunsch = m; } }
            Err(e) => { g.luefter.voll = false; if let Some(m) = m { g.opt.kurven[m as usize % 3].an = false; g.opt.speichern(); } g.luefter.gesetzt = Some(("auto".into(), 0)); g.sag(format!("Lüfter: {e}"), false); }
        }
        return;
    }
    if g.luefter.job.is_some() || g.modus_laeuft || wartet { return; }
    let alt = g.luefter.gesetzt.as_ref().map(|x| x.0.clone()).unwrap_or("auto".into());
    // Ein Moduswechsel oder Fn + Q nimmt dem Laptop die eigene Stufe wieder weg
    let weg = soll.starts_with("kurve") && g.modus.and_then(|m| m.lenovo).is_some_and(|l| l.stufe != 255) && g.luefter.zuletzt.is_none_or(|z| z.elapsed().as_secs() > 30);
    if soll == alt && !weg { return; }
    g.luefter.zuletzt = Some(Instant::now());
    g.luefter.gesetzt = Some((soll.clone(), 0));
    log(&format!("Lüfter Lenovo: {alt} → {soll}"));
    let mut s = String::new();
    if alt == "voll" { s += &voll_skript(false); }
    if soll == "voll" { s += &voll_skript(true); }
    if let Some(k) = soll.strip_prefix("kurve ") { s += &kurve_skript(&k.split(' ').next_back().unwrap_or("").split(',').filter_map(|x| x.parse().ok()).collect::<Vec<u8>>()); }
    // zurück auf die normale Stufe des Modus
    if soll == "auto" && alt.starts_with("kurve") { if let Some(m) = m { g.modus_wunsch = Some(m); } return; }
    g.luefter.job = Some(Job::start(move |_| lenovo_tun(&s)));
}
/// Beim Beenden: der Huawei-Helfer gibt die Lüfter selbst frei, Lenovo behält die volle Drehzahl sonst bei
pub fn ende(g: &mut Gemeinsam) { if g.luefter.voll && matches!(g.luefter.art(), Some(Art::Lenovo(_))) { let _ = lenovo_tun(&voll_skript(false)); } }

// ------------------------------------------------------------------ Anzeige
pub fn alle(d: &Daten) -> Vec<&Stat> { d.werte.iter().filter(|s| s.w.gruppe.ends_with("Lüfter") && (s.w.einheit == "U/min" || s.w.teil == Teil::Gpu)).collect() }
/// Großer Umschalter „Volle Drehzahl“; zeigt nichts, wenn das Gerät es nicht kann
pub fn voll_knopf(ui: &mut Ui, g: &mut Gemeinsam, breit: bool) -> bool {
    if !g.luefter.art().is_some_and(|a| a.kann_voll()) { return false; }
    let an = g.luefter.voll;
    let b = if breit { ui.available_width() } else { 210.0 };
    let (r, k) = ui.allocate_exact_size(vec2(b, 40.0), Sense::click());
    let ak = akzent(ui);
    let v = ui.visuals();
    ui.painter().rect(r, 8.0, if an { v.selection.bg_fill } else if k.hovered() { v.widgets.hovered.weak_bg_fill } else { v.widgets.inactive.weak_bg_fill }, if an { Stroke::new(1.5, ak) } else { Stroke::NONE }, StrokeKind::Inside);
    fluegel(ui, r.left_center() + vec2(22.0, 0.0), 9.0, if an { 1.0 } else { 0.0 }, ak);
    let t = if an { "Volle Drehzahl an" } else { "Volle Drehzahl" };
    ui.painter().text(r.left_center() + vec2(42.0, 0.0), Align2::LEFT_CENTER, t, FontId::new(14.0, if an { FontFamily::Name("fett".into()) } else { FontFamily::Proportional }), ui.visuals().override_text_color.unwrap());
    k.widget_info(|| WidgetInfo::selected(Role::Button, true, an, t));
    if k.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if an { "Zurück auf normal" } else { "Alle Lüfter so schnell wie möglich" }).clicked() && g.luefter.job.is_none() { g.luefter.voll = !an; }
    true
}
/// Lüfterrad, das sich mit `tempo` dreht (0 = steht)
pub fn fluegel(ui: &Ui, m: Pos2, r: f32, tempo: f32, c: Color32) {
    let w = if tempo > 0.0 && !cfg!(feature = "demo") { ui.ctx().request_repaint_after(std::time::Duration::from_millis(50)); (ui.input(|i| i.time) as f32 * (2.0 + tempo * 10.0)) % std::f32::consts::TAU } else { 0.4 };
    let p = ui.painter();
    p.circle_stroke(m, r, Stroke::new(r * 0.13, c));
    for i in 0..5 { let a = w + i as f32 * std::f32::consts::TAU / 5.0; let (x, y) = (Vec2::angled(a), Vec2::angled(a + 0.75)); p.add(Shape::convex_polygon(vec![m + x * r * 0.2, m + x * r * 0.78, m + y * r * 0.72], c.gamma_multiply(0.75), Stroke::NONE)); }
    p.circle_filled(m, r * 0.2, c);
}
/// Balken zum Ziehen; true, sobald losgelassen wurde
fn editor(ui: &mut Ui, f: &Form, s: &mut Vec<u8>, an: bool, temp: Option<f32>) -> bool {
    let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 230.0), if an { Sense::click_and_drag() } else { Sense::hover() });
    let (links, unten) = (62.0, 24.0);
    let fl = Rect::from_min_max(r.min + vec2(links, 8.0), r.max - vec2(0.0, unten));
    let (n, max) = (f.temp.len(), f.upm.len() - 1);
    let (ak, sw) = (akzent(ui), schwach(ui));
    let p = ui.painter().clone();
    p.rect_filled(fl, 6.0, ui.visuals().extreme_bg_color);
    let b = fl.width() / n as f32;
    let y = |x: f32| fl.bottom() - 4.0 - x / max as f32 * (fl.height() - 10.0);
    for (i, u) in f.upm.iter().enumerate() {
        if max > 7 && i % 2 == 1 { continue; }
        p.line_segment([pos2(fl.left(), y(i as f32)), pos2(fl.right(), y(i as f32))], Stroke::new(0.5, ui.visuals().widgets.noninteractive.bg_stroke.color));
        p.text(pos2(fl.left() - 8.0, y(i as f32)), Align2::RIGHT_CENTER, if i == max && f.min.len() == 7 { "höchste".into() } else { u.to_string() }, FontId::proportional(11.5), sw);
    }
    if let (true, Some(q)) = (an, a.interact_pointer_pos()) { if a.dragged() || a.clicked() {
        let i = (((q.x - fl.left()) / b).floor().max(0.0) as usize).min(n - 1);
        let w = ((fl.bottom() - 4.0 - q.y) / (fl.height() - 10.0) * max as f32).round().clamp(0.0, max as f32) as u8;
        s[i] = w.max(f.min[i]);
        // Nachbarn mitnehmen, damit die Kurve nie fällt
        for j in 0..i { s[j] = s[j].min(s[i]); }
        for j in i + 1..n { s[j] = s[j].max(s[i]); }
        richten(s, f);
    } }
    let jetzt = temp.map(|t| f.temp.iter().rposition(|x| t >= *x as f32).unwrap_or(0));
    for i in 0..n {
        let x = fl.left() + b * i as f32;
        let oben = y(s[i] as f32);
        let c = if !an { sw.gamma_multiply(0.5) } else if jetzt == Some(i) { ak } else { ak.gamma_multiply(0.55) };
        p.rect_filled(Rect::from_min_max(pos2(x + 4.0, oben), pos2(x + b - 4.0, fl.bottom() - 2.0)), 4.0, c);
        if an { p.circle_filled(pos2(x + b / 2.0, oben), 5.0, ak); }
        p.text(pos2(x + b / 2.0, r.bottom() - unten / 2.0), Align2::CENTER_CENTER, if f.temp[i] == 0 { "kühl".into() } else { format!("ab {}°", f.temp[i]) }, FontId::proportional(11.5), if jetzt == Some(i) { ak } else { sw });
    }
    if an && a.hovered() { ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical); }
    a.drag_stopped() || a.clicked()
}
pub fn seite(ui: &mut Ui, g: &mut Gemeinsam, d: &Daten) {
    crate::pc::sensortreiber(ui, g, d);
    let v: Vec<Stat> = alle(d).into_iter().cloned().collect();
    karte(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| { ui.label(fett("Deine Lüfter", 16.0)); if g.luefter.kann.laeuft() || g.luefter.job.is_some() { ui.spinner(); } ui.with_layout(Layout::right_to_left(Align::Center), |ui| { voll_knopf(ui, g, false); }); });
        if v.is_empty() { leise(ui, "Dieser Rechner meldet keine Drehzahl. Bei vielen Laptops kennt sie nur die Firmware, bei Stand-PCs braucht es meist den Sensortreiber."); }
        let b = spaltenbreite(ui, 3);
        let ak = akzent(ui);
        for z in v.chunks(3) { ui.horizontal(|ui| for s in z {
            let (r, _) = ui.allocate_exact_size(vec2(b, 84.0), Sense::hover());
            ui.painter().rect_filled(r, 9.0, ui.visuals().widgets.inactive.weak_bg_fill);
            let t = if s.w.einheit == "%" { s.w.w / 100.0 } else { s.w.w / s.max.max(5000.0) };
            fluegel(ui, r.left_center() + vec2(42.0, 0.0), 25.0, if s.w.w > 0.0 { t.max(0.05) } else { 0.0 }, ak);
            let p = ui.painter_at(r.shrink(4.0));
            p.text(r.left_top() + vec2(80.0, 12.0), Align2::LEFT_TOP, &s.w.name, FontId::proportional(12.5), schwach(ui));
            p.text(r.left_top() + vec2(80.0, 42.0), Align2::LEFT_CENTER, if s.w.w > 0.0 { s.text(s.w.w) } else { "steht".into() }, FontId::new(20.0, FontFamily::Name("fett".into())), ui.visuals().override_text_color.unwrap());
            p.text(r.left_bottom() + vec2(80.0, -10.0), Align2::LEFT_BOTTOM, format!("bisher bis {}", s.text(s.max)), FontId::proportional(12.0), schwach(ui));
        }); }
        if d.cpu_temp.is_some() { leise(ui, format!("Prozessor gerade {}", crate::s_live::grad(d.cpu_temp))); }
    });
    let Some(art) = g.luefter.art().cloned() else {
        if g.luefter.kann.laeuft() || g.luefter.kann.nie() { leise(ui, "Rigly fragt den Rechner, was er kann …"); return; }
        karte(ui, |ui| { ui.set_width(ui.available_width()); ui.label(fett("Einstellen geht hier nicht", 16.0)); leise(ui, "Eigene Kurven und volle Drehzahl kann Rigly bisher beim Huawei MateBook 14 (2024) und bei Lenovo Legion und LOQ, soweit das Modell es zulässt. Bei Stand-PCs stellst du die Lüfter im BIOS ein. Die drei Energiemodi ändern bei vielen Laptops auch die Lüfter."); });
        return;
    };
    g.luefter.zieht = ui.input(|i| i.pointer.any_down());
    let Some(f) = art.form() else { hinweis(ui, BLAU, "Dieses Modell gibt keine Lüfterkurve heraus. Volle Drehzahl geht trotzdem."); return };
    karte(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(fett("Eigene Kurve je Energiemodus", 16.0));
        let m = g.modus.map(|m| m.windows as usize % 3);
        let st = &mut g.luefter;
        let namen: Vec<String> = NAMEN.iter().enumerate().map(|(i, n)| format!("{n}{}", if m == Some(i) { " (aktiv)" } else { "" })).collect();
        reiter(ui, &mut st.reiter, &[(0, &namen[0]), (1, &namen[1]), (2, &namen[2])]);
        let i = st.reiter.min(2);
        let k = &mut g.opt.kurven[i];
        let mut s = gueltig(k, &f, i);
        let mut neu = false;
        ui.horizontal(|ui| {
            neu |= ui.checkbox(&mut k.an, format!("Eigene Kurve bei „{}“ benutzen", NAMEN[i])).changed();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.add_enabled(k.an, Button::new("Vorschlag")).clicked() { s = vorgabe(&f, i); richten(&mut s, &f); neu = true; });
        });
        let fertig = editor(ui, &f, &mut s, k.an, d.cpu_temp.filter(|_| m == Some(i)));
        // Während des Ziehens nur merken, erst beim Loslassen speichern und einstellen
        if k.an { k.stufen = s; }
        let an = k.an;
        if neu || fertig { g.opt.speichern(); }
        leise(ui, if an { "Balken nach oben oder unten ziehen. Ganz leise geht bei hoher Temperatur nicht, dafür gibt es feste Mindestwerte." } else { "Ohne Haken regelt der Laptop die Lüfter selbst." });
        match &art {
            Art::Huawei => {
                if g.luefter.meldung == "heiss" { hinweis(ui, MITTEL, "Es ist gerade sehr warm, deshalb regelt Huawei. Sobald der Prozessor unter 72 °C ist, gilt wieder deine Kurve."); }
                leise(ui, "Deine Kurve gilt, solange Rigly läuft, minimiert reicht. Ab 85 °C, bei einem stehenden Lüfter oder wenn Rigly beendet wird, übernimmt sofort wieder die Automatik von Huawei.");
            }
            Art::Lenovo(_) => { leise(ui, "Lenovo nimmt eine eigene Kurve nur auf der Stufe „Benutzerdefiniert“ an. Rigly stellt sie dafür um. Dabei gelten auch die Wattgrenzen, die Lenovo für diese Stufe vorsieht, die Leistung kann sich also ändern. Schau nach dem Einschalten, ob die Drehzahl oben wirklich folgt: Manche LOQ-Modelle halten sich nicht daran."); }
        }
    });
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    // Lenovo-Skripte gegen eine nachgestellte Steuerung
    let spiel = "$script:st=2;$script:v=0;$script:t=@(1,2,3,4,5,6,7,8,9,10);function Get-CimInstance($Namespace,$ClassName,$ErrorAction){if($ClassName -eq 'LENOVO_FAN_TABLE_DATA'){return @([pscustomobject]@{Mode=1;Fan_Id=1;Sensor_ID=4;FanTable_Data=@(0);SensorTable_Data=@(0)},[pscustomobject]@{Mode=255;Fan_Id=1;Sensor_ID=4;FanTable_Data=@(1500,1800,2100,2400,2700,3000,3300,3700,4200,4800);SensorTable_Data=@(40,45,50,55,60,65,70,75,80,90)})};[pscustomobject]@{k=$ClassName}};\
        function Invoke-CimMethod($InputObject,$MethodName,$Arguments){switch($MethodName){'IsSupportSmartFan'{[pscustomobject]@{Data=1}}'GetSmartFanMode'{[pscustomobject]@{Data=$script:st}}'SetSmartFanMode'{$script:st=$Arguments.Data}'GetFeatureValue'{if($Arguments.IDs -ne 0x04020000){throw 'ID'};[pscustomobject]@{Value=$script:v}}'SetFeatureValue'{$script:v=$Arguments.value}'Fan_Set_Table'{if($Arguments.FanTable.Length -ne 64 -or $script:st -ne 255){throw 'Tabelle'};$b=$Arguments.FanTable;$script:t=@(0..9|%{$b[6+2*$_]+256*$b[7+2*$_]})}'Fan_Get_Table'{[pscustomobject]@{FanTable=[uint32[]]($script:t+@(0,0));FanTableSize=10}}}};";
    let lauf = |s: &str| powershell_bis(&format!("{spiel}{}{L_FN}{s}{L_AUS}", crate::modus::LENOVO_LESEN), || false).and_then(|t| serde_json::from_str::<Lenovo>(t.unwrap_or_default().trim()).map_err(txt));
    let r = (|| -> Erg<String> {
        let a = lauf("")?;
        let b = lauf(&voll_skript(true))?;
        let c = lauf(&format!("{}if((W 'GetSmartFanMode') -ne 255 -or $script:t[9] -ne 9){{throw 'Kurve'}};", kurve_skript(&[1, 1, 1, 2, 3, 4, 5, 6, 7, 9])))?;
        if a.weg == "neu" && a.voll == 0 && b.voll == 1 && Art::Lenovo(c.clone()).form().is_some_and(|f| f.upm[10] == 4800) { Ok(format!("{c:?}")) } else { Err(format!("{a:?} {b:?} {c:?}")) }
    })();
    vec![("Lüfter Lenovo (nachgestellt)", r), ("Lüfter", Ok(format!("{:?}", erkennen())))]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kurven() {
        let f = Art::Huawei.form().unwrap();
        for m in 0..3 { let v = gueltig(&Kurve::default(), &f, m); let mut w = v.clone(); richten(&mut w, &f); assert_eq!(v, w, "Vorschlag ist schon gültig"); }
        // zu leise bei Hitze wird angehoben, und nichts fällt
        let mut s = vec![6, 0, 0, 0, 0, 0, 0];
        richten(&mut s, &f);
        assert_eq!(s, [6; 7]);
        let mut s = vec![0; 7];
        richten(&mut s, &f);
        assert_eq!(s, H_MIN);
        let mut g = Steuerung::default();
        g.kann.da = Some(Some(Art::Huawei));
        let mut k: [Kurve; 3] = Default::default();
        assert_eq!(g.soll(&k, Some(1)), "auto");
        k[1].an = true;
        assert_eq!(g.soll(&k, Some(1)), "kurve 0:3200 50:3200 58:3800 64:5100 70:6300 76:7400 82:9300");
        assert_eq!(g.soll(&k, Some(0)), "auto");
        g.voll = true;
        assert_eq!(g.soll(&k, Some(0)), "voll");
        assert!(Art::Lenovo(Lenovo { upm: vec![0; 10], temp: vec![0; 10], ..Default::default() }).form().is_none());
    }
}
