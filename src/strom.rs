//! Wohin geht der Strom? Watt je Programm, Akkufresser, Geräte am USB-Anschluss.
use crate::live::Proz;
use crate::util::*;
use std::collections::{HashMap, HashSet, VecDeque};

/// Verteilt die gemessene Leistung von CPU und NVIDIA-Karte auf die Programme
#[derive(Default)]
pub struct Verteiler { cpu_ruhe: Option<f32>, gpu_ruhe: Option<f32>, alt: HashMap<(u32, u64), f32> }
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Strom {
    /// Summe über alle Programme, None = CPU-Leistung unbekannt
    pub programme: Option<f32>,
    /// Bildschirm, WLAN, USB, Leerlauf …
    pub rest: Option<f32>,
}
impl Verteiler {
    pub fn schritt(&mut self, p: &mut [Proz], cpu: Option<f32>, gpu: Option<f32>, verbrauch: Option<f32>) -> Strom {
        let Some(cpu) = cpu else { self.alt.clear(); return Strom::default() };
        // Was der Prozessor auch im Leerlauf braucht, gehört keinem Programm. Die Untergrenze lernt Rigly im Betrieb.
        let ruhe = |r: &mut Option<f32>, w: f32| { let x = r.unwrap_or(w).min(w); *r = Some(x); (w - x).max(0.0) };
        let c = ruhe(&mut self.cpu_ruhe, cpu);
        let g = gpu.map(|g| ruhe(&mut self.gpu_ruhe, g)).unwrap_or(0.0);
        let (sc, sg) = (p.iter().map(|p| p.cpu).sum::<f32>(), p.iter().map(|p| p.gpu_nv).sum::<f32>());
        let mut neu = HashMap::new();
        for x in p.iter_mut() {
            let w = if sc > 0.0 { c * x.cpu / sc } else { 0.0 } + if sg > 0.5 { g * x.gpu_nv / sg } else { 0.0 };
            let k = (x.pid, x.start);
            // glätten, sonst springt die Spalte im Sekundentakt
            let w = self.alt.get(&k).map(|a| a + (w - a) * 0.3).unwrap_or(w);
            neu.insert(k, w);
            x.watt = Some(w);
        }
        self.alt = neu;
        let s = p.iter().filter_map(|p| p.watt).sum::<f32>();
        Strom { programme: Some(s), rest: verbrauch.map(|v| (v - s).max(0.0)) }
    }
}

