//! Tests: SSD-Geschwindigkeit, Arbeitsspeicher, Dauerlast, Latenz (DPC/ISR über die Windows-Kernelaufzeichnung).
use crate::live::{Live, Volumen};
use crate::mess::Teil;
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// ------------------------------------------------------------------ SSD
#[derive(Clone, Default, Debug)]
pub struct SsdErg { pub lesen: f64, pub schreiben: f64, pub l32: f64, pub s32: f64, pub l1: f64, pub s1: f64 }
pub struct Puffer(*mut u8, std::alloc::Layout);
unsafe impl Send for Puffer {}
impl Puffer {
    /// auf 4096 Byte ausgerichtet, sonst lehnt Windows ungepufferte Zugriffe ab
    pub fn neu(n: usize, saat: u64) -> Self {
        let l = std::alloc::Layout::from_size_align(n, 4096).unwrap();
        let p = unsafe { std::alloc::alloc(l) };
        if p.is_null() { std::alloc::handle_alloc_error(l) }
        let mut s = Self(p, l);
        // Zufallsdaten, damit komprimierende Controller nicht schummeln
        let mut x = saat | 1;
        for c in s.alles().chunks_exact_mut(8) { x ^= x << 13; x ^= x >> 7; x ^= x << 17; c.copy_from_slice(&x.to_le_bytes()); }
        s
    }
    pub fn alles(&mut self) -> &mut [u8] { unsafe { std::slice::from_raw_parts_mut(self.0, self.1.size()) } }
}
impl Drop for Puffer { fn drop(&mut self) { unsafe { std::alloc::dealloc(self.0, self.1) } } }
struct Weg(PathBuf);
impl Drop for Weg { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }
pub fn ssd_test(v: Volumen, gross: u64, f: &Fortschritt) -> Erg<SsdErg> {
    use std::os::windows::fs::{FileExt, OpenOptionsExt};
    const M: u64 = 1 << 20;
    let frei = crate::live::volumen().into_iter().find(|x| x.pfad == v.pfad).map(|x| x.frei).unwrap_or(v.frei);
    if frei < gross + 2_000_000_000 { return Err(format!("Auf {} ist zu wenig Platz für den Test.", v.pfad)); }
    let datei = Weg(PathBuf::from(&v.pfad).join(format!("Rigly-Speedtest-{}.tmp", std::process::id())));
    let oeffne = |neu: bool| std::fs::OpenOptions::new().read(true).write(true).create_new(neu).share_mode(7).custom_flags(0x2000_0000 | 0x8000_0000).open(&datei.0).map_err(|e| format!("Testdatei lässt sich nicht öffnen: {e}"));
    let d = oeffne(true)?;
    f.sag("Schreiben am Stück …");
    let mut p = Puffer::neu(M as usize * 4, 42);
    d.set_len(gross).map_err(txt)?;
    // erst ganz beschreiben: Lesen von nie beschriebenen Bereichen wäre unrealistisch schnell
    for o in (0..gross).step_by(4 * M as usize) {
        if f.ab() { return Err("Abgebrochen.".into()); }
        d.seek_write(p.alles(), o).map_err(|e| format!("Schreibfehler: {e}"))?;
        f.anteil(o as f32 / gross as f32 * 0.25);
    }
    drop(d);
    let lauf = |titel: &str, block: u64, faeden: usize, schreiben: bool, zufall: bool, ab: f32| -> Erg<f64> {
        f.sag(titel);
        f.anteil(ab);
        let sekunden = 3.0;
        let (bytes, next) = (AtomicU64::new(0), AtomicU64::new(0));
        let start = Instant::now();
        let fehler = Mutex::new(None);
        std::thread::scope(|s| for t in 0..faeden {
            let (bytes, next, fehler, oeffne) = (&bytes, &next, &fehler, &oeffne);
            s.spawn(move || {
                let mut p = Puffer::neu(block as usize, 1000 + t as u64);
                let r = (|| -> Erg<()> {
                    let d = oeffne(false)?;
                    let mut x = 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(t as u64 + 1) | 1;
                    while start.elapsed().as_secs_f64() < sekunden && !f.ab() {
                        let n = gross / block;
                        let o = if zufall { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x % n } else { next.fetch_add(1, Relaxed) % n } * block;
                        let k = if schreiben { d.seek_write(p.alles(), o) } else { d.seek_read(p.alles(), o) }.map_err(txt)?;
                        bytes.fetch_add(k as u64, Relaxed);
                    }
                    Ok(())
                })();
                if let Err(e) = r { *sperre(fehler) = Some(e); }
            });
        });
        if f.ab() { return Err("Abgebrochen.".into()); }
        if let Some(e) = fehler.into_inner().unwrap() { return Err(e); }
        Ok(bytes.load(Relaxed) as f64 / start.elapsed().as_secs_f64() / 1e6)
    };
    Ok(SsdErg {
        lesen: lauf("Lesen am Stück …", M, 8, false, false, 0.25)?,
        schreiben: lauf("Schreiben am Stück …", M, 8, true, false, 0.4)?,
        l32: lauf("Viele kleine Zugriffe lesen …", 4096, 32, false, true, 0.55)?,
        s32: lauf("Viele kleine Zugriffe schreiben …", 4096, 32, true, true, 0.67)?,
        l1: lauf("Einzelne kleine Zugriffe lesen …", 4096, 1, false, true, 0.8)?,
        s1: lauf("Einzelne kleine Zugriffe schreiben …", 4096, 1, true, true, 0.9)?,
    })
}

// ------------------------------------------------------------------ RAM
fn muster(r: usize, i: u64) -> u64 {
    match r { 0 => 0, 1 => !0, 2 => 0xAAAA_AAAA_AAAA_AAAA, 3 => 0x5555_5555_5555_5555, 4 => i, 5 => !i, _ => { let mut x = i.wrapping_add(r as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15); x ^= x >> 30; x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9); x ^ (x >> 27) } }
}
/// Schreibt Muster und liest sie zurück; gibt die Zahl der falschen Speicherstellen zurück
fn ram_pruefen(b: &mut [u64], f: &Fortschritt, runden: usize, kaputt: Option<usize>) -> u64 {
    let n = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4);
    let st = b.len().div_ceil(n).max(1);
    let fehler = AtomicU64::new(0);
    for r in 0..runden {
        if f.ab() { break; }
        f.anteil(r as f32 / runden as f32);
        f.sag(format!("Durchgang {} von {runden} · {} Fehler", r + 1, fehler.load(Relaxed)));
        std::thread::scope(|s| for (t, c) in b.chunks_mut(st).enumerate() { s.spawn(move || for (j, bl) in c.chunks_mut(1 << 17).enumerate() { if f.ab() { return; } let o = (t * st + j * (1 << 17)) as u64; for (i, x) in bl.iter_mut().enumerate() { *x = muster(r, o + i as u64); } }); });
        std::hint::black_box(&mut *b);
        if let Some(k) = kaputt { b[k] ^= 1 << 17; }
        std::thread::scope(|s| for (t, c) in b.chunks(st).enumerate() { let fehler = &fehler; s.spawn(move || for (j, bl) in c.chunks(1 << 17).enumerate() { if f.ab() { return; } let o = (t * st + j * (1 << 17)) as u64; let k = bl.iter().enumerate().filter(|(i, x)| **x != muster(r, o + *i as u64)).count(); if k > 0 { fehler.fetch_add(k as u64, Relaxed); } }); });
    }
    fehler.into_inner()
}
pub fn ram_test(gb: f32, runden: usize, f: &Fortschritt) -> Erg<(u64, f32)> {
    f.sag("Speicher wird belegt …");
    let n = (gb as f64 * (1u64 << 30) as f64 / 8.0) as usize;
    let mut v: Vec<u64> = vec![];
    v.try_reserve_exact(n).map_err(|_| "So viel Speicher ist gerade nicht frei. Bitte weniger wählen oder Programme schließen.".to_string())?;
    v.resize(n, 0);
    let e = ram_pruefen(&mut v, f, runden, None);
    if f.ab() && e == 0 { return Err("Abgebrochen. Bis dahin war kein Fehler dabei.".into()); }
    Ok((e, gb))
}

