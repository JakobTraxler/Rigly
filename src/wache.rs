//! Läuft auch bei minimiertem Fenster: Modus beim An- und Abstecken, Lade-Erinnerung, Herunterfahren bei Untätigkeit.
use crate::laptop::{melden, untaetig};
use crate::ui::*;
use crate::util::*;
use crate::App;
use eframe::egui::*;
use std::time::Instant;

#[derive(Default)]
pub struct Wache {
    netz: Option<bool>,
    unten: bool,
    oben: bool,
    /// Zeitpunkt des Herunterfahrens, solange die Warnung läuft
    aus: Option<Instant>,
    aus_fertig: bool,
    frage: Laden<bool>,
    geprueft: Option<Instant>,
    klein_seit: Option<Instant>,
    klein_da: bool,
}
/// Hält etwas den PC wach oder arbeitet er gerade?
fn beschaeftigt(d: &crate::live::Daten) -> Option<&'static str> {
    let m = |v: &std::collections::VecDeque<f32>, n: usize| { let k = v.len().min(n); if k < n { f32::MAX } else { v.iter().rev().take(k).sum::<f32>() / k as f32 } };
    if m(&d.v.rein, 60) + m(&d.v.raus, 60) > 100_000.0 { return Some("Netzwerk ist aktiv"); }
    if m(&d.v.lesen, 60) + m(&d.v.schreiben, 60) > 3e6 { return Some("Laufwerke arbeiten"); }
    if m(&d.v.cpu, 60) > 25.0 { return Some("Prozessor ist beschäftigt"); }
    None
}
/// Erinnerung fällig? Gibt (unten, oben) zurück; einmal je Seite, bis der Akku wieder dazwischen liegt.
fn erinnern(p: f32, netz: bool, unten: u8, oben: u8, schon: (bool, bool)) -> (bool, bool) { (!netz && p <= unten as f32 && !schon.0, netz && p >= oben as f32 && !schon.1) }
impl App {
    pub fn wachen(&mut self, ctx: &Context) {
        let d = sperre(&self.g.live.d).clone();
        let w = &mut self.wache;
        // ein Eintrag im Protokoll zeigt, dass Rigly auch minimiert weiterarbeitet
        if ctx.input(|i| i.viewport().minimized == Some(true)) { let s = *w.klein_seit.get_or_insert_with(Instant::now); if !w.klein_da && s.elapsed().as_secs() >= 3 { w.klein_da = true; log("Arbeitet minimiert weiter"); } } else { w.klein_seit = None; }
        if let Some(a) = &d.akku {
            if w.netz.is_some_and(|n| n != a.netz) {
                w.unten = false;
                w.oben = false;
                if self.g.opt.auto_modus && self.pc.modi.lauf.is_none() && self.te.frei() {
                    let m = if a.netz { self.g.opt.modus_netz } else { self.g.opt.modus_akku }.min(2);
                    log(&format!("Netzteil {}: Modus {}", if a.netz { "angesteckt" } else { "abgesteckt" }, crate::vergleich::NAMEN[m as usize]));
                    self.g.modus_wunsch = Some(m);
                }
            }
            w.netz = Some(a.netz);
            if self.g.opt.lade_melden && a.prozent > 0.0 {
                let (u, o) = erinnern(a.prozent, a.netz, self.g.opt.lade_unten, self.g.opt.lade_oben, (w.unten, w.oben));
                if u { w.unten = true; melden("Jetzt anstecken", &format!("Der Akku ist bei {:.0} %.", a.prozent)); }
                if o { w.oben = true; melden("Jetzt abstecken", &format!("Der Akku ist bei {:.0} %.", a.prozent)); }
            }
        }
        // ---- Herunterfahren
        let nach = self.g.opt.aus_nach;
        if nach == 0 { w.aus = None; return; }
        let ruhe = untaetig();
        w.frage.pruef();
        if let Some(t) = w.aus {
            if ruhe < 10 { w.aus = None; log("Herunterfahren abgebrochen, jemand ist da"); return; }
            if t.elapsed().as_secs() >= 60 && !w.aus_fertig {
                w.aus_fertig = true;
                w.aus = None;
                log(&format!("Fahre herunter: {} Minuten ohne Eingabe", ruhe / 60));
                // ohne /f: Programme mit ungespeicherter Arbeit dürfen nachfragen
                let _ = still(sys32("shutdown.exe")).args(["/s", "/t", "0"]).spawn();
            }
            return;
        }
        if ruhe < nach * 60 { w.aus_fertig = false; w.frage.da = None; return; }
        if w.aus_fertig || self.g.kon.laeuft() || !self.te.frei() || self.ges.laeuft() || self.pc.modi.lauf.is_some() || beschaeftigt(&d).is_some() { w.frage.da = None; return; }
        // Fragt Windows, ob ein Video, Musik oder ein Programm den PC wach hält
        match w.frage.da {
            Some(false) if w.geprueft.is_some_and(|g| g.elapsed().as_secs() < 20) => { w.frage.da = None; w.aus = Some(Instant::now()); melden("Der PC fährt gleich herunter", "In einer Minute, weil niemand ihn benutzt. Maus bewegen bricht ab."); }
            _ => if !w.frage.laeuft() && w.geprueft.is_none_or(|g| g.elapsed().as_secs() >= 60) { w.geprueft = Some(Instant::now()); w.frage.da = None; w.frage.start(|_| { let o = still(sys32("powercfg.exe")).arg("/requests").output().map_err(txt)?; Ok(!crate::strom::sperren_lesen(&entziffern(&o.stdout)).is_empty()) }); },
        }
    }
    pub fn wache_zeigen(&mut self, ctx: &Context) {
        let Some(t) = self.wache.aus else { return };
        let mut weg = false;
        fenster("aus").show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(fett("Der PC fährt gleich herunter", 18.0));
            ui.label(format!("Noch {} Sekunden. Seit {} Minuten hat niemand den PC benutzt.", 60u64.saturating_sub(t.elapsed().as_secs()), self.g.opt.aus_nach));
            ui.add_space(6.0);
            if haupt(ui, "Abbrechen").clicked() { weg = true; }
        });
        if weg { self.wache.aus = None; }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn erinnerung() {
        assert_eq!(erinnern(40.0, false, 40, 80, (false, false)), (true, false));
        assert_eq!(erinnern(40.0, false, 40, 80, (true, false)), (false, false));
        assert_eq!(erinnern(40.0, true, 40, 80, (false, false)), (false, false));
        assert_eq!(erinnern(81.0, true, 40, 80, (false, false)), (false, true));
    }
    #[test]
    fn arbeit_haelt_wach() {
        let mut d = crate::live::Daten::default();
        assert!(beschaeftigt(&d).is_some(), "ohne Messwerte nie herunterfahren");
        let v = |x: f32| (0..60).map(|_| x).collect::<std::collections::VecDeque<f32>>();
        d.v.rein = v(10.0); d.v.raus = v(10.0); d.v.lesen = v(0.0); d.v.schreiben = v(0.0); d.v.cpu = v(4.0);
        assert!(beschaeftigt(&d).is_none());
        d.v.rein = v(900_000.0);
        assert!(beschaeftigt(&d).is_some());
    }
}
