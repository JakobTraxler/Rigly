//! Tests: SSD-Geschwindigkeit, Arbeitsspeicher, Dauerlast, Latenz (DPC/ISR über die Windows-Kernelaufzeichnung).
use crate::live::{Live, Volumen};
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
struct Puffer(*mut u8, std::alloc::Layout);
unsafe impl Send for Puffer {}
impl Puffer {
    /// auf 4096 Byte ausgerichtet, sonst lehnt Windows ungepufferte Zugriffe ab
    fn neu(n: usize, saat: u64) -> Self {
        let l = std::alloc::Layout::from_size_align(n, 4096).unwrap();
        let p = unsafe { std::alloc::alloc(l) };
        if p.is_null() { std::alloc::handle_alloc_error(l) }
        let mut s = Self(p, l);
        // Zufallsdaten, damit komprimierende Controller nicht schummeln
        let mut x = saat | 1;
        for c in s.alles().chunks_exact_mut(8) { x ^= x << 13; x ^= x >> 7; x ^= x << 17; c.copy_from_slice(&x.to_le_bytes()); }
        s
    }
    fn alles(&mut self) -> &mut [u8] { unsafe { std::slice::from_raw_parts_mut(self.0, self.1.size()) } }
}
impl Drop for Puffer { fn drop(&mut self) { unsafe { std::alloc::dealloc(self.0, self.1) } } }
struct Weg(PathBuf);
impl Drop for Weg { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }
fn ssd_test(v: Volumen, gross: u64, f: &Fortschritt) -> Erg<SsdErg> {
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
fn ram_test(gb: f32, runden: usize, f: &Fortschritt) -> Erg<(u64, f32)> {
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
fn rechnen() -> u64 {
    if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") { unsafe { rechnen_avx() } } else { rechnen_kern() }
}
/// Was belastet wird und wann Schluss ist
#[derive(Clone)]
pub struct Plan { cpu: bool, gpu: Option<(usize, String)>, minuten: u32, limit: f32, limit_gpu: f32 }
/// Warum die Grafikkarte gerade nicht belastet werden darf
fn gpu_halt(d: &crate::live::Daten, i: usize, limit: f32) -> Option<String> {
    let Some(g) = d.gpus.get(i) else { return Some("Die Grafikkarte ist nicht mehr da".into()) };
    if d.akku.as_ref().is_some_and(|a| !a.netz) { return Some("Das Netzteil ist nicht angesteckt".into()); }
    match g.temp { None => Some("Die Karte liefert keine Temperatur".into()), Some(t) if t >= limit => Some(format!("Temperaturgrenze der Grafikkarte von {limit:.0} °C erreicht")), _ => None }
}
fn stress(live: Live, p: Plan, f: &Fortschritt) -> Erg<LastErg> {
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
        let d = { let d = sperre(&live.d); (d.cpu_temp, d.mhz, d.temp_grob, d.takt, d.gpus.get(p.gpu.as_ref().map(|g| g.0).unwrap_or(0)).cloned(), p.gpu.as_ref().and_then(|g| gpu_halt(&d, g.0, p.limit_gpu)), d.bilanz) };
        let (t, m) = (d.0, d.1);
        if d.3 != takt {
            takt = d.3;
            if let Some(t) = t { e.max = Some(e.max.unwrap_or(0.0).max(t)); heiss = if t >= p.limit { heiss + 1 } else { 0 }; }
            e.grob = d.2;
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
fn vram_frei(g: &crate::live::Gpu) -> Option<f32> { g.vram.map(|(b, n)| (n.saturating_sub(b) as f32 / (1u64 << 30) as f32 - 0.7).max(0.0)) }

// ------------------------------------------------------------------ Latenz
#[derive(Clone, Default, Debug)]
pub struct Treiberzeit { pub name: String, pub max: f64, pub summe: f64, pub zahl: u64 }
#[derive(Clone, Default)]
pub struct LatErg { pub treiber: Vec<Treiberzeit>, pub sek: f64 }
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
fn recht(name: &str) {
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
    Ok(LatErg { treiber: zuordnen(&s.adr, &treiber_adressen()), sek: start.elapsed().as_secs_f64() })
}
fn treiber_text(n: &str) -> &'static str {
    let n = n.to_lowercase();
    let p = |x: &str| n.starts_with(x);
    if p("nvlddmkm") { "NVIDIA-Grafik" } else if p("igdkmd") { "Intel-Grafik" } else if p("amdkmdag") { "AMD-Grafik" } else if p("dxgkrnl") || p("dxgmms") { "Windows-Grafik" } else if p("ndis") || p("tcpip") { "Netzwerk" }
    else if p("netwtw") || p("mtkwl") || p("rtwlan") || p("qcwlan") { "WLAN" } else if p("storport") || p("stornvme") || p("iastor") { "Laufwerke" } else if p("acpi") { "Energieverwaltung / BIOS" } else if p("usbxhci") || p("ucx") { "USB" }
    else if p("hdaudbus") || p("portcls") || p("rtkvhd") { "Ton" } else if p("ntoskrnl") { "Windows-Kern" } else if p("wdf01000") { "Treiber-Rahmen (mehrere Geräte)" } else if p("pawnio") { "Sensortreiber von Rigly" } else { "" }
}

// ------------------------------------------------------------------ Seite
pub struct SeiteTests {
    tab: usize,
    lw: usize,
    ssd: Laden<SsdErg>,
    gb: f32,
    runden: usize,
    ram: Laden<(u64, f32)>,
    min: u32,
    last: Laden<LastErg>,
    ziel: u8,
    karte: Option<usize>,
    vram: Laden<(u64, u64)>,
    vram_gb: f32,
    vram_runden: u32,
    lat: Laden<LatErg>,
    lat_sek: u64,
}
impl Default for SeiteTests {
    fn default() -> Self { Self { tab: 0, lw: 0, ssd: Default::default(), gb: 0.0, runden: 8, ram: Default::default(), min: 10, last: Default::default(), ziel: 0, karte: None, vram: Default::default(), vram_gb: 0.0, vram_runden: 16, lat: Default::default(), lat_sek: 60 } }
}
impl SeiteTests {
    fn kartenwahl(&mut self, ui: &mut Ui, d: &crate::live::Daten) {
        if self.karte.is_none_or(|k| k >= d.gpus.len()) { self.karte = d.gpus.iter().position(|g| g.nvidia).or((!d.gpus.is_empty()).then_some(0)); }
        let Some(mut i) = self.karte else { return };
        if d.gpus.len() > 1 { ui.horizontal(|ui| { ui.label("Karte"); ComboBox::from_id_salt("karte").selected_text(&d.gpus[i].name).width(300.0).show_ui(ui, |ui| for (j, g) in d.gpus.iter().enumerate() { ui.selectable_value(&mut i, j, &g.name); }); }); }
        if self.karte != Some(i) { self.karte = Some(i); self.vram_gb = 0.0; }
    }
    pub fn stopp(&mut self) {
        for p in [self.ssd.job.as_ref().map(|j| &j.p), self.ram.job.as_ref().map(|j| &j.p), self.last.job.as_ref().map(|j| &j.p), self.lat.job.as_ref().map(|j| &j.p), self.vram.job.as_ref().map(|j| &j.p)].into_iter().flatten() { p.stopp.store(true, Relaxed); }
        // Testdatei und Kernelaufzeichnung sauber abschließen
        for _ in 0..40 {
            self.ssd.pruef(); self.lat.pruef(); self.last.pruef(); self.ram.pruef(); self.vram.pruef();
            if !(self.ssd.laeuft() || self.lat.laeuft() || self.last.laeuft() || self.vram.laeuft()) { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    #[cfg(feature = "demo")]
    pub fn demo_tab(&mut self, n: u8) { self.tab = n as usize; self.ziel = 2; if self.last.da.is_none() { self.last.da = Some(LastErg { cpu: true, sek: 600.0, max: Some(91.0), takt_min: 3100, takt_start: 4600, grund: "Zeit abgelaufen".into(), akku_hilft: 12.0, gpu: Some(GpuErg { name: "NVIDIA GeForce RTX 5060 Laptop GPU".into(), max: Some(78.0), watt: Some(99.0), takt_max: 2430, takt_min: 2050, ..Default::default() }), ..Default::default() }); } }
    #[cfg(feature = "demo")]
    pub fn demo(&mut self) { self.ssd.da = Some(SsdErg { lesen: 6820.0, schreiben: 5310.0, l32: 2950.0, s32: 2410.0, l1: 78.0, s1: 214.0 }); }
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Tests", "Wie schnell und wie stabil ist der Rechner?");
        reiter(ui, &mut self.tab, &[(0, "SSD-Geschwindigkeit"), (1, "Arbeitsspeicher"), (2, "Dauerlast"), (4, "Grafikspeicher"), (3, "Latenz")]);
        self.ssd.pruef(); self.ram.pruef(); self.last.pruef(); self.lat.pruef(); self.vram.pruef();
        let frei = !(self.vram.laeuft() || self.ssd.laeuft() || self.ram.laeuft() || self.last.laeuft() || self.lat.laeuft());
        let d = sperre(&g.live.d).clone();
        for (i, p, n) in [(0, self.ssd.job.as_ref().map(|j| &j.p), "SSD-Test"), (1, self.ram.job.as_ref().map(|j| &j.p), "RAM-Test"), (2, self.last.job.as_ref().map(|j| &j.p), "Dauerlast"), (3, self.lat.job.as_ref().map(|j| &j.p), "Latenzmessung"), (4, self.vram.job.as_ref().map(|j| &j.p), "Grafikspeicher-Test")] {
            if let Some(p) = p.filter(|_| i != self.tab) { leise(ui, format!("Im Hintergrund läuft noch: {n}")); warten(ui, p); }
        }
        match self.tab {
            0 => {
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    leise(ui, "Schreibt eine Testdatei von 1 GB, misst und löscht sie wieder. Dauert etwa 25 Sekunden.");
                    ui.horizontal(|ui| {
                        let n = d.volumen.get(self.lw).map(|v| format!("{} {}", v.pfad.trim_end_matches('\\'), v.name)).unwrap_or_default();
                        ComboBox::from_id_salt("vol").selected_text(n).width(180.0).show_ui(ui, |ui| for (i, v) in d.volumen.iter().enumerate() { ui.selectable_value(&mut self.lw, i, format!("{} {}", v.pfad.trim_end_matches('\\'), v.name)); });
                        if haupt_an(ui, frei && d.volumen.get(self.lw).is_some(), "Test starten").clicked() { let v = d.volumen[self.lw].clone(); self.ssd.da = None; self.ssd.start(move |f| ssd_test(v, 1 << 30, f)); }
                    });
                    if let Some(j) = &self.ssd.job { warten(ui, &j.p); }
                });
                if let Some(f) = &self.ssd.fehler { hinweis(ui, MITTEL, f); }
                if let Some(e) = &self.ssd.da {
                    let ak = akzent(ui);
                    karte(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (t, i, l, s, max, io) in [("Am Stück", "große Dateien kopieren", e.lesen, e.schreiben, 7500.0, false), ("Viele kleine Zugriffe", "mehrere Programme gleichzeitig", e.l32, e.s32, 3500.0, true), ("Einzelne kleine Zugriffe", "Programme starten, Windows im Alltag", e.l1, e.s1, 300.0, true)] {
                            ui.label(fett(t, 15.0));
                            leise(ui, i);
                            for (n, w, c) in [("Lesen", l, ak), ("Schreiben", s, BLAU)] { ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(vec2(80.0, 20.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(80.0); ui.label(n); });
                                let b = (ui.available_width() - 260.0).max(80.0);
                                balken(ui, (w / max) as f32, b, 12.0, c);
                                ui.label(fett(format!("{w:.0} MB/s"), 14.5));
                                if io { leise(ui, format!("{:.0} Tsd. Zugriffe/s", w * 1e6 / 4096.0 / 1000.0)); }
                            }); }
                            ui.add_space(6.0);
                        }
                    });
                }
            }
            1 => {
                let platz = ((d.ram_ges.saturating_sub(d.ram_belegt)) as f32 / (1u64 << 30) as f32 - 1.5).max(0.5);
                let platz = if self.ram.laeuft() { self.gb } else { platz };
                if self.gb == 0.0 { self.gb = (platz * 0.6).max(0.5).round().max(0.5); }
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    leise(ui, "Beschreibt freien Arbeitsspeicher mit Mustern und liest sie zurück. Schon ein einziger Fehler bedeutet: RAM, Übertaktung oder XMP-Profil prüfen.");
                    ui.add_enabled_ui(frei, |ui| ui.horizontal(|ui| { ui.label("Größe"); ui.add(Slider::new(&mut self.gb, 0.5..=platz.max(1.0)).step_by(0.5).suffix(" GB")); ui.add_space(12.0); ui.label("Durchgänge"); ui.add(Slider::new(&mut self.runden, 6..=60)); }));
                    ui.horizontal(|ui| {
                        if haupt_an(ui, frei, "Test starten").clicked() { let (a, b) = (self.gb.min(platz), self.runden); self.ram.da = None; self.ram.start(move |f| ram_test(a, b, f)); }
                        if ui.button("Gründlicher Test beim Neustart …").on_hover_text("Öffnet die Windows-Speicherdiagnose").clicked() { let _ = still(sys32("mdsched.exe")).spawn(); }
                    });
                    if let Some(j) = &self.ram.job { warten(ui, &j.p); }
                });
                if let Some(f) = &self.ram.fehler { hinweis(ui, MITTEL, f); }
                match &self.ram.da {
                    Some((0, gb)) => hinweis(ui, GUT, &format!("Kein Fehler in {} GB. Belegten Speicher kann der Test nicht prüfen, das macht nur die Windows-Speicherdiagnose beim Neustart.", zahl(*gb as f64, 1))),
                    Some((n, _)) => hinweis(ui, SCHLECHT, &format!("{n} falsche Speicherstellen! Bitte wichtige Daten sichern, XMP/EXPO im BIOS ausschalten und erneut testen. Bleiben die Fehler, die Module einzeln prüfen.")),
                    None => {}
                }
            }
            2 => {
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    leise(ui, "Rechnet unter Volllast und prüft jedes Ergebnis. Zeigt, ob Kühlung, Prozessor und Grafikkarte durchhalten.");
                    ui.add_enabled_ui(frei, |ui| { reiter(ui, &mut self.ziel, &[(0, "Prozessor"), (1, "Grafikkarte"), (2, "Beides gleichzeitig")]); if self.ziel > 0 { self.kartenwahl(ui, &d); } });
                    let halt = (self.ziel > 0).then(|| gpu_halt(&d, self.karte.unwrap_or(0), g.opt.limit_gpu)).flatten();
                    if let Some(h) = &halt { if frei { hinweis(ui, MITTEL, &format!("{h}. So startet der Grafiktest nicht.")); } }
                    if self.ziel == 1 {} else if d.cpu_temp.is_none() { hinweis(ui, MITTEL, "Rigly sieht gerade keine CPU-Temperatur und kann deshalb nicht bei Hitze abbrechen. Der Prozessor schützt sich zwar selbst, besser ist es, zuerst unter „Sensoren & Zustand“ den Sensortreiber einzurichten."); }
                    else if d.temp_grob { hinweis(ui, MITTEL, "Die angezeigte Temperatur ist nur ein grober Wert vom Mainboard. Für einen verlässlichen Abbruch bei Hitze zuerst unter „Sensoren & Zustand“ den Sensortreiber einrichten."); }
                    ui.horizontal(|ui| {
                        ui.label("Dauer"); ui.add(Slider::new(&mut self.min, 1..=60).suffix(" Min."));
                        leise(ui, format!("bricht ab bei {} (Einstellungen)", match self.ziel { 0 => format!("{:.0} °C", g.opt.temp_limit), 1 => format!("{:.0} °C", g.opt.limit_gpu), _ => format!("CPU {:.0} °C oder GPU {:.0} °C", g.opt.temp_limit, g.opt.limit_gpu) }));
                        if haupt_an(ui, frei && halt.is_none(), "Starten").clicked() {
                            let i = self.karte.unwrap_or(0);
                            let p = Plan { cpu: self.ziel != 1, gpu: d.gpus.get(i).filter(|_| self.ziel > 0).map(|k| (i, k.name.clone())), minuten: self.min, limit: g.opt.temp_limit, limit_gpu: g.opt.limit_gpu };
                            let l = g.live.clone();
                            self.last.da = None;
                            self.last.start(move |f| stress(l, p, f));
                        }
                    });
                    if let Some(j) = &self.last.job { warten(ui, &j.p); }
                    let ak = akzent(ui);
                    if let Some((v, k)) = self.karte.filter(|_| self.ziel > 0).and_then(|i| Some((d.v.gpus.get(i)?, d.gpus.get(i)?))) {
                        kurve(ui, &[(&v.0, BLAU), (&v.1, SCHLECHT)], 110.0, vec2(ui.available_width(), 110.0));
                        leise(ui, format!("{} · blau: Last, rot: Temperatur · jetzt {:.0} %{}{}{}", k.name, k.last, k.temp.map(|t| format!(", {t:.0} °C")).unwrap_or_default(), k.watt.map(|w| format!(", {w:.0} W")).unwrap_or_default(), k.takt.map(|t| format!(", {t} MHz")).unwrap_or_default()));
                    }
                    if self.ziel == 1 { return; }
                    kurve(ui, &[(&d.v.cpu, ak), (&d.v.cpu_temp, SCHLECHT)], 110.0, vec2(ui.available_width(), 110.0));
                    leise(ui, format!("Prozessor · violett: Last, rot: Temperatur · jetzt {:.0} %{}{}", d.cpu, d.cpu_temp.map(|t| format!(", {t:.0} °C")).unwrap_or_default(), if d.mhz > 0 { format!(", {} GHz", zahl(d.mhz as f64 / 1000.0, 2)) } else { String::new() }));
                });
                if let Some(f) = &self.last.fehler { hinweis(ui, SCHLECHT, f); }
                if let Some(e) = &self.last.da {
                    karte(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(fett("Ergebnis", 16.0));
                        zeile(ui, "Gelaufen", format!("{}:{:02} Min., {}", e.sek as u32 / 60, e.sek as u32 % 60, e.grund));
                        if e.cpu { if e.gpu.is_some() { ui.label(fett("Prozessor", 14.0)); }
                        zeile(ui, "Höchste Temperatur", e.max.map(|t| format!("{}{t:.0} °C", if e.grob { "ca. " } else { "" })).unwrap_or("nicht messbar".into()));
                        if e.takt_min < u32::MAX { zeile(ui, "Takt", format!("anfangs {} GHz, tiefster Wert {} GHz", zahl(e.takt_start as f64 / 1000.0, 2), zahl(e.takt_min as f64 / 1000.0, 2))); }
                        zeile(ui, "Rechenfehler", e.fehler.to_string()); }
                        if let Some(x) = &e.gpu {
                            ui.label(fett(&x.name, 14.0));
                            zeile(ui, "Höchste Temperatur", x.max.map(|t| format!("{t:.0} °C")).unwrap_or("nicht messbar".into()));
                            zeile(ui, "Höchste Leistung", x.watt.map(|w| format!("{w:.0} W")).unwrap_or_default());
                            if x.takt_min < u32::MAX { zeile(ui, "Takt", format!("höchster {} MHz, tiefster {} MHz", x.takt_max, x.takt_min)); }
                            zeile(ui, "Rechenfehler", x.fehler.to_string());
                            if let Some(a) = &x.aus { hinweis(ui, SCHLECHT, &format!("Die Grafikkarte ist unter Last ausgefallen: {a}")); }
                        }
                        if e.akku_hilft > 1.0 { hinweis(ui, MITTEL, &format!("Das Netzteil allein hat nicht gereicht: Der Akku hat mit bis zu {:.0} W mitgeholfen.", e.akku_hilft)); }
                        leise(ui, "Dass der Takt nach einer Weile sinkt, ist bei Laptops normal. Rechenfehler sind es nie.");
                    });
                }
            }
            4 => {
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    leise(ui, "Beschreibt freien Grafikspeicher mit Mustern und liest ihn zurück. Bildfehler, Abstürze in Spielen oder CAD kommen manchmal von defektem Grafikspeicher.");
                    ui.add_enabled_ui(frei, |ui| self.kartenwahl(ui, &d));
                    let i = self.karte.unwrap_or(0);
                    let platz = d.gpus.get(i).and_then(vram_frei);
                    let halt = gpu_halt(&d, i, g.opt.limit_gpu);
                    let Some(platz) = platz else { hinweis(ui, MITTEL, "Für diese Karte kennt Rigly den freien Grafikspeicher nicht. Der Test geht nur mit NVIDIA-Karten am Netzteil."); return };
                    if let Some(h) = halt.as_ref().filter(|_| frei) { hinweis(ui, MITTEL, &format!("{h}. So startet der Test nicht.")); }
                    if self.vram_gb == 0.0 { self.vram_gb = (platz * 0.9 * 2.0).floor() / 2.0; }
                    let max = if self.vram.laeuft() { self.vram_gb } else { platz };
                    ui.add_enabled_ui(frei, |ui| ui.horizontal(|ui| { ui.label("Größe"); ui.add(Slider::new(&mut self.vram_gb, 0.5..=max.max(1.0)).step_by(0.5).suffix(" GB")); ui.add_space(12.0); ui.label("Durchgänge"); ui.add(Slider::new(&mut self.vram_runden, 8..=200)); }));
                    if haupt_an(ui, frei && halt.is_none() && platz >= 0.5, "Test starten").clicked() {
                        let (n, b, r, l, lim) = (d.gpus[i].name.clone(), (self.vram_gb.min(platz) as f64 * (1u64 << 30) as f64) as u64, self.vram_runden, g.live.clone(), g.opt.limit_gpu);
                        self.vram.da = None;
                        self.vram.start(move |f| crate::gpu::speicher(&n, b, r, f, || gpu_halt(&sperre(&l.d), i, lim), false));
                    }
                    if let Some(j) = &self.vram.job { warten(ui, &j.p); }
                });
                if let Some(f) = &self.vram.fehler { hinweis(ui, MITTEL, f); }
                match &self.vram.da {
                    Some((0, b)) => hinweis(ui, GUT, &format!("Kein Fehler in {} Grafikspeicher. Was andere Programme gerade belegen, kann der Test nicht prüfen.", gib(*b))),
                    Some((n, _)) => hinweis(ui, SCHLECHT, &format!("{n} falsche Speicherstellen! Übertaktung zurücknehmen und erneut testen. Bleiben die Fehler, ist der Grafikspeicher defekt.")),
                    None => {}
                }
            }
            _ => {
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    leise(ui, "Misst wie LatencyMon, welcher Treiber Windows wie lange blockiert. Das ist die übliche Ursache für Knacksen im Ton und kurze Ruckler.");
                    ui.horizontal(|ui| {
                        ui.label("Dauer"); ui.add(Slider::new(&mut self.lat_sek, 15..=600).suffix(" s"));
                        if haupt_an(ui, frei, "Messen").clicked() { let s = self.lat_sek; self.lat.da = None; self.lat.start(move |f| latenz(s, f)); }
                    });
                    if let Some(j) = &self.lat.job { warten(ui, &j.p); }
                });
                if let Some(f) = &self.lat.fehler { hinweis(ui, SCHLECHT, f); }
                if let Some(e) = &self.lat.da {
                    let m = e.treiber.first().map(|t| t.max).unwrap_or(0.0);
                    let wer = e.treiber.first().map(|t| t.name.as_str()).unwrap_or("");
                    if m < 500.0 { hinweis(ui, GUT, &format!("Gut für Ton und Video: Kein Treiber hat länger als {m:.0} µs blockiert.")); }
                    else if m < 1000.0 { hinweis(ui, MITTEL, &format!("Grenzwertig: {wer} hat bis zu {m:.0} µs blockiert.")); }
                    else { hinweis(ui, SCHLECHT, &format!("Zu lang: {wer} hat bis zu {} ms blockiert. Zuerst diesen Treiber aktualisieren.", zahl(m / 1000.0, 1))); }
                    karte(ui, |ui| {
                        ui.set_width(ui.available_width());
                        Grid::new("lat").num_columns(5).striped(true).spacing([28.0, 7.0]).show(ui, |ui| {
                            for t in ["Treiber", "Wofür", "Längste Sperre", "Aufrufe", "Zeit gesamt"] { ui.label(fett(t, 13.0)); }
                            ui.end_row();
                            for t in e.treiber.iter().take(25) {
                                ui.label(&t.name);
                                leise(ui, treiber_text(&t.name));
                                ui.label(fett(format!("{:.0} µs", t.max), 14.0).color(ampel(t.max as f32, 500.0, 1000.0)));
                                ui.label(t.zahl.to_string());
                                ui.label(format!("{} %", zahl(t.summe / 1e6 / e.sek.max(0.1) * 100.0, 3)));
                                ui.end_row();
                            }
                        });
                    });
                }
            }
        }
    }
}

