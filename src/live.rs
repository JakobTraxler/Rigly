//! Laufende Messwerte: ein Thread misst einmal pro Sekunde, die Oberfläche liest nur.
use crate::leistung::{Bilanz, Lerner};
use crate::util::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

pub const VERLAUF: usize = 120;

#[derive(Clone, Default)]
pub struct Proz {
    pub pid: u32,
    pub eltern: u32,
    pub start: u64,
    pub name: String,
    pub titel: String,
    pub exe: Option<PathBuf>,
    pub cpu: f32,
    pub ram: u64,
    pub lesen: u64,
    pub schreiben: u64,
    pub gpu: f32,
    /// Last nur auf der NVIDIA-Karte
    pub gpu_nv: f32,
    /// geschätzter Verbrauch
    pub watt: Option<f32>,
    pub haengt: bool,
}
#[derive(Clone, Default)]
pub struct Gpu {
    pub name: String,
    pub last: f32,
    pub temp: Option<f32>,
    pub watt: Option<f32>,
    pub takt: Option<u32>,
    pub luefter: Option<u32>,
    pub vram: Option<(u64, u64)>,
    pub nvidia: bool,
    /// Karte wird im Akkubetrieb in Ruhe gelassen
    pub schlaf: bool,
    /// Kennung in den Leistungsindikatoren
    pub schluessel: String,
    pub gemeinsam: Option<u64>,
    /// Last je Einheit: 3D, Video, Kopieren
    pub einheiten: Vec<(String, f32)>,
    /// weitere Messwerte: Gruppe, Name, Einheit, Nachkommastellen, Wert
    pub mehr: Vec<(&'static str, String, &'static str, usize, f32)>,
    pub info: Vec<(String, String)>,
    /// warum die Karte gerade nicht höher taktet
    pub bremst: Vec<&'static str>,
}
#[derive(Clone, Default)]
pub struct Akku {
    pub prozent: f32,
    pub netz: bool,
    /// positiv = lädt, negativ = entlädt, in Watt
    pub watt: Option<f32>,
    pub volt: Option<f32>,
    pub neu_wh: f32,
    pub jetzt_wh: f32,
    pub zyklen: Option<u32>,
}
#[derive(Clone, Default)]
pub struct Ssd {
    pub nr: u32,
    pub name: String,
    pub groesse: u64,
    pub art: String,
    pub temp: Option<f32>,
    /// Restgesundheit in Prozent
    pub gesund: Option<f32>,
    pub geschrieben: Option<u64>,
    pub gelesen: Option<u64>,
    pub stunden: Option<u64>,
    pub starts: Option<u64>,
    pub fehler: Option<u64>,
    pub warnung: bool,
    pub mehr: Vec<(String, String)>,
}
#[derive(Clone, Default, serde::Deserialize)]
pub struct Sensor {
    /// Gerät
    pub g: String,
    /// Geräteart, z. B. Cpu, GpuNvidia, Memory
    pub a: String,
    /// Name
    pub n: String,
    /// Art: Temperature, Fan, Power, Clock, Voltage …
    pub t: String,
    pub w: f32,
}
#[derive(Clone, Default)]
pub struct Netz {
    pub name: String,
    pub rein: f64,
    pub raus: f64,
    pub summe_rein: u64,
    pub summe_raus: u64,
}
#[derive(Clone, Default)]
pub struct Volumen {
    pub pfad: String,
    pub name: String,
    pub ges: u64,
    pub frei: u64,
}
#[derive(Default, Clone)]
pub struct Verlauf {
    pub cpu: VecDeque<f32>,
    pub ram: VecDeque<f32>,
    /// Lesen und Schreiben aller Programme in Byte je Sekunde, Leistung aller Programme in Watt
    pub io: VecDeque<f32>,
    pub prog_watt: VecDeque<f32>,
    pub cpu_temp: VecDeque<f32>,
    /// je Karte: Last und Temperatur
    pub gpus: Vec<(VecDeque<f32>, VecDeque<f32>)>,
    /// alle Laufwerke zusammen, Byte je Sekunde
    pub lesen: VecDeque<f32>,
    pub schreiben: VecDeque<f32>,
    pub rein: VecDeque<f32>,
    pub raus: VecDeque<f32>,
    /// Leistung in Watt: Laden, Verbrauch, Eingang
    pub laden: VecDeque<f32>,
    pub verbrauch: VecDeque<f32>,
    pub eingang: VecDeque<f32>,
}
pub fn dazu(v: &mut VecDeque<f32>, x: f32) {
    if v.len() >= VERLAUF {
        v.pop_front();
    }
    v.push_back(x);
}
#[derive(Clone, Default)]
pub struct Daten {
    pub takt: u64,
    pub cpu_name: String,
    pub cpu: f32,
    pub kerne: Vec<f32>,
    pub mhz: u32,
    /// Grundtakt laut Windows
    pub basis: u32,
    /// Anteil der Zeit, in der gerechnet wird; anders als `cpu` unabhängig vom Takt
    pub cpu_zeit: f32,
    /// so viele Sekunden schon unter dem Grundtakt, obwohl der Prozessor voll beschäftigt ist
    pub langsam: u32,
    /// Wärmezone des Mainboards: sagt nichts über den Prozessor
    pub zone: Option<f32>,
    pub ram_ges: u64,
    pub ram_belegt: u64,
    pub cpu_temp: Option<f32>,
    pub ram_temp: Option<f32>,
    pub cpu_watt: Option<f32>,
    pub gpus: Vec<Gpu>,
    pub akku: Option<Akku>,
    pub bilanz: Bilanz,
    pub strom: crate::strom::Strom,
    pub usb: Vec<(String, String, crate::strom::UsbWatt)>,
    pub ssds: Vec<Ssd>,
    pub prozesse: Vec<Proz>,
    pub sensoren: Vec<Sensor>,
    pub sensor_status: String,
    pub netze: Vec<Netz>,
    pub volumen: Vec<Volumen>,
    pub laufzeit: u64,
    pub ram: crate::mess::RamLage,
    pub platten: Vec<crate::mess::Tempo>,
    pub kern_mhz: Vec<u32>,
    pub kern_schnell: Vec<bool>,
    /// erlaubte Leistung des Prozessors in Prozent
    pub limit: Option<f32>,
    /// Lüfter laut Laptop-Hersteller in U/min
    pub luefter: Vec<f32>,
    pub werte: Arc<Vec<crate::mess::Stat>>,
    pub v: Verlauf,
}
#[derive(Clone)]
pub struct Live {
    pub d: Arc<Mutex<Daten>>,
    pub sensor_neu: Arc<AtomicBool>,
    /// niedrigste und höchste Werte neu beginnen
    pub werte_neu: Arc<AtomicBool>,
    pub helfer: crate::hw::Helfer,
}