// ------------------------------------------------------------------ USB
#[derive(Clone, Debug, PartialEq)]
pub enum UsbWatt { Misst, Watt(f32), Kaum }
/// Merkt im Akkubetrieb, um wie viel der Verbrauch steigt, wenn ein Gerät angesteckt wird
#[derive(Default)]
pub struct UsbWaechter { da: Option<HashSet<String>>, vor: VecDeque<f32>, neu: Option<(Vec<(String, String)>, f32, u32, Vec<f32>)>, pub erg: Vec<(String, String, UsbWatt)> }
fn mitte(v: impl Iterator<Item = f32>) -> f32 { let mut v: Vec<f32> = v.collect(); v.sort_by(f32::total_cmp); v.get(v.len() / 2).copied().unwrap_or(0.0) }
impl UsbWaechter {
    /// Einmal pro Sekunde. `geraete` = Kennung und Name; `rest` = Verbrauch ohne CPU und Grafik, nur im Akkubetrieb
    pub fn schritt(&mut self, geraete: Option<&[(String, String)]>, rest: Option<f32>) {
        let Some(rest) = rest else {
            // Am Netzteil lässt sich nichts messen: Gerätestand trotzdem mitführen
            self.vor.clear(); self.neu = None; self.erg.clear();
            if let Some(g) = geraete { self.da = Some(g.iter().map(|x| x.0.clone()).collect()); }
            return;
        };
        if let Some(g) = geraete {
            let jetzt: HashSet<String> = g.iter().map(|x| x.0.clone()).collect();
            if let Some(da) = &self.da {
                let dazu: Vec<(String, String)> = g.iter().filter(|x| !da.contains(&x.0)).cloned().collect();
                if da.iter().any(|x| !jetzt.contains(x)) { self.vor.clear(); }
                self.erg.retain(|e| jetzt.contains(&e.0));
                if self.neu.as_ref().is_some_and(|n| !n.0.iter().any(|x| jetzt.contains(&x.0))) { self.neu = None; }
                if !dazu.is_empty() {
                    match &mut self.neu {
                        // Handys melden sich oft in mehreren Teilen
                        Some(n) => { n.0.extend(dazu); n.2 = 0; n.3.clear(); }
                        None if self.vor.len() >= 10 => self.neu = Some((dazu, mitte(self.vor.iter().copied()), 0, vec![])),
                        None => {}
                    }
                }
            }
            self.da = Some(jetzt);
        }
        if let Some(n) = &mut self.neu {
            n.2 += 1;
            if n.2 > 10 { n.3.push(rest); }
            let id = n.0[0].0.clone();
            let name = n.0.iter().map(|x| &x.1).find(|x| !x.is_empty() && !allgemein(x)).cloned().unwrap_or("USB-Gerät".into());
            self.erg.retain(|e| e.0 != id);
            if n.3.len() >= 20 {
                let w = mitte(n.3.iter().copied()) - n.1;
                self.erg.push((id, name, if w >= 1.0 { UsbWatt::Watt(w) } else { UsbWatt::Kaum }));
                self.neu = None;
                self.vor.clear();
            } else { self.erg.push((id, name, UsbWatt::Misst)); }
        } else {
            self.vor.push_back(rest);
            if self.vor.len() > 20 { self.vor.pop_front(); }
        }
    }
}
fn allgemein(n: &str) -> bool { let n = n.to_lowercase(); ["usb-verbund", "composite", "usb-massen", "mass storage", "usb-eingabe", "usb input", "unbekannt", "unknown"].iter().any(|x| n.contains(x)) }