// ------------------------------------------------------------------ Dauerlast
#[derive(Default)]
pub struct Last { stopp: AtomicBool, fehler: AtomicU64, runden: AtomicU64 }
#[derive(Clone, Default)]
pub struct LastErg { pub cpu: bool, pub gpu: Option<GpuErg>, pub akku_hilft: f32, pub sek: f32, pub max: Option<f32>, pub grob: bool, pub takt_min: u32, pub takt_start: u32, pub fehler: u64, pub grund: String }
#[derive(Clone, Default)]
pub struct GpuErg { pub name: String, pub max: Option<f32>, pub watt: Option<f32>, pub takt_max: u32, pub takt_min: u32, pub fehler: u64, pub aus: Option<String> }
#[inline(always)]
fn rechnen_kern() -> u64 {
    let mut a = [0f64; 64];
    for (i, x) in a.iter_mut().enumerate() { *x = 1.0 + i as f64 * 1e-3; }
    for _ in 0..200_000 { for x in a.iter_mut() { *x = x.mul_add(0.999_999_7, 1.234e-7); } }
    a.iter().fold(0u64, |s, x| s.rotate_left(7) ^ x.to_bits())
}
#[target_feature(enable = "avx2,fma")]
unsafe fn rechnen_avx() -> u64 { rechnen_kern() }
pub fn rechnen() -> u64 {
    if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") { unsafe { rechnen_avx() } } else { rechnen_kern() }
}
/// Was belastet wird und wann Schluss ist
#[derive(Clone)]
pub struct Plan { cpu: bool, gpu: Option<(usize, String)>, minuten: u32, limit: f32, limit_gpu: f32 }
impl Plan { pub fn neu(cpu: bool, gpu: Option<(usize, String)>, minuten: u32, (limit, limit_gpu): (f32, f32)) -> Self { Self { cpu, gpu, minuten, limit, limit_gpu } } }
/// Warum die Grafikkarte gerade nicht belastet werden darf
pub fn gpu_halt(d: &crate::live::Daten, i: usize, limit: f32) -> Option<String> {
    let Some(g) = d.gpus.get(i) else { return Some("Die Grafikkarte ist nicht mehr da".into()) };
    if d.akku.as_ref().is_some_and(|a| !a.netz) { return Some("Das Netzteil ist nicht angesteckt".into()); }
    match g.temp { None => Some("Die Karte liefert keine Temperatur".into()), Some(t) if t >= limit => Some(format!("Temperaturgrenze der Grafikkarte von {limit:.0} °C erreicht")), _ => None }
}
pub fn stress(live: Live, p: Plan, f: &Fortschritt) -> Erg<LastErg> {
    use windows::Win32::System::Threading::*;
    if let Some((i, _)) = &p.gpu { if let Some(h) = gpu_halt(&sperre(&live.d), *i, p.limit_gpu) { return Err(format!("{h}. Der Grafiktest startet deshalb nicht.")); } }
    let l = Arc::new(Last::default());
    let gs = Arc::new(crate::gpu::Stand::default());
    let gt = p.gpu.clone().map(|(_, n)| { let gs = gs.clone(); std::thread::spawn(move || crate::gpu::last(&n, &gs, false)) });
    if gt.is_some() {
        f.sag("Die Grafikkarte wird vorbereitet …");
        while !gs.bereit.load(Relaxed) && !gt.as_ref().unwrap().is_finished() && !f.ab() { std::thread::sleep(Duration::from_millis(50)); }
    }
    let soll = rechnen();
    let n = if p.cpu { std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4) } else { 0 };
    let start = Instant::now();
    let mut e = LastErg { cpu: p.cpu, takt_min: u32::MAX, takt_start: sperre(&live.d).mhz, grund: "Zeit abgelaufen".into(), gpu: p.gpu.as_ref().map(|g| GpuErg { name: g.1.clone(), takt_min: u32::MAX, ..Default::default() }), ..Default::default() };
    let faeden: Vec<_> = (0..n).map(|_| { let l = l.clone(); std::thread::spawn(move || {
        // niedrige Priorität: Rigly und Windows bleiben bedienbar
        unsafe { let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST); }
        while !l.stopp.load(Relaxed) { if rechnen() != soll { l.fehler.fetch_add(1, Relaxed); } l.runden.fetch_add(1, Relaxed); }
    }) }).collect();
    let (mut heiss, mut takt, mut gpu_schlecht) = (0, 0, 0);
    while start.elapsed().as_secs() < p.minuten as u64 * 60 {
        std::thread::sleep(Duration::from_millis(500));
        if f.ab() { e.grund = "von dir beendet".into(); break; }
        let s = start.elapsed().as_secs();
        let d = { let d = sperre(&live.d); (d.cpu_temp, d.mhz, d.cpu_temp.is_none(), d.takt, d.gpus.get(p.gpu.as_ref().map(|g| g.0).unwrap_or(0)).cloned(), p.gpu.as_ref().and_then(|g| gpu_halt(&d, g.0, p.limit_gpu)), d.bilanz) };
        let (t, m) = (d.0, d.1);
        if d.3 != takt {
            takt = d.3;
            if let Some(t) = t { e.max = Some(e.max.unwrap_or(0.0).max(t)); heiss = if t >= p.limit { heiss + 1 } else { 0 }; }
            if s > 5 && m > 0 { e.takt_min = e.takt_min.min(m); }
            if s < 5 { e.takt_start = e.takt_start.max(m); }
            if d.6.netz && d.6.entladen > 1.0 { e.akku_hilft = e.akku_hilft.max(d.6.entladen); }
            if let (Some(x), Some(g)) = (&mut e.gpu, &d.4) {
                if let Some(t) = g.temp { x.max = Some(x.max.unwrap_or(0.0).max(t)); }
                if let Some(w) = g.watt { x.watt = Some(x.watt.unwrap_or(0.0).max(w)); }
                if let Some(k) = g.takt { x.takt_max = x.takt_max.max(k); if s > 5 { x.takt_min = x.takt_min.min(k); } }
                gpu_schlecht = if d.5.is_some() { gpu_schlecht + 1 } else { 0 };
            }
        }
        if heiss >= 2 { e.grund = format!("Temperaturgrenze von {:.0} °C erreicht", p.limit); break; }
        // zwei Messungen hintereinander, damit ein einzelner Ausreißer nichts abbricht
        if gpu_schlecht >= 2 { e.grund = d.5.unwrap_or_default(); break; }
        if l.fehler.load(Relaxed) + gs.fehler.load(Relaxed) > 0 { e.grund = "Rechenfehler gefunden".into(); break; }
        if gt.as_ref().is_some_and(|t| t.is_finished()) { e.grund = "Der Grafiktest ist ausgefallen".into(); break; }
        f.anteil(s as f32 / (p.minuten * 60) as f32);
        let mut z = vec![format!("Volle Last seit {}:{:02} Min.", s / 60, s % 60)];
        if p.cpu { z.push(format!("CPU {}", t.map(|t| format!("{t:.0} °C")).unwrap_or("ohne Temperatur".into()))); }
        if let (Some(_), Some(g)) = (&p.gpu, &d.4) { z.push(format!("GPU {}{}", g.temp.map(|t| format!("{t:.0} °C")).unwrap_or_default(), g.watt.map(|w| format!(", {w:.0} W")).unwrap_or_default())); }
        f.sag(z.join(" · "));
    }
    l.stopp.store(true, Relaxed);
    gs.stopp.store(true, Relaxed);
    for x in faeden { let _ = x.join(); }
    e.sek = start.elapsed().as_secs_f32();
    e.fehler = l.fehler.load(Relaxed);
    if let (Some(t), Some(x)) = (gt, &mut e.gpu) {
        x.aus = t.join().unwrap_or_else(|_| Err("Interner Fehler".into())).err();
        x.fehler = gs.fehler.load(Relaxed);
        if x.aus.is_some() && !gs.bereit.load(Relaxed) { return Err(x.aus.clone().unwrap()); }
    }
    Ok(e)
}
/// So viel Grafikspeicher lässt sich prüfen, ohne dem laufenden Bild etwas wegzunehmen
fn vram_frei(g: &crate::live::Gpu) -> Option<f32> { g.vram.map(|(b, n)| { let gb = |x: u64| x as f32 / (1u64 << 30) as f32; (gb(n.saturating_sub(b)) - (gb(n) * 0.1).clamp(0.15, 0.7)).max(0.0) }) }

