//! Bringt der Energiemodus etwas? Alle drei Modi nacheinander unter gleichen Bedingungen messen.
use crate::live::Live;
use crate::ui::*;
use crate::util::*;
use eframe::egui::*;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const NAMEN: [&str; 3] = ["Energie sparen", "Ausbalanciert", "Volle Leistung"];
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Lauf {
    pub modus: u8, pub ein: f64, pub spitze: f64, pub dauer: f64, pub gpu: Option<f64>, pub ram: f64, pub ssd: Option<f64>,
    /// Mittel unter Dauerlast
    pub watt: Option<f32>, pub mhz: u32, pub temp: Option<f32>, pub gwatt: Option<f32>, pub gtemp: Option<f32>,
    pub hinweis: Option<String>,
}
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Vergleich { pub zeit: String, pub netz: bool, pub lang: bool, pub eigene: bool, pub v: Vec<Lauf> }
struct Plan { lang: bool, limit: f32, limit_gpu: f32, vol: Option<crate::live::Volumen> }
fn halt(f: &Fortschritt) -> Erg<()> { if f.ab() { Err("Abgebrochen. Dein alter Modus ist wieder eingestellt.".into()) } else { Ok(()) } }
/// Warten, bis der Prozessor wieder etwa so kühl ist wie am Anfang: sonst startet der nächste Modus im Nachteil
fn abkuehlen(live: &Live, start: Option<f32>, max: u64, f: &Fortschritt) -> Erg<()> {
    let t = Instant::now();
    while t.elapsed().as_secs() < max {
        halt(f)?;
        std::thread::sleep(Duration::from_millis(500));
        let d = sperre(&live.d);
        if t.elapsed().as_secs() >= 6 && d.cpu < 25.0 { if let (Some(a), Some(b)) = (start, d.cpu_temp) { if b <= a + 4.0 { break; } } }
    }
    Ok(())
}
/// Rechenrunden je Sekunde: ganz am Anfang und im hinteren Teil, wenn Hitze und Wattgrenzen greifen
fn cpu(live: &Live, faeden: usize, sek: f64, limit: f32, l: &mut Lauf, f: &Fortschritt) -> Erg<(f64, f64)> {
    let (z, start) = (AtomicU64::new(0), Instant::now());
    let aus = std::sync::atomic::AtomicBool::new(false);
    let r = std::thread::scope(|s| {
        for _ in 0..faeden { s.spawn(|| while !aus.load(Relaxed) { std::hint::black_box(crate::tests_hw::rechnen()); z.fetch_add(1, Relaxed); }); }
        let (mut spitze, mut ab, mut takt, mut heiss) = (0.0f64, None, 0, 0);
        let (mut w, mut m, mut n) = (0.0f64, 0.0f64, 0u32);
        let r = loop {
            std::thread::sleep(Duration::from_millis(200));
            let (t, k) = (start.elapsed().as_secs_f64(), z.load(Relaxed) as f64);
            if let Err(e) = halt(f) { break Err(e); }
            if t < 5.0 { spitze = k / t; }
            if t >= sek * 0.4 && ab.is_none() { ab = Some((t, k)); }
            let d = sperre(&live.d);
            if d.takt != takt {
                takt = d.takt;
                if let Some(x) = d.cpu_temp { if faeden > 1 { l.temp = Some(l.temp.unwrap_or(0.0).max(x)); } heiss = if x >= limit { heiss + 1 } else { 0 }; }
                if ab.is_some() { n += 1; m += d.mhz as f64; w += d.cpu_watt.unwrap_or(0.0) as f64; }
            }
            drop(d);
            if heiss >= 3 { l.hinweis = Some(format!("Bei {limit:.0} °C vorzeitig beendet")); }
            if t >= sek || heiss >= 3 { let (t0, k0) = ab.unwrap_or((0.0, 0.0)); if n > 0 && faeden > 1 { l.mhz = (m / n as f64) as u32; if w > 0.0 { l.watt = Some((w / n as f64) as f32); } } break Ok((spitze, (k - k0) / (t - t0).max(0.1))); }
        };
        aus.store(true, Relaxed);
        r
    });
    r
}
fn grafik(live: &Live, sek: f64, limit: f32, l: &mut Lauf, f: &Fortschritt) -> Erg<Option<f64>> {
    let (i, name) = { let d = sperre(&live.d); let Some(i) = d.gpus.iter().position(|g| g.nvidia) else { return Ok(None) }; if let Some(h) = crate::tests_hw::gpu_halt(&d, i, limit) { l.hinweis = Some(format!("Grafikkarte ausgelassen: {h}")); return Ok(None); } (i, d.gpus[i].name.clone()) };
    let s = Arc::new(crate::gpu::Stand::default());
    let s2 = s.clone();
    let t = std::thread::spawn(move || crate::gpu::last(&name, &s2, false));
    while !s.bereit.load(Relaxed) && !t.is_finished() && !f.ab() { std::thread::sleep(Duration::from_millis(50)); }
    let (st, mut ab) = (Instant::now(), None);
    let (mut w, mut n, mut takt) = (0.0, 0u32, 0);
    while st.elapsed().as_secs_f64() < sek && !t.is_finished() && !f.ab() {
        std::thread::sleep(Duration::from_millis(200));
        if st.elapsed().as_secs_f64() > sek * 0.4 && ab.is_none() { ab = Some((Instant::now(), s.arbeit.load(Relaxed))); }
        let d = sperre(&live.d);
        if d.takt != takt { takt = d.takt; if let Some(g) = d.gpus.get(i) { if let Some(x) = g.temp { l.gtemp = Some(l.gtemp.unwrap_or(0.0).max(x)); } if let (Some(x), true) = (g.watt, ab.is_some()) { w += x; n += 1; } } if let Some(h) = crate::tests_hw::gpu_halt(&d, i, limit) { l.hinweis = Some(h); break; } }
    }
    let p = ab.map(|(t0, a)| (s.arbeit.load(Relaxed) - a) as f64 / t0.elapsed().as_secs_f64().max(0.1) / 1e8);
    s.stopp.store(true, Relaxed);
    let r = t.join().unwrap_or_else(|_| Err("Interner Fehler".into()));
    halt(f)?;
    if let Err(e) = r { l.hinweis = Some(format!("Grafiktest ausgefallen: {e}")); return Ok(None); }
    if n > 0 { l.gwatt = Some(w / n as f32); }
    Ok(p)
}
fn laufen(live: Live, p: Plan, f: &Fortschritt) -> Erg<Vergleich> {
    f.sag("Stand wird gemerkt …");
    let vor = crate::modus::stand()?;
    let (start, netz) = { let d = sperre(&live.d); (d.cpu_temp, d.akku.as_ref().is_none_or(|a| a.netz)) };
    let r = (|| -> Erg<Vec<Lauf>> {
        let mut v = vec![];
        for (i, m) in [1u8, 2, 0].into_iter().enumerate() {
            let sag = |t: &str, x: f32| { f.sag(format!("{} ({} von 3): {t}", NAMEN[m as usize], i + 1)); f.anteil((i as f32 + x) / 3.0); };
            let mut l = Lauf { modus: m, ..Default::default() };
            sag("umschalten …", 0.0);
            let (_, h) = crate::modus::alles_setzen(m, Some(vor))?;
            l.hinweis = h;
            sag("abkühlen …", 0.02);
            abkuehlen(&live, start, if p.lang { 60 } else { 20 }, f)?;
            sag("ein Kern …", 0.15);
            l.ein = cpu(&live, 1, if p.lang { 8.0 } else { 5.0 }, p.limit, &mut l, f)?.1 * 10.0;
            sag("Arbeitsspeicher …", 0.2);
            l.ram = crate::tests_hw::ram_tempo(&Fortschritt::neu()).map(|x| x.0).unwrap_or(0.0);
            halt(f)?;
            if p.lang { if let Some(x) = p.vol.clone() { sag("Laufwerk …", 0.25); l.ssd = crate::tests_hw::ssd_test(x, 512 << 20, &Fortschritt::neu()).ok().map(|e| e.lesen); halt(f)?; } }
            sag("alle Kerne, Dauerlast …", 0.3);
            let n = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4);
            let (s, d) = cpu(&live, n, if p.lang { 110.0 } else { 30.0 }, p.limit, &mut l, f)?;
            (l.spitze, l.dauer) = (s * 10.0, d * 10.0);
            sag("Grafikkarte …", 0.75);
            l.gpu = grafik(&live, if p.lang { 50.0 } else { 18.0 }, p.limit_gpu, &mut l, f)?;
            log(&format!("Modi vergleichen: {l:?}"));
            v.push(l);
        }
        v.sort_by_key(|l| l.modus);
        Ok(v)
    })();
    f.sag("Alter Modus wird wieder eingestellt …");
    let z = crate::modus::alles_setzen(vor.windows, Some(vor));
    let v = r?;
    if let Err(e) = z { log(&format!("Alter Modus ließ sich nicht wieder einstellen: {e}")); }
    Ok(Vergleich { zeit: jetzt(), netz, lang: p.lang, eigene: vor.eigene(), v })
}
fn mehr(a: f64, b: f64) -> f64 { if b > 0.0 { (a / b - 1.0) * 100.0 } else { 0.0 } }
/// Unterschiede unter 3 % sind Messschwankung
fn worte(n: &str, p: f64) -> String { if p.abs() < 3.0 { format!("{n} gleich schnell") } else { format!("{n} {:.0} % {}", p.abs(), if p > 0.0 { "schneller" } else { "langsamer" }) } }
/// Klare Sätze zum Ergebnis: (0 gut, 1 auffällig, 2 neutral), Text
pub fn urteil(e: &Vergleich) -> Vec<(u8, String)> {
    let Some(mi) = e.v.iter().find(|l| l.modus == 1) else { return vec![] };
    let mut aus = vec![];
    for m in [2u8, 0] {
        let Some(l) = e.v.iter().find(|l| l.modus == m) else { continue };
        let (c, k) = (mehr(l.dauer, mi.dauer), mehr(l.ein, mi.ein));
        let g = l.gpu.zip(mi.gpu).map(|(a, b)| mehr(a, b));
        let mut t = vec![worte("alle Kerne", c), worte("ein Kern", k)];
        if let Some(g) = g { t.push(worte("Grafikkarte", g)); }
        if let (Some(a), Some(b)) = (l.watt, mi.watt) { if (a - b).abs() >= 2.0 { t.push(format!("{:.0} W {}", (a - b).abs(), if a > b { "mehr" } else { "weniger" })); } }
        if let (Some(a), Some(b)) = (l.temp, mi.temp) { if (a - b).abs() >= 3.0 { t.push(format!("{:.0} °C {}", (a - b).abs(), if a > b { "wärmer" } else { "kühler" })); } }
        let nix = c.abs() < 3.0 && k.abs() < 3.0 && g.is_none_or(|g| g.abs() < 3.0);
        aus.push(if nix { (1, format!("„{}“ bringt bei dir gegenüber „Ausbalanciert“ praktisch nichts.", NAMEN[m as usize])) } else { (if m == 2 { 0 } else { 2 }, format!("„{}“ gegenüber „Ausbalanciert“: {}.", NAMEN[m as usize], t.join(", "))) });
    }
    if aus.iter().any(|x| x.0 == 1) && !e.eigene { aus.push((2, "Rigly konnte hier nur den Modus von Windows umschalten. Die Wattgrenzen steuert oft das Programm des Laptop-Herstellers.".into())); }
    if !e.netz { aus.push((2, "Gemessen im Akkubetrieb. Am Netzteil sind die Unterschiede meist größer.".into())); }
    aus
}
fn ablage() -> std::path::PathBuf { daten().join("Modivergleich.json") }
#[derive(Default)]
pub struct Seite { pub lauf: Option<Job<Vergleich>>, pub alt: Vec<Vergleich>, geladen: bool, fehler: Option<String> }
impl Seite {
    pub fn stopp(&self) { if let Some(j) = &self.lauf { j.p.stopp.store(true, Relaxed); for _ in 0..120 { if j.fertig().is_some() { break; } std::thread::sleep(Duration::from_millis(100)); } } }
    #[cfg(feature = "demo")]
    pub fn demo(&mut self) {
        self.geladen = true;
        let l = |m, e, d, g, r, w, z, t, gw| Lauf { modus: m, ein: e, spitze: d * 1.2, dauer: d, gpu: Some(g), ram: r, ssd: Some(6900.0), watt: Some(w), mhz: z, temp: Some(t), gwatt: Some(gw), gtemp: Some(t - 8.0), hinweis: None };
        self.alt = vec![Vergleich { zeit: "2026-12-31 15.10.00".into(), netz: true, lang: true, eigene: true, v: vec![l(0, 720.0, 5200.0, 8100.0, 61.0, 32.0, 2600, 68.0, 55.0), l(1, 940.0, 7900.0, 11300.0, 63.0, 62.0, 3700, 84.0, 82.0), l(2, 945.0, 9100.0, 12900.0, 63.0, 88.0, 4200, 92.0, 100.0)] }];
    }
    pub fn takt(&mut self) {
        if !self.geladen { self.geladen = true; if let Some(v) = std::fs::read(ablage()).ok().and_then(|b| serde_json::from_slice(&b).ok()) { self.alt = v; } }
        if let Some(r) = self.lauf.as_ref().and_then(|j| j.fertig()) {
            self.lauf = None;
            match r { Ok(v) => { self.alt.push(v); if self.alt.len() > 30 { self.alt.remove(0); } if let Ok(b) = serde_json::to_vec_pretty(&self.alt) { let _ = std::fs::write(ablage(), b); } } Err(e) => self.fehler = Some(e) }
        }
    }
    /// `frei`: gerade läuft kein anderer Test
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut crate::Gemeinsam, frei: bool) {
        let mut los = None;
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| { ui.set_width(ui.available_width() - 330.0); ui.label(fett("Bringen die Energiemodi etwas?", 16.0)); leise(ui, "Rigly schaltet alle drei Modi nacheinander durch, misst Prozessor, Grafikkarte und Speicher und stellt danach deinen Modus wieder ein. Schließe vorher Programme, die viel rechnen, und steck das Netzteil an."); });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(j) = &self.lauf { if rot(ui, true, "Beenden").clicked() { j.p.stopp.store(true, Relaxed); } }
                    else { if haupt_an(ui, frei, "Genau, etwa 13 Min.").clicked() { los = Some(true); } if ui.add_enabled(frei, Button::new("Kurz, etwa 5 Min.")).clicked() { los = Some(false); } }
                });
            });
            if let Some(j) = &self.lauf {
                let c = akzent(ui);
                balken(ui, sperre(&j.p.anteil).unwrap_or(0.0), ui.available_width(), 7.0, c);
                let d = sperre(&g.live.d);
                let mut t = vec![sperre(&j.p.text).clone()];
                if let Some(x) = d.cpu_temp { t.push(format!("CPU {x:.0} °C")); }
                if let Some(x) = d.cpu_watt { t.push(format!("{x:.0} W")); }
                leise(ui, t.join(" · "));
            }
            if let Some(e) = &self.fehler { fehler(ui, e); }
        });
        if let Some(lang) = los {
            self.fehler = None;
            let live = g.live.clone();
            let vol = sperre(&live.d).volumen.iter().find(|v| v.frei > 4 << 30).cloned();
            let p = Plan { lang, limit: g.opt.temp_limit, limit_gpu: g.opt.limit_gpu, vol };
            self.lauf = Some(Job::start(move |f| laufen(live, p, f)));
        }
        let Some(e) = self.alt.last() else { return };
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(fett("Ergebnis", 16.0)); leise(ui, format!("{}, {}{}", { let z = e.zeit.get(..16).unwrap_or(""); if z.len() == 16 { format!("{}.{}.{} {}", &z[8..10], &z[5..7], &z[..4], z[11..].replace('.', ":")) } else { z.to_string() } }, if e.netz { "am Netzteil" } else { "im Akkubetrieb" }, if e.lang { "" } else { ", Kurzfassung" })); });
            for (s, t) in urteil(e) { ui.horizontal(|ui| { let (y, c) = match s { 0 => (Sym::Haken, GUT), 1 => (Sym::Warnung, MITTEL), _ => (Sym::Info, BLAU) }; sym_ui(ui, y, 16.0, c); ui.add(Label::new(t).wrap()); }); }
            ui.add_space(6.0);
            let ak = akzent(ui);
            let farbe = [GUT, BLAU, ak];
            type F = fn(&Lauf) -> Option<f64>;
            let z: [(&str, F, &str, usize); 9] = [("Alle Kerne, Dauerlast", |l| Some(l.dauer), "Punkte", 0), ("Alle Kerne, erste Sekunden", |l| Some(l.spitze), "Punkte", 0), ("Ein Kern", |l| Some(l.ein), "Punkte", 0), ("Grafikkarte", |l| l.gpu, "Punkte", 0), ("Arbeitsspeicher lesen", |l| Some(l.ram).filter(|x| *x > 0.0), "GB/s", 0), ("Laufwerk lesen", |l| l.ssd, "MB/s", 0), ("CPU unter Last", |l| l.watt.map(|x| x as f64), "W", 0), ("CPU höchstens", |l| l.temp.map(|x| x as f64), "°C", 0), ("Grafikkarte unter Last", |l| l.gwatt.map(|x| x as f64), "W", 0)];
            let b = spaltenbreite(ui, 3);
            for r in z.iter().filter(|z| e.v.iter().any(|l| (z.1)(l).is_some())).collect::<Vec<_>>().chunks(3) {
                ui.horizontal_top(|ui| for (n, f, eh, nk) in r {
                    ui.allocate_ui_with_layout(vec2(b, 108.0), Layout::top_down(Align::LEFT), |ui| {
                        ui.set_min_width(b);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(fett(*n, 13.5));
                        let max = e.v.iter().filter_map(|l| f(l)).fold(0.0, f64::max).max(0.001);
                        for l in &e.v {
                            let (re, _) = ui.allocate_exact_size(vec2(b - 12.0, 24.0), Sense::hover());
                            let w = f(l);
                            ui.painter().rect_filled(re, 5.0, ui.visuals().widgets.inactive.weak_bg_fill);
                            if let Some(w) = w { ui.painter().rect_filled(Rect::from_min_size(re.min, vec2(re.width() * (w / max) as f32, re.height())), 5.0, farbe[l.modus as usize % 3].gamma_multiply(0.45)); }
                            let c = ui.visuals().override_text_color.unwrap();
                            ui.painter().text(re.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, NAMEN[l.modus as usize % 3], FontId::proportional(12.5), c);
                            ui.painter().text(re.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, w.map(|w| format!("{} {eh}", zahl(w, *nk))).unwrap_or("nicht gemessen".into()), FontId::new(12.5, FontFamily::Name("fett".into())), c);
                        }
                    });
                });
                ui.add_space(6.0);
            }
            for l in &e.v { if let Some(h) = &l.hinweis { leise(ui, format!("{}: {h}", NAMEN[l.modus as usize % 3])); } }
        });
        if self.lauf.is_some() { ui.ctx().request_repaint_after(Duration::from_millis(250)); }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn klare_saetze() {
        let l = |m, d, g| Lauf { modus: m, ein: 100.0, dauer: d, gpu: Some(g), watt: Some(30.0), temp: Some(70.0), ..Default::default() };
        let e = Vergleich { netz: true, eigene: false, v: vec![l(0, 70.0, 80.0), l(1, 100.0, 100.0), l(2, 101.0, 99.0)], ..Default::default() };
        let u = urteil(&e);
        assert!(u[0].1.contains("praktisch nichts") && u[0].0 == 1, "{u:?}");
        assert!(u[1].1.contains("alle Kerne 30 % langsamer") && u[1].1.contains("Grafikkarte 20 % langsamer"), "{u:?}");
        assert_eq!(u.len(), 3);
        let e = Vergleich { netz: true, eigene: true, v: vec![l(1, 100.0, 100.0), Lauf { watt: Some(45.0), temp: Some(78.0), ..l(2, 112.0, 100.0) }], ..Default::default() };
        assert_eq!(urteil(&e), [(0, "„Volle Leistung“ gegenüber „Ausbalanciert“: alle Kerne 12 % schneller, ein Kern gleich schnell, Grafikkarte gleich schnell, 15 W mehr, 8 °C wärmer.".to_string())]);
    }
}
