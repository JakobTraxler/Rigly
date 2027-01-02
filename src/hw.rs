//! Hardware auslesen: Grafikkarte (NVML), Auslastung (PDH), SSD-Gesundheit (NVMe/SMART), Akku, Sensor-Helfer.
use crate::live::{Akku, Gpu, Sensor, Ssd};
use crate::util::*;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::io::BufRead;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::IO::DeviceIoControl;

/// Im Akkubetrieb wird die NVIDIA-Karte nur geweckt, wenn jemand die Werte ansieht.
pub static GPU_ANSEHEN: AtomicBool = AtomicBool::new(false);

// ------------------------------------------------------------------ Leistungsindikatoren
pub struct Pdh {
    q: PDH_HQUERY,
    c: PDH_HCOUNTER,
    ok: bool,
}
impl Pdh {
    pub fn neu(pfad: &str) -> Self {
        let mut s = Self { q: Default::default(), c: Default::default(), ok: false };
        let w = weit(pfad);
        unsafe {
            s.ok = PdhOpenQueryW(PCWSTR::null(), 0, &mut s.q) == 0 && PdhAddEnglishCounterW(s.q, PCWSTR(w.as_ptr()), 0, &mut s.c) == 0;
            if s.ok {
                PdhCollectQueryData(s.q);
            }
        }
        s
    }
    pub fn lesen(&mut self) -> Vec<(String, f64)> {
        if !self.ok {
            return vec![];
        }
        unsafe {
            if PdhCollectQueryData(self.q) != 0 {
                return vec![];
            }
            let (mut n, mut z) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(self.c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), &mut n, &mut z, None);
            if n == 0 || n > 16_000_000 {
                return vec![];
            }
            // u64-Puffer, damit die Ausrichtung stimmt
            let mut b = vec![0u64; n as usize / 8 + 1];
            if PdhGetFormattedCounterArrayW(self.c, PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000), &mut n, &mut z, Some(b.as_mut_ptr() as _)) != 0 {
                return vec![];
            }
            let it = std::slice::from_raw_parts(b.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W, z as usize);
            it.iter().filter(|x| x.FmtValue.CStatus <= 1).map(|x| (x.szName.to_string().unwrap_or_default(), x.FmtValue.Anonymous.doubleValue)).collect()
        }
    }
}
/// Grafik-Auslastung je Prozess und je Karte (über alle Hersteller)
pub struct PdhGpu(Pdh, pub HashMap<String, Vec<(String, f32)>>);
impl PdhGpu {
    pub fn neu() -> Self {
        Self(Pdh::neu(r"\GPU Engine(*)\Utilization Percentage"), Default::default())
    }
    pub fn lesen(&mut self) -> GpuTeile {
        let v = self.0.lesen();
        self.1 = gpu_einheiten(&v);
        gpu_aufteilen(&v)
    }
}
/// Last je Karte und Einheit (3D, Video …)
fn gpu_einheiten(v: &[(String, f64)]) -> HashMap<String, Vec<(String, f32)>> {
    let mut m: HashMap<(String, String, String), f64> = Default::default();
    for (n, w) in v {
        let Some((_, r)) = n.split_once("_luid_") else { continue };
        let Some((l, e)) = r.split_once("_phys_") else { continue };
        let Some((e, art)) = e.split_once("_engtype_") else { continue };
        *m.entry((l.to_lowercase(), art.to_string(), e.to_string())).or_default() += w;
    }
    let mut g: HashMap<String, HashMap<&'static str, f32>> = Default::default();
    for ((l, art, _), w) in &m {
        let a = art.to_lowercase();
        let n = if a == "3d" { "3D" } else if a.starts_with("videodecode") { "Video abspielen" } else if a.starts_with("videoencode") { "Video aufnehmen" } else if a.starts_with("videoprocessing") { "Video bearbeiten" } else if a.starts_with("copy") { "Kopieren" } else if a.starts_with("compute") { "Rechnen" } else { continue };
        let e = g.entry(l.clone()).or_default().entry(n).or_default();
        *e = e.max(w.min(100.0) as f32);
    }
    g.into_iter().map(|(l, x)| { let mut x: Vec<_> = x.into_iter().map(|(n, w)| (n.to_string(), w)).collect(); x.sort_by(|a, b| a.0.cmp(&b.0)); (l, x) }).collect()
}
/// Last je Prozess, je Karte und je Prozess auf einer bestimmten Karte
pub type GpuTeile = (HashMap<u32, f32>, HashMap<String, f32>, HashMap<(u32, String), f32>);
fn gpu_aufteilen(v: &[(String, f64)]) -> GpuTeile {
    // Instanz: pid_1234_luid_0x0_0xABC_phys_0_eng_3_engtype_3D. Es zählt die am stärksten belastete Einheit.
    let (mut p, mut k): (HashMap<(u32, String, String), f64>, HashMap<(String, String), f64>) = Default::default();
    for (n, w) in v {
        let Some(r) = n.strip_prefix("pid_") else { continue };
        let Some((pid, rest)) = r.split_once("_luid_") else { continue };
        let Some((luid, eng)) = rest.split_once("_phys_") else { continue };
        *p.entry((pid.parse().unwrap_or(0), luid.to_lowercase(), eng.to_string())).or_default() += w;
        *k.entry((luid.to_lowercase(), eng.to_string())).or_default() += w;
    }
    let (mut a, mut b, mut c): GpuTeile = Default::default();
    for ((pid, l, _), w) in p {
        let e = c.entry((pid, l)).or_default();
        *e = e.max(w.min(100.0) as f32);
        let e = a.entry(pid).or_default();
        *e = e.max(w.min(100.0) as f32);
    }
    for ((l, _), w) in k {
        let e = b.entry(l).or_default();
        *e = e.max(w.min(100.0) as f32);
    }
    (a, b, c)
}
/// CPU-Last wie im Windows-Taskmanager (berücksichtigt den Takt); ältere Windows-Versionen kennen nur „Processor Time“.
pub struct CpuLast(Pdh, Pdh, (u64, u64), /// zuletzt gemessener Anteil der Rechenzeit
    pub f32);