// ------------------------------------------------------------------ Latenz
#[derive(Clone, Default, Debug)]
pub struct Treiberzeit { pub name: String, pub max: f64, pub summe: f64, pub zahl: u64 }
#[derive(Clone, Default)]
pub struct LatErg { pub treiber: Vec<Treiberzeit> }
struct Sammler { adr: HashMap<u64, (f64, f64, u64)>, freq: f64 }
/// Eine Kernelmeldung auswerten: Nutzdaten beginnen mit Startzeit und Adresse der Treiberroutine.
fn meldung(s: &mut Sammler, code: u8, ende: i64, d: &[u8]) {
    if !(66..=69).contains(&code) || d.len() < 16 { return; }
    let (a, r) = (i64::from_le_bytes(d[..8].try_into().unwrap()), u64::from_le_bytes(d[8..16].try_into().unwrap()));
    let us = (ende - a) as f64 / s.freq * 1e6;
    if !(0.0..5_000_000.0).contains(&us) { return; }
    let e = s.adr.entry(r).or_default();
    e.0 = e.0.max(us);
    e.1 += us;
    e.2 += 1;
}
fn treiber_adressen() -> Vec<(u64, String)> {
    use windows::Win32::System::ProcessStatus::*;
    let mut v = vec![std::ptr::null_mut(); 4096];
    let mut n = 0;
    unsafe {
        if K32EnumDeviceDrivers(v.as_mut_ptr(), (v.len() * 8) as u32, &mut n).as_bool() {
            let mut a: Vec<_> = v.iter().take(n as usize / 8).filter(|p| !p.is_null()).map(|p| { let mut b = [0u16; 260]; let k = K32GetDeviceDriverBaseNameW(*p, &mut b); (*p as u64, String::from_utf16_lossy(&b[..k as usize])) }).collect();
            a.sort();
            return a;
        }
    }
    vec![]
}
fn zuordnen(adr: &HashMap<u64, (f64, f64, u64)>, tr: &[(u64, String)]) -> Vec<Treiberzeit> {
    let mut m: HashMap<String, Treiberzeit> = HashMap::new();
    for (a, (max, sum, n)) in adr {
        let i = tr.partition_point(|t| t.0 <= *a);
        let name = if i == 0 { "unbekannt".to_string() } else { tr[i - 1].1.clone() };
        let e = m.entry(name.clone()).or_insert(Treiberzeit { name, ..Default::default() });
        e.max = e.max.max(*max);
        e.summe += sum;
        e.zahl += n;
    }
    let mut v: Vec<_> = m.into_values().collect();
    v.sort_by(|a, b| b.max.total_cmp(&a.max));
    v
}
pub fn recht(name: &str) {
    use windows::Win32::Foundation::*;
    use windows::Win32::Security::*;
    use windows::Win32::System::Threading::*;
    unsafe {
        let mut t = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut t).is_err() { return; }
        let t = crate::hw::Griff(t);
        let mut l = LUID::default();
        let w = weit(name);
        if LookupPrivilegeValueW(windows::core::PCWSTR::null(), windows::core::PCWSTR(w.as_ptr()), &mut l).is_ok() {
            let p = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: l, Attributes: SE_PRIVILEGE_ENABLED }] };
            let _ = AdjustTokenPrivileges(t.0, false, Some(&p), 0, None, None);
        }
    }
}
fn latenz(sek: u64, f: &Fortschritt) -> Erg<LatErg> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::System::Diagnostics::Etw::*;
    use windows::Win32::System::Performance::QueryPerformanceFrequency;
    const NAME: &str = "Rigly-Latenz";
    // Treiberadressen gibt Windows 11 nur mit diesen Rechten heraus
    recht("SeDebugPrivilege");
    recht("SeSystemProfilePrivilege");
    let groesse = std::mem::size_of::<EVENT_TRACE_PROPERTIES>();
    let props = || -> Vec<u64> {
        let mut b = vec![0u64; (groesse + 256) / 8 + 1];
        let p = unsafe { &mut *(b.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
        p.Wnode.BufferSize = (groesse + 256) as u32;
        p.Wnode.Guid = windows::core::GUID::from_u128(0x5b1d3f0a_6a0e_4c1c_9a56_72a8d1f0c3e7);
        p.Wnode.ClientContext = 1;
        p.Wnode.Flags = 0x0002_0000;
        p.BufferSize = 256;
        p.MinimumBuffers = 32;
        p.MaximumBuffers = 128;
        p.FlushTimer = 1;
        p.LogFileMode = 0x100 | 0x0200_0000; // Echtzeit, Kernelanbieter in eigener Sitzung
        p.EnableFlags = EVENT_TRACE_FLAG(0x20 | 0x40);
        p.LoggerNameOffset = groesse as u32;
        b
    };
    let w = weit(NAME);
    let stopp = || { let mut b = props(); unsafe { let _ = ControlTraceW(CONTROLTRACE_HANDLE::default(), PCWSTR(w.as_ptr()), b.as_mut_ptr() as _, EVENT_TRACE_CONTROL_STOP); } };
    stopp();
    let mut h = CONTROLTRACE_HANDLE::default();
    let mut b = props();
    let r = unsafe { StartTraceW(&mut h, PCWSTR(w.as_ptr()), b.as_mut_ptr() as _) };
    if r.0 != 0 { return Err(format!("Windows lässt die Aufzeichnung nicht zu (Code {}). Rigly braucht dafür Administratorrechte.", r.0)); }
    struct Ende<F: Fn()>(F);
    impl<F: Fn()> Drop for Ende<F> { fn drop(&mut self) { (self.0)() } }
    let ende = Ende(&stopp);
    let mut fr = 0i64;
    unsafe { let _ = QueryPerformanceFrequency(&mut fr); }
    let s = Mutex::new(Sammler { adr: HashMap::new(), freq: fr.max(1) as f64 });
    unsafe extern "system" fn ruf(e: *mut EVENT_RECORD) {
        let e = &*e;
        if e.EventHeader.ProviderId.data1 != 0xce1d_bfb4 || e.UserData.is_null() || e.UserContext.is_null() { return; }
        let d = std::slice::from_raw_parts(e.UserData as *const u8, e.UserDataLength as usize);
        meldung(&mut sperre(&*(e.UserContext as *const Mutex<Sammler>)), e.EventHeader.EventDescriptor.Opcode, e.EventHeader.TimeStamp, d);
    }
    let start = Instant::now();
    std::thread::scope(|sc| -> Erg<()> {
        let mut n = weit(NAME);
        let mut lf = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(n.as_mut_ptr()), Context: &s as *const _ as *mut _, ..Default::default() };
        lf.Anonymous1.ProcessTraceMode = 0x100 | 0x1000 | 0x1000_0000; // Echtzeit, EVENT_RECORD, Rohzeit
        lf.Anonymous2.EventRecordCallback = Some(ruf);
        let t = unsafe { OpenTraceW(&mut lf) };
        if t.Value == u64::MAX { return Err("Die Aufzeichnung lässt sich nicht lesen.".into()); }
        sc.spawn(move || unsafe { let _ = ProcessTrace(&[t], None, None); let _ = CloseTrace(t); });
        while start.elapsed().as_secs() < sek && !f.ab() {
            std::thread::sleep(Duration::from_millis(250));
            let m = sperre(&s).adr.values().map(|x| x.0).fold(0.0, f64::max);
            f.anteil(start.elapsed().as_secs_f32() / sek as f32);
            f.sag(format!("Messung läuft, höchster Wert bisher {m:.0} µs. Am besten jetzt Musik oder ein Video laufen lassen."));
        }
        drop(ende); // beendet auch ProcessTrace
        Ok(())
    })?;
    let s = s.into_inner().unwrap_or_else(|e| e.into_inner());
    if s.adr.is_empty() { return Err("Windows hat keine Messwerte geliefert.".into()); }
    Ok(LatErg { treiber: zuordnen(&s.adr, &treiber_adressen()) })
}
fn treiber_text(n: &str) -> &'static str {
    let n = n.to_lowercase();
    let p = |x: &str| n.starts_with(x);
    if p("nvlddmkm") { "NVIDIA-Grafik" } else if p("igdkmd") { "Intel-Grafik" } else if p("amdkmdag") { "AMD-Grafik" } else if p("dxgkrnl") || p("dxgmms") { "Windows-Grafik" } else if p("ndis") || p("tcpip") { "Netzwerk" }
    else if p("netwtw") || p("mtkwl") || p("rtwlan") || p("qcwlan") { "WLAN" } else if p("storport") || p("stornvme") || p("iastor") { "Laufwerke" } else if p("acpi") { "Energieverwaltung / BIOS" } else if p("usbxhci") || p("ucx") { "USB" }
    else if p("hdaudbus") || p("portcls") || p("rtkvhd") { "Ton" } else if p("ntoskrnl") { "Windows-Kern" } else if p("wdf01000") { "Treiber-Rahmen (mehrere Geräte)" } else if p("pawnio") { "Sensortreiber von Rigly" } else { "" }
}

// ------------------------------------------------------------------ Tempo
/// Prozessor: Rechenrunden je Sekunde auf allen Kernen und auf einem. Punkte sind nur mit eigenen früheren Werten vergleichbar.
fn cpu_tempo(sek: f64, f: &Fortschritt) -> Erg<(f64, f64)> {
    let lauf = |n: usize, ab: f32| -> Erg<f64> {
        let (z, start) = (AtomicU64::new(0), Instant::now());
        std::thread::scope(|s| for t in 0..n {
            let z = &z;
            s.spawn(move || while start.elapsed().as_secs_f64() < sek && !f.ab() { std::hint::black_box(rechnen()); z.fetch_add(1, Relaxed); if t == 0 { f.anteil(ab + (start.elapsed().as_secs_f64() / sek) as f32 * 0.5); } });
        });
        if f.ab() { return Err("Abgebrochen.".into()); }
        Ok(z.into_inner() as f64 / start.elapsed().as_secs_f64())
    };
    f.sag("Alle Kerne rechnen …");
    let alle = lauf(std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4), 0.0)?;
    f.sag("Ein Kern rechnet …");
    Ok((alle, lauf(1, 0.5)?))
}
/// Arbeitsspeicher: Lesen und Kopieren in GB/s, Zugriffszeit in ns
pub fn ram_tempo(f: &Fortschritt) -> Erg<(f64, f64, f64)> {
    let n = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4).min(16);
    let st = 48 << 20 >> 3; // 48 MB je Faden, deutlich mehr als der Zwischenspeicher
    let mut a: Vec<u64> = vec![];
    a.try_reserve_exact(st * n * 2).map_err(|_| "Dafür ist zu wenig Arbeitsspeicher frei.".to_string())?;
    a.resize(st * n * 2, 1);
    let mut messen = |t: &str, ab: f32, kopie: bool| -> Erg<f64> {
        f.sag(t);
        f.anteil(ab);
        let (z, start) = (AtomicU64::new(0), Instant::now());
        std::thread::scope(|s| for c in a.chunks_mut(st * 2) {
            let z = &z;
            s.spawn(move || { let (q, d) = c.split_at_mut(st); while start.elapsed().as_secs_f64() < 2.5 && !f.ab() { if kopie { d.copy_from_slice(q); std::hint::black_box(&mut *d); } else { std::hint::black_box(q.iter().fold(0u64, |x, y| x.wrapping_add(*y))); } z.fetch_add((st * 8) as u64, Relaxed); } });
        });
        if f.ab() { Err("Abgebrochen.".into()) } else { Ok(z.into_inner() as f64 / start.elapsed().as_secs_f64() / 1e9) }
    };
    let (l, k) = (messen("Lesen …", 0.0, false)?, messen("Kopieren …", 0.4, true)?);
    f.sag("Zugriffszeit …");
    f.anteil(0.8);
    // Jeder Zugriff verrät erst, wohin es weitergeht: So kann der Prozessor nichts vorausladen
    let m = (128usize << 20 >> 3).min(a.len());
    let w = &mut a[..m];
    for (i, x) in w.iter_mut().enumerate() { *x = i as u64; }
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    for i in (1..m).rev() { x ^= x << 13; x ^= x >> 7; x ^= x << 17; let j = (x % i as u64) as usize; w.swap(i, j); }
    let (mut p, z, start) = (0usize, 4_000_000u64, Instant::now());
    for _ in 0..z { p = w[p] as usize; }
    std::hint::black_box(p);
    Ok((l, k, start.elapsed().as_secs_f64() * 1e9 / z as f64))
}

