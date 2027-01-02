//! Alle Messwerte eines Bauteils mit niedrigstem, höchstem und mittlerem Wert seit dem Start.
use crate::hw::Pdh;
use crate::live::{dazu, Daten, Sensor};
use crate::util::*;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Teil { #[default] Alle, Cpu, Gpu, Ram, Strom, Platten, Display, Luefter, Board }
#[derive(Clone, Debug, PartialEq)]
pub struct Wert { pub teil: Teil, pub gruppe: String, pub name: String, pub einheit: &'static str, pub nk: usize, pub w: f32 }
#[derive(Clone, Debug)]
pub struct Stat { pub w: Wert, pub min: f32, pub max: f32, summe: f64, n: u32, pub v: VecDeque<f32>, weg: u32 }
impl Stat {
    pub fn schnitt(&self) -> f32 { (self.summe / self.n.max(1) as f64) as f32 }
    pub fn text(&self, x: f32) -> String { if self.w.einheit == "ja" { return if x > 0.5 { "ja" } else { "nein" }.into(); } format!("{} {}", zahl(x as f64, self.w.nk), self.w.einheit).trim().into() }
    pub fn schluessel(&self) -> String { format!("{:?}|{}|{}", self.w.teil, self.w.gruppe, self.w.name) }
}
/// Neue Messung eintragen. Was sich nicht mehr meldet (schlafende Karte, abgezogener Stick), bleibt noch zwei Minuten stehen.
pub fn eintragen(alt: &mut Vec<Stat>, neu: Vec<Wert>) {
    let mut m: HashMap<(Teil, String, String), Stat> = alt.drain(..).map(|s| ((s.w.teil, s.w.gruppe.clone(), s.w.name.clone()), s)).collect();
    for w in neu {
        if !w.w.is_finite() { continue; }
        let k = (w.teil, w.gruppe.clone(), w.name.clone());
        if alt.iter().any(|s| s.w.teil == w.teil && s.w.gruppe == w.gruppe && s.w.name == w.name) { continue; }
        let mut s = m.remove(&k).unwrap_or(Stat { min: w.w, max: w.w, summe: 0.0, n: 0, v: VecDeque::new(), weg: 0, w: w.clone() });
        s.min = s.min.min(w.w);
        s.max = s.max.max(w.w);
        s.summe += w.w as f64;
        s.n += 1;
        s.weg = 0;
        dazu(&mut s.v, w.w);
        s.w = w;
        alt.push(s);
    }
    let mut rest: Vec<Stat> = m.into_values().filter_map(|mut s| { s.weg += 1; (s.weg < 120).then_some(s) }).collect();
    rest.sort_by(|a, b| (&a.w.gruppe, &a.w.name).cmp(&(&b.w.gruppe, &b.w.name)));
    alt.extend(rest);
}
/// Namen aus der Sensorbibliothek ins Deutsche bringen
fn deutsch(n: &str) -> String {
    let fest = [("CPU Package", "Gesamter Prozessor"), ("Core Max", "Heißester Kern"), ("Core Average", "Kerne im Schnitt"), ("CPU Cores", "Nur die Kerne"), ("CPU Graphics", "Eingebaute Grafik"), ("CPU Memory", "Speichersteuerung"), ("CPU Platform", "Ganze Plattform"), ("Bus Speed", "Grundtakt"), ("CPU Total", "Alle Kerne"), ("CPU Core Max", "Am stärksten belasteter Kern"), ("CPU Core", "Kernspannung"),
        ("Memory Used", "Belegt"), ("Memory Available", "Frei verfügbar"), ("Virtual Memory Used", "Zugesagt"), ("Virtual Memory Available", "Zusage frei"), ("Memory", "Belegt"), ("Virtual Memory", "Zugesagt")];
    if let Some(x) = fest.iter().find(|x| x.0 == n) { return x.1.into(); }
    let mut t = n.to_string();
    let grenze = t.ends_with(" Distance to TjMax");
    t = t.replace(" Distance to TjMax", "");
    for (a, b) in [("P-Core", "Schneller Kern"), ("LP E-Core", "Sparsamster Kern"), ("LPE-Core", "Sparsamster Kern"), ("E-Core", "Sparsamer Kern"), ("CPU Core", "Kern"), ("Core", "Kern"), ("Fan Control", "Lüfterregelung"), ("Fan", "Lüfter"), ("Temperature", "Temperatur"), ("Voltage", "Spannung"), ("Thread", "Faden"), ("DIMM", "Riegel")] { if t.contains(a) { t = t.replace(a, b); break; } }
    t = t.replace(" #", " ");
    if grenze { format!("Abstand zur Grenze, {t}") } else { t }
}
/// Einen Sensor der Bibliothek einordnen
fn sensor(s: &Sensor) -> Option<Wert> {
    let teil = match s.a.as_str() { "Cpu" => Teil::Cpu, "Memory" => Teil::Ram, _ => Teil::Board };
    let (gruppe, einheit, nk) = match s.t.as_str() { "Temperature" => ("Temperaturen", "°C", 0), "Fan" => ("Lüfter", "U/min", 0), "Power" => ("Verbrauch", "W", 1), "Clock" => ("Takt", "MHz", 0), "Voltage" => ("Spannungen", "V", 3), "Load" => ("Auslastung", "%", 0), "Control" => ("Lüfter", "%", 0), "Current" => ("Ströme", "A", 1), "Data" => ("Belegung", "GB", 1), _ => return None };
    if s.t == "Temperature" && !(1.0..=130.0).contains(&s.w) && !s.n.contains("Distance") { return None; }
    // Stehende oder nicht angeschlossene Messstellen melden 0
    if s.w == 0.0 && matches!(s.t.as_str(), "Voltage" | "Clock" | "Power") { return None; }
    if teil == Teil::Ram && s.t == "Data" { return None; }
    if s.n.contains("Resolution") || s.n.contains("Limit") { return None; }
    Some(Wert { teil, gruppe: gruppe.into(), name: deutsch(&s.n), einheit, nk, w: s.w })
}
const GB: f32 = (1u64 << 30) as f32;
pub fn sammeln(d: &Daten) -> Vec<Wert> {
    let mut v: Vec<Wert> = vec![];
    let w = |teil, gruppe: &str, name: &str, einheit, nk, w: f32| Wert { teil, gruppe: gruppe.into(), name: name.into(), einheit, nk, w };
    use Teil::*;
    // ---- Prozessor
    let s: Vec<Wert> = d.sensoren.iter().filter_map(sensor).collect();
    let von = |t: Teil, g: &str| s.iter().filter(|x| x.teil == t && x.gruppe == g).cloned().collect::<Vec<_>>();
    let tp = von(Cpu, "Temperaturen");
    if tp.is_empty() { if let Some(t) = d.cpu_temp { v.push(w(Cpu, "Temperaturen", "Prozessor", "°C", 0, t)); } }
    v.extend(tp);
    if d.mhz > 0 { v.push(w(Cpu, "Takt", "Durchschnitt aller Kerne", "MHz", 0, d.mhz as f32)); }
    let tk = von(Cpu, "Takt");
    if tk.is_empty() { for (i, m) in d.kern_mhz.iter().enumerate() { v.push(w(Cpu, "Takt", &format!("Faden {}", i + 1), "MHz", 0, *m as f32)); } }
    v.extend(tk);
    let vb = von(Cpu, "Verbrauch");
    if vb.is_empty() { if let Some(x) = d.cpu_watt { v.push(w(Cpu, "Verbrauch", "Gesamter Prozessor", "W", 1, x)); } }
    v.extend(vb);
    v.extend(von(Cpu, "Spannungen"));
    v.extend(von(Cpu, "Ströme"));
    v.push(w(Cpu, "Auslastung", "Alle Kerne", "%", 0, d.cpu));
    for (i, k) in d.kerne.iter().enumerate() { v.push(w(Cpu, "Auslastung", &format!("Faden {}{}", i + 1, match d.kern_schnell.get(i) { Some(true) if d.kern_schnell.contains(&false) => " (schnell)", Some(false) => " (sparsam)", _ => "" }), "%", 0, *k)); }
    if let Some(l) = d.limit { v.push(w(Cpu, "Bremst er?", "Von Windows oder der Firmware begrenzt", "ja", 0, (l < 99.5) as u8 as f32)); v.push(w(Cpu, "Bremst er?", "Erlaubte Leistung", "%", 0, l)); }
    if let Some(n) = naehe(d) { v.push(w(Cpu, "Bremst er?", "An der Temperaturgrenze", "ja", 0, (n <= 2.0) as u8 as f32)); }
    if d.basis > 0 && d.mhz > 0 { v.push(w(Cpu, "Bremst er?", "Unter Last langsamer als der Grundtakt", "ja", 0, (d.langsam >= 3) as u8 as f32)); }
    v.push(w(Cpu, "System", "Prozesse", "", 0, d.prozesse.len() as f32));
    // ---- Grafik
    for g in &d.gpus {
        let mehrere = d.gpus.len() > 1;
        let gr = |t: &str| if mehrere { format!("{}: {t}", crate::pc::kurzname(&g.name)) } else { t.to_string() };
        v.push(w(Gpu, &gr("Auslastung"), "Gesamt", "%", 0, g.last));
        for (n, x) in &g.einheiten { v.push(w(Gpu, &gr("Auslastung"), n, "%", 0, *x)); }
        if let Some(t) = g.temp { v.push(w(Gpu, &gr("Temperatur und Verbrauch"), "Temperatur", "°C", 0, t)); }
        if let Some(t) = g.watt { v.push(w(Gpu, &gr("Temperatur und Verbrauch"), "Verbrauch", "W", 1, t)); }
        if let Some(t) = g.takt { v.push(w(Gpu, &gr("Takt"), "Grafikchip", "MHz", 0, t as f32)); }
        if let Some((b, _)) = g.vram { v.push(w(Gpu, &gr("Speicher"), "Eigener Speicher belegt", "GB", 1, b as f32 / GB)); }
        if let Some(b) = g.gemeinsam { v.push(w(Gpu, &gr("Speicher"), "Geliehener Arbeitsspeicher", "GB", 1, b as f32 / GB)); }
        if let Some(t) = g.luefter { v.push(w(Gpu, &gr("Lüfter"), "Lüfter", "%", 0, t as f32)); }
        for (a, n, e, nk, x) in &g.mehr { v.push(w(Gpu, &gr(a), n, e, *nk, *x)); }
    }
    // ---- Arbeitsspeicher
    let r = &d.ram;
    v.push(w(Ram, "Belegung", "Belegt", "GB", 1, d.ram_belegt as f32 / GB));
    if r.da { for (n, x) in [("Standby (sofort frei, wenn nötig)", r.standby), ("Ganz leer", r.leer), ("Geändert, muss noch auf die SSD", r.geaendert), ("Zugesagt", r.zugesagt), ("Zusage höchstens", r.zusage_max), ("Windows-Kern, fest", r.kern_fest), ("Windows-Kern, auslagerbar", r.kern_lose)] { v.push(w(Ram, "Belegung", n, "GB", 1, x as f32 / GB)); }
        v.push(w(Ram, "Auslagern", "Seiten je Sekunde von und zur SSD", "", 0, r.seiten)); if let Some(x) = r.datei { v.push(w(Ram, "Auslagern", "Auslagerungsdatei benutzt", "%", 0, x)); } }
    v.push(w(Ram, "Auslastung", "Belegt", "%", 0, d.ram_belegt as f32 / d.ram_ges.max(1) as f32 * 100.0));
    v.extend(von(Ram, "Temperaturen"));
    // ---- Strom
    if let Some(a) = &d.akku {
        let b = d.bilanz;
        v.push(w(Strom, "Akku", "Ladestand", "%", 0, a.prozent));
        v.push(w(Strom, "Akku", "Lädt mit", "W", 1, b.laden));
        v.push(w(Strom, "Akku", "Entlädt mit", "W", 1, b.entladen));
        if let Some(x) = a.volt { v.push(w(Strom, "Akku", "Spannung", "V", 2, x)); if x > 1.0 { v.push(w(Strom, "Akku", "Strom", "A", 2, (b.laden - b.entladen) / x)); } }
        if a.jetzt_wh > 0.0 { v.push(w(Strom, "Akku", "Inhalt", "Wh", 1, a.jetzt_wh * a.prozent / 100.0)); v.push(w(Strom, "Akku", "Volle Ladung", "Wh", 1, a.jetzt_wh)); }
        if let Some(x) = b.verbrauch { v.push(w(Strom, "Laptop", if b.genau { "Verbrauch" } else { "Verbrauch (geschätzt)" }, "W", 1, x)); }
        if let Some(x) = b.eingang { v.push(w(Strom, "Laptop", "Eingang vom Netzteil (geschätzt)", "W", 1, x)); }
    }
    if let Some(x) = d.cpu_watt { v.push(w(Strom, "Bauteile", "Prozessor", "W", 1, x)); }
    for g in &d.gpus { if let Some(x) = g.watt { v.push(w(Strom, "Bauteile", &crate::pc::kurzname(&g.name), "W", 1, x)); } }
    if let Some(x) = d.strom.programme { v.push(w(Strom, "Bauteile", "Programme zusammen (geschätzt)", "W", 1, x)); }
    // ---- Laufwerke
    for s in &d.ssds {
        let g = if d.ssds.iter().filter(|x| x.name == s.name).count() > 1 { format!("{} ({})", s.name, s.nr) } else { s.name.clone() };
        if let Some(t) = s.temp { v.push(w(Platten, &g, "Temperatur", "°C", 0, t)); }
        if let Some(t) = d.platten.iter().find(|p| p.nr == s.nr) {
            v.push(w(Platten, &g, "Lesen", "MB/s", 1, t.lesen as f32 / 1e6));
            v.push(w(Platten, &g, "Schreiben", "MB/s", 1, t.schreiben as f32 / 1e6));
            v.push(w(Platten, &g, "Beschäftigt", "%", 0, t.aktiv));
            v.push(w(Platten, &g, "Antwortzeit", "ms", 1, t.antwort));
        }
    }
    // ---- Mainboard
    if let Some(t) = d.zone { v.push(w(Board, "Temperaturen", "Wärmezone von Windows (nicht der Prozessor)", "°C", 0, t)); }
    for (i, x) in d.luefter.iter().enumerate() { v.push(w(Board, "Lüfter", if i == 0 { "Prozessor-Lüfter" } else { "Grafik-Lüfter" }, "U/min", 0, *x)); }
    v.extend(s.iter().filter(|x| x.teil == Board).cloned());
    v
}
/// Warum der Prozessor gerade langsamer läuft, als er könnte. Leer = nichts bremst.
pub fn bremst(d: &Daten, sparen: bool) -> Vec<String> {
    let mut v = vec![];
    let heiss = naehe(d).is_some_and(|n| n <= 2.0) || d.cpu_temp.is_some_and(|t| t >= 99.0);
    if heiss { v.push("er ist an seiner Temperaturgrenze".to_string()); }
    if let Some(l) = d.limit.filter(|l| *l < 99.5) { v.push(format!("Windows oder die Firmware erlaubt gerade nur {l:.0} % der Leistung")); }
    if d.langsam >= 3 {
        let g = |m: u32| zahl(m as f64 / 1000.0, 1);
        v.push(format!("er läuft unter Last nur mit {} GHz, sein Grundtakt ist {} GHz{}", g(d.mhz), g(d.basis), if heiss { "" } else if d.cpu_temp.is_none() { ". Den Grund sieht man erst mit dem Sensortreiber: meist Hitze oder eine Stromgrenze" } else if sparen { ". Gerade ist „Energie sparen“ an" } else { ". Heiß ist er nicht, also begrenzt ihn vermutlich das Mainboard oder das Netzteil" }));
    }
    v
}
/// Abstand des heißesten Kerns zur Temperaturgrenze in °C
pub fn naehe(d: &Daten) -> Option<f32> { d.sensoren.iter().filter(|s| s.a == "Cpu" && s.t == "Temperature" && s.n.contains("Distance")).map(|s| s.w).reduce(f32::min) }

#[derive(Clone, Default, Debug)]
pub struct RamLage { pub da: bool, pub standby: u64, pub leer: u64, pub geaendert: u64, pub zugesagt: u64, pub zusage_max: u64, pub kern_fest: u64, pub kern_lose: u64, pub seiten: f32, pub datei: Option<f32> }
#[derive(Clone, Default, Debug)]
pub struct Tempo { pub nr: u32, pub lesen: f64, pub schreiben: f64, pub aktiv: f32, pub antwort: f32 }
/// Zusätzliche Leistungsindikatoren von Windows
pub struct Zusatz { p: Vec<Pdh> }
impl Zusatz {
    pub fn neu() -> Self {
        Self { p: [r"\Memory\Standby Cache Normal Priority Bytes", r"\Memory\Standby Cache Reserve Bytes", r"\Memory\Standby Cache Core Bytes", r"\Memory\Free & Zero Page List Bytes", r"\Memory\Modified Page List Bytes", r"\Memory\Committed Bytes", r"\Memory\Commit Limit", r"\Memory\Pool Nonpaged Bytes", r"\Memory\Pool Paged Bytes", r"\Memory\Pages/sec", r"\Paging File(_Total)\% Usage",
            r"\PhysicalDisk(*)\Disk Read Bytes/sec", r"\PhysicalDisk(*)\Disk Write Bytes/sec", r"\PhysicalDisk(*)\% Idle Time", r"\PhysicalDisk(*)\Avg. Disk sec/Transfer", r"\Processor Information(_Total)\% Performance Limit", r"\Processor Information(*)\% Processor Performance", r"\Processor Information(*)\Processor Frequency", r"\GPU Adapter Memory(*)\Shared Usage", r"\GPU Adapter Memory(*)\Dedicated Usage"].iter().map(|x| Pdh::neu(x)).collect() }
    }
    pub fn lesen(&mut self, d: &mut Daten) {
        let mut e = |i: usize| self.p[i].lesen();
        let mut z = [0.0f64; 11];
        let mut da = 0;
        for (i, x) in z.iter_mut().enumerate() { if let Some(w) = e(i).first() { *x = w.1; if i < 4 { da += 1; } } }
        d.ram = RamLage { da: da == 4, standby: (z[0] + z[1] + z[2]) as u64, leer: z[3] as u64, geaendert: z[4] as u64, zugesagt: z[5] as u64, zusage_max: z[6] as u64, kern_fest: z[7] as u64, kern_lose: z[8] as u64, seiten: z[9] as f32, datei: (z[10] > 0.0).then_some(z[10] as f32) };
        let (l, s, leer, a) = (e(11), e(12), e(13), e(14));
        d.platten = l.iter().filter_map(|(n, x)| {
            let nr = n.split(' ').next()?.parse().ok()?;
            let f = |v: &[(String, f64)]| v.iter().find(|y| &y.0 == n).map(|y| y.1).unwrap_or(0.0);
            Some(Tempo { nr, lesen: *x, schreiben: f(&s), aktiv: (100.0 - f(&leer)).clamp(0.0, 100.0) as f32, antwort: (f(&a) * 1000.0) as f32 })
        }).collect();
        d.limit = e(15).first().map(|x| x.1 as f32).filter(|x| *x > 0.0 && *x <= 100.0);
        let (p, q) = (e(16), e(17));
        let mut k: Vec<((u32, u32), u32)> = p.iter().filter_map(|(n, x)| { let (g, c) = n.split_once(',')?; let f = q.iter().find(|y| &y.0 == n)?.1; Some(((g.parse().ok()?, c.parse().ok()?), (x / 100.0 * f) as u32)) }).collect();
        k.sort();
        d.kern_mhz = k.into_iter().map(|x| x.1).filter(|m| (50..9000).contains(m)).collect();
        let (ge, ei) = (e(18), e(19));
        for g in &mut d.gpus {
            let f = |v: &[(String, f64)]| v.iter().filter(|x| !g.schluessel.is_empty() && x.0.to_lowercase().contains(&g.schluessel)).map(|x| x.1).reduce(|a, b| a + b).map(|x| x as u64);
            g.gemeinsam = f(&ge);
            if g.vram.is_none() && !g.nvidia { if let Some(b) = f(&ei).filter(|b| *b > 0) { g.mehr.push(("Speicher", "Fest zugeteilter Speicher belegt".into(), "GB", 1, b as f32 / GB)); } }
        }
    }
}
/// Welche logischen Prozessoren gehören zu schnellen Kernen? Leer, wenn alle gleich sind oder Windows es nicht sagt.
pub fn kernarten() -> Vec<bool> {
    use windows::Win32::System::SystemInformation::*;
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut n = 0;
        let _ = GetSystemCpuSetInformation(None, 0, &mut n, Some(GetCurrentProcess()), None);
        if n == 0 { return vec![]; }
        let mut b = vec![0u64; n as usize / 8 + 1];
        if !GetSystemCpuSetInformation(Some(b.as_mut_ptr() as _), n, &mut n, Some(GetCurrentProcess()), None).as_bool() { return vec![]; }
        let (p, mut o, mut v) = (b.as_ptr() as *const u8, 0usize, vec![]);
        while o + 24 <= n as usize {
            // Größe, Art, Kennung, Gruppe, Nummer, Kern, Cache, Knoten, Effizienzklasse
            let g = (p.add(o) as *const u32).read_unaligned() as usize;
            if g < 24 { break; }
            if (p.add(o + 4) as *const u32).read_unaligned() == 0 { v.push(((p.add(o + 12) as *const u16).read_unaligned(), *p.add(o + 14), *p.add(o + 18))); }
            o += g;
        }
        v.sort();
        let max = v.iter().map(|x| x.2).max().unwrap_or(0);
        if v.iter().all(|x| x.2 == max) { vec![] } else { v.iter().map(|x| x.2 == max).collect() }
    }
}
/// Wirft den Standby-Speicher weg. Windows füllt ihn danach von selbst wieder.
pub fn standby_leeren() -> Erg<()> {
    crate::tests_hw::recht("SeProfileSingleProcessPrivilege");
    #[link(name = "ntdll")]
    extern "system" { fn NtSetSystemInformation(art: i32, p: *const i32, n: u32) -> i32; }
    let r = unsafe { NtSetSystemInformation(80, &4, 4) };
    if r == 0 { log("Standby-Speicher geleert"); Ok(()) } else { Err(format!("Windows hat das Leeren abgelehnt (Code {r:08X}). Rigly braucht dafür Administratorrechte.")) }
}

// ------------------------------------------------------------------ Bildschirme
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Schirm { pub geraet: String, pub name: String, pub zoll: Option<f32>, pub b: u32, pub h: u32, pub hz: f32, pub hz_max: u32, pub bit: Option<u32>, pub hdr: Option<bool>, pub anschluss: String, pub innen: bool, pub karte: String, pub skal: Option<u32>, pub haupt: bool, pub ort: (i32, i32), pub jahr: Option<u32> }
fn edid(pfad: &str) -> (Option<f32>, Option<u32>) {
    // \\?\DISPLAY#BOE0A1C#4&2b...&UID8388688#{…}
    let t: Vec<&str> = pfad.trim_start_matches(r"\\?\").split('#').collect();
    if t.len() < 3 { return (None, None); }
    let Some(b) = crate::reg::auf(crate::reg::Wurzel::Hklm, &format!(r"SYSTEM\CurrentControlSet\Enum\{}\{}\{}\Device Parameters", t[0], t[1], t[2])).and_then(|k| k.get_value("EDID").ok()).map(|v| v.to_vec()) else { return (None, None) };
    edid_lesen(&b)
}
fn edid_lesen(b: &[u8]) -> (Option<f32>, Option<u32>) {
    if b.len() < 128 { return (None, None); }
    // Größe in mm aus der ersten Zeitangabe, sonst in ganzen cm
    let (mut x, mut y) = (b[66] as f32 + ((b[68] >> 4) as f32) * 256.0, b[67] as f32 + ((b[68] & 15) as f32) * 256.0);
    if x < 50.0 || y < 50.0 { x = b[21] as f32 * 10.0; y = b[22] as f32 * 10.0; }
    let z = (x * x + y * y).sqrt() / 25.4;
    ((4.0..200.0).contains(&z).then_some(z), (b[17] > 0).then_some(1990 + b[17] as u32))
}
pub fn bildschirme() -> Erg<Vec<Schirm>> {
    use windows::core::PCWSTR;
    use windows::Win32::Devices::Display::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;
    let text = |b: &[u16]| String::from_utf16_lossy(b.split(|x| *x == 0).next().unwrap_or(&[])).trim().to_string();
    let karten = crate::hw::karten();
    let mut aus = vec![];
    unsafe {
        let (mut np, mut nm) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).0 != 0 { return Err("Windows nennt keine Bildschirme.".into()); }
        let (mut p, mut m) = (vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize]);
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, p.as_mut_ptr(), &mut nm, m.as_mut_ptr(), None).0 != 0 { return Err("Windows nennt keine Bildschirme.".into()); }
        for x in p.iter().take(np as usize) {
            let mut s = Schirm::default();
            let mut q = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            q.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, size: std::mem::size_of_val(&q) as u32, adapterId: x.sourceInfo.adapterId, id: x.sourceInfo.id };
            if DisplayConfigGetDeviceInfo(&mut q.header) == 0 { s.geraet = text(&q.viewGdiDeviceName); }
            let mut t = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            t.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, size: std::mem::size_of_val(&t) as u32, adapterId: x.targetInfo.adapterId, id: x.targetInfo.id };
            if DisplayConfigGetDeviceInfo(&mut t.header) == 0 { s.name = text(&t.monitorFriendlyDeviceName); (s.zoll, s.jahr) = edid(&text(&t.monitorDevicePath)); }
            let art = x.targetInfo.outputTechnology.0;
            s.innen = matches!(art as u32, 0x8000_0000 | 11 | 13 | 6);
            s.anschluss = match art as u32 { 0x8000_0000 | 11 | 13 | 6 => "eingebaut", 5 => "HDMI", 10 => "DisplayPort (auch über USB-C)", 0 => "VGA", 4 => "DVI", 15 | 16 => "Funk (Miracast) oder USB", 12 => "UDI", 17 | 18 => "virtuell", _ => "" }.into();
            let mut f = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            f.header = DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, size: std::mem::size_of_val(&f) as u32, adapterId: x.targetInfo.adapterId, id: x.targetInfo.id };
            if DisplayConfigGetDeviceInfo(&mut f.header) == 0 { let w = f.Anonymous.value; if w & 1 != 0 { s.hdr = Some(w & 2 != 0); } if f.bitsPerColorChannel > 0 { s.bit = Some(f.bitsPerColorChannel); } }
            let l = x.targetInfo.adapterId;
            s.karte = karten.iter().find(|k| k.luid == (l.LowPart, l.HighPart)).map(|k| k.name.clone()).unwrap_or_default();
            let r = x.targetInfo.refreshRate;
            if r.Denominator > 0 { s.hz = r.Numerator as f32 / r.Denominator as f32; }
            let g = weit(&s.geraet);
            let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
            if EnumDisplaySettingsW(PCWSTR(g.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm).as_bool() {
                (s.b, s.h) = (dm.dmPelsWidth, dm.dmPelsHeight);
                s.ort = (dm.Anonymous1.Anonymous2.dmPosition.x, dm.Anonymous1.Anonymous2.dmPosition.y);
                s.haupt = s.ort == (0, 0);
                if s.hz < 1.0 { s.hz = dm.dmDisplayFrequency as f32; }
                for i in 0..4000 { let mut e = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() }; if !EnumDisplaySettingsW(PCWSTR(g.as_ptr()), ENUM_DISPLAY_SETTINGS_MODE(i), &mut e).as_bool() { break; } if (e.dmPelsWidth, e.dmPelsHeight) == (s.b, s.h) { s.hz_max = s.hz_max.max(e.dmDisplayFrequency); } }
                let mo = MonitorFromPoint(POINT { x: s.ort.0 + 5, y: s.ort.1 + 5 }, MONITOR_DEFAULTTONEAREST);
                let (mut dx, mut dy) = (0, 0);
                if windows::Win32::UI::HiDpi::GetDpiForMonitor(mo, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() { s.skal = Some((dx as f32 / 96.0 * 100.0).round() as u32); }
            }
            if s.name.is_empty() { s.name = if s.innen { "Eingebauter Bildschirm".into() } else { "Bildschirm".into() }; }
            aus.push(s);
        }
    }
    aus.sort_by_key(|s| (!s.innen, !s.haupt));
    Ok(aus)
}
/// Bildrate setzen. Erst nur vorläufig; ohne Bestätigung stellt `hz_zurueck` den alten Stand wieder her.
pub fn hz_setzen(geraet: &str, hz: u32, fest: bool) -> Erg<()> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::*;
    let g = weit(geraet);
    unsafe {
        let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        if !EnumDisplaySettingsW(PCWSTR(g.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm).as_bool() { return Err("Dieser Bildschirm ist nicht mehr da.".into()); }
        dm.dmDisplayFrequency = hz;
        dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
        if ChangeDisplaySettingsExW(PCWSTR(g.as_ptr()), Some(&dm), None, CDS_TEST, None) != DISP_CHANGE_SUCCESSFUL { return Err(format!("Der Bildschirm lässt {hz} Hz nicht zu.")); }
        let r = ChangeDisplaySettingsExW(PCWSTR(g.as_ptr()), Some(&dm), None, if fest { CDS_UPDATEREGISTRY } else { CDS_TYPE(0) }, None);
        if r != DISP_CHANGE_SUCCESSFUL { return Err(format!("Windows hat {hz} Hz nicht übernommen (Code {}).", r.0)); }
    }
    log(&format!("Bildrate {geraet}: {hz} Hz{}", if fest { ", dauerhaft" } else { ", vorläufig" }));
    Ok(())
}
pub fn hz_zurueck(geraet: &str) { use windows::Win32::Graphics::Gdi::*; let g = weit(geraet); unsafe { ChangeDisplaySettingsExW(windows::core::PCWSTR(g.as_ptr()), None, None, CDS_TYPE(0), None); } log("Bildrate zurückgestellt"); }
/// Einfarbige Flächen über den ganzen Bildschirm: Klick oder Taste schaltet weiter, Esc beendet.
pub fn pixeltest(s: &Schirm) {
    use windows::core::w;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::HiDpi::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    const F: [u32; 6] = [0xFFFFFF, 0x000000, 0x0000FF, 0x00FF00, 0xFF0000, 0x808080];
    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            let i = GetWindowLongPtrW(h, GWLP_USERDATA) as usize;
            match m {
                WM_PAINT => {
                    let mut p = PAINTSTRUCT::default();
                    let dc = BeginPaint(h, &mut p);
                    let mut r = RECT::default();
                    let _ = GetClientRect(h, &mut r);
                    let b = CreateSolidBrush(COLORREF(F[i % F.len()]));
                    FillRect(dc, &r, b);
                    let _ = DeleteObject(b.into());
                    if i == 0 { SetBkMode(dc, TRANSPARENT); let t: Vec<u16> = "Such nach Punkten, die eine andere Farbe haben. Klick: nächste Farbe, Esc: Ende".encode_utf16().collect(); let _ = TextOutW(dc, 40, 40, &t); }
                    let _ = EndPaint(h, &p);
                    return LRESULT(0);
                }
                WM_LBUTTONUP | WM_KEYDOWN => { if m == WM_KEYDOWN && w.0 == VK_ESCAPE.0 as usize || i + 1 >= F.len() { let _ = DestroyWindow(h); } else { SetWindowLongPtrW(h, GWLP_USERDATA, i as isize + 1); let _ = InvalidateRect(Some(h), None, true); } return LRESULT(0); }
                WM_RBUTTONUP => { let _ = DestroyWindow(h); return LRESULT(0); }
                WM_DESTROY => { PostQuitMessage(0); return LRESULT(0); }
                _ => {}
            }
            DefWindowProcW(h, m, w, l)
        }
    }
    let (x, y, b, h) = (s.ort.0, s.ort.1, s.b as i32, s.h as i32);
    std::thread::spawn(move || unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let c = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("RiglyPixeltest"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
        let Ok(f) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("RiglyPixeltest"), w!("Rigly Pixeltest"), WS_POPUP | WS_VISIBLE, x, y, b, h, None, None, None, None) else { return };
        let _ = SetForegroundWindow(f);
        let _ = SetFocus(Some(f));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 { DispatchMessageW(&m); }
    });
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let mut d = Daten { gpus: crate::hw::karten().into_iter().map(|k| crate::live::Gpu { name: k.name, schluessel: k.schluessel, ..Default::default() }).collect(), ssds: crate::hw::ssds(), prozesse: vec![], ram_ges: 1, ..Default::default() };
    let mut z = Zusatz::neu();
    std::thread::sleep(std::time::Duration::from_millis(1200));
    z.lesen(&mut d);
    let mut s = vec![];
    eintragen(&mut s, sammeln(&d));
    let vor = d.ram.standby;
    let leer = standby_leeren();
    std::thread::sleep(std::time::Duration::from_millis(300));
    z.lesen(&mut d);
    vec![("RAM-Lage", if d.ram.da { Ok(format!("{:?}", d.ram)) } else { Err(format!("{:?}", d.ram)) }), ("Standby leeren", leer.map(|_| format!("{} → {}", gr(vor), gr(d.ram.standby)))), ("Plattentempo", if d.platten.is_empty() { Err("leer".into()) } else { Ok(format!("{:?}", d.platten)) }), ("Kerntakt", Ok(format!("{:?} Grenze {:?} Arten {:?}", d.kern_mhz, d.limit, kernarten()))),
        ("Messwerte", Ok(format!("{}: {:?}", s.len(), s.iter().map(|x| format!("{} {}={}", x.w.gruppe, x.w.name, x.text(x.w.w))).collect::<Vec<_>>()))), ("Bildschirme", bildschirme().map(|b| format!("{b:?}")))]
}
#[cfg(test)]
mod tests {
    use super::*;
    fn w(n: &str, x: f32) -> Wert { Wert { teil: Teil::Cpu, gruppe: "A".into(), name: n.into(), einheit: "W", nk: 1, w: x } }
    #[test]
    fn grenzwerte() {
        let mut s = vec![];
        for x in [5.0, 1.0, 9.0] { eintragen(&mut s, vec![w("a", x), w("a", 77.0), w("b", 2.0)]); }
        assert_eq!((s.len(), s[0].min, s[0].max, s[0].schnitt(), s[0].v.len()), (2, 1.0, 9.0, 5.0, 3));
        eintragen(&mut s, vec![w("a", f32::NAN), w("b", 3.0)]);
        assert_eq!(s.len(), 2, "kurze Aussetzer bleiben stehen");
        for _ in 0..130 { eintragen(&mut s, vec![w("b", 3.0)]); }
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].text(3.14159), "3,1 W");
    }
    #[test]
    fn namen() {
        for (a, b) in [("CPU Package", "Gesamter Prozessor"), ("P-Core #3", "Schneller Kern 3"), ("E-Core #12 Distance to TjMax", "Abstand zur Grenze, Sparsamer Kern 12"), ("CPU Core #2", "Kern 2"), ("Fan #1", "Lüfter 1")] { assert_eq!(deutsch(a), b); }
        let s = |t: &str, n: &str, x| Sensor { a: "Cpu".into(), t: t.into(), n: n.into(), w: x, g: String::new() };
        assert!(sensor(&s("Temperature", "Core Max", 0.0)).is_none() && sensor(&s("Throughput", "x", 1.0)).is_none());
        assert_eq!(sensor(&s("Power", "CPU Package", 28.0)).unwrap().gruppe, "Verbrauch");
    }
    #[test]
    fn bildschirmgroesse() {
        let mut b = vec![0u8; 128];
        b[17] = 34; b[21] = 34; b[22] = 19;
        assert!((edid_lesen(&b).0.unwrap() - 15.3).abs() < 0.1);
        b[66] = 88; b[67] = 194; b[68] = 0x10;
        assert!((edid_lesen(&b).0.unwrap() - 15.6).abs() < 0.1);
        assert_eq!(edid_lesen(&b).1, Some(2024));
    }
}