impl CpuLast {
    pub fn neu() -> Self {
        Self(Pdh::neu(r"\Processor Information(*)\% Processor Utility"), Pdh::neu(r"\Processor Information(*)\% Processor Time"), (0, 0), 0.0)
    }
    pub fn lesen(&mut self) -> (f32, Vec<f32>) {
        let (a, b) = (self.0.lesen(), self.1.lesen());
        self.3 = cpu_aufteilen(&b).0;
        if a.is_empty() && b.is_empty() {
            // beschädigte Leistungsindikatoren kommen auf echten PCs vor: Last dann direkt aus den Systemzeiten
            let (mut l, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
            if unsafe { windows::Win32::System::Threading::GetSystemTimes(Some(&mut l), Some(&mut k), Some(&mut u)) }.is_err() { return (0.0, vec![]); }
            let z = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
            let (leer, alles) = (z(l), z(k) + z(u));
            let (dl, da) = (leer.saturating_sub(self.2 .0), alles.saturating_sub(self.2 .1));
            self.2 = (leer, alles);
            return (if da == 0 { 0.0 } else { (100.0 - dl as f32 / da as f32 * 100.0).clamp(0.0, 100.0) }, vec![]);
        }
        cpu_aufteilen(if a.is_empty() { &b } else { &a })
    }
}
fn cpu_aufteilen(v: &[(String, f64)]) -> (f32, Vec<f32>) {
    let mut k: Vec<((u32, u32), f32)> = v.iter().filter_map(|(n, w)| { let (g, c) = n.split_once(',')?; Some(((g.parse().ok()?, c.parse().ok()?), w.clamp(0.0, 100.0) as f32)) }).collect();
    k.sort_by_key(|x| x.0);
    let ges = v.iter().find(|x| x.0 == "_Total").map(|x| x.1.clamp(0.0, 100.0) as f32).unwrap_or(0.0);
    (ges, k.into_iter().map(|x| x.1).collect())
}
pub struct Waermezone(Pdh);
impl Waermezone {
    pub fn neu() -> Self {
        Self(Pdh::neu(r"\Thermal Zone Information(*)\Temperature"))
    }
    /// Wärmezone des Mainboards in °C, grober Ersatz ohne Sensortreiber
    pub fn lesen(&mut self) -> Option<f32> {
        self.0.lesen().iter().map(|x| (x.1 - 273.15) as f32).filter(|t| (15.0..115.0).contains(t)).reduce(f32::max)
    }
}
pub fn takt() -> Option<u32> {
    thread_local!(static T: std::cell::RefCell<(Pdh, Pdh)> = std::cell::RefCell::new((
        Pdh::neu(r"\Processor Information(_Total)\% Processor Performance"), Pdh::neu(r"\Processor Information(_Total)\Processor Frequency"))));
    T.with(|t| {
        let t = &mut *t.borrow_mut();
        let (a, b) = (t.0.lesen().first()?.1, t.1.lesen().first()?.1);
        let m = a / 100.0 * b;
        (m > 100.0 && m < 9000.0).then_some(m as u32)
    })
}

// ------------------------------------------------------------------ NVIDIA
type Dev = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct Paar(u32, u32);
#[repr(C)]
#[derive(Default)]
struct Speicher(u64, u64, u64);
struct Nvml {
    karten: Vec<(Dev, String)>,
    temp: unsafe extern "C" fn(Dev, u32, *mut u32) -> u32,
    last: unsafe extern "C" fn(Dev, *mut Paar) -> u32,
    watt: unsafe extern "C" fn(Dev, *mut u32) -> u32,
    takt: unsafe extern "C" fn(Dev, u32, *mut u32) -> u32,
    fan: unsafe extern "C" fn(Dev, *mut u32) -> u32,
    mem: unsafe extern "C" fn(Dev, *mut Speicher) -> u32,
    ende: unsafe extern "C" fn() -> u32,
    modul: HMODULE,
}
impl Drop for Nvml { fn drop(&mut self) { unsafe { (self.ende)(); } } }
impl Nvml {
    fn laden() -> Option<Self> {
        use windows::Win32::System::LibraryLoader::*;
        unsafe {
            let p = weit(sys32("nvml.dll").as_os_str());
            let m = LoadLibraryW(PCWSTR(p.as_ptr())).ok()?;
            macro_rules! f { ($n:literal) => { std::mem::transmute(GetProcAddress(m, PCSTR(concat!($n, "\0").as_ptr()))?) } }
            let init: unsafe extern "C" fn() -> u32 = f!("nvmlInit_v2");
            let zahl: unsafe extern "C" fn(*mut u32) -> u32 = f!("nvmlDeviceGetCount_v2");
            let griff: unsafe extern "C" fn(u32, *mut Dev) -> u32 = f!("nvmlDeviceGetHandleByIndex_v2");
            let name: unsafe extern "C" fn(Dev, *mut u8, u32) -> u32 = f!("nvmlDeviceGetName");
            if init() != 0 {
                return None;
            }
            let mut n = 0;
            zahl(&mut n);
            let mut karten = vec![];
            for i in 0..n {
                let (mut d, mut b) = (std::ptr::null_mut(), [0u8; 128]);
                if griff(i, &mut d) == 0 && name(d, b.as_mut_ptr(), 128) == 0 {
                    karten.push((d, String::from_utf8_lossy(b.split(|x| *x == 0).next().unwrap()).into()));
                }
            }
            Some(Self { karten, temp: f!("nvmlDeviceGetTemperature"), last: f!("nvmlDeviceGetUtilizationRates"), watt: f!("nvmlDeviceGetPowerUsage"),
                takt: f!("nvmlDeviceGetClockInfo"), fan: f!("nvmlDeviceGetFanSpeed"), mem: f!("nvmlDeviceGetMemoryInfo"), ende: f!("nvmlShutdown"), modul: m })
        }
    }
}
pub fn netzbetrieb() -> bool {
    use windows::Win32::System::Power::*;
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).is_err() || s.ACLineStatus != 0 }
}
/// Eine Grafikkarte, wie Windows sie kennt
#[derive(Clone, Debug)]
pub struct Karte { pub name: String, pub nvidia: bool, pub intel: bool, pub luid: (u32, i32), pub schluessel: String }
pub fn karten() -> Vec<Karte> {
    use windows::Win32::Graphics::Dxgi::*;
    let mut v: Vec<Karte> = vec![];
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return v };
        for i in 0..16 {
            let Ok(a) = f.EnumAdapters1(i) else { break };
            let Ok(d) = a.GetDesc1() else { continue };
            // reine Software-Grafik überspringen
            if d.Flags & 2 != 0 || d.VendorId == 0x1414 { continue; }
            let luid = (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart);
            if v.iter().any(|k| k.luid == luid) { continue; }
            let name = String::from_utf16_lossy(d.Description.split(|x| *x == 0).next().unwrap_or(&[]));
            v.push(Karte { name: name.replace("(R)", "").replace("(TM)", "").trim().into(), nvidia: d.VendorId == 0x10DE, intel: d.VendorId == 0x8086, luid, schluessel: luid_text(luid) });
        }
    }
    v
}
/// So schreibt Windows die Karte in den Leistungsindikatoren: 0x00000000_0x0000ABCD
fn luid_text(l: (u32, i32)) -> String { format!("0x{:08x}_0x{:08x}", l.1, l.0) }
/// Temperatur aus der Windows-Grafikschicht (gleiche Quelle wie der Taskmanager), ohne die NVIDIA-Schnittstelle zu öffnen
fn temp_windows(luid: (u32, i32)) -> Option<f32> {
    #[repr(C)]
    struct Auf { lo: u32, hi: i32, h: u32 }
    #[repr(C)]
    struct Frage { h: u32, art: i32, p: *mut c_void, n: u32 }
    #[repr(C)]
    struct Zu { h: u32 }
    #[repr(C)]
    #[derive(Default)]
    struct Leistung { karte: u32, takt: u64, takt_max: u64, takt_oc: u64, bandbreite: u64, pcie: u64, luefter: u32, watt: u32, temp: u32, zustand: u8 }
    #[link(name = "gdi32")]
    extern "system" {
        fn D3DKMTOpenAdapterFromLuid(a: *mut Auf) -> i32;
        fn D3DKMTQueryAdapterInfo(a: *const Frage) -> i32;
        fn D3DKMTCloseAdapter(a: *const Zu) -> i32;
    }
    unsafe {
        let mut a = Auf { lo: luid.0, hi: luid.1, h: 0 };
        if D3DKMTOpenAdapterFromLuid(&mut a) != 0 { return None; }
        let mut l = Leistung::default();
        let r = D3DKMTQueryAdapterInfo(&Frage { h: a.h, art: 62, p: &mut l as *mut _ as _, n: std::mem::size_of::<Leistung>() as u32 });
        D3DKMTCloseAdapter(&Zu { h: a.h });
        let t = l.temp as f32 / 10.0;
        (r == 0 && t > 5.0 && t < 130.0).then_some(t)
    }
}
/// CPU-Verbrauch aus den Energiezählern von Windows 11 (ohne Zusatztreiber, falls der Laptop sie anbietet)
pub struct Energiezaehler(Pdh);
impl Energiezaehler {
    pub fn neu() -> Self { Self(Pdh::neu(r"\Energy Meter(*)\Power")) }
    pub fn cpu(&mut self) -> Option<f32> { cpu_energie(&self.0.lesen()) }
}
fn cpu_energie(v: &[(String, f64)]) -> Option<f32> {
    // Milliwatt; PKG ist der ganze Prozessor, PP0/PP1 sind Teile davon
    let s: f64 = v.iter().filter(|x| x.0.to_uppercase().ends_with("PKG")).map(|x| x.1 / 1000.0).sum();
    (s > 0.2 && s < 500.0).then_some(s as f32)
}
pub struct GpuMesser {
    nv: Option<Nvml>,
    versucht: bool,
    karten: Vec<Karte>,
    n: u32,
    merk: Vec<Gpu>,
    seit: u32,
}
impl GpuMesser {
    pub fn neu() -> Self {
        Self { nv: None, versucht: false, karten: vec![], n: 0, merk: vec![], seit: 0 }
    }
    pub fn lesen(&mut self, luids: &HashMap<String, f32>) -> Vec<Gpu> {
        if self.karten.is_empty() && self.n % 30 == 0 { self.karten = karten(); }
        self.n += 1;
        // Im Akkubetrieb darf Rigly die Karte nicht selbst wach halten: schläft sie, wird sie in Ruhe gelassen;
        // ist sie ohnehin wach, liest Rigly nur alle 25 Sekunden, dazwischen kann sie einschlafen.
        let netz = netzbetrieb();
        let lage = if netz { Some(true) } else { nvidia_wach() };
        if !netz {
            self.seit += 1;
            let lesen = lage != Some(false) && (self.merk.is_empty() || self.seit >= 25) && (lage == Some(true) || GPU_ANSEHEN.load(Relaxed));
            if !lesen {
                self.nv = None;
                self.versucht = false;
                return self.karten.iter().map(|k| {
                    let mut g: Gpu = self.merk.iter().find(|m| m.name == k.name).cloned().unwrap_or(Gpu { name: k.name.clone(), nvidia: k.nvidia, ..Default::default() });
                    g.last = luids.get(&k.schluessel).copied().unwrap_or(0.0);
                    if k.nvidia { if lage == Some(false) { g = Gpu { name: k.name.clone(), nvidia: true, schlaf: true, last: g.last, ..Default::default() }; } g.schlaf = lage != Some(true); }
                    else { g.temp = temp_windows(k.luid); }
                    g.schluessel = k.schluessel.clone();
                    g
                }).collect();
            }
            self.seit = 0;
        }
        let wach = true;
        if wach && !self.versucht {
            self.versucht = true;
            self.nv = Nvml::laden();
        }
        let mut nr = 0;
        let mut v: Vec<Gpu> = self.karten.iter().map(|k| {
            let mut g = Gpu { name: k.name.clone(), nvidia: k.nvidia, last: luids.get(&k.schluessel).copied().unwrap_or(0.0), temp: temp_windows(k.luid), schluessel: k.schluessel.clone(), ..Default::default() };
            if k.nvidia {
                g.schlaf = !wach;
                if let Some(n) = self.nv.as_ref().filter(|_| wach) { n.ergaenzen(nr, &mut g); }
                nr += 1;
            }
            g
        }).collect();
        if v.is_empty() {
            let mut g = Gpu { name: "Grafik".into(), last: luids.values().copied().fold(0.0, f32::max), ..Default::default() };
            if let Some(n) = self.nv.as_ref().filter(|n| wach && !n.karten.is_empty()) { g.name = n.karten[0].1.clone(); g.nvidia = true; n.ergaenzen(0, &mut g); }
            v.push(g);
        }
        if netz { self.merk.clear(); self.seit = 25; } else { self.merk = v.clone(); self.nv = None; self.versucht = false; }
        v
    }
}
impl Nvml {
    /// Funktion der NVIDIA-Schnittstelle, die es je nach Treiber gibt oder nicht
    unsafe fn fn_<T: Copy>(&self, n: &str) -> Option<T> {
        let n = format!("{n}\0");
        unsafe { windows::Win32::System::LibraryLoader::GetProcAddress(self.modul, PCSTR(n.as_ptr())).map(|f| std::mem::transmute_copy(&f)) }
    }
    unsafe fn weitere(&self, d: Dev, g: &mut Gpu) {
        type U = unsafe extern "C" fn(Dev, *mut u32) -> u32;
        type A = unsafe extern "C" fn(Dev, u32, *mut u32) -> u32;
        type T = unsafe extern "C" fn(Dev, *mut u8, u32) -> u32;
        unsafe {
            let u = |n: &str| { let f: U = self.fn_(n)?; let mut x = 0; (f(d, &mut x) == 0).then_some(x) };
            let a = |n: &str, k: u32| { let f: A = self.fn_(n)?; let mut x = 0; (f(d, k, &mut x) == 0).then_some(x) };
            let mut m = |g_: &'static str, n: &str, e, nk, x: Option<f32>| if let Some(x) = x { g.mehr.push((g_, n.into(), e, nk, x)); };
            m("Takt", "Grafikspeicher", "MHz", 0, a("nvmlDeviceGetClockInfo", 2).map(|x| x as f32));
            m("Takt", "Video", "MHz", 0, a("nvmlDeviceGetClockInfo", 3).map(|x| x as f32));
            let grenze = u("nvmlDeviceGetEnforcedPowerLimit").map(|x| x as f32 / 1000.0).filter(|x| *x > 1.0);
            m("Temperatur und Verbrauch", "Wattgrenze", "W", 0, grenze);
            if let Some(f) = self.fn_::<unsafe extern "C" fn(Dev, *mut Paar) -> u32>("nvmlDeviceGetUtilizationRates") { let mut p = Paar::default(); if f(d, &mut p) == 0 { m("Auslastung", "Speicherzugriffe", "%", 0, Some(p.1 as f32)); } }
            m("Anbindung", "PCIe-Version", "", 0, u("nvmlDeviceGetCurrPcieLinkGeneration").map(|x| x as f32));
            m("Anbindung", "PCIe-Leitungen", "", 0, u("nvmlDeviceGetCurrPcieLinkWidth").map(|x| x as f32));
            m("Takt", "Leistungsstufe (0 ist die höchste)", "", 0, u("nvmlDeviceGetPerformanceState").filter(|x| *x < 16).map(|x| x as f32));
            let t = |n: &str| { let f: T = self.fn_(n)?; let mut b = [0u8; 96]; (f(d, b.as_mut_ptr(), 96) == 0).then(|| String::from_utf8_lossy(b.split(|x| *x == 0).next().unwrap()).to_string()) };
            let mut i: Vec<(String, String)> = vec![];
            if let Some(f) = self.fn_::<unsafe extern "C" fn(*mut u8, u32) -> u32>("nvmlSystemGetDriverVersion") { let mut b = [0u8; 96]; if f(b.as_mut_ptr(), 96) == 0 { i.push(("NVIDIA-Treiber".into(), String::from_utf8_lossy(b.split(|x| *x == 0).next().unwrap()).into())); } }
            if let Some(x) = a("nvmlDeviceGetMaxClockInfo", 0) { i.push(("Höchster Takt".into(), format!("{x} MHz"))); }
            if let (Some(v), Some(b)) = (u("nvmlDeviceGetMaxPcieLinkGeneration"), u("nvmlDeviceGetMaxPcieLinkWidth")) { i.push(("Anbindung höchstens".into(), format!("PCIe {v}.0 x{b}"))); }
            if let Some(x) = grenze { i.push(("Wattgrenze".into(), format!("{x:.0} W"))); }
            if let Some(x) = a("nvmlDeviceGetTemperatureThreshold", 1) { i.push(("Bremst ab".into(), format!("{x} °C"))); }
            if let Some(x) = t("nvmlDeviceGetVbiosVersion") { i.push(("Grafik-BIOS".into(), x)); }
            g.info = i;
            if let Some(f) = self.fn_::<unsafe extern "C" fn(Dev, *mut u64) -> u32>("nvmlDeviceGetCurrentClocksThrottleReasons") {
                let mut r = 0u64;
                if f(d, &mut r) == 0 { g.bremst = bremsgruende(r); }
            }
        }
    }
    fn ergaenzen(&self, i: usize, g: &mut Gpu) {
        let Some((d, _)) = self.karten.get(i) else { return };
        unsafe {
            let u = |f: unsafe extern "C" fn(Dev, *mut u32) -> u32| { let mut x = 0; (f(*d, &mut x) == 0).then_some(x) };
            let (mut t, mut k, mut l, mut m) = (0, 0, Paar::default(), Speicher::default());
            if (self.temp)(*d, 0, &mut t) == 0 { g.temp = Some(t as f32); }
            if (self.takt)(*d, 0, &mut k) == 0 { g.takt = Some(k); }
            if (self.last)(*d, &mut l) == 0 { g.last = g.last.max(l.0 as f32); }
            g.watt = u(self.watt).map(|w| w as f32 / 1000.0);
            g.luefter = u(self.fan);
            if (self.mem)(*d, &mut m) == 0 { g.vram = Some((m.2, m.0)); }
            self.weitere(*d, g);
        }
    }
}