#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> { vec![("Latenz", latenz(6, &Fortschritt::neu()).map(|e| format!("{} Treiber {:?}", e.treiber.len(), e.treiber.iter().take(6).collect::<Vec<_>>())))] }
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
        let live = Live { d: Arc::new(Mutex::new(d(None, true))), sensor_neu: Default::default() };
        assert!(stress(live, Plan { cpu: false, gpu: Some((0, "x".into())), minuten: 1, limit: 90.0, limit_gpu: 87.0 }, &Fortschritt::neu()).is_err());
        assert_eq!(vram_frei(&Gpu { vram: Some((2 << 30, 8 << 30)), ..Default::default() }).unwrap(), 5.3);
    }
    #[test]
    fn stress_bricht_bei_hitze_ab() {
        let live = Live { d: Default::default(), sensor_neu: Default::default() };
        let l2 = live.clone();
        std::thread::spawn(move || for i in 0..40 { { let mut d = sperre(&l2.d); d.takt = i; d.cpu_temp = Some(60.0 + i as f32 * 5.0); } std::thread::sleep(Duration::from_millis(200)); });
        let e = stress(live, Plan { cpu: true, gpu: None, minuten: 1, limit: 90.0, limit_gpu: 87.0 }, &Fortschritt::neu()).unwrap();
        assert!(e.grund.contains("Temperatur") && e.sek < 20.0 && e.fehler == 0, "{}", e.grund);
    }
}