// ------------------------------------------------------------------ Akkufresser
#[derive(Clone, Debug, PartialEq)]
pub struct Wach { pub art: String, pub wer: String, pub grund: String }
/// Ausgabe von „powercfg /requests“, unabhängig von der Sprache: Überschriften enden mit „:“, Einträge beginnen mit „[“.
pub fn sperren_lesen(t: &str) -> Vec<Wach> {
    let mut v: Vec<Wach> = vec![];
    let (mut nr, mut offen) = (0, false);
    for z in t.lines().map(|z| z.trim()) {
        if z.is_empty() { offen = false; continue; }
        if z.ends_with(':') && !z.starts_with('[') && !z.contains(' ') && !z.contains('\\') { nr += 1; offen = false; continue; }
        if let Some((_, r)) = z.strip_prefix('[').and_then(|z| z.split_once(']')) {
            let r = r.trim();
            let wer = if r.contains('\\') && !r.contains('(') { r.rsplit('\\').next().unwrap_or(r) } else { r };
            v.push(Wach { art: match nr { 1 => "Bildschirm bleibt an", 2 => "kein Standby", 3 => "läuft im Standby weiter", 4 => "läuft im Hintergrund weiter", 5 => "voller Takt", _ => "kein Sperrbildschirm" }.into(), wer: wer.into(), grund: String::new() });
            offen = true;
        } else if offen { if let Some(w) = v.last_mut() { if !w.grund.is_empty() { w.grund.push(' '); } w.grund += z; } }
    }
    v
}
#[derive(Clone, Debug, Default)]
pub struct Fresser { pub sperren: Vec<Wach>, pub karte: Option<bool>, pub gpu: Vec<GpuProz> }
#[derive(Clone, Debug, Default)]
pub struct GpuProz { pub name: String, pub exe: String, pub mb: f32, pub last: f32 }
pub fn fresser(prozesse: Vec<Proz>) -> Erg<Fresser> {
    let o = still(sys32("powercfg.exe")).arg("/requests").output().map_err(txt)?;
    // nur einmal nachsehen: das Aufzählen der Karten könnte sie wecken
    static KARTE: std::sync::OnceLock<Option<crate::hw::Karte>> = std::sync::OnceLock::new();
    let karte = KARTE.get_or_init(|| crate::hw::karten().into_iter().find(|k| k.nvidia));
    let mut f = Fresser { sperren: sperren_lesen(&entziffern(&o.stdout)), karte: crate::hw::nvidia_wach(), gpu: vec![] };
    let Some(k) = karte else { return Ok(f) };
    let mut last = crate::hw::Pdh::neu(r"\GPU Engine(*)\Utilization Percentage");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let (last, mem) = (last.lesen(), crate::hw::Pdh::neu(r"\GPU Process Memory(*)\Dedicated Usage").lesen());
    f.gpu = auf_karte(&last, &mem, &k.schluessel, &prozesse);
    Ok(f)
}
fn auf_karte(last: &[(String, f64)], mem: &[(String, f64)], luid: &str, prozesse: &[Proz]) -> Vec<GpuProz> {
    let teil = |n: &str| -> Option<u32> { let (p, r) = n.strip_prefix("pid_")?.split_once("_luid_")?; r.to_lowercase().starts_with(luid).then(|| p.parse().ok()).flatten() };
    let mut m: HashMap<u32, (f32, f32)> = HashMap::new();
    for (n, w) in mem { if let Some(p) = teil(n) { m.entry(p).or_default().0 += *w as f32 / 1048576.0; } }
    for (n, w) in last { if let Some(p) = teil(n) { let e = m.entry(p).or_default(); e.1 = e.1.max(*w as f32); } }
    let mut v: Vec<GpuProz> = m.into_iter().filter(|x| x.0 > 4 && (x.1 .0 >= 1.0 || x.1 .1 >= 0.1)).map(|(pid, (mb, last))| {
        let p = prozesse.iter().find(|p| p.pid == pid);
        GpuProz { name: p.map(|p| p.name.clone()).unwrap_or(format!("Prozess {pid}")), exe: p.and_then(|p| p.exe.as_ref()).map(|e| e.display().to_string()).unwrap_or_default(), mb, last }
    }).collect();
    v.sort_by(|a, b| b.last.total_cmp(&a.last).then(b.mb.total_cmp(&a.mb)));
    v
}
const WAHL: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
/// Windows-Einstellung „Grafik“: Soll dieses Programm die sparsame Karte nehmen?
pub fn sparsam(exe: &str) -> bool { crate::reg::auf(crate::reg::Wurzel::Hkcu, WAHL).map(|k| crate::reg::text(&k, exe).contains("GpuPreference=1;")).unwrap_or(false) }
pub fn sparsam_setzen(exe: &str, an: bool) -> Erg<()> {
    let k = windows_registry::CURRENT_USER.create(WAHL).map_err(|e| e.message().to_string())?;
    // andere Angaben in derselben Zeile bleiben erhalten
    let mut t: Vec<String> = crate::reg::text(&k, exe).split(';').filter(|x| !x.is_empty() && !x.starts_with("GpuPreference=")).map(|x| x.to_string()).collect();
    if an { t.push("GpuPreference=1".into()); }
    log(&format!("Grafik für {exe}: {}", if an { "sparsam" } else { "automatisch" }));
    if t.is_empty() { let _ = k.remove_value(exe); Ok(()) } else { k.set_string(exe, format!("{};", t.join(";"))).map_err(|e| e.message().to_string()) }
}