/// Bitfeld der NVIDIA-Schnittstelle in Worte fassen. Leerlauf ist kein Bremsen.
fn bremsgruende(r: u64) -> Vec<&'static str> {
    [(0x4, "an der Wattgrenze"), (0x20 | 0x40, "wegen Hitze"), (0x80, "Netzteil oder Laptop begrenzt"), (0x8, "vom Laptop begrenzt")].iter().filter(|x| r & x.0 != 0).map(|x| x.1).collect()
}

// ------------------------------------------------------------------ Fenster und Hänger
pub fn fenster() -> (HashMap<u32, String>, HashSet<u32>) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    struct S(HashMap<u32, String>, HashSet<u32>);
    unsafe extern "system" fn f(h: HWND, l: LPARAM) -> windows::core::BOOL {
        let s = &mut *(l.0 as *mut S);
        if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).map(|o| o.is_invalid()).unwrap_or(true) {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            // Titel aus dem Fensterkopf, ohne ein hängendes Programm zu befragen
            let mut b = [0u16; 256];
            let n = InternalGetWindowText(h, &mut b);
            if n > 0 {
                s.0.entry(pid).or_insert_with(|| String::from_utf16_lossy(&b[..n as usize]));
                if IsHungAppWindow(h).as_bool() {
                    s.1.insert(pid);
                }
            }
        }
        true.into()
    }
    let mut s = S(Default::default(), Default::default());
    unsafe {
        let _ = EnumWindows(Some(f), LPARAM(&mut s as *mut S as isize));
    }
    (s.0, s.1)
}

