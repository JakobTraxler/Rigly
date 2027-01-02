//! Gerätegesundheit: ein Durchlauf prüft Hardware und Windows und sagt in klaren Worten, was zu tun ist.
use crate::live::Live;
use crate::mess::Teil;
use crate::ui::*;
use crate::util::*;
use crate::{Gemeinsam, Seite};
use eframe::egui::*;

#[derive(Clone, Default, Debug)]
pub struct Lw { pub name: String, pub gesund: Option<f32>, pub warnung: bool, pub fehler: u64, pub stunden: u64, pub temp: Option<f32>, pub hdd: bool }
/// Alles, was gemessen wurde. Die Bewertung ist davon getrennt und lässt sich so prüfen.
#[derive(Clone, Default, Debug)]
pub struct Messung {
    pub cpu_max: Option<f32>, pub cpu_fehler: u64, pub takt_min: u32, pub basis: u32, pub watt: Option<f32>, pub cpu_lief: bool, pub heiss_ab: bool,
    pub gpu: Option<(String, Option<f32>, bool)>, pub gpu_nicht: Option<String>,
    pub ram_fehler: Option<u64>, pub ram_ges: u64, pub ram_belegt: u64, pub ram_gross: Vec<String>,
    pub lw: Vec<Lw>, pub vol: Vec<(String, u64, u64)>, pub win_hdd: bool, pub tempo: Option<f64>,
    pub akku: Option<(f32, Option<u32>)>,
    pub w: Windows, pub bremsen: Vec<String>, pub geraete: Vec<String>, pub laufzeit: u64,
}
#[derive(Clone, Default, Debug, serde::Deserialize)]
#[serde(default)]
pub struct Windows { pub start: Option<f64>, pub schutz: Option<bool>, pub andere: Option<String>, pub hart: u32, pub blau: u32, pub hw: u32, pub neustart: bool }
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Punkt { /// 0 gut, 1 auffällig, 2 Problem, 3 nicht geprüft
    pub stufe: u8, pub gebiet: String, pub titel: String, pub rat: String, /// Nummer in ZIELE
    pub ziel: Option<usize> }
