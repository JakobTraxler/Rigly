//! Leistungsbilanz: Was kommt vom Netzteil, was geht in den Akku, was braucht der Laptop?
//! Der Akku misst seine eigene Leistung genau. Im Akkubetrieb ist das zugleich der ganze Verbrauch. Dabei lernt Rigly,
//! was der Laptop neben CPU und Grafikkarte braucht (Bildschirm, SSD, WLAN …), und rechnet es am Netzteil dazu.
use crate::live::Akku;
use crate::util::*;
use std::collections::VecDeque;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Bilanz {
    pub netz: bool,
    /// in den Akku hinein, gemessen
    pub laden: f32,
    /// aus dem Akku heraus, gemessen
    pub entladen: f32,
    pub verbrauch: Option<f32>,
    /// Verbrauch gemessen (Akkubetrieb) statt geschätzt
    pub genau: bool,
    pub eingang: Option<f32>,
    /// Schätzung stützt sich auf gelernte Werte dieses Laptops
    pub gelernt: bool,
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
#[serde(default)]
struct Wissen { rest: f32, zahl: u32 }
pub struct Lerner {
    w: Wissen,
    netz: Option<bool>,
    seit: u32,
    bekannt: VecDeque<f32>,
    akku: VecDeque<f32>,
    pub speichern: bool,
}
const OHNE_WISSEN: f32 = 12.0;
fn mittel(v: &VecDeque<f32>) -> f32 { v.iter().sum::<f32>() / v.len().max(1) as f32 }
impl Lerner {
    pub fn neu() -> Self {
        Self::mit(std::fs::read(daten().join("leistung.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default(), true)
    }
    fn mit(w: Wissen, speichern: bool) -> Self {
        Self { w, netz: None, seit: 0, bekannt: Default::default(), akku: Default::default(), speichern }
    }
    /// Einmal pro Sekunde. gpu = None: Die Karte arbeitet, ihr Verbrauch ist aber unbekannt.
    pub fn schritt(&mut self, a: &Akku, cpu: Option<f32>, gpu: Option<f32>) -> Bilanz {
        if self.netz != Some(a.netz) {
            self.netz = Some(a.netz);
            self.seit = 0;
            self.bekannt.clear();
            self.akku.clear();
        }
        self.seit += 1;
        let watt = a.watt.unwrap_or(0.0);
        let mut b = Bilanz { netz: a.netz, laden: watt.max(0.0), entladen: (-watt).max(0.0), gelernt: self.w.zahl >= 3, ..Default::default() };
        // Lastspitzen glätten: der Akku meldet seine Werte nur alle paar Sekunden
        let bekannt = cpu.map(|c| c + gpu.unwrap_or(0.0));
        if let Some(k) = bekannt {
            self.bekannt.push_back(k);
            if self.bekannt.len() > 30 { self.bekannt.pop_front(); }
        }
        if !a.netz {
            if watt < -0.1 {
                b.verbrauch = Some(b.entladen);
                b.genau = true;
                // nach dem Abstecken 15 s abwarten, dann über je 30 s vergleichen
                if self.seit == 15 { self.bekannt.clear(); }
                if self.seit > 15 && bekannt.is_some() && gpu.is_some() {
                    self.akku.push_back(b.entladen);
                    if self.akku.len() >= 30 {
                        let r = mittel(&self.akku) - mittel(&self.bekannt);
                        if (1.0..80.0).contains(&r) {
                            self.w.rest = if self.w.zahl == 0 { r } else { self.w.rest + (r - self.w.rest) / (self.w.zahl as f32 + 1.0).min(20.0) };
                            self.w.zahl += 1;
                            if self.speichern { if let Ok(j) = serde_json::to_vec(&self.w) { let _ = std::fs::write(daten().join("leistung.json"), j); } }
                        }
                        self.akku.clear();
                    }
                } else { self.akku.clear(); }
            }
            return b;
        }
        if bekannt.is_some() && a.watt.is_some() {
            let n = self.bekannt.len().min(5);
            let k = self.bekannt.iter().rev().take(n).sum::<f32>() / n.max(1) as f32;
            // Hilft der Akku mit, braucht der Laptop mindestens so viel, wie der Akku liefert
            let v = (k + if self.w.zahl > 0 { self.w.rest } else { OHNE_WISSEN }).max(b.entladen);
            b.verbrauch = Some(v);
            b.eingang = Some((v + b.laden - b.entladen).max(0.0));
        }
        b
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn a(netz: bool, watt: f32) -> Akku { Akku { netz, watt: Some(watt), ..Default::default() } }
    #[test]
    fn lernen_und_schaetzen() {
        let mut l = Lerner::mit(Default::default(), false);
        // ohne Wissen: Schätzung mit Standardwert, als ungelernt gekennzeichnet
        let b = l.schritt(&a(true, 40.0), Some(10.0), Some(5.0));
        assert_eq!((b.verbrauch, b.eingang, b.laden, b.gelernt, b.genau), (Some(27.0), Some(67.0), 40.0, false, false));
        // Akkubetrieb: 33 W gesamt, davon 15 W CPU → 18 W Rest
        let mut b = Bilanz::default();
        for _ in 0..200 { b = l.schritt(&a(false, -33.0), Some(15.0), Some(0.0)); }
        assert_eq!((b.verbrauch, b.genau, b.eingang, b.gelernt), (Some(33.0), true, None, true));
        assert!((l.w.rest - 18.0).abs() < 0.01, "{}", l.w.rest);
        // wieder am Netz: 60 W in den Akku, CPU 20 W, GPU 10 W → 48 W Verbrauch, 108 W Eingang
        for _ in 0..10 { b = l.schritt(&a(true, 60.0), Some(20.0), Some(10.0)); }
        assert_eq!((b.verbrauch.unwrap().round(), b.eingang.unwrap().round(), b.gelernt), (48.0, 108.0, true));
        // Akku hilft unter Volllast mit 25 W aus
        for _ in 0..10 { b = l.schritt(&a(true, -25.0), Some(90.0), Some(80.0)); }
        assert_eq!((b.entladen, b.verbrauch.unwrap().round(), b.eingang.unwrap().round()), (25.0, 188.0, 163.0));
        // voll geladen: Eingang = Verbrauch
        for _ in 0..10 { b = l.schritt(&a(true, 0.0), Some(20.0), Some(0.0)); }
        assert_eq!(b.eingang, b.verbrauch);
    }
    #[test]
    fn ohne_cpu_wert_und_unbekannte_gpu() {
        let mut l = Lerner::mit(Default::default(), false);
        let b = l.schritt(&a(true, 40.0), None, Some(0.0));
        assert_eq!((b.verbrauch, b.eingang, b.laden), (None, None, 40.0));
        for _ in 0..200 { l.schritt(&a(false, -60.0), Some(15.0), None); }
        assert_eq!(l.w.zahl, 0, "mit unbekannter Grafiklast wird nichts gelernt");
        assert_eq!(l.schritt(&a(false, -60.0), None, None).verbrauch, Some(60.0), "Akkubetrieb ist immer gemessen");
    }
}