impl Live {
    pub fn start(ctx: eframe::egui::Context) -> Self {
        let l = Live { d: Default::default(), sensor_neu: Arc::new(AtomicBool::new(true)), werte_neu: Default::default(), helfer: Default::default() };
        #[cfg(feature = "demo")]
        {
            *sperre(&l.d) = crate::demo::daten();
            let _ = ctx;
            return l;
        }
        #[cfg(not(feature = "demo"))]
        {
            let l2 = l.clone();
            std::thread::spawn(move || l2.messen(ctx));
            l
        }
    }
    #[allow(dead_code)]
    fn messen(&self, ctx: eframe::egui::Context) {
        use sysinfo::*;
        let (Ok(mut sys), Ok(mut netze)) = (System::new(), Networks::new_with_refreshed_list()) else {
            log("Messwerte: Windows gibt keine Prozessliste heraus");
            return;
        };
        let mut gpu = crate::hw::GpuMesser::neu();
        let mut last = crate::hw::PdhGpu::neu();
        let mut zone = crate::hw::Waermezone::neu();
        let helfer = self.helfer.clone();
        let mut cpu = crate::hw::CpuLast::neu();
        let cpu_name = crate::reg::auf(crate::reg::Wurzel::Hklm, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0").map(|k| crate::reg::text(&k, "ProcessorNameString")).unwrap_or_default();
        let basis = crate::reg::auf(crate::reg::Wurzel::Hklm, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0").and_then(|k| k.get_u32("~MHz").ok()).unwrap_or(0);
        let mut zaehler = crate::hw::Energiezaehler::neu();
        let mut lerner = Lerner::neu();
        let mut verteiler = crate::strom::Verteiler::default();
        let mut zusatz = crate::mess::Zusatz::neu();
        let arten = crate::mess::kernarten();
        let mut waechter = crate::strom::UsbWaechter::default();
        let mut ruhe = VecDeque::new();
        let nv = crate::hw::karten().into_iter().find(|k| k.nvidia).map(|k| k.schluessel).unwrap_or_default();
        let mut alt_zeit: HashMap<(u32, u64), u64> = HashMap::new();
        let mut i = 0u64;
        let mut vorher = std::time::Instant::now();
        loop {
            let t0 = std::time::Instant::now();
            if self.sensor_neu.swap(false, Relaxed) {
                helfer.starten();
            }
            sys.refresh_memory();
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu().with_memory().with_disk_usage().with_exe(UpdateKind::OnlyIfNotSet));
            netze.refresh(true);
            let dt = vorher.elapsed().as_secs_f64().max(0.2);
            vorher = std::time::Instant::now();
            let kerne = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(1) as f32;
            let last_kerne = cpu.lesen();
            let (titel, haenger) = crate::hw::fenster();
            let (gp, gl, gn) = last.lesen();
            let mut prozesse: Vec<Proz> = sys.processes().values().map(|p| {
                let pid = p.pid().as_u32();
                let du = p.disk_usage();
                Proz {
                    pid,
                    eltern: p.parent().map(|x| x.as_u32()).unwrap_or(0),
                    start: p.start_time(),
                    name: p.name().to_string_lossy().into(),
                    titel: titel.get(&pid).cloned().unwrap_or_default(),
                    exe: p.exe().filter(|e| !e.as_os_str().is_empty()).map(|e| e.to_path_buf()),
                    cpu: anteil(&alt_zeit, (pid, p.start_time()), p.accumulated_cpu_time(), dt, kerne),
                    ram: p.memory(),
                    lesen: (du.read_bytes as f64 / dt) as u64,
                    schreiben: (du.written_bytes as f64 / dt) as u64,
                    gpu: gp.get(&pid).copied().unwrap_or(0.0),
                    gpu_nv: gn.get(&(pid, nv.clone())).copied().unwrap_or(0.0),
                    watt: None,
                    haengt: haenger.contains(&pid),
                }
            }).collect();
            alt_zeit = sys.processes().values().map(|p| ((p.pid().as_u32(), p.start_time()), p.accumulated_cpu_time())).collect();
            let mut gpus = gpu.lesen(&gl);
            for g in &mut gpus { if let Some(e) = last.1.get(&g.schluessel) { g.einheiten = e.clone(); } }
            let akku = if i % 2 == 0 { Some(crate::hw::akku()) } else { None };
            let ssds = if i % 15 == 0 { Some(crate::hw::ssds()) } else { None };
            let vol = if i % 10 == 0 { Some(volumen()) } else { None };
            let usb = if i % 2 == 0 { Some(crate::hw::usb_geraete()) } else { None };
            let (sens, status) = helfer.stand();
            let energie = zaehler.cpu();
            {
                let mut d = sperre(&self.d);
                d.takt = i + 1;
                d.cpu = last_kerne.0;
                d.kerne = last_kerne.1;
                if d.cpu_name.is_empty() { d.cpu_name = cpu_name.clone(); }
                d.mhz = crate::hw::takt().unwrap_or(0);
                d.basis = basis;
                d.cpu_zeit = cpu.3;
                d.langsam = if zu_langsam(d.cpu_zeit, d.mhz, basis) { d.langsam + 1 } else { 0 };
                d.ram_ges = sys.total_memory();
                d.ram_belegt = sys.used_memory();
                d.laufzeit = System::uptime().unwrap_or(0);
                let temp = |art: &str, bevorzugt: &[&str]| -> Option<f32> {
                    let v: Vec<_> = sens.iter().filter(|s| s.a == art && s.t == "Temperature" && s.w > 1.0 && s.w < 130.0 && !s.n.contains("Distance") && !s.n.contains("Limit") && !s.n.contains("Resolution")).collect();
                    bevorzugt.iter().find_map(|b| v.iter().find(|s| s.n.contains(b))).map(|s| s.w).or_else(|| v.iter().map(|s| s.w).reduce(f32::max))
                };
                let genau = temp("Cpu", &["Package", "Tctl", "Core Max", "Average"]);
                // Die Wärmezone von Windows gehört oft gar nicht zum Prozessor. Lieber „unbekannt“ als eine falsche Zahl.
                d.cpu_temp = genau.or_else(|| sens.iter().find(|s| s.a == "Huawei" && s.t == "Temperature" && s.w > 1.0).map(|s| s.w));
                d.zone = zone.lesen();
                d.ram_temp = temp("Memory", &[]);
                d.cpu_watt = sens.iter().find(|s| s.a == "Cpu" && s.t == "Power" && s.n.contains("Package") && s.w > 0.0).map(|s| s.w).or(energie);
                d.sensoren = sens;
                d.sensor_status = status;
                d.gpus = gpus;
                if let Some(a) = akku {
                    d.akku = a;
                }
                if let Some(s) = ssds {
                    d.ssds = s;
                }
                if let Some(v) = vol {
                    d.volumen = v;
                }
                d.netze = netze.iter().map(|(n, x)| Netz { name: n.to_string_lossy().into(), rein: x.received() as f64 / dt, raus: x.transmitted() as f64 / dt, summe_rein: x.total_received(), summe_raus: x.total_transmitted() })
                    .filter(|n| n.summe_rein + n.summe_raus > 0).collect();
                d.netze.sort_by(|a, b| b.summe_rein.cmp(&a.summe_rein).then(a.name.cmp(&b.name)));
                let ram = d.ram_belegt as f32 / d.ram_ges.max(1) as f32 * 100.0;
                let n = d.gpus.len();
                d.v.gpus.resize_with(n, Default::default);
                for i in 0..n {
                    let (l, t) = (d.gpus[i].last, d.gpus[i].temp);
                    dazu(&mut d.v.gpus[i].0, l);
                    if let Some(t) = t { dazu(&mut d.v.gpus[i].1, t); }
                }
                if let Some(a) = d.akku.clone() {
                    // Eigene Karte ohne Messwert: im Leerlauf schläft sie (0 W), unter Last ist ihr Verbrauch unbekannt. Prozessorgrafik zählt zur CPU.
                    let gw = d.gpus.iter().filter(|g| g.nvidia).try_fold(0.0, |s, g| g.watt.or(if g.last < 1.0 { Some(0.0) } else { None }).map(|w| s + w));
                    let b = lerner.schritt(&a, d.cpu_watt, gw);
                    d.bilanz = b;
                    dazu(&mut d.v.laden, b.laden);
                    dazu(&mut d.v.verbrauch, b.verbrauch.unwrap_or(0.0));
                    dazu(&mut d.v.eingang, b.eingang.unwrap_or(0.0));
                }
                d.kern_schnell = if arten.len() == d.kerne.len() { arten.clone() } else { vec![] };
                d.luefter = d.sensoren.iter().filter(|s| matches!(s.a.as_str(), "Lenovo" | "Huawei") && s.t == "Fan").map(|s| s.w).collect();
                d.sensoren.retain(|s| !matches!(s.a.as_str(), "Lenovo" | "Huawei"));
                let gw = d.gpus.iter().filter(|g| g.nvidia).filter_map(|g| g.watt).reduce(|a, b| a + b);
                d.strom = verteiler.schritt(&mut prozesse, d.cpu_watt, gw, d.bilanz.verbrauch);
                d.prozesse = prozesse;
                // Verbrauch ohne CPU und Grafik; der Akku meldet träge, daher die CPU ebenfalls glätten
                let rest = d.bilanz.genau.then(|| { dazu(&mut ruhe, d.cpu_watt.unwrap_or(0.0) + gw.unwrap_or(0.0)); let n = ruhe.len().min(10); d.bilanz.entladen - ruhe.iter().rev().take(n).sum::<f32>() / n as f32 });
                waechter.schritt(usb.as_deref(), rest);
                d.usb = waechter.erg.clone();
                let (c, ct) = (d.cpu, d.cpu_temp);
                let (r, s) = d.netze.iter().fold((0.0, 0.0), |a, n| (a.0 + n.rein as f32, a.1 + n.raus as f32));
                dazu(&mut d.v.cpu, c);
                dazu(&mut d.v.ram, ram);
                let io = d.prozesse.iter().map(|p| p.lesen + p.schreiben).sum::<u64>() as f32;
                dazu(&mut d.v.io, io);
                let w = d.strom.programme.unwrap_or(0.0);
                dazu(&mut d.v.prog_watt, w);
                dazu(&mut d.v.rein, r);
                dazu(&mut d.v.raus, s);
                if let Some(t) = ct {
                    dazu(&mut d.v.cpu_temp, t);
                }
                let z = &mut *d;
                zusatz.lesen(z);
                let (l, s) = z.platten.iter().fold((0.0, 0.0), |a, p| (a.0 + p.lesen as f32, a.1 + p.schreiben as f32));
                dazu(&mut z.v.lesen, l);
                dazu(&mut z.v.schreiben, s);
                let neu = crate::mess::sammeln(z);
                let w = Arc::make_mut(&mut z.werte);
                if self.werte_neu.swap(false, Relaxed) { w.clear(); }
                crate::mess::eintragen(w, neu);
            }
            ctx.request_repaint();
            i += 1;
            std::thread::sleep(std::time::Duration::from_millis(1000).saturating_sub(t0.elapsed()).max(std::time::Duration::from_millis(150)));
        }
    }
}
/// Voll beschäftigt und trotzdem deutlich unter dem Grundtakt: dann bremst etwas
fn zu_langsam(zeit: f32, mhz: u32, basis: u32) -> bool { zeit > 70.0 && mhz > 0 && basis > 0 && (mhz as f32) < basis as f32 * 0.93 }
/// CPU-Anteil am ganzen Prozessor aus der verbrauchten Rechenzeit (ms) seit der letzten Messung
fn anteil(alt: &HashMap<(u32, u64), u64>, id: (u32, u64), jetzt: u64, dt: f64, kerne: f32) -> f32 {
    alt.get(&id).map(|a| (jetzt.saturating_sub(*a) as f64 / 1000.0 / dt / kerne as f64 * 100.0).clamp(0.0, 100.0) as f32).unwrap_or(0.0)
}
pub fn volumen() -> Vec<Volumen> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::*;
    let m = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| m >> i & 1 == 1).filter_map(|i| {
        let pfad = format!(r"{}:\", (b'A' + i) as char);
        let w = weit(&pfad);
        let p = PCWSTR(w.as_ptr());
        unsafe {
            // nur feste Platten und Wechseldatenträger, keine Netzlaufwerke und DVDs
            if !matches!(GetDriveTypeW(p), 2 | 3) { return None; }
            let (mut frei, mut ges, mut n) = (0, 0, [0u16; 261]);
            GetDiskFreeSpaceExW(p, None, Some(&mut ges), Some(&mut frei)).ok()?;
            let _ = GetVolumeInformationW(p, Some(&mut n), None, None, None, None);
            let name = String::from_utf16_lossy(n.split(|x| *x == 0).next().unwrap_or(&[]));
            (ges > 0).then_some(Volumen { pfad, name, ges, frei })
        }
    }).collect()
}