const ZIELE: [(Seite, &str); 10] = [(Seite::Pc(Teil::Cpu, 0), "Zur CPU"), (Seite::Pc(Teil::Gpu, 0), "Zur Grafik"), (Seite::Pc(Teil::Ram, 2), "Gründlich testen"), (Seite::Pc(Teil::Platten, 0), "Zu den Laufwerken"), (Seite::Pc(Teil::Platten, 5), "Aufräumen"), (Seite::Pc(Teil::Strom, 3), "Akku schonen"), (Seite::Autostart, "Autostart"), (Seite::Reparatur, "Abstürze ansehen"), (Seite::Updates, "Zu den Treibern"), (Seite::Sicherheit, "Zur Sicherheit")];
pub fn bewerten(m: &Messung) -> Vec<Punkt> {
    let mut v: Vec<Punkt> = vec![];
    let mut p = |s: u8, g: &str, t: String, r: &str, z: Option<usize>| v.push(Punkt { stufe: s, gebiet: g.into(), titel: t, rat: r.into(), ziel: z });
    let ghz = |m: u32| zahl(m as f64 / 1000.0, 1);
    // ---- Prozessor
    let langsam = m.basis > 0 && m.takt_min > 0 && m.takt_min < u32::MAX && (m.takt_min as f32) < m.basis as f32 * 0.93;
    if m.cpu_fehler > 0 { p(2, "Prozessor", "Der Prozessor verrechnet sich unter Last".into(), "Übertaktung oder Undervolting zurücknehmen und noch einmal prüfen. Bleibt es dabei, ist der Prozessor, das Mainboard oder das Netzteil defekt.", Some(0)); }
    else if !m.cpu_lief { p(3, "Prozessor", "Nicht geprüft".into(), "Der Belastungstest ist nicht gelaufen.", Some(0)); }
    else { match m.cpu_max {
        Some(t) if t >= 97.0 && langsam => p(2, "Prozessor", format!("Der Prozessor wird {t:.0} °C heiß und bremst auf {} GHz", ghz(m.takt_min)), if m.watt.is_some_and(|w| w < 45.0) { "Er überhitzt schon bei wenig Leistung. Das spricht stark für alte Wärmeleitpaste, Staub oder einen lockeren Kühler: Kühler reinigen, Paste erneuern und schauen, ob sich der Lüfter dreht." } else { "Kühler und Lüfter reinigen. Hilft das nicht, die Wärmeleitpaste erneuern." }, Some(0)),
        Some(t) if t >= 97.0 || m.heiss_ab => p(1, "Prozessor", format!("Der Prozessor wird unter Last {t:.0} °C heiß"), "Bei vielen Laptops ist das unter voller Last normal. War es früher weniger, Lüfter und Lüftungsschlitze reinigen.", Some(0)),
        Some(t) if langsam => p(1, "Prozessor", format!("Der Prozessor läuft unter Last nur mit {} statt {} GHz, obwohl er mit {t:.0} °C nicht zu heiß ist", ghz(m.takt_min), ghz(m.basis)), "Meist begrenzt ihn „Energie sparen“, der Akkubetrieb oder das Mainboard.", Some(0)),
        Some(t) => p(0, "Prozessor", format!("Unter Last höchstens {t:.0} °C, keine Rechenfehler"), "", None),
        None if langsam => p(1, "Prozessor", format!("Der Prozessor läuft unter Last nur mit {} statt {} GHz", ghz(m.takt_min), ghz(m.basis)), "Häufig ist er zu heiß. Richte bei der CPU den Sensortreiber ein, dann siehst du die Temperatur.", Some(0)),
        None => p(1, "Prozessor", "Keine Rechenfehler, die Temperatur ist aber unbekannt".into(), "Richte den Sensortreiber ein und prüfe noch einmal.", Some(0)),
    } }
    // ---- Grafik
    match (&m.gpu, &m.gpu_nicht) {
        (Some((n, _, true)), _) => p(2, "Grafikkarte", format!("{n} macht Fehler unter Last"), "Übertaktung zurücknehmen und den Treiber neu installieren. Bleibt es dabei, ist die Karte oder das Netzteil defekt.", Some(1)),
        (Some((n, Some(t), _)), _) if *t >= 85.0 => p(1, "Grafikkarte", format!("{n} wird {t:.0} °C heiß"), "Lüfter und Kühlkörper der Karte reinigen und im Gehäuse für Luft sorgen.", Some(1)),
        (Some((n, t, _)), _) => p(0, "Grafikkarte", format!("{n}: keine Fehler{}", t.map(|t| format!(", höchstens {t:.0} °C")).unwrap_or_default()), "", None),
        (None, Some(g)) => p(3, "Grafikkarte", "Nicht geprüft".into(), g, Some(1)),
        _ => {}
    }
    // ---- Arbeitsspeicher
    match m.ram_fehler { Some(0) => p(0, "Arbeitsspeicher", "Kein Fehler im geprüften Teil".into(), "", None), Some(n) => p(2, "Arbeitsspeicher", format!("{n} falsche Speicherstellen"), "Wichtige Daten sichern. XMP oder EXPO im BIOS ausschalten und noch einmal prüfen. Bleiben die Fehler, die Riegel einzeln testen und den kaputten tauschen.", Some(2)), None => p(3, "Arbeitsspeicher", "Nicht auf Fehler geprüft".into(), "Es war zu wenig Speicher frei, oder die Prüfung wurde abgebrochen.", Some(2)) }
    let gb = m.ram_ges as f64 / (1u64 << 30) as f64;
    if m.ram_ges > 0 && m.ram_belegt as f64 / m.ram_ges as f64 > 0.85 { p(1, "Arbeitsspeicher", format!("{:.0} % sind schon jetzt belegt", m.ram_belegt as f64 / m.ram_ges as f64 * 100.0), &format!("Am meisten brauchen {}. Schließ, was du nicht brauchst{}", m.ram_gross.join(", "), if gb < 12.0 { ", oder rüste Speicher nach." } else { "." }), Some(6)); }
    else if gb > 0.5 && gb < 7.5 { p(1, "Arbeitsspeicher", format!("Nur {} GB eingebaut", zahl(gb, 0)), "Für Windows 11 mit Browser ist das knapp. 8 GB oder mehr machen den PC deutlich angenehmer.", None); }
    // ---- Laufwerke
    for l in &m.lw {
        if l.warnung || l.fehler > 0 && l.hdd { p(2, "Laufwerke", format!("{} meldet {}", l.name, if l.fehler > 0 { format!("{} defekte oder unsichere Stellen", l.fehler) } else { "ein Problem".into() }), "Sichere deine Daten jetzt auf ein anderes Laufwerk und ersetze dieses bald.", Some(3)); }
        else if l.gesund.is_some_and(|g| g < 20.0) { p(2, "Laufwerke", format!("{} ist fast abgenutzt ({:.0} % übrig)", l.name, l.gesund.unwrap()), "Daten sichern und die SSD bald ersetzen.", Some(3)); }
        else if l.temp.is_some_and(|t| t >= if l.hdd { 55.0 } else { 72.0 }) { p(1, "Laufwerke", format!("{} ist {:.0} °C warm", l.name, l.temp.unwrap()), "Für mehr Luft sorgen, bei einer SSD hilft ein kleiner Kühlkörper.", Some(3)); }
        else if l.stunden > if l.hdd { 40_000 } else { 60_000 } { p(1, "Laufwerke", format!("{} ist schon {} Stunden gelaufen", l.name, l.stunden), "Das ist ein hohes Alter. Halte eine aktuelle Sicherung bereit.", Some(3)); }
        else { p(0, "Laufwerke", format!("{}: {}", l.name, l.gesund.map(|g| format!("{g:.0} % gesund")).unwrap_or("keine Warnung".into())), "", None); }
    }
    if m.win_hdd { p(1, "Laufwerke", "Windows läuft auf einer alten Festplatte".into(), "Eine SSD ist die Aufrüstung, die man am meisten spürt: Start und Programme gehen ein Vielfaches schneller.", Some(3)); }
    else if m.tempo.is_some_and(|t| t < 150.0) { p(1, "Laufwerke", format!("Das Windows-Laufwerk liest nur {:.0} MB/s", m.tempo.unwrap()), "Für eine SSD ist das langsam. Oft ist sie fast voll oder falsch angeschlossen.", Some(3)); }
    for (n, f, g) in &m.vol { if *g > 20_000_000_000 && f * 10 < *g { p(if f * 25 < *g { 2 } else { 1 }, "Speicherplatz", format!("{n} ist fast voll ({} frei)", gr(*f)), "Windows braucht Luft zum Arbeiten. Räum auf oder verschiebe große Dateien.", Some(4)); } }
    // ---- Akku
    if let Some((h, z)) = m.akku { let zy = z.map(|z| format!(", {z} Ladezyklen")).unwrap_or_default(); if h < 60.0 { p(2, "Akku", format!("Der Akku fasst nur noch {h:.0} %{zy}"), "Er ist verbraucht. Ein neuer Akku bringt die alte Laufzeit zurück.", Some(5)); } else if h < 80.0 { p(1, "Akku", format!("Der Akku fasst noch {h:.0} %{zy}"), "Er lässt nach. Eine Ladegrenze bremst den Verschleiß.", Some(5)); } else { p(0, "Akku", format!("Der Akku fasst noch {h:.0} %{zy}"), "", None); } }
    // ---- Windows
    if let Some(s) = m.w.start { if s > 90.0 { p(1, "Windows", format!("Windows braucht {s:.0} Sekunden zum Starten"), if m.bremsen.is_empty() { "Schau in den Autostart und schalte ab, was nicht gleich gebraucht wird." } else { "Schalte im Autostart ab, was nicht gleich gebraucht wird." }, Some(6)); } else { p(0, "Windows", format!("Startet in {s:.0} Sekunden"), "", None); } }
    if m.bremsen.len() >= 3 { p(1, "Windows", format!("{} Programme bremsen den Start stark", m.bremsen.len()), &format!("Zum Beispiel {}.", m.bremsen.iter().take(4).cloned().collect::<Vec<_>>().join(", ")), Some(6)); }
    if m.w.hart + m.w.blau > 0 { p(if m.w.hart + m.w.blau >= 3 { 2 } else { 1 }, "Abstürze", format!("In 30 Tagen {}-mal hart ausgegangen, {} Bluescreens", m.w.hart, m.w.blau), if m.cpu_max.is_some_and(|t| t >= 97.0) { "Der Prozessor überhitzt, das ist die wahrscheinlichste Ursache. Behebe das zuerst." } else if m.ram_fehler.is_some_and(|n| n > 0) { "Der Arbeitsspeicher macht Fehler, das ist die wahrscheinlichste Ursache." } else { "Ohne Fehlercode steckt oft Hitze, das Netzteil oder der Arbeitsspeicher dahinter. Hast du den PC selbst lange am Knopf ausgeschaltet, zählt das mit." }, Some(7)); } else { p(0, "Abstürze", "Keine Abstürze in den letzten 30 Tagen".into(), "", None); }
    if m.w.hw > 0 { p(1, "Abstürze", format!("Windows hat {} Hardwarefehler aufgezeichnet", m.w.hw), "Einzelne davon sind oft harmlos. Häufen sie sich, sind Prozessor, Grafikkarte oder Steckplatz verdächtig.", Some(7)); }
    if !m.geraete.is_empty() { p(1, "Treiber", format!("{} Geräte haben ein Problem", m.geraete.len()), &m.geraete.iter().take(4).cloned().collect::<Vec<_>>().join(", "), Some(8)); } else { p(0, "Treiber", "Alle Geräte arbeiten richtig".into(), "", None); }
    match (m.w.schutz, &m.w.andere) { (Some(true), _) => p(0, "Sicherheit", "Der Virenschutz ist an".into(), "", None), (_, Some(a)) if !a.is_empty() => p(0, "Sicherheit", format!("{a} schützt den PC"), "", None), (Some(false), _) => p(2, "Sicherheit", "Der Virenschutz ist aus".into(), "Schalte den Echtzeitschutz wieder ein.", Some(9)), _ => {} }
    if m.w.neustart { p(1, "Windows", "Windows wartet auf einen Neustart".into(), "Updates werden erst danach fertig.", None); } else if m.laufzeit > 14 * 86400 { p(1, "Windows", format!("Seit {} Tagen nicht neu gestartet", m.laufzeit / 86400), "Ein Neustart räumt auf und behebt viele kleine Macken.", None); }
    v.sort_by_key(|x| match x.stufe { 2 => 0, 1 => 1, 3 => 2, _ => 3 });
    v
}
const SKRIPT: &str = "$s=(Get-Date).AddDays(-30);function N($l,$p,$i){try{@(Get-WinEvent -FilterHashtable @{LogName=$l;ProviderName=$p;Id=$i;StartTime=$s} -EA Stop).Count}catch{0}};\
    $b=$null;try{$e=Get-WinEvent -FilterHashtable @{LogName='Microsoft-Windows-Diagnostics-Performance/Operational';Id=100} -MaxEvents 1 -EA Stop;$b=[double](([xml]$e.ToXml()).Event.EventData.Data|?{$_.Name -eq 'BootTime'}).'#text'/1000}catch{};\
    $r=$null;try{$r=[bool](Get-MpComputerStatus -EA Stop).RealTimeProtectionEnabled}catch{};$a='';try{$a=(@(Get-CimInstance -Namespace root/SecurityCenter2 -ClassName AntiVirusProduct -EA Stop|?{$_.displayName -notlike '*Defender*' -and (([int]$_.productState -shr 12) -band 15) -eq 1})|%{$_.displayName}) -join ', '}catch{};\
    $h=0;try{$h=@(Get-WinEvent -FilterHashtable @{LogName='System';ProviderName='Microsoft-Windows-WHEA-Logger';StartTime=$s;Level=1,2,3} -EA Stop).Count}catch{};\
    [pscustomobject]@{start=$b;schutz=$r;andere=$a;hart=(N 'System' 'Microsoft-Windows-Kernel-Power' 41);blau=(N 'System' 'Microsoft-Windows-WER-SystemErrorReporting' 1001);hw=$h;neustart=(Test-Path 'HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\WindowsUpdate\\Auto Update\\RebootRequired')}|ConvertTo-Json -Compress";