// ------------------------------------------------------------------ Welche Tests es gibt und was dabei herauskam
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Art { CpuTempo, CpuLast, GpuTempo, GpuLast, GpuSpeicher, RamTempo, RamFehler, SsdTempo, SsdZustand, AkkuZustand, Latenz, VolleLast }
impl Art {
    /// Zu welchem Bauteil in „Mein PC“ der Test gehört
    pub fn teil(self) -> Teil { match self { Art::CpuTempo | Art::CpuLast => Teil::Cpu, Art::GpuTempo | Art::GpuLast | Art::GpuSpeicher => Teil::Gpu, Art::RamTempo | Art::RamFehler => Teil::Ram, Art::SsdTempo | Art::SsdZustand => Teil::Platten, Art::AkkuZustand => Teil::Strom, Art::Latenz | Art::VolleLast => Teil::Alle } }
    fn name(self) -> &'static str { match self { Art::CpuTempo => "Prozessor: Tempo", Art::CpuLast => "Prozessor: Dauerlast", Art::GpuTempo => "Grafikkarte: Tempo", Art::GpuLast => "Grafikkarte: Dauerlast", Art::GpuSpeicher => "Grafikspeicher", Art::RamTempo => "Arbeitsspeicher: Tempo", Art::RamFehler => "Arbeitsspeicher: Fehlersuche", Art::SsdTempo => "Laufwerk: Tempo", Art::SsdZustand => "Laufwerk: Zustand", Art::AkkuZustand => "Akku: Zustand", Art::Latenz => "Latenz", Art::VolleLast => "Volle Last" } }
    fn last(self) -> bool { matches!(self, Art::CpuLast | Art::GpuLast | Art::VolleLast) }
}
#[derive(Clone, Default, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TestErg { pub zeit: String, pub ziel: String, pub art: Option<Art>, /// 0 gut, 1 auffällig, 2 Fehler
    pub stufe: u8, /// Vergleichswert, größer ist besser
    pub wert: Option<f64>, pub kurz: String, pub details: Vec<(String, String)> }