#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let u = crate::hw::usb_geraete();
    vec![("Akkufresser", fresser(vec![]).map(|f| format!("{f:?}"))), ("USB", Ok(format!("{} {:?}", u.len(), u.iter().take(5).collect::<Vec<_>>())))]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verteilen() {
        let mut v = Verteiler::default();
        let mut p = vec![Proz { pid: 1, cpu: 0.0, ..Default::default() }, Proz { pid: 2, cpu: 0.0, ..Default::default() }];
        v.schritt(&mut p, Some(5.0), Some(3.0), Some(20.0));
        p[0].cpu = 30.0; p[1].cpu = 10.0; p[1].gpu_nv = 50.0;
        let mut s = Strom::default();
        for _ in 0..60 { s = v.schritt(&mut p, Some(25.0), Some(43.0), Some(80.0)); }
        // 20 W CPU im Verhältnis 3:1, 40 W Grafik ganz an Programm 2
        assert!((p[0].watt.unwrap() - 15.0).abs() < 0.1 && (p[1].watt.unwrap() - 45.0).abs() < 0.1, "{:?} {:?}", p[0].watt, p[1].watt);
        assert!((s.rest.unwrap() - 20.0).abs() < 0.2);
        assert_eq!(v.schritt(&mut p, None, None, Some(50.0)), Strom::default());
    }
    #[test]
    fn handy_am_usb() {
        let g = |n: &[&str]| n.iter().map(|x| (x.to_string(), if *x == "h" { "Galaxy".to_string() } else { "USB-Verbundgerät".to_string() })).collect::<Vec<_>>();
        let mut u = UsbWaechter::default();
        for _ in 0..25 { u.schritt(Some(&g(&["maus"])), Some(14.0)); }
        u.schritt(Some(&g(&["maus", "v"])), Some(16.0));
        for _ in 0..5 { u.schritt(Some(&g(&["maus", "v", "h"])), Some(20.0)); }
        assert_eq!(u.erg[0].2, UsbWatt::Misst);
        for _ in 0..40 { u.schritt(Some(&g(&["maus", "v", "h"])), Some(21.5)); }
        assert_eq!(u.erg, [("v".to_string(), "Galaxy".to_string(), UsbWatt::Watt(7.5))]);
        u.schritt(Some(&g(&["maus"])), Some(14.0));
        assert!(u.erg.is_empty());
        // am Netzteil wird nichts behauptet
        for _ in 0..60 { u.schritt(Some(&g(&["maus", "h"])), None); }
        assert!(u.erg.is_empty());
    }
    #[test]
    fn standby_sperren() {
        let t = "DISPLAY:\n[PROCESS] \\Device\\HarddiskVolume3\\Program Files\\Google\\Chrome\\Application\\chrome.exe\nVideo Wake Lock\n\nSYSTEM:\n[DRIVER] Realtek(R) Audio (HDAUDIO\\FUNC_01&VEN_10EC)\nAn audio stream is currently in use.\n[PROCESS] \\Device\\HarddiskVolume3\\x\\chrome.exe\nVideo Wake Lock\n\nAWAYMODE:\nNone.\n\nEXECUTION:\nNone.\n\nPERFBOOST:\nNone.\n\nACTIVELOCKSCREEN:\nNone.\n";
        let v = sperren_lesen(t);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0], Wach { art: "Bildschirm bleibt an".into(), wer: "chrome.exe".into(), grund: "Video Wake Lock".into() });
        assert!(v[1].wer.starts_with("Realtek(R) Audio") && v[1].art == "kein Standby");
        assert!(sperren_lesen("ANZEIGE:\nKeine.\n\nSYSTEM:\nKeine.\n").is_empty());
    }
    #[test]
    fn programme_auf_der_karte() {
        let l = "0x00000000_0x0000abcd";
        let v = |n: &str, w: f64| (n.to_string(), w);
        let p = [Proz { pid: 7, name: "a.exe".into(), ..Default::default() }];
        let r = auf_karte(&[v("pid_7_luid_0x00000000_0x0000ABCD_phys_0_eng_0_engtype_3D", 12.0), v("pid_9_luid_0x00000000_0x00001111_phys_0_eng_0_engtype_3D", 80.0)], &[v("pid_7_luid_0x00000000_0x0000ABCD_phys_0", 104857600.0), v("pid_8_luid_0x00000000_0x0000ABCD_phys_0", 0.0)], l, &p);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].name.as_str(), r[0].mb, r[0].last), ("a.exe", 100.0, 12.0));
    }
    #[test]
    fn grafikwahl() {
        let e = r"C:\RiglyTest\x.exe";
        windows_registry::CURRENT_USER.create(WAHL).unwrap().set_string(e, "SwapEffectUpgradeEnable=1;GpuPreference=2;").unwrap();
        sparsam_setzen(e, true).unwrap();
        assert!(sparsam(e));
        sparsam_setzen(e, false).unwrap();
        assert_eq!(windows_registry::CURRENT_USER.open(WAHL).unwrap().get_string(e).unwrap(), "SwapEffectUpgradeEnable=1;");
        windows_registry::CURRENT_USER.create(WAHL).unwrap().remove_value(e).unwrap();
    }
}