pub fn windows_lesen() -> Erg<Windows> { ps_json::<Windows>(SKRIPT)?.into_iter().next().ok_or("keine Antwort".into()) }
fn lauf(live: Live, lim: (f32, f32), f: &Fortschritt) -> Erg<Vec<Punkt>> {
    use crate::tests_hw as t;
    let ab = || if f.ab() { Err("Abgebrochen.".to_string()) } else { Ok(()) };
    let d = sperre(&live.d).clone();
    let mut m = Messung { basis: d.basis, ram_ges: d.ram_ges, ram_belegt: d.ram_belegt, laufzeit: d.laufzeit, vol: d.volumen.iter().map(|v| (v.pfad.trim_end_matches('\\').to_string(), v.frei, v.ges)).collect(), ..Default::default() };
    let mut z = crate::live::gruppieren(&d.prozesse, &windir().to_string_lossy());
    z.sort_by_key(|x| std::cmp::Reverse(x.ram));
    m.ram_gross = z.iter().take(3).map(|x| format!("{} ({})", x.haupt.name.trim_end_matches(".exe"), gib(x.ram))).collect();
    m.akku = d.akku.as_ref().filter(|a| a.neu_wh > 0.0).map(|a| (a.jetzt_wh / a.neu_wh * 100.0, a.zyklen));
    let schritt = |n: u32, s: &str| { f.sag(format!("Schritt {n} von 6: {s}")); f.anteil((n - 1) as f32 / 6.0); };
    schritt(1, "Windows, Autostart und Treiber");
    m.w = windows_lesen().unwrap_or_else(|e| { log(&format!("Gesundheit: {e}")); Default::default() });
    m.bremsen = crate::updates::bremsen();
    m.geraete = crate::treiber::geraete_laden().unwrap_or_default().iter().filter(|g| g.code != 0 && g.code != 45 && g.code != 22).map(|g| g.name().to_string()).collect();
    ab()?;
    schritt(2, "Laufwerke");
    m.lw = crate::hw::ssds().into_iter().map(|s| Lw { hdd: crate::optimieren::dreht(s.nr) == Some(true), name: s.name, gesund: s.gesund, warnung: s.warnung, fehler: s.fehler.unwrap_or(0), stunden: s.stunden.unwrap_or(0), temp: s.temp }).collect();
    m.win_hdd = crate::platten::system_nummern().unwrap_or_default().iter().any(|n| crate::optimieren::dreht(*n) == Some(true));
    // Auf alten Festplatten dauert der Tempo-Test lange und sagt nichts Neues
    if !m.win_hdd { if let Some(v) = d.volumen.iter().find(|v| v.pfad.starts_with(&*env("SystemDrive").to_string_lossy())) { m.tempo = t::ssd_test(v.clone(), 256 << 20, &still_(f)).ok().map(|e| e.lesen); } }
    ab()?;
    schritt(3, "Arbeitsspeicher, etwa eine halbe Minute");
    let fr = d.ram_ges.saturating_sub(d.ram_belegt) as f32 / (1u64 << 30) as f32;
    if fr > 1.0 { m.ram_fehler = t::ram_test(((fr - 0.7) * 0.6).clamp(0.3, 2.0), 6, &still_(f)).ok().map(|x| x.0); }
    ab()?;
    schritt(4, "Prozessor unter voller Last, eine Minute");
    if let Ok(e) = t::stress(live.clone(), t::Plan::neu(true, None, 1, lim), &still_(f)) { m.cpu_lief = true; m.cpu_max = e.max; m.cpu_fehler = e.fehler; m.takt_min = e.takt_min; m.heiss_ab = e.grund.starts_with("Temperaturgrenze"); m.watt = d_watt(&live); }
    ab()?;
    schritt(5, "Grafikkarte unter voller Last, eine Minute");
    if let Some(i) = d.gpus.iter().position(|g| g.nvidia).or((!d.gpus.is_empty()).then_some(0)) {
        let n = d.gpus[i].name.clone();
        match t::stress(live.clone(), t::Plan::neu(false, Some((i, n.clone())), 1, lim), &still_(f)) { Ok(e) => { let g = e.gpu.unwrap_or_default(); m.gpu = Some((n, g.max, g.fehler > 0 || g.aus.is_some())); } Err(e) => m.gpu_nicht = Some(e) }
    }
    ab()?;
    schritt(6, "Auswertung");
    log(&format!("Gerätegesundheit: {m:?}"));
    Ok(bewerten(&m))
}
/// höchster Verbrauch der letzten Minute
fn d_watt(l: &Live) -> Option<f32> { sperre(&l.d).werte.iter().find(|s| s.w.teil == Teil::Cpu && s.w.gruppe == "Verbrauch").map(|s| s.v.iter().rev().take(60).copied().fold(0.0, f32::max)).filter(|w| *w > 1.0) }
/// Gemeinsamer Stopp, aber eigene Texte: der Gesamtschritt bleibt stehen
fn still_(f: &Fortschritt) -> Fortschritt { Fortschritt { stopp: f.stopp.clone(), ..Fortschritt::neu() } }
#[derive(Default)]
pub struct Gesund { job: Option<Job<Vec<Punkt>>>, pub da: Option<(String, Vec<Punkt>)>, geladen: bool, fehler: Option<String>, alles: bool }
impl Gesund {
    pub fn laeuft(&self) -> bool { self.job.is_some() }
    pub fn stopp(&self) { if let Some(j) = &self.job { j.p.stopp.store(true, std::sync::atomic::Ordering::Relaxed); std::thread::sleep(std::time::Duration::from_millis(900)); } }
    fn ablage() -> std::path::PathBuf { daten().join("Gesundheit.json") }
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam, frei: bool) {
        if !self.geladen { self.geladen = true; if self.da.is_none() { self.da = std::fs::read(Self::ablage()).ok().and_then(|b| serde_json::from_slice(&b).ok()); } }
        if let Some(r) = self.job.as_ref().and_then(|j| j.fertig()) { self.job = None; match r { Ok(v) => { self.da = Some((jetzt(), v)); if let Ok(b) = serde_json::to_vec(&self.da) { let _ = std::fs::write(Self::ablage(), b); } } Err(e) => self.fehler = Some(e) } }
        let laeuft = self.job.is_some();
        kopf_mit(ui, "Gerätegesundheit", "Prüft den ganzen PC und sagt dir, was du tun kannst. Dauert etwa 5 Minuten.", |ui| if haupt_an(ui, !laeuft && frei, if self.da.is_some() { "Noch einmal prüfen" } else { "Jetzt prüfen" }).on_disabled_hover_text("Es läuft noch ein Test").clicked() {
            self.fehler = None;
            let (l, lim) = (g.live.clone(), (g.opt.temp_limit.max(100.0), g.opt.limit_gpu));
            self.job = Some(Job::start(move |f| lauf(l, lim, f)));
        });
        if let Some(j) = &self.job { karte(ui, |ui| { ui.set_width(ui.available_width()); warten(ui, &j.p); leise(ui, "Der PC wird dabei laut und warm. Am besten so lange nichts anderes damit machen, Laptops bitte ans Netzteil stecken."); }); ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)); }
        if let Some(f) = &self.fehler { fehler(ui, f); }
        let Some((zeit, v)) = &self.da else { if !laeuft { karte(ui, |ui| { ui.set_width(ui.available_width()); ui.label(fett("Das wird geprüft", 16.0)); for (s, t) in [(Sym::Chip, "Prozessor und Grafikkarte unter Last: Hitze, Bremsen, Rechenfehler"), (Sym::Raster, "Arbeitsspeicher: Fehler und ob er reicht"), (Sym::Platte, "Laufwerke: Zustand, Alter, Tempo und freier Platz"), (Sym::Akku, "Akku: wie viel er noch fasst"), (Sym::Fenster, "Windows: Startzeit, Autostart, Abstürze, Treiber und Virenschutz")] { ui.horizontal(|ui| { let c = akzent(ui); sym_ui(ui, s, 18.0, c); ui.label(t); }); } }); } return };
        let n = |s: u8| v.iter().filter(|p| p.stufe == s).count();
        let (schlecht, mittel, gut) = (n(2), n(1), n(0));
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let c = if schlecht > 0 { SCHLECHT } else if mittel > 0 { MITTEL } else { GUT };
                ring(ui, gut as f32 / (gut + mittel + schlecht).max(1) as f32, 84.0, c, &format!("{gut}/{}", gut + mittel + schlecht));
                ui.add_space(6.0);
                ui.vertical(|ui| { ui.add_space(14.0); ui.label(fett(if schlecht > 0 { format!("{schlecht} {} bald erledigt werden", if schlecht == 1 { "Sache sollte" } else { "Sachen sollten" }) } else if mittel > 0 { "Im Großen und Ganzen in Ordnung".into() } else { "Alles gesund".to_string() }, 19.0)); leise(ui, format!("{gut} in Ordnung, {mittel} auffällig, {schlecht} Probleme. Geprüft am {}", { let z: Vec<&str> = zeit.split([' ', '-', '.']).collect(); if z.len() > 4 { format!("{}.{}.{} um {}:{}", z[2], z[1], z[0], z[3], z[4]) } else { zeit.clone() } })); });
            });
        });
        for p in v.iter().filter(|p| p.stufe != 0) { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                sym_ui(ui, if p.stufe == 3 { Sym::Info } else { Sym::Warnung }, 24.0, match p.stufe { 2 => SCHLECHT, 1 => MITTEL, _ => BLAU });
                ui.add_space(4.0);
                let b = ui.available_width() - 170.0;
                ui.vertical(|ui| { ui.set_width(b); ui.spacing_mut().item_spacing.y = 2.0; let c = schwach(ui); ui.label(RichText::new(&p.gebiet).size(12.0).color(c)); ui.add(Label::new(fett(&p.titel, 15.0)).wrap()); if !p.rat.is_empty() { ui.add(Label::new(&p.rat).wrap()); } });
                if let Some((s, t)) = p.ziel.and_then(|z| ZIELE.get(z)) { ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button(*t).clicked() { g.gehe = Some(*s); }); }
            });
        }); }
        if gut > 0 { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { let a = self.alles; if pfeil(ui, a).clicked() | ui.add(Button::new(fett(format!("{gut} in Ordnung"), 15.0)).frame(false)).clicked() { self.alles = !a; } });
            if self.alles { for p in v.iter().filter(|p| p.stufe == 0) { ui.horizontal(|ui| { sym_ui(ui, Sym::Haken, 16.0, GUT); ui.add(Label::new(format!("{}: {}", p.gebiet, p.titel)).wrap()); }); } }
        }); }
    }
    #[cfg(feature = "demo")]
    pub fn demo(&mut self) { let m = Messung { cpu_lief: true, cpu_max: Some(100.0), takt_min: 2000, basis: 2712, watt: Some(25.0), gpu: Some(("GeForce GTX 750 Ti".into(), Some(71.0), false)), ram_fehler: Some(0), ram_ges: 8 << 30, ram_belegt: 4 << 30, lw: vec![Lw { name: "Beispiel-SSD 500 GB".into(), gesund: Some(91.0), ..Default::default() }], vol: vec![("C:".into(), 31_000_000_000, 499_000_000_000)], tempo: Some(520.0), w: Windows { start: Some(41.0), schutz: Some(true), hart: 4, ..Default::default() }, ..Default::default() }; self.geladen = true; self.alles = true; self.da = Some(("2027-01-02 15.40.00".into(), bewerten(&m))); }
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> { vec![("Gesundheit Windows", windows_lesen().map(|w| format!("{w:?}")))] }
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn werkstatt_pc() {
        let m = Messung { cpu_lief: true, cpu_max: Some(100.0), takt_min: 2000, basis: 2712, watt: Some(25.3), ram_fehler: Some(0), ram_ges: 8 << 30, ram_belegt: 3 << 30, w: Windows { hart: 5, ..Default::default() }, ..Default::default() };
        let v = bewerten(&m);
        assert!(v[0].stufe == 2 && v[0].titel.contains("100 °C") && v[0].rat.contains("Wärmeleitpaste"), "{v:?}");
        assert!(v.iter().any(|p| p.gebiet == "Abstürze" && p.stufe == 2 && p.rat.contains("überhitzt")));
    }
    #[test]
    fn gesunder_pc_und_fehlende_werte() {
        let m = Messung { cpu_lief: true, cpu_max: Some(78.0), takt_min: 3900, basis: 2600, ram_fehler: Some(0), ram_ges: 32 << 30, ram_belegt: 9 << 30, lw: vec![Lw { name: "SSD".into(), gesund: Some(97.0), ..Default::default() }], akku: Some((92.0, Some(110))), w: Windows { start: Some(20.0), schutz: Some(true), ..Default::default() }, ..Default::default() };
        assert!(bewerten(&m).iter().all(|p| p.stufe == 0), "{:?}", bewerten(&m));
        // nichts gemessen heißt „nicht geprüft“ und nie „in Ordnung“
        let v = bewerten(&Messung::default());
        assert!(v.iter().filter(|p| ["Prozessor", "Arbeitsspeicher"].contains(&p.gebiet.as_str())).all(|p| p.stufe == 3));
        for p in &v { assert!(p.ziel.is_none_or(|z| z < ZIELE.len())); }
    }
}