fn punkte(x: f64) -> String { let n = x.round() as u64; if n >= 1000 { format!("{}.{:03}", n / 1000, n % 1000) } else { n.to_string() } }
/// „2 % schneller als am 12.11.“
fn vergleich(neu: f64, alt: &TestErg) -> Option<String> {
    let a = alt.wert.filter(|a| *a > 0.0)?;
    let p = (neu / a - 1.0) * 100.0;
    let d: Vec<&str> = alt.zeit.split(' ').next()?.split('-').collect();
    let am = if d.len() == 3 { format!("am {}.{}.{}", d[2], d[1], d[0]) } else { "beim letzten Mal".into() };
    Some(if p.abs() < 2.0 { format!("gleich schnell wie {am}") } else { format!("{:.0} % {} als {am}", p.abs(), if p > 0.0 { "schneller" } else { "langsamer" }) })
}
fn last_erg(e: &LastErg) -> TestErg {
    let mut d = vec![("Gelaufen".to_string(), format!("{}:{:02} Min., {}", e.sek as u32 / 60, e.sek as u32 % 60, e.grund))];
    let mut kurz = vec![];
    let grad = |t: Option<f32>, g: bool| t.map(|t| format!("{}{t:.0} °C", if g { "ca. " } else { "" })).unwrap_or("nicht messbar".into());
    if e.cpu {
        d.push(("Prozessor höchstens".into(), grad(e.max, e.grob)));
        if e.takt_min < u32::MAX { d.push(("Prozessor Takt".into(), format!("anfangs {} GHz, tiefster Wert {} GHz", zahl(e.takt_start as f64 / 1000.0, 2), zahl(e.takt_min as f64 / 1000.0, 2)))); }
        d.push(("Prozessor Rechenfehler".into(), e.fehler.to_string()));
        if e.max.is_some() { kurz.push(format!("Unter Last höchstens {}", grad(e.max, e.grob))); }
    }
    let mut stufe = if e.fehler > 0 { 2 } else { 0 };
    if let Some(x) = &e.gpu {
        d.push((format!("{} höchstens", x.name), grad(x.max, false)));
        if let Some(w) = x.watt { d.push(("Grafikkarte Leistung".into(), format!("bis {w:.0} W"))); }
        if x.takt_min < u32::MAX { d.push(("Grafikkarte Takt".into(), format!("höchster {} MHz, tiefster {} MHz", x.takt_max, x.takt_min))); }
        d.push(("Grafikkarte Rechenfehler".into(), x.fehler.to_string()));
        if let Some(a) = &x.aus { d.push(("Ausgefallen".into(), a.clone())); }
        if x.fehler > 0 || x.aus.is_some() { stufe = 2; }
        if !e.cpu { if x.max.is_some() { kurz.push(format!("Unter Last höchstens {}", grad(x.max, false))); } if let Some(w) = x.watt { kurz.push(format!("bis {w:.0} W")); } }
    }
    if e.akku_hilft > 1.0 { d.push(("Netzteil".into(), format!("reicht allein nicht, der Akku half mit bis zu {:.0} W", e.akku_hilft))); if stufe == 0 { stufe = 1; } if e.gpu.is_some() && e.cpu { kurz.push("Netzteil reicht unter Volllast nicht ganz".into()); } } else if e.cpu && e.gpu.is_some() { kurz.push("Netzteil reicht unter Volllast".into()); }
    if e.grund.starts_with("Temperaturgrenze") { stufe = stufe.max(1); kurz = vec!["Wurde zu heiß und hat abgebrochen".into()]; }
    if stufe == 2 { kurz = vec!["Fehler unter Last gefunden!".into()]; }
    TestErg { stufe, kurz: kurz.join(", "), details: d, ..Default::default() }
}
struct Lauf { art: Art, ziel: String, job: Job<TestErg>, start: Instant }
/// Ein Auftrag in der Warteschlange: Test und worauf er zielt (Laufwerk, Karte)
type Auftrag = (Art, String);
pub struct SeiteTests {
    lauf: Option<Lauf>,
    wartet: std::collections::VecDeque<Auftrag>,
    /// Ergebnisse von „Alles testen“ für die Zusammenfassung
    runde: Option<(usize, Vec<TestErg>)>,
    pub alt: Vec<TestErg>,
    geladen: bool,
    fehler: Option<(String, String)>,
    zeigt: Option<TestErg>,
    pub verlauf: bool,
    optionen: bool,
    min: u32,
    ram_gb: f32,
    runden: usize,
    lat_sek: u64,
}
impl Default for SeiteTests {
    fn default() -> Self { Self { lauf: None, wartet: Default::default(), runde: None, alt: vec![], geladen: false, fehler: None, zeigt: None, verlauf: false, optionen: false, min: 10, ram_gb: 0.0, runden: 8, lat_sek: 60 } }
}
fn ablage() -> PathBuf { daten().join("Testergebnisse.json") }
impl SeiteTests {
    pub fn stopp(&mut self) {
        self.wartet.clear();
        let Some(l) = &self.lauf else { return };
        l.job.p.stopp.store(true, Relaxed);
        // Testdatei und Kernelaufzeichnung sauber abschließen
        for _ in 0..40 { if l.job.fertig().is_some() { break; } std::thread::sleep(Duration::from_millis(100)); }
    }
    #[cfg(feature = "demo")]
    pub fn demo(&mut self, laeuft: bool) {
        self.geladen = true;
        let e = |z: &str, a, ziel: &str, s, w, k: &str| TestErg { zeit: z.into(), ziel: ziel.into(), art: Some(a), stufe: s, wert: w, kurz: k.into(), details: vec![("Beispiel".into(), "Wert".into())] };
        let g = "NVIDIA GeForce RTX 5060 Laptop GPU";
        self.alt = vec![e("2026-11-12 10.00.00", Art::CpuTempo, "", 0, Some(8250.0), "8.250 Punkte"), e("2026-12-30 21.00.00", Art::CpuTempo, "", 0, Some(8420.0), "8.420 Punkte"), e("2026-12-30 21.10.00", Art::CpuLast, "", 0, None, "Unter Last höchstens 91 °C"), e("2026-12-30 21.20.00", Art::GpuTempo, g, 0, Some(12150.0), "12.150 Punkte"), e("2026-12-30 21.30.00", Art::GpuSpeicher, g, 0, None, "Kein Fehler in 6,5 GB"), e("2026-12-30 21.30.00", Art::SsdTempo, r"C:\", 0, Some(6820.0), "Lesen 6.820 MB/s, Schreiben 5.310 MB/s"), e("2026-12-30 21.40.00", Art::Latenz, "", 0, None, "Kein Treiber blockiert länger als 380 µs"), e("2026-12-30 21.40.00", Art::VolleLast, "", 1, None, "Netzteil reicht unter Volllast nicht ganz")];
        if laeuft && self.lauf.is_none() { self.lauf = Some(Lauf { art: Art::GpuLast, ziel: g.into(), start: Instant::now(), job: Job::start(|f| { f.anteil(0.66); f.sag("Volle Last seit 6:40 Min. · GPU 76 °C, 98 W"); std::thread::sleep(Duration::from_secs(600)); Err("".into()) }) }); }
        if !laeuft { self.lauf = None; }
    }
    fn letztes(&self, a: Art, ziel: &str) -> Option<&TestErg> { self.alt.iter().rev().find(|e| e.art == Some(a) && e.ziel == ziel) }
    fn starten(&mut self, (art, ziel): Auftrag, g: &mut Gemeinsam) {
        let d = sperre(&g.live.d).clone();
        self.fehler = None;
        self.zeigt = None;
        let live = g.live.clone();
        let (lim, lim_g, min, runden, sek) = (g.opt.temp_limit, g.opt.limit_gpu, if self.runde.is_some() { 3 } else { self.min }, self.runden, if self.runde.is_some() { 30 } else { self.lat_sek });
        let gi = d.gpus.iter().position(|x| x.name == ziel).or(d.gpus.iter().position(|x| x.nvidia)).unwrap_or(0);
        let z2 = ziel.clone();
        let vol = d.volumen.iter().find(|v| v.pfad == ziel).cloned();
        let frei_gb = ((d.ram_ges.saturating_sub(d.ram_belegt)) as f32 / (1u64 << 30) as f32 - 1.5).max(0.5);
        let gb = if self.ram_gb > 0.0 { self.ram_gb.min(frei_gb) } else { (frei_gb * 0.7).max(0.5) };
        let job = Job::start(move |f| -> Erg<TestErg> {
            let plan = |cpu: bool, gpu: bool| Plan { cpu, gpu: d.gpus.get(gi).filter(|_| gpu).map(|k| (gi, k.name.clone())), minuten: min, limit: lim, limit_gpu: lim_g };
            match art {
                Art::CpuTempo => { let (a, e) = cpu_tempo(5.0, f)?; let p = a * 10.0; Ok(TestErg { wert: Some(p), kurz: format!("{} Punkte", punkte(p)), details: vec![("Alle Kerne".into(), format!("{} Punkte", punkte(p))), ("Ein Kern".into(), format!("{} Punkte", punkte(e * 10.0))), ("Gewinn durch alle Kerne".into(), format!("{}-fach", zahl(a / e.max(0.001), 1)))], ..Default::default() }) }
                Art::CpuLast => stress(live, plan(true, false), f).map(|e| last_erg(&e)),
                Art::GpuLast => stress(live, plan(false, true), f).map(|e| last_erg(&e)),
                Art::VolleLast => { let halt = gpu_halt(&d, gi, lim_g); stress(live, plan(true, halt.is_none() && !d.gpus.is_empty()), f).map(|e| { let mut r = last_erg(&e); if let Some(h) = halt { r.details.push(("Grafikkarte".into(), format!("nicht dabei: {h}"))); } r }) }
                Art::GpuTempo => {
                    if let Some(h) = gpu_halt(&d, gi, lim_g) { return Err(format!("{h}. Der Grafiktest startet deshalb nicht.")); }
                    let s = Arc::new(crate::gpu::Stand::default());
                    let (s2, n) = (s.clone(), z2.clone());
                    f.sag("Die Grafikkarte wird vorbereitet …");
                    let t = std::thread::spawn(move || crate::gpu::last(&n, &s2, false));
                    while !s.bereit.load(Relaxed) && !t.is_finished() && !f.ab() { std::thread::sleep(Duration::from_millis(50)); }
                    let (st, v) = (Instant::now(), s.arbeit.load(Relaxed));
                    let mut heiss = None;
                    while st.elapsed().as_secs_f64() < 10.0 && !t.is_finished() && !f.ab() && heiss.is_none() { std::thread::sleep(Duration::from_millis(100)); f.anteil(st.elapsed().as_secs_f32() / 10.0); f.sag("Die Grafikkarte rechnet …"); heiss = gpu_halt(&sperre(&live.d), gi, lim_g); }
                    let p = (s.arbeit.load(Relaxed) - v) as f64 / st.elapsed().as_secs_f64() / 1e8;
                    s.stopp.store(true, Relaxed);
                    t.join().unwrap_or_else(|_| Err("Interner Fehler".into()))?;
                    if f.ab() { return Err("Abgebrochen.".into()); }
                    if let Some(h) = heiss { return Err(h); }
                    if s.fehler.load(Relaxed) > 0 { return Ok(TestErg { stufe: 2, kurz: "Rechenfehler gefunden!".into(), ..Default::default() }); }
                    Ok(TestErg { wert: Some(p), kurz: format!("{} Punkte", punkte(p)), details: vec![("Rechenleistung".into(), format!("{} Punkte", punkte(p)))], ..Default::default() })
                }
                Art::GpuSpeicher => {
                    if let Some(h) = gpu_halt(&d, gi, lim_g) { return Err(format!("{h}. Der Grafiktest startet deshalb nicht.")); }
                    let p = d.gpus.get(gi).and_then(vram_frei).ok_or("Diese Karte meldet ihren Grafikspeicher nicht. Der Test geht nur mit NVIDIA-Karten und deren Treiber.")?;
                    if p < 0.25 { return Err(format!("Vom Grafikspeicher ist zu wenig frei ({}). Bitte Browser und andere Programme schließen und noch einmal versuchen.", gib((p as f64 * (1u64 << 30) as f64) as u64))); }
                    let (n, b) = crate::gpu::speicher(&z2, (p as f64 * 0.9 * (1u64 << 30) as f64) as u64, 16, f, || gpu_halt(&sperre(&live.d), gi, lim_g), false)?;
                    Ok(if n == 0 { TestErg { kurz: format!("Kein Fehler in {}", gib(b)), details: vec![("Geprüft".into(), gib(b)), ("Hinweis".into(), "Was andere Programme gerade belegen, kann der Test nicht prüfen.".into())], ..Default::default() } } else { TestErg { stufe: 2, kurz: format!("{n} falsche Speicherstellen!"), details: vec![("Was tun".into(), "Übertaktung zurücknehmen und erneut testen. Bleiben die Fehler, ist der Grafikspeicher defekt.".into())], ..Default::default() } })
                }
                Art::RamTempo => { let (l, k, n) = ram_tempo(f)?; Ok(TestErg { wert: Some(l), kurz: format!("Lesen {} GB/s, Zugriff {n:.0} ns", zahl(l, 0)), details: vec![("Lesen".into(), format!("{} GB/s", zahl(l, 1))), ("Kopieren".into(), format!("{} GB/s", zahl(k, 1))), ("Zugriffszeit".into(), format!("{n:.0} ns, weniger ist besser"))], ..Default::default() }) }
                Art::RamFehler => { let (n, gb) = ram_test(gb, runden, f)?; Ok(if n == 0 { TestErg { kurz: format!("Kein Fehler in {} GB", zahl(gb as f64, 1)), details: vec![("Geprüft".into(), format!("{} GB in {runden} Durchgängen", zahl(gb as f64, 1))), ("Hinweis".into(), "Belegten Speicher prüft nur die Windows-Speicherdiagnose beim Neustart.".into())], ..Default::default() } } else { TestErg { stufe: 2, kurz: format!("{n} falsche Speicherstellen!"), details: vec![("Was tun".into(), "Wichtige Daten sichern, XMP/EXPO im BIOS ausschalten und erneut testen. Bleiben die Fehler, die Module einzeln prüfen.".into())], ..Default::default() } }) }
                Art::SsdTempo => { let e = ssd_test(vol.ok_or("Das Laufwerk ist nicht mehr da.")?, 1 << 30, f)?; let m = |a: f64, b: f64| format!("Lesen {} MB/s, Schreiben {} MB/s", punkte(a), punkte(b)); Ok(TestErg { wert: Some(e.lesen), kurz: m(e.lesen, e.schreiben), details: vec![("Große Dateien".into(), m(e.lesen, e.schreiben)), ("Viele kleine Zugriffe".into(), m(e.l32, e.s32)), ("Einzelne kleine Zugriffe".into(), m(e.l1, e.s1))], ..Default::default() }) }
                Art::SsdZustand => {
                    let s = crate::hw::ssds().into_iter().find(|s| s.name == z2 || crate::platten::nummer_von(&z2).contains(&s.nr)).ok_or("Dieses Laufwerk gibt seinen Zustand nicht aus.")?;
                    let mut v = vec![("Laufwerk".to_string(), s.name.clone())];
                    if let Some(g) = s.gesund { v.push(("Gesundheit".into(), format!("{g:.0} %"))); }
                    if let Some(t) = s.temp { v.push(("Temperatur".into(), format!("{t:.0} °C"))); }
                    if let Some(h) = s.stunden { v.push(("Betriebsstunden".into(), h.to_string())); }
                    if let Some(w) = s.geschrieben { v.push(("Insgesamt geschrieben".into(), gr_dez(w))); }
                    if let Some(n) = s.fehler { v.push(("Fehler".into(), n.to_string())); }
                    if v.len() < 2 { return Err("Dieses Laufwerk gibt seinen Zustand nicht aus.".into()); }
                    let st = if s.warnung { 2 } else if s.gesund.is_some_and(|g| g < 20.0) || s.temp.is_some_and(|t| t > 70.0) { 1 } else { 0 };
                    Ok(TestErg { stufe: st, kurz: if st == 2 { "Meldet ein Problem, Daten sichern!".into() } else { s.gesund.map(|g| format!("Gesundheit {g:.0} %")).unwrap_or("Keine Warnung".into()) }, details: v, ..Default::default() })
                }
                Art::AkkuZustand => {
                    let a = crate::hw::akku().ok_or("In diesem Rechner steckt kein Akku.")?;
                    let h = if a.neu_wh > 0.0 { a.jetzt_wh / a.neu_wh * 100.0 } else { return Err("Der Akku gibt seine Kapazität nicht aus.".into()) };
                    Ok(TestErg { stufe: if h < 60.0 { 2 } else if h < 80.0 { 1 } else { 0 }, wert: Some(h as f64), kurz: format!("Noch {h:.0} % der ursprünglichen Kapazität"), details: vec![("Volle Ladung".into(), format!("{} Wh, neu waren es {} Wh", zahl(a.jetzt_wh as f64, 1), zahl(a.neu_wh as f64, 1))), ("Ladezyklen".into(), a.zyklen.map(|z| z.to_string()).unwrap_or("unbekannt".into()))], ..Default::default() })
                }
                Art::Latenz => {
                    let e = latenz(sek, f)?;
                    let m = e.treiber.first().map(|t| t.max).unwrap_or(0.0);
                    let wer = e.treiber.first().map(|t| t.name.clone()).unwrap_or_default();
                    Ok(TestErg { stufe: if m < 500.0 { 0 } else if m < 1000.0 { 1 } else { 2 }, kurz: if m < 500.0 { format!("Kein Treiber blockiert länger als {m:.0} µs") } else { format!("{wer} blockiert bis zu {} ms", zahl(m / 1000.0, 1)) },
                        details: e.treiber.iter().take(12).map(|t| (t.name.clone(), format!("{:.0} µs längste Sperre, {} Aufrufe{}", t.max, t.zahl, if treiber_text(&t.name).is_empty() { String::new() } else { format!(" · {}", treiber_text(&t.name)) }))).collect(), ..Default::default() })
                }
            }
        });
        self.lauf = Some(Lauf { art, ziel, job, start: Instant::now() });
    }
    pub fn takt(&mut self, g: &mut Gemeinsam) {
        if !self.geladen { self.geladen = true; if let Some(v) = std::fs::read(ablage()).ok().and_then(|b| serde_json::from_slice(&b).ok()) { self.alt = v; } }
        if let Some(r) = self.lauf.as_ref().and_then(|l| l.job.fertig()) {
            let l = self.lauf.take().unwrap();
            match r {
                Ok(mut e) => {
                    e.zeit = jetzt();
                    e.art = Some(l.art);
                    e.ziel = l.ziel.clone();
                    if let (Some(w), Some(a)) = (e.wert, self.letztes(l.art, &l.ziel)) { if l.art != Art::AkkuZustand { if let Some(v) = vergleich(w, a) { e.details.push(("Vergleich".into(), v)); } } }
                    log(&format!("Test {}: {} {:?}", l.art.name(), e.kurz, e.details));
                    self.alt.push(e.clone());
                    if self.alt.len() > 400 { self.alt.drain(..100); }
                    if let Ok(b) = serde_json::to_vec_pretty(&self.alt) { let _ = std::fs::write(ablage(), b); }
                    if let Some((_, v)) = &mut self.runde { v.push(e); } else { self.zeigt = Some(e); }
                }
                Err(e) => {
                    let ab = e.starts_with("Abgebrochen");
                    if ab { self.wartet.clear(); }
                    if let Some((_, v)) = self.runde.as_mut().filter(|_| !ab) { v.push(TestErg { art: Some(l.art), ziel: l.ziel.clone(), stufe: 1, kurz: format!("ausgelassen: {e}"), ..Default::default() }); } else { self.fehler = Some((l.art.name().into(), e)); }
                }
            }
        }
        if self.lauf.is_none() { if let Some(a) = self.wartet.pop_front() { self.starten(a, g); } }
    }
    pub fn frei(&self) -> bool { self.lauf.is_none() && self.wartet.is_empty() }
    /// Alle Tests nacheinander einreihen
    pub fn alles(&mut self, d: &crate::live::Daten) {
        if !self.frei() { return; }
        let gn = d.gpus.iter().find(|x| x.nvidia).or(d.gpus.first()).map(|x| x.name.clone());
        let mut los: Vec<Auftrag> = vec![(Art::CpuTempo, String::new()), (Art::RamTempo, String::new()), (Art::RamFehler, String::new())];
        for v in d.volumen.iter().take(2) { los.push((Art::SsdTempo, v.pfad.clone())); los.push((Art::SsdZustand, v.pfad.clone())); }
        if let Some(n) = &gn { los.push((Art::GpuTempo, n.clone())); if d.gpus.iter().any(|x| &x.name == n && x.vram.is_some()) { los.push((Art::GpuSpeicher, n.clone())); } }
        if d.akku.is_some() { los.push((Art::AkkuZustand, String::new())); }
        los.push((Art::VolleLast, String::new()));
        los.push((Art::Latenz, String::new()));
        self.runde = Some((los.len(), vec![]));
        self.wartet.extend(los);
    }
    /// Die neuesten Ergebnisse eines Bauteils in Worten
    pub fn letzte(&self, t: Teil) -> Vec<String> {
        let mut v: Vec<(Art, String)> = vec![];
        let mut aus = vec![];
        for e in self.alt.iter().rev() {
            let Some(a) = e.art.filter(|a| a.teil() == t) else { continue };
            if v.contains(&(a, e.ziel.clone())) { continue; }
            v.push((a, e.ziel.clone()));
            let tag: Vec<&str> = e.zeit.split(' ').next().unwrap_or("").split('-').collect();
            aus.push(format!("{}{}: {}{}{}", a.name().split(": ").last().unwrap_or(""), if e.ziel.len() == 3 { format!(" {}", &e.ziel[..2]) } else { String::new() }, e.kurz, e.details.iter().find(|d| d.0 == "Vergleich").map(|d| format!(", {}", d.1)).unwrap_or_default(), if tag.len() == 3 { format!(" ({}.{}.)", tag[2], tag[1]) } else { String::new() }));
            if aus.len() == 4 { break; }
        }
        aus
    }
    /// Tests für das ganze System auf der Startseite von „Mein PC“
    pub fn gesamt(&mut self, ui: &mut Ui, d: &crate::live::Daten) {
        let (frei, mut los) = (self.frei(), vec![]);
        self.kacheln(ui, d, None, frei, &mut los, Teil::Alle);
        self.wartet.extend(los);
    }
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam, teil: Option<Teil>) {
        let d = sperre(&g.live.d).clone();
        let frei = self.frei();
        let gn = d.gpus.iter().find(|x| x.nvidia).or(d.gpus.first()).map(|x| x.name.clone());
        let mut los: Vec<Auftrag> = vec![];
        ui.horizontal(|ui| {
            if ui.button("Dauer und Umfang …").clicked() { self.optionen = !self.optionen; }
            if ui.button(if self.verlauf { "Frühere ausblenden" } else { "Frühere Ergebnisse" }).clicked() { self.verlauf = !self.verlauf; }
        });
        if self.optionen { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            Grid::new("opt").num_columns(3).spacing([14.0, 8.0]).show(ui, |ui| {
                ui.label("Dauerlast"); ui.add(Slider::new(&mut self.min, 1..=60).suffix(" Min.")); leise(ui, format!("bricht bei CPU {:.0} °C oder Grafikkarte {:.0} °C ab, änderbar in den Einstellungen", g.opt.temp_limit, g.opt.limit_gpu)); ui.end_row();
                ui.label("Arbeitsspeicher"); let mut auto = self.ram_gb == 0.0; ui.horizontal(|ui| { if ui.checkbox(&mut auto, "automatisch").changed() { self.ram_gb = if auto { 0.0 } else { 4.0 }; } if !auto { ui.add(Slider::new(&mut self.ram_gb, 0.5..=(d.ram_ges >> 30).max(2) as f32).step_by(0.5).suffix(" GB")); } }); ui.add(Slider::new(&mut self.runden, 6..=60).suffix(" Durchgänge")); ui.end_row();
                ui.label("Latenz"); ui.add(Slider::new(&mut self.lat_sek, 15..=600).suffix(" s")); leise(ui, "dabei am besten Musik oder ein Video laufen lassen"); ui.end_row();
            });
            if ui.button("Arbeitsspeicher beim Neustart gründlich prüfen …").on_hover_text("Öffnet die Windows-Speicherdiagnose").clicked() { let _ = still(sys32("mdsched.exe")).spawn(); }
        }); }
        self.laufend(ui, &d, g);
        self.ergebnis(ui, teil);
        if self.verlauf { self.fruehere(ui, teil); }
        self.kacheln(ui, &d, gn, frei, &mut los, teil.unwrap_or(Teil::Alle));
        self.wartet.extend(los);
        if self.lauf.is_some() { ui.ctx().request_repaint_after(Duration::from_millis(200)); }
    }
    pub fn laufend(&mut self, ui: &mut Ui, d: &crate::live::Daten, g: &Gemeinsam) {
        if self.lauf.is_some() { ui.ctx().request_repaint_after(Duration::from_millis(200)); }
        let Some(l) = &self.lauf else { return };
        let c = akzent(ui);
        Frame::new().fill(kartenfarbe(ui)).stroke(Stroke::new(2.0, c)).corner_radius(11).inner_margin(Margin::same(14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.set_width(ui.available_width() - 130.0);
                    ui.label(fett(format!("{} läuft{}", l.art.name(), match &self.runde { Some((n, v)) => format!(" · Test {} von {n}", v.len() + 1), None => String::new() }), 16.0));
                    let s = l.start.elapsed().as_secs();
                    leise(ui, if l.art.last() { format!("{}:{:02} von {}:00 Minuten, bricht ab {}", s / 60, s % 60, if self.runde.is_some() { 3 } else { self.min }, match l.art { Art::CpuLast => format!("bei {:.0} °C", g.opt.temp_limit), Art::GpuLast => format!("bei {:.0} °C", g.opt.limit_gpu), _ => format!("bei CPU {:.0} °C oder Grafik {:.0} °C", g.opt.temp_limit, g.opt.limit_gpu) }) } else { sperre(&l.job.p.text).clone() });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if rot(ui, true, "Beenden").clicked() { l.job.p.stopp.store(true, Relaxed); });
            });
            if let Some(a) = *sperre(&l.job.p.anteil) { balken(ui, a, ui.available_width(), 7.0, c); }
            if !(l.art.last() || matches!(l.art, Art::GpuSpeicher | Art::GpuTempo | Art::CpuTempo)) { return; }
            let gi = d.gpus.iter().position(|x| x.name == l.ziel).or(d.gpus.iter().position(|x| x.nvidia)).unwrap_or(0);
            let grafik = matches!(l.art, Art::GpuLast | Art::GpuSpeicher | Art::GpuTempo);
            let k = d.gpus.get(gi);
            let o = |x: Option<String>| x.unwrap_or("–".into());
            let w: Vec<(&str, String)> = if grafik { vec![("Temperatur", o(k.and_then(|k| k.temp).map(|t| format!("{t:.0} °C")))), ("Leistung", o(k.and_then(|k| k.watt).map(|w| format!("{w:.0} W")))), ("Takt", o(k.and_then(|k| k.takt).map(|t| format!("{} MHz", punkte(t as f64))))), ("Auslastung", o(k.map(|k| format!("{:.0} %", k.last))))] }
                else { let mut v = vec![("Prozessor", o(d.cpu_temp.map(|t| format!("{t:.0} °C")))), ("Leistung", o(d.cpu_watt.map(|w| format!("{w:.0} W")))), ("Takt", if d.mhz > 0 { format!("{} GHz", zahl(d.mhz as f64 / 1000.0, 2)) } else { "–".into() })]; if l.art == Art::VolleLast { v.push(("Grafikkarte", o(k.and_then(|k| k.temp).map(|t| format!("{t:.0} °C"))))); } else { v.push(("Auslastung", format!("{:.0} %", d.cpu))); } v };
            let b = spaltenbreite(ui, 4);
            ui.horizontal(|ui| for (t, x) in &w { wert(ui, b, t, x); });
            if l.art == Art::CpuLast && d.cpu_temp.is_none() { hinweis(ui, MITTEL, "Rigly sieht gerade keine CPU-Temperatur und kann deshalb nicht bei Hitze abbrechen. Der Prozessor schützt sich zwar selbst, besser ist es, zuerst unter „Mein PC“, „CPU“ den Sensortreiber einzurichten."); }
            let leer = Default::default();
            let (last, temp) = if grafik { d.v.gpus.get(gi).map(|x| (&x.0, &x.1)).unwrap_or((&leer, &leer)) } else { (&d.v.cpu, &d.v.cpu_temp) };
            kurve(ui, &[(last, BLAU), (temp, SCHLECHT)], 110.0, vec2(ui.available_width(), 100.0));
            leise(ui, "blau: Auslastung, rot: Temperatur, letzte 2 Minuten");
        });
        ui.add_space(4.0);
    }
    /// Auf einer Bauteil-Seite nur, was dazu gehört
    pub fn ergebnis(&mut self, ui: &mut Ui, teil: Option<Teil>) {
        if let Some((n, e)) = &self.fehler { fehler(ui, &format!("{n}: {e}")); }
        let fertig = self.runde.is_some() && self.lauf.is_none() && self.wartet.is_empty();
        let mut zu = false;
        if let Some((_, v)) = self.runde.as_ref().filter(|r| fertig && !r.1.is_empty()) {
            karte(ui, |ui| {
                ui.set_width(ui.available_width());
                let s = v.iter().map(|e| e.stufe).max().unwrap_or(0);
                ui.horizontal(|ui| { ui.label(fett(match s { 0 => "Alles getestet, alles gut", 1 => "Alles getestet, ein paar Dinge sind auffällig", _ => "Es gab Fehler" }, 16.0)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button("Schließen").clicked() { zu = true; }); });
                for e in v { ui.horizontal(|ui| { let (y, c) = [(Sym::Haken, GUT), (Sym::Warnung, MITTEL), (Sym::Warnung, SCHLECHT)][e.stufe.min(2) as usize]; sym_ui(ui, y, 16.0, c); ui.allocate_ui_with_layout(vec2(250.0, 20.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(250.0); ui.label(fett(format!("{}{}", e.art.map(|a| a.name()).unwrap_or(""), if e.ziel.len() == 3 { format!(" {}", &e.ziel[..2]) } else { String::new() }), 14.0)); }); ui.add(Label::new(&e.kurz).wrap()); }); }
            });
            ui.add_space(4.0);
        }
        if zu || self.runde.as_ref().is_some_and(|r| fertig && r.1.is_empty()) { self.runde = None; }
        let mut zu = false;
        if let Some(e) = self.zeigt.as_ref().filter(|e| teil.is_none() || e.art.map(|a| a.teil()) == teil) { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { let (t, c) = stufe_text(e.stufe); ui.label(fett(e.art.map(|a| a.name()).unwrap_or(""), 16.0)); marke(ui, t, c); leise(ui, &e.kurz); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button("Schließen").clicked() { zu = true; }); });
            for (n, w) in &e.details { zeile(ui, n, w); }
        }); ui.add_space(4.0); }
        if zu { self.zeigt = None; }
    }
    pub fn fruehere(&mut self, ui: &mut Ui, teil: Option<Teil>) {
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Frühere Ergebnisse", 16.0));
            if self.alt.is_empty() { leise(ui, "Noch keine. Sobald ein Test fertig ist, steht er hier."); }
            let mut z = None;
            ScrollArea::vertical().max_height(230.0).auto_shrink([false, true]).show(ui, |ui| Grid::new("alt").num_columns(4).striped(true).spacing([24.0, 6.0]).show(ui, |ui| for e in self.alt.iter().rev().filter(|e| teil.is_none() || e.art.map(|a| a.teil()) == teil).take(150) {
                leise(ui, e.zeit.get(..16).unwrap_or(&e.zeit).replacen('.', ":", 1));
                if ui.add(Label::new(e.art.map(|a| a.name()).unwrap_or("")).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked() { z = Some(e.clone()); }
                let (t, c) = stufe_text(e.stufe); marke(ui, t, c);
                ui.label(format!("{}{}", if e.ziel.len() == 3 { format!("{} ", &e.ziel[..2]) } else { String::new() }, e.kurz));
                ui.end_row();
            }));
            if z.is_some() { self.zeigt = z; }
        });
        ui.add_space(4.0);
    }
    fn kacheln(&mut self, ui: &mut Ui, d: &crate::live::Daten, gn: Option<String>, frei: bool, los: &mut Vec<Auftrag>, teil: Teil) {
        struct K { b: Bild, t: String, u: String, ziel: String, z: Vec<String>, k: Vec<(&'static str, Art)> }
        let mut v = vec![K { b: Bild::Cpu, t: "Prozessor".into(), u: d.cpu_name.clone(), ziel: String::new(), z: vec![], k: vec![("Tempo", Art::CpuTempo), ("Dauerlast", Art::CpuLast)] }];
        for g in d.gpus.iter().filter(|g| Some(&g.name) == gn.as_ref()).chain(d.gpus.iter().filter(|g| Some(&g.name) != gn.as_ref())) { let mut k = vec![("Tempo", Art::GpuTempo), ("Dauerlast", Art::GpuLast)]; if g.nvidia { k.push(("Speicher", Art::GpuSpeicher)); } v.push(K { b: Bild::Gpu, t: "Grafikkarte".into(), u: g.name.clone(), ziel: g.name.clone(), z: vec![], k }); }
        v.push(K { b: Bild::Ram, t: "Arbeitsspeicher".into(), u: gib(d.ram_ges), ziel: String::new(), z: vec![], k: vec![("Tempo", Art::RamTempo), ("Fehler suchen", Art::RamFehler)] });
        for (i, x) in d.volumen.iter().enumerate() { let s = if d.ssds.len() == 1 { d.ssds.first() } else { d.ssds.get(i) }; v.push(K { b: if s.is_none_or(|s| s.art == "NVMe") { Bild::Nvme } else if s.is_some_and(|s| s.art == "USB") { Bild::Stick } else { Bild::Ssd }, t: format!("Laufwerk ({})", x.pfad.trim_end_matches('\\')), u: format!("{}{}", if x.name.is_empty() { String::new() } else { format!("{}, ", x.name) }, gr(x.ges)), ziel: x.pfad.clone(), z: vec![], k: vec![("Tempo", Art::SsdTempo), ("Zustand", Art::SsdZustand)] }); }
        if let Some(a) = &d.akku { v.push(K { b: Bild::Akku, t: "Akku".into(), u: format!("{} Wh{}", zahl(a.neu_wh as f64, 0), a.zyklen.map(|z| format!(", {z} Ladezyklen")).unwrap_or_default()), ziel: String::new(), z: if a.neu_wh > 0.0 { vec![format!("Noch {:.0} % der ursprünglichen Kapazität", a.jetzt_wh / a.neu_wh * 100.0)] } else { vec![] }, k: vec![("Zustand", Art::AkkuZustand)] }); }
        v.push(K { b: Bild::Laptop, t: "Gesamtsystem".into(), u: "Prozessor und Grafikkarte zusammen".into(), ziel: String::new(), z: vec![], k: vec![("Latenz", Art::Latenz), ("Volle Last", Art::VolleLast)] });
        v.retain(|k| k.k[0].1.teil() == teil);
        let b = spaltenbreite(ui, if teil == Teil::Alle { 2 } else { 3 });
        let hoch = if teil == Teil::Alle { 206.0 } else { 232.0 };
        for reihe in v.chunks(3) { ui.horizontal(|ui| for k in reihe {
            let laeuft = self.lauf.as_ref().filter(|l| l.ziel == k.ziel && k.k.iter().any(|x| x.1 == l.art)).map(|l| l.art);
            let (r, _) = ui.allocate_exact_size(vec2(b, hoch), Sense::hover());
            let ak = akzent(ui);
            let st = if laeuft.is_some() { Stroke::new(2.0, ak) } else { ui.visuals().widgets.noninteractive.bg_stroke };
            ui.painter().rect(r, 11.0, kartenfarbe(ui), st, StrokeKind::Inside);
            let mut u = ui.new_child(UiBuilder::new().max_rect(r.shrink(14.0)).layout(Layout::top_down(Align::LEFT)));
            u.set_clip_rect(r.intersect(ui.clip_rect()));
            let ui = &mut u;
            ui.spacing_mut().item_spacing.y = 3.0;
            let erg: Vec<&TestErg> = k.k.iter().filter_map(|x| self.letztes(x.1, &k.ziel)).collect();
            ui.horizontal(|ui| {
                bild_ui(ui, k.b, vec2(100.0, 60.0));
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| match (laeuft, erg.iter().map(|e| e.stufe).max()) { (Some(_), _) => marke(ui, "läuft gerade", ak), (_, None) => marke(ui, "noch nicht getestet", schwach(ui)), (_, Some(s)) => { let (t, c) = stufe_text(s); marke(ui, t, c) } });
            });
            ui.label(fett(&k.t, 15.5));
            let c = schwach(ui);
            ui.add(Label::new(RichText::new(&k.u).size(13.0).color(c)).truncate());
            ui.add_space(3.0);
            let mut z: Vec<String> = k.z.clone();
            for e in &erg { if e.art == Some(Art::AkkuZustand) { continue; } let v = e.details.iter().find(|d| d.0 == "Vergleich").map(|d| format!(", {}", d.1)).unwrap_or_default(); z.push(format!("{}{}{v}", if matches!(e.art, Some(Art::CpuTempo | Art::GpuTempo)) { "Tempo " } else if e.art == Some(Art::GpuSpeicher) { "Speicher: " } else { "" }, e.kurz)); }
            for t in z.iter().take(3) { ui.add(Label::new(RichText::new(t).size(12.5)).truncate()).on_hover_text(t); }
            let mut unten = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.left() + 14.0, r.bottom() - 46.0), r.max - vec2(14.0, 12.0))).layout(Layout::left_to_right(Align::Center)));
            for (t, a) in &k.k {
                let kn = if laeuft == Some(*a) { haupt_an(&mut unten, false, t) } else { unten.add_enabled(frei, Button::new(*t)) };
                if kn.clicked() { self.runde = None; los.push((*a, k.ziel.clone())); }
            }
        }); }
        if teil != Teil::Alle { leise(ui, "Die Punkte sind nur mit deinen eigenen früheren Werten vergleichbar, nicht mit anderen Programmen."); }
    }
}
fn stufe_text(s: u8) -> (&'static str, Color32) { match s { 0 => ("alles gut", GUT), 1 => ("auffällig", MITTEL), _ => ("Fehler", SCHLECHT) } }

#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> { vec![("CPU-Tempo", cpu_tempo(1.0, &Fortschritt::neu()).map(|x| format!("{x:?}"))), ("RAM-Tempo", ram_tempo(&Fortschritt::neu()).map(|x| format!("{x:?}"))), ("Latenz", latenz(6, &Fortschritt::neu()).map(|e| format!("{} Treiber {:?}", e.treiber.len(), e.treiber.iter().take(6).collect::<Vec<_>>())))] }
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ram_findet_fehler() {
        let mut v = vec![0u64; 3_000_000];
        assert_eq!(ram_pruefen(&mut v, &Fortschritt::neu(), 8, None), 0);
        assert_eq!(ram_pruefen(&mut v, &Fortschritt::neu(), 8, Some(2_999_999)), 8, "ein gekipptes Bit je Durchgang");
    }
    #[test]
    fn vergleichen() {
        let a = TestErg { zeit: "2026-11-12 10.00.00".into(), wert: Some(100.0), ..Default::default() };
        assert_eq!(vergleich(103.0, &a).unwrap(), "3 % schneller als am 12.11.2026");
        assert_eq!(vergleich(90.0, &a).unwrap(), "10 % langsamer als am 12.11.2026");
        assert_eq!(vergleich(101.0, &a).unwrap(), "gleich schnell wie am 12.11.2026");
        assert!(vergleich(5.0, &TestErg::default()).is_none());
        assert_eq!((punkte(12150.4), punkte(8.0), punkte(1005.0)), ("12.150".into(), "8".into(), "1.005".into()));
    }
    #[test]
    fn tempo_messbar() {
        let f = Fortschritt::neu();
        let (a, e) = cpu_tempo(0.3, &f).unwrap();
        assert!(e > 0.0 && a > e * 0.8, "{a} {e}");
        let (l, k, n) = ram_tempo(&f).unwrap();
        assert!(l > 0.5 && k > 0.2 && n > 1.0 && n < 2000.0, "{l} {k} {n}");
    }
    #[test]
    fn last_bewerten() {
        assert_eq!(last_erg(&LastErg { cpu: true, max: Some(80.0), ..Default::default() }).stufe, 0);
        assert_eq!(last_erg(&LastErg { cpu: true, fehler: 1, ..Default::default() }).stufe, 2);
        assert_eq!(last_erg(&LastErg { cpu: true, akku_hilft: 9.0, gpu: Some(Default::default()), ..Default::default() }).stufe, 1);
    }
    #[test]
    fn rechnung_ist_wiederholbar() { let a = rechnen(); assert!((0..20).all(|_| rechnen() == a)); }
    #[test]
    fn latenz_auswerten() {
        let mut s = Sammler { adr: HashMap::new(), freq: 10_000_000.0 };
        let d = |a: i64, r: u64| { let mut v = a.to_le_bytes().to_vec(); v.extend(r.to_le_bytes()); v.push(0); v };
        meldung(&mut s, 68, 1500, &d(1000, 0x2050)); // 500 Ticks = 50 µs
        meldung(&mut s, 67, 3000, &d(1000, 0x2060)); // 200 µs
        meldung(&mut s, 10, 9000, &d(1000, 0x2060)); // andere Meldung
        meldung(&mut s, 68, 100, &d(1000, 0x5000)); // Uhr rückwärts
        meldung(&mut s, 68, 1500, &[0; 4]);
        let v = zuordnen(&s.adr, &[(0x1000, "a.sys".into()), (0x2000, "b.sys".into()), (0x9000, "c.sys".into())]);
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].name.as_str(), v[0].max.round(), v[0].summe.round(), v[0].zahl), ("b.sys", 200.0, 250.0, 2));
    }
    #[test]
    fn ssd_lauf() {
        let v = crate::live::volumen().into_iter().find(|v| v.pfad.starts_with('C')).unwrap();
        let p = v.pfad.clone();
        let e = ssd_test(v, 32 << 20, &Fortschritt::neu()).unwrap();
        assert!(e.lesen > 1.0 && e.s1 > 0.0, "{e:?}");
        assert!(!std::fs::read_dir(&p).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with("Rigly-Speed")), "Testdatei bleibt liegen");
    }
    #[test]
    fn grafik_nur_wenn_sicher() {
        use crate::live::*;
        let d = |t, netz| Daten { gpus: vec![Gpu { temp: t, ..Default::default() }], akku: Some(Akku { netz, ..Default::default() }), ..Default::default() };
        assert!(gpu_halt(&d(Some(60.0), true), 0, 87.0).is_none());
        for (x, i) in [(d(None, true), 0), (d(Some(60.0), false), 0), (d(Some(87.0), true), 0), (d(Some(60.0), true), 1)] { assert!(gpu_halt(&x, i, 87.0).is_some()); }
        let live = Live { d: Arc::new(Mutex::new(d(None, true))), sensor_neu: Default::default(), werte_neu: Default::default(), helfer: Default::default() };
        assert!(stress(live, Plan { cpu: false, gpu: Some((0, "x".into())), minuten: 1, limit: 90.0, limit_gpu: 87.0 }, &Fortschritt::neu()).is_err());
        assert_eq!(vram_frei(&Gpu { vram: Some((2 << 30, 8 << 30)), ..Default::default() }).unwrap(), 5.3);
    }
    #[test]
    fn stress_bricht_bei_hitze_ab() {
        let live = Live { d: Default::default(), sensor_neu: Default::default(), werte_neu: Default::default(), helfer: Default::default() };
        let l2 = live.clone();
        std::thread::spawn(move || for i in 0..40 { { let mut d = sperre(&l2.d); d.takt = i; d.cpu_temp = Some(60.0 + i as f32 * 5.0); } std::thread::sleep(Duration::from_millis(200)); });
        let e = stress(live, Plan { cpu: true, gpu: None, minuten: 1, limit: 90.0, limit_gpu: 87.0 }, &Fortschritt::neu()).unwrap();
        assert!(e.grund.contains("Temperatur") && e.sek < 20.0 && e.fehler == 0, "{}", e.grund);
    }
}