// ------------------------------------------------------------------ Prozesse beenden
const NIE: &[&str] = &["system", "registry", "secure system", "memory compression", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe", "idle", "system idle process", "msmpeng.exe"];
pub fn kritisch(p: &Proz) -> bool {
    p.pid <= 4 || p.pid == std::process::id() || NIE.contains(&p.name.to_lowercase().as_str())
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Art { App, Hintergrund, Windows }
/// Eine Zeile im Taskmanager: ein Programm mit allen seinen Prozessen
#[derive(Clone)]
pub struct Zeile { pub art: Art, pub haupt: Proz, pub teile: Vec<Proz>, pub cpu: f32, pub ram: u64, pub io: u64, pub gpu: f32, pub watt: Option<f32> }
/// Einteilung wie im Windows-Taskmanager: Apps haben ein sichtbares Fenster, Windows-Prozesse liegen im Windows-Ordner.
pub fn gruppieren(alle: &[Proz], windows: &str) -> Vec<Zeile> {
    let w = format!("{}\\", windows.to_lowercase().trim_end_matches('\\'));
    let nr: HashMap<u32, usize> = alle.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    // Oberster Vorfahr mit demselben Programmnamen (Chrome, Edge, Discord … starten sich selbst mehrfach)
    let kopf = |mut i: usize| {
        for _ in 0..32 {
            let p = &alle[i];
            match nr.get(&p.eltern) { Some(&e) if e != i && alle[e].name.eq_ignore_ascii_case(&p.name) && alle[e].start <= p.start && !p.name.eq_ignore_ascii_case("svchost.exe") => i = e, _ => break }
        }
        i
    };
    let mut g: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..alle.len() { g.entry(kopf(i)).or_default().push(i); }
    g.into_iter().map(|(k, v)| {
        let t: Vec<&Proz> = v.iter().map(|i| &alle[*i]).collect();
        let h = &alle[k];
        let fenster = t.iter().find(|p| !p.titel.is_empty() && p.titel != "Program Manager");
        let win = h.pid <= 4 || kritisch_name(&h.name) || h.exe.as_ref().is_some_and(|e| e.to_string_lossy().to_lowercase().starts_with(&w));
        let art = if fenster.is_some() && !kritisch_name(&h.name) { Art::App } else if win { Art::Windows } else { Art::Hintergrund };
        let mut haupt = h.clone();
        if let Some(f) = fenster { haupt.titel = f.titel.clone(); }
        haupt.haengt = t.iter().any(|p| p.haengt);
        let mut teile: Vec<Proz> = t.iter().map(|p| (*p).clone()).collect();
        teile.sort_by(|a, b| (a.pid != h.pid).cmp(&(b.pid != h.pid)).then(b.ram.cmp(&a.ram)));
        Zeile { art, cpu: t.iter().map(|p| p.cpu).sum(), ram: t.iter().map(|p| p.ram).sum(), io: t.iter().map(|p| p.lesen + p.schreiben).sum(), gpu: t.iter().map(|p| p.gpu).sum::<f32>().min(100.0), watt: t.iter().map(|p| p.watt).try_fold(0.0, |s, w| w.map(|w| s + w)), haupt, teile }
    }).collect()
}
fn kritisch_name(n: &str) -> bool { NIE.contains(&n.to_lowercase().as_str()) }
/// Der Prozess und alles, was er gestartet hat. Startzeiten verhindern Verwechslung bei wiederverwendeten Nummern.
pub fn baum(alle: &[Proz], pid: u32) -> Vec<Proz> {
    let mut kinder: HashMap<u32, Vec<&Proz>> = HashMap::new();
    for p in alle {
        kinder.entry(p.eltern).or_default().push(p);
    }
    let (mut aus, mut da, mut offen) = (vec![], HashSet::new(), vec![]);
    offen.extend(alle.iter().find(|p| p.pid == pid));
    while let Some(p) = offen.pop() {
        if !da.insert(p.pid) {
            continue;
        }
        aus.push(p.clone());
        offen.extend(kinder.get(&p.pid).into_iter().flatten().filter(|k| k.start >= p.start));
    }
    aus
}
pub fn beenden(ps: &[Proz]) -> Erg<usize> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::*;
    let (mut n, mut f) = (0, vec![]);
    for p in ps {
        if kritisch(p) {
            f.push(format!("{} gehört zu Windows", p.name));
            continue;
        }
        unsafe {
            let h = match OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, p.pid) {
                Ok(h) => h,
                Err(_) => {
                    f.push(format!("{}: kein Zugriff oder schon beendet", p.name));
                    continue;
                }
            };
            let (mut a, mut b, mut c, mut d) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
            let gleich = GetProcessTimes(h, &mut a, &mut b, &mut c, &mut d).is_ok() && {
                let s = (((a.dwHighDateTime as u64) << 32 | a.dwLowDateTime as u64) / 10_000_000).saturating_sub(11_644_473_600);
                s.abs_diff(p.start) <= 1
            };
            if gleich && TerminateProcess(h, 1).is_ok() {
                n += 1;
                log(&format!("Beendet: {} ({})", p.name, p.pid));
            } else {
                f.push(format!("{}: nicht beendet", p.name));
            }
            let _ = CloseHandle(h);
        }
    }
    if f.is_empty() { Ok(n) } else { Err(f.join("\n")) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prozessbaum() {
        let p = |pid, eltern, start| Proz { pid, eltern, start, name: format!("p{pid}"), ..Default::default() };
        // 12 trägt eine alte Elternnummer (10 wurde neu vergeben) und gehört nicht dazu
        let v = [p(10, 1, 100), p(11, 10, 101), p(12, 10, 50), p(13, 11, 102), p(14, 99, 200)];
        let mut b: Vec<_> = baum(&v, 10).iter().map(|x| x.pid).collect();
        b.sort();
        assert_eq!(b, [10, 11, 13]);
    }
    #[test]
    fn bremsen_erkennen() {
        assert!(zu_langsam(100.0, 2000, 2712), "Werkstatt-PC: i5-6400 bei 100 °C");
        assert!(!zu_langsam(100.0, 3100, 2712) && !zu_langsam(10.0, 800, 2712) && !zu_langsam(100.0, 0, 2712));
    }
    #[test]
    fn cpu_anteil() {
        let alt = HashMap::from([((7, 1), 1000)]);
        assert_eq!(anteil(&alt, (7, 1), 2000, 1.0, 4.0), 25.0);
        assert_eq!(anteil(&alt, (7, 2), 2000, 1.0, 4.0), 0.0, "neuer Prozess mit alter Nummer");
    }
    #[test]
    fn einteilung() {
        let p = |pid, eltern, name: &str, titel: &str, exe: &str| Proz { pid, eltern, start: pid as u64, name: name.into(), titel: titel.into(), exe: Some(exe.into()), cpu: 1.0, ram: 10, ..Default::default() };
        let v = [p(10, 5, "chrome.exe", "Seite", r"C:\P\chrome.exe"), p(11, 10, "chrome.exe", "", r"C:\P\chrome.exe"), p(12, 11, "chrome.exe", "", r"C:\P\chrome.exe"), p(20, 5, "OneDrive.exe", "", r"C:\P\OneDrive.exe"),
            p(30, 5, "sihost.exe", "", r"C:\Windows\System32\sihost.exe"), p(40, 5, "svchost.exe", "", r"C:\Windows\System32\svchost.exe"), p(41, 40, "svchost.exe", "", r"C:\Windows\System32\svchost.exe"), p(5, 1, "explorer.exe", "Program Manager", r"C:\Windows\explorer.exe")];
        let z = gruppieren(&v, r"C:\Windows");
        let f = |pid| z.iter().find(|x| x.haupt.pid == pid).unwrap();
        assert_eq!((f(10).art, f(10).teile.len(), f(10).ram), (Art::App, 3, 30));
        assert_eq!((f(20).art, f(30).art, f(5).art), (Art::Hintergrund, Art::Windows, Art::Windows));
        assert_eq!(z.iter().filter(|x| x.haupt.name == "svchost.exe").count(), 2, "Dienste bleiben einzeln");
        assert_eq!(z.iter().map(|x| x.teile.len()).sum::<usize>(), v.len());
    }
    #[test]
    fn beenden_echt() {
        let mut k = still(sys32("ping.exe")).args(["-n", "60", "127.0.0.1"]).spawn().or_else(|_| still(sys32("cmd.exe")).args(["/c", "pause"]).spawn()).unwrap();
        let pid = k.id();
        let mut s = sysinfo::System::new().unwrap();
        s.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        if let Some(x) = s.process(sysinfo::Pid::from_u32(pid)) {
            let falsch = Proz { pid, start: x.start_time() + 500, name: "x".into(), ..Default::default() };
            assert!(beenden(&[falsch]).is_err(), "falsche Startzeit darf nicht beenden");
            let _ = beenden(&[Proz { pid, start: x.start_time(), name: "x".into(), ..Default::default() }]);
        }
        let _ = k.kill();
        assert!(beenden(&[Proz { pid: 4, name: "System".into(), ..Default::default() }]).is_err());
    }
}