// ------------------------------------------------------------------ Geräte
pub struct Griff(pub HANDLE);
impl Drop for Griff {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
pub fn geraet(p: &str, zugriff: u32) -> Option<Griff> {
    let w = weit(p);
    unsafe { CreateFileW(PCWSTR(w.as_ptr()), zugriff, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok().map(Griff) }
}
pub fn ioctl(h: &Griff, code: u32, ein: &[u8], aus: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    unsafe {
        DeviceIoControl(h.0, code, (!ein.is_empty()).then_some(ein.as_ptr() as _), ein.len() as u32, (!aus.is_empty()).then_some(aus.as_mut_ptr() as _), aus.len() as u32, Some(&mut n), None).ok()?;
    }
    Some(n as usize)
}
fn u32le(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}
fn u128le(b: &[u8], o: usize) -> u64 {
    u128::from_le_bytes(b[o..o + 16].try_into().unwrap()).min(u64::MAX as u128) as u64
}
pub fn nvme_auswerten(d: &[u8], s: &mut Ssd) {
    let k = u16::from_le_bytes([d[1], d[2]]) as f32 - 273.15;
    s.temp = (k > -20.0 && k < 130.0).then_some(k);
    s.gesund = Some(100.0 - (d[5] as f32).min(100.0));
    s.gelesen = Some(u128le(d, 32).saturating_mul(512_000));
    s.geschrieben = Some(u128le(d, 48).saturating_mul(512_000));
    s.starts = Some(u128le(d, 112));
    s.stunden = Some(u128le(d, 128));
    s.fehler = Some(u128le(d, 160));
    s.warnung = d[0] != 0;
    let mut m = |n: &str, w: String| s.mehr.push((n.into(), w));
    m("Reservespeicher", format!("{} % übrig (Grenze {} %)", d[3], d[4]));
    m("Hart ausgeschaltet", format!("{}-mal", u128le(d, 144)));
    let (warn, krit) = (u32le(d, 192), u32le(d, 196));
    if warn + krit > 0 { m("Zu heiß gewesen", format!("{} Min.", warn + krit)); }
    for i in 0..8 { let k = u16::from_le_bytes([d[200 + i * 2], d[201 + i * 2]]) as f32 - 273.15; if k > 0.0 && k < 130.0 { m(&format!("Messstelle {}", i + 1), format!("{k:.0} °C")); } }
}
pub fn smart_auswerten(d: &[u8], s: &mut Ssd) {
    for a in d[2..362].chunks_exact(12) {
        let (id, wert) = (a[0], a[3]);
        let roh = u64::from_le_bytes([a[5], a[6], a[7], a[8], a[9], a[10], 0, 0]);
        match id {
            194 => s.temp = Some(a[5] as f32),
            190 if s.temp.is_none() => s.temp = Some(a[5] as f32),
            9 => s.stunden = Some(roh & 0xFFFF_FFFF),
            12 => s.starts = Some(roh),
            // Restlebensdauer, je nach Hersteller unter verschiedenen Nummern
            231 | 233 | 202 | 177 | 173 if s.gesund.is_none() && wert > 0 && wert <= 100 => s.gesund = Some(wert as f32),
            // Einheit ist nicht genormt; nur übernehmen, wenn 512-Byte-Blöcke plausibel sind
            241 if roh > 20_000_000 => s.geschrieben = Some(roh.saturating_mul(512)),
            242 if roh > 20_000_000 => s.gelesen = Some(roh.saturating_mul(512)),
            5 | 187 | 197 if roh & 0xFFFF_FFFF > 0 => {
                s.fehler = Some(s.fehler.unwrap_or(0) + (roh & 0xFFFF_FFFF));
                s.warnung = id != 187 || s.warnung;
            }
            _ => {}
        }
    }
    s.fehler.get_or_insert(0);
}
pub fn ssds() -> Vec<Ssd> {
    let mut v = vec![];
    for i in 0..16 {
        let p = format!(r"\\.\PhysicalDrive{i}");
        let Some(h) = geraet(&p, GENERIC_READ.0 | GENERIC_WRITE.0).or_else(|| geraet(&p, 0)) else { continue };
        let mut s = Ssd { nr: i, name: format!("Laufwerk {i}"), ..Default::default() };
        let mut b = vec![0u8; 1024];
        let mut bus = 0;
        if ioctl(&h, 0x2D1400, &[0u8; 12], &mut b).is_some() {
            let t = |o: usize| { let o = u32le(&b, o) as usize; if o == 0 || o >= b.len() { String::new() } else { String::from_utf8_lossy(b[o..].split(|x| *x == 0).next().unwrap()).trim().to_string() } };
            let n = format!("{} {}", t(12), t(16)).trim().to_string();
            if !n.is_empty() {
                s.name = n;
            }
            bus = u32le(&b, 28);
            let f = t(20);
            if !f.is_empty() { s.mehr.push(("Firmware".into(), f)); }
        }
        s.art = match bus { 17 => "NVMe", 11 => "SATA", 7 => "USB", 12 => "SD-Karte", 14 | 15 => "Virtuell", 8 => "RAID", _ => "" }.into();
        let mut l = [0u8; 8];
        if ioctl(&h, 0x7405C, &[], &mut l).is_some() {
            s.groesse = u64::from_le_bytes(l);
        }
        if s.groesse == 0 {
            continue;
        }
        if bus == 17 || bus == 8 {
            let mut e = vec![0u8; 8 + 40 + 512];
            for (o, w) in [(0usize, 50u32), (8, 3), (12, 2), (16, 2), (24, 40), (28, 512)] {
                e[o..o + 4].copy_from_slice(&w.to_le_bytes());
            }
            let mut a = e.clone();
            if ioctl(&h, 0x2D1400, &e, &mut a).is_some() {
                let o = 8 + u32le(&a, 24) as usize;
                if a.len() >= o + 512 && a[o..o + 512].iter().any(|x| *x != 0) {
                    nvme_auswerten(&a[o..o + 512], &mut s);
                }
            }
        } else if bus == 11 || bus == 3 {
            let mut e = [0u8; 33];
            e[0..4].copy_from_slice(&512u32.to_le_bytes());
            e[4..12].copy_from_slice(&[0xD0, 1, 1, 0x4F, 0xC2, 0xA0, 0xB0, 0]);
            e[12] = i as u8;
            let mut a = [0u8; 16 + 512];
            if ioctl(&h, 0x7C088, &e, &mut a).is_some() {
                smart_auswerten(&a[16..], &mut s);
            }
        }
        v.push(s);
    }
    v
}
/// Ist die NVIDIA-Karte gerade eingeschaltet? Fragt nur den Gerätemanager und weckt sie nicht. None = unbekannt oder keine da.
pub fn nvidia_wach() -> Option<bool> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    let klasse = windows::core::GUID::from_u128(0x4d36e968_e325_11ce_bfc1_08002be10318);
    unsafe {
        let set = SetupDiGetClassDevsW(Some(&klasse), PCWSTR::null(), None, DIGCF_PRESENT).ok()?;
        let mut r = None;
        for i in 0..16 {
            let mut d = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut d).is_err() { break; }
            let mut n = [0u16; 400];
            if SetupDiGetDeviceInstanceIdW(set, &d, Some(&mut n), None).is_err() || !String::from_utf16_lossy(&n).to_uppercase().contains("VEN_10DE") { continue; }
            // CM_POWER_DATA: Größe, zuletzt gemeldeter Zustand (1 = D0 eingeschaltet, 4 = D3 schläft)
            let mut b = [0u8; 64];
            if SetupDiGetDeviceRegistryPropertyW(set, &d, SPDRP_DEVICE_POWER_DATA, None, Some(&mut b), None).is_ok() { match u32le(&b, 4) { 1 => r = Some(true), 2..=4 => { r.get_or_insert(false); } _ => {} } }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        r
    }
}
/// Angesteckte USB-Geräte (Kennung, Name) ohne Verteiler und Unterfunktionen
pub fn usb_geraete() -> Vec<(String, String)> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    let mut v = vec![];
    let e = weit("USB");
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR(e.as_ptr()), None, DIGCF_PRESENT | DIGCF_ALLCLASSES) else { return v };
        for i in 0..200 {
            let mut d = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut d).is_err() { break; }
            let mut n = [0u16; 400];
            if SetupDiGetDeviceInstanceIdW(set, &d, Some(&mut n), None).is_err() { continue; }
            let text = |b: &[u16]| String::from_utf16_lossy(b.split(|x| *x == 0).next().unwrap_or(&[])).trim().to_string();
            let id = text(&n);
            if id.to_uppercase().contains("ROOT_HUB") || id.to_uppercase().contains("&MI_") { continue; }
            // Name, den das Gerät selbst nennt („Galaxy S24“), sonst der aus Windows
            let mut b = [0u8; 512];
            let mut art = Default::default();
            let k = windows::Win32::Foundation::DEVPROPKEY { fmtid: windows::core::GUID::from_u128(0x540b947e_8b40_45bc_a8a2_6a0b894cbda2), pid: 4 };
            let mut name = String::new();
            let w = |b: &[u8]| text(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
            if SetupDiGetDevicePropertyW(set, &d, &k, &mut art, Some(&mut b), None, 0).is_ok() { name = w(&b); }
            for p in [SPDRP_FRIENDLYNAME, SPDRP_DEVICEDESC] { if name.is_empty() { b = [0; 512]; if SetupDiGetDeviceRegistryPropertyW(set, &d, p, None, Some(&mut b), None).is_ok() { name = w(&b); } } }
            if name.to_lowercase().contains("hub") { continue; }
            v.push((id, name));
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    v
}
pub fn akku() -> Option<Akku> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    let klasse = windows::core::GUID::from_u128(0x72631e54_78a4_11d0_bcf7_00aa00b7b32a);
    let mut summe: Option<Akku> = None;
    let (mut inhalt, mut voll) = (0.0, 0.0);
    unsafe {
        let set = SetupDiGetClassDevsW(Some(&klasse), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).ok()?;
        for i in 0..8 {
            let mut d = SP_DEVICE_INTERFACE_DATA { cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(set, None, &klasse, i, &mut d).is_err() {
                break;
            }
            let mut n = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &d, None, 0, Some(&mut n), None);
            if n < 6 {
                continue;
            }
            let mut b = vec![0u64; n as usize / 8 + 1];
            *(b.as_mut_ptr() as *mut u32) = 8; // cbSize der 64-Bit-Struktur
            if SetupDiGetDeviceInterfaceDetailW(set, &d, Some(b.as_mut_ptr() as _), n, None, None).is_err() {
                continue;
            }
            let pfad = PCWSTR((b.as_ptr() as *const u8).add(4) as *const u16).to_string().unwrap_or_default();
            let Some(h) = geraet(&pfad, GENERIC_READ.0 | GENERIC_WRITE.0) else { continue };
            let mut tag = [0u8; 4];
            if ioctl(&h, 0x294040, &0u32.to_le_bytes(), &mut tag).is_none() || tag == [0; 4] {
                continue;
            }
            let mut q = [0u8; 12];
            q[..4].copy_from_slice(&tag);
            let mut a = [0u8; 36];
            if ioctl(&h, 0x294044, &q, &mut a).is_none() {
                continue;
            }
            let mut w = [0u8; 20];
            w[..4].copy_from_slice(&tag);
            let mut st = [0u8; 16];
            if ioctl(&h, 0x29404C, &w, &mut st).is_none() {
                continue;
            }
            let rel = u32le(&a, 0) & 0x4000_0000 != 0;
            let (neu, jetzt, zyk) = (u32le(&a, 12), u32le(&a, 16), u32le(&a, 32));
            let (lage, cap, volt, rate) = (u32le(&st, 0), u32le(&st, 4), u32le(&st, 8), u32le(&st, 12) as i32);
            let s = summe.get_or_insert_with(Akku::default);
            s.netz = lage & 1 != 0;
            if cap != u32::MAX {
                inhalt += cap as f32;
                voll += jetzt as f32;
            }
            if !rel {
                s.neu_wh += neu as f32 / 1000.0;
                s.jetzt_wh += jetzt as f32 / 1000.0;
                if rate != i32::MIN {
                    s.watt = Some(s.watt.unwrap_or(0.0) + rate as f32 / 1000.0);
                }
            }
            if zyk > 0 && zyk < 100_000 {
                s.zyklen = Some(zyk);
            }
            if volt != u32::MAX && volt > 0 {
                s.volt = Some(volt as f32 / 1000.0);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    if let Some(s) = &mut summe {
        s.prozent = if voll > 0.0 { (inhalt / voll * 100.0).min(100.0) } else { 0.0 };
    }
    summe
}

// ------------------------------------------------------------------ Sensor-Helfer (LibreHardwareMonitor-Bibliothek)
#[derive(Clone, Default)]
pub struct Helfer(Arc<Mutex<(Vec<Sensor>, String, u32)>>, Arc<Mutex<(Option<std::process::ChildStdin>, String)>>);
impl Helfer {
    /// Befehl an die Lüfterregelung; false, wenn der Helfer nicht läuft
    pub fn befehl(&self, b: &str) -> bool { use std::io::Write; let mut g = sperre(&self.1); let ok = g.0.as_mut().is_some_and(|k| writeln!(k, "luefter {b}").and_then(|_| k.flush()).is_ok()); log(&format!("Lüfter: {b}{}", if ok { "" } else { " (Helfer läuft nicht)" })); ok }
    /// Nummer des Laufs und was die Lüfterregelung zuletzt gemeldet hat
    pub fn regelung(&self) -> (u32, String) { (sperre(&self.0).2, sperre(&self.1).1.clone()) }
    pub fn stand(&self) -> (Vec<Sensor>, String) {
        let g = sperre(&self.0);
        (g.0.clone(), g.1.clone())
    }
    /// Startet den Helfer (neu); er endet von selbst, sobald Rigly weg ist oder ein neuerer Lauf beginnt.
    pub fn starten(&self) {
        let me = self.clone();
        let lauf = {
            let mut g = sperre(&self.0);
            g.2 += 1;
            g.1 = "Sensoren starten …".into();
            g.2
        };
        std::thread::spawn(move || {
            let exe = std::env::current_exe().unwrap_or_default().with_file_name("Sensoren").join("RiglySensoren.exe");
            let sag = |t: &str| {
                let mut g = sperre(&me.0);
                if g.2 == lauf {
                    g.0.clear();
                    g.1 = t.into();
                }
                log(&format!("Sensor-Helfer: {t}"));
            };
            if !exe.exists() {
                return sag("Sensor-Modul fehlt (Ordner „Sensoren“ neben Rigly.exe).");
            }
            let mut k = match still(&exe).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() {
                Ok(k) => k,
                Err(e) => return sag(&format!("Sensor-Modul startet nicht: {e}")),
            };
            *sperre(&me.1) = (k.stdin.take(), String::new());
            let mut letzter = String::new();
            for z in std::io::BufReader::new(k.stdout.take().unwrap()).lines() {
                let Ok(z) = z else { break };
                let mut g = sperre(&me.0);
                if g.2 != lauf {
                    break;
                }
                if let Some(t) = z.strip_prefix('!') {
                    sperre(&me.1).1 = t.to_string();
                    log(&format!("Lüfterregelung: {t}"));
                } else if let Some(t) = z.strip_prefix("#") {
                    g.1 = t.to_string();
                    letzter = t.to_string();
                } else if let Ok(v) = serde_json::from_str::<Vec<Sensor>>(&z) {
                    g.0 = v;
                    if g.1.starts_with("Sensoren starten") {
                        g.1 = "ok".into();
                    }
                }
            }
            // Schließt ein neuerer Lauf diesen ab, gehört die Leitung schon ihm
            if sperre(&me.0).2 == lauf { *sperre(&me.1) = (None, String::new()); }
            // Zeit lassen: der Helfer gibt beim Beenden die Lüfter frei
            for _ in 0..40 { if k.try_wait().ok().flatten().is_some() { break; } std::thread::sleep(std::time::Duration::from_millis(100)); }
            let _ = k.kill();
            let _ = k.wait();
            sag(if letzter.is_empty() || letzter == "ok" { "Sensor-Modul wurde beendet." } else { &letzter });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nvme() {
        let mut d = [0u8; 512];
        d[1..3].copy_from_slice(&318u16.to_le_bytes());
        d[5] = 7;
        d[48..64].copy_from_slice(&20_000_000u128.to_le_bytes());
        d[128..144].copy_from_slice(&1234u128.to_le_bytes());
        let mut s = Ssd::default();
        nvme_auswerten(&d, &mut s);
        assert!((s.temp.unwrap() - 44.85).abs() < 0.01);
        assert_eq!((s.gesund, s.geschrieben, s.stunden, s.warnung), (Some(93.0), Some(10_240_000_000_000), Some(1234), false));
        d[5] = 255;
        nvme_auswerten(&d, &mut s);
        assert_eq!(s.gesund, Some(0.0));
    }
    #[test]
    fn cpu_instanzen() {
        let v: Vec<(String, f64)> = [("0,10", 5.0), ("0,2", 130.0), ("0,_Total", 9.0), ("_Total", 9.0), ("0,0", 1.0)].iter().map(|x| (x.0.to_string(), x.1)).collect();
        assert_eq!(cpu_aufteilen(&v), (9.0, vec![1.0, 100.0, 5.0]));
    }
    #[test]
    fn energiezaehler() {
        let v = |n: &str, w: f64| (n.to_string(), w);
        assert_eq!(cpu_energie(&[v("RAPL_Package0_PKG", 15_500.0), v("RAPL_Package0_PP0", 9000.0), v("RAPL_Package0_DRAM", 900.0), v("_Total", 25_400.0)]), Some(15.5));
        assert_eq!(cpu_energie(&[v("_Total", 5000.0)]), None);
        assert_eq!(luid_text((0xabcd, 0)), "0x00000000_0x0000abcd");
    }
    #[test]
    fn gpu_instanzen() {
        let v = vec![("pid_5_luid_0x0_0xA_phys_0_eng_0_engtype_3D".to_string(), 30.0), ("pid_6_luid_0x0_0xA_phys_0_eng_0_engtype_3D".to_string(), 20.0),
            ("pid_5_luid_0x0_0xA_phys_0_eng_1_engtype_Copy".to_string(), 5.0), ("kaputt".to_string(), 1.0)];
        let (p, k, j) = gpu_aufteilen(&v);
        assert_eq!(j[&(6, "0x0_0xa".to_string())], 20.0);
        assert_eq!((p[&5], p[&6]), (30.0, 20.0));
        assert_eq!(k["0x0_0xa"], 50.0);
    }
    #[test]
    fn echte_abfragen_stuerzen_nicht_ab() {
        let _ = (ssds(), akku(), fenster(), takt(), netzbetrieb());
        let _ = GpuMesser::neu().lesen(&Default::default());
        let _ = Waermezone::neu().lesen();
    }
}
