//! Rechnen auf der Grafikkarte: Dauerlast mit Ergebnisprüfung und Test des Grafikspeichers.
use crate::util::*;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LAST: &str = "
struct P { k: u32, n: u32, a: u32, b: u32 }
@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var<storage, read_write> aus: array<u32>;
@group(0) @binding(2) var<storage, read_write> soll: array<u32>;
@group(0) @binding(3) var<storage, read_write> feld: array<vec4<u32>>;
@group(0) @binding(4) var<storage, read_write> falsch: atomic<u32>;
@compute @workgroup_size(256)
fn fuellen(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x * 2654435769u;
    feld[id.x] = vec4<u32>(x, x ^ (x >> 15u), x * 2246822519u, ~x);
}
@compute @workgroup_size(256)
fn rechnen(@builtin(global_invocation_id) id: vec3<u32>) {
    let s = f32(id.x & 65535u) * 0.0001;
    var a = vec4<f32>(s, s + 0.1, s + 0.2, s + 0.3);
    var b = vec4<f32>(0.7, 0.5, 0.3, 0.1) + s;
    var c = b * 0.37;
    var d = a * 0.61;
    var h = id.x * 2654435769u + 12345u;
    for (var i = 0u; i < p.k; i++) {
        a = a * 0.4999 + b.yzwx * 0.4871 + 0.0131;
        b = b * 0.5113 + c.wxyz * 0.4703 + 0.0127;
        c = c * 0.4937 + d.zwxy * 0.4911 + 0.0119;
        d = d * 0.5051 + a.yxwz * 0.4801 + 0.0109;
        h = h * 1664525u + 1013904223u;
        if ((i & 15u) == 0u) { let m = feld[h % p.n]; h = h ^ m.x ^ (m.w >> 7u); }
    }
    let q = bitcast<vec4<u32>>(a + b * 0.5 + c * 0.25 + d * 0.125);
    aus[id.x] = aus[id.x] * 31u + (h ^ q.x ^ (q.y << 3u) ^ (q.z << 5u) ^ (q.w << 7u));
}
@compute @workgroup_size(256)
fn vergleichen(@builtin(global_invocation_id) id: vec3<u32>) {
    if (aus[id.x] != soll[id.x]) { atomicAdd(&falsch, 1u); }
}";
const SPEICHER: &str = "
struct Q { runde: u32, basis: u32, a: u32, b: u32 }
@group(0) @binding(0) var<uniform> q: Q;
@group(0) @binding(1) var<storage, read_write> feld: array<vec4<u32>>;
@group(0) @binding(2) var<storage, read_write> falsch: atomic<u32>;
fn muster(i: u32) -> vec4<u32> {
    let v = vec4<u32>(i, i + 1u, i + 2u, i + 3u);
    switch q.runde {
        case 0u: { return vec4<u32>(0u); }
        case 1u: { return vec4<u32>(0xFFFFFFFFu); }
        case 2u: { return vec4<u32>(0xAAAAAAAAu); }
        case 3u: { return vec4<u32>(0x55555555u); }
        case 4u: { return v; }
        case 5u: { return ~v; }
        default: {
            var x = (v + vec4<u32>(q.runde)) * 2654435769u;
            x = (x ^ (x >> vec4<u32>(15u))) * 2246822519u;
            return x ^ (x >> vec4<u32>(13u));
        }
    }
}
@compute @workgroup_size(64)
fn schreiben(@builtin(global_invocation_id) id: vec3<u32>) {
    for (var j = 0u; j < 16u; j++) { let i = id.x * 16u + j; feld[i] = muster(q.basis + i * 4u); }
}
@compute @workgroup_size(64)
fn pruefen(@builtin(global_invocation_id) id: vec3<u32>) {
    var n = 0u;
    for (var j = 0u; j < 16u; j++) { let i = id.x * 16u + j; n += dot(vec4<u32>(feld[i] != muster(q.basis + i * 4u)), vec4<u32>(1u)); }
    if (n > 0u) { atomicAdd(&falsch, n); }
}";

#[derive(Default)]
pub struct Stand { pub stopp: AtomicBool, pub runden: AtomicU64, pub fehler: AtomicU64, /// gerechnete Schleifendurchläufe
    pub arbeit: AtomicU64, pub bereit: AtomicBool }

struct Karte { d: wgpu::Device, q: wgpu::Queue, max: u64, aus: Arc<Mutex<Option<String>>> }
/// Gleicht Schreibweisen wie „Intel(R)“ an
fn kurz(n: &str) -> String { n.replace("(R)", "").replace("(TM)", "").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase() }
impl Karte {
    fn oeffnen(name: &str) -> Erg<Self> {
        let mut i = wgpu::InstanceDescriptor::new_without_display_handle();
        i.backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12;
        let i = wgpu::Instance::new(i);
        let (mut da, mut warum) = (false, String::new());
        // Vulkan meldet vollen Grafikspeicher ehrlich, DirectX lagert ihn still aus
        for b in [wgpu::Backends::VULKAN, wgpu::Backends::DX12] {
            for a in pollster::block_on(i.enumerate_adapters(b)) {
                let n = kurz(&a.get_info().name);
                if n.is_empty() || !(n.contains(&kurz(name)) || kurz(name).contains(&n)) { continue; }
                da = true;
                let l = a.limits();
                let e = wgpu::Limits { max_buffer_size: l.max_buffer_size, max_storage_buffer_binding_size: l.max_storage_buffer_binding_size, ..Default::default() };
                match pollster::block_on(a.request_device(&wgpu::DeviceDescriptor { required_limits: e, ..Default::default() })) {
                    Ok((d, q)) => {
                        let aus = Arc::new(Mutex::new(None));
                        let (x, y) = (aus.clone(), aus.clone());
                        d.on_uncaptured_error(Arc::new(move |e: wgpu::Error| { sperre(&x).get_or_insert(e.to_string()); }));
                        d.set_device_lost_callback(move |g, t| if !matches!(g, wgpu::DeviceLostReason::Destroyed) { sperre(&y).get_or_insert(format!("Der Grafiktreiber wurde zurückgesetzt. {t}")); });
                        log(&format!("Grafiktest auf {} ({:?})", a.get_info().name, a.get_info().backend));
                        return Ok(Self { d, q, max: l.max_buffer_size.min(l.max_storage_buffer_binding_size), aus });
                    }
                    Err(e) => warum = e.to_string(),
                }
            }
        }
        Err(if da { format!("{name} lässt sich nicht ansprechen: {warum}") } else { format!("{name} bietet weder Vulkan noch DirectX 12 an.") })
    }
    fn heil(&self) -> Erg<()> { match sperre(&self.aus).clone() { Some(e) => Err(e), None => Ok(()) } }
    fn puffer(&self, n: u64, u: wgpu::BufferUsages) -> wgpu::Buffer { self.d.create_buffer(&wgpu::BufferDescriptor { label: None, size: n, usage: u, mapped_at_creation: false }) }
    fn teile(&self, quelle: &str, puffer: usize, namen: &[&str]) -> (wgpu::BindGroupLayout, Vec<wgpu::ComputePipeline>) {
        let m = self.d.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(quelle.into()) });
        let e: Vec<_> = (0..puffer as u32).map(|i| wgpu::BindGroupLayoutEntry { binding: i, visibility: wgpu::ShaderStages::COMPUTE, count: None,
            ty: wgpu::BindingType::Buffer { ty: if i == 0 { wgpu::BufferBindingType::Uniform } else { wgpu::BufferBindingType::Storage { read_only: false } }, has_dynamic_offset: false, min_binding_size: None } }).collect();
        let g = self.d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &e });
        let l = self.d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&g)], immediate_size: 0 });
        let p = namen.iter().map(|n| self.d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: None, layout: Some(&l), module: &m, entry_point: Some(n), compilation_options: Default::default(), cache: None })).collect();
        (g, p)
    }
    fn gruppe(&self, l: &wgpu::BindGroupLayout, p: &[&wgpu::Buffer]) -> wgpu::BindGroup {
        let e: Vec<_> = p.iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect();
        self.d.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: l, entries: &e })
    }
    fn warten(&self, s: wgpu::SubmissionIndex) -> Erg<()> {
        // Hängt die Karte länger, setzt Windows den Treiber nach etwa 2 Sekunden selbst zurück
        self.d.poll(wgpu::PollType::Wait { submission_index: Some(s), timeout: Some(Duration::from_secs(20)) }).map_err(|_| "Die Grafikkarte antwortet nicht mehr.".to_string())?;
        self.heil()
    }
    /// Zahl aus einem Lesepuffer holen, sobald der Auftrag fertig ist
    fn zahl(&self, b: &wgpu::Buffer, s: wgpu::SubmissionIndex) -> Erg<u32> {
        b.map_async(wgpu::MapMode::Read, .., |_| {});
        self.warten(s)?;
        let x = { let r = b.get_mapped_range(..).map_err(txt)?; u32::from_le_bytes(r[..4].try_into().unwrap()) };
        b.unmap();
        Ok(x)
    }
}
fn worte(w: [u32; 4]) -> [u8; 16] { let mut b = [0; 16]; for (i, x) in w.iter().enumerate() { b[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes()); } b }
fn schicht(e: &mut wgpu::CommandEncoder, p: &wgpu::ComputePipeline, g: &wgpu::BindGroup, n: u32) {
    let mut c = e.begin_compute_pass(&Default::default());
    c.set_pipeline(p);
    c.set_bind_group(0, g, &[]);
    c.dispatch_workgroups(n, 1, 1);
}

/// Rechnet, bis `stopp` gesetzt ist. Jeder Auftrag dauert nur etwa 30 ms, damit das Bild flüssig bleibt.
pub fn last(name: &str, s: &Stand, kaputt: bool) -> Erg<()> {
    use wgpu::BufferUsages as U;
    let k = Karte::oeffnen(name)?;
    let feld_n = (64u32 << 20).min(k.max as u32) / 16;
    let mut gruppen = 4096u32;
    let n = gruppen as u64 * 256 * 4;
    let (uni, aus, soll, feld, falsch) = (k.puffer(16, U::UNIFORM | U::COPY_DST), k.puffer(n, U::STORAGE | U::COPY_SRC | U::COPY_DST), k.puffer(n, U::STORAGE | U::COPY_DST), k.puffer(feld_n as u64 * 16, U::STORAGE), k.puffer(4, U::STORAGE | U::COPY_SRC | U::COPY_DST));
    let lesen = [k.puffer(4, U::MAP_READ | U::COPY_DST), k.puffer(4, U::MAP_READ | U::COPY_DST)];
    let (l, p) = k.teile(LAST, 5, &["fuellen", "rechnen", "vergleichen"]);
    let g = k.gruppe(&l, &[&uni, &aus, &soll, &feld, &falsch]);
    let mut e = k.d.create_command_encoder(&Default::default());
    schicht(&mut e, &p[0], &g, feld_n / 256);
    k.warten(k.q.submit([e.finish()]))?;
    let auftrag = |gruppen: u32, ziel: Option<&wgpu::Buffer>| {
        let mut e = k.d.create_command_encoder(&Default::default());
        e.clear_buffer(&aus, 0, None);
        for _ in 0..3 { schicht(&mut e, &p[1], &g, gruppen); }
        match ziel {
            Some(z) => { e.clear_buffer(&falsch, 0, None); schicht(&mut e, &p[2], &g, gruppen); e.copy_buffer_to_buffer(&falsch, 0, z, 0, 4); }
            None => e.copy_buffer_to_buffer(&aus, 0, &soll, 0, n),
        }
        k.q.submit([e.finish()])
    };
    // Häppchen passend zur Karte wählen; sie taktet dabei erst hoch
    let (start, mut tiefe) = (Instant::now(), 64u32);
    for i in 0..200 {
        if s.stopp.load(Relaxed) { return Ok(()); }
        k.q.write_buffer(&uni, 0, &worte([tiefe, feld_n, 0, 0]));
        let t = Instant::now();
        k.warten(auftrag(gruppen, None))?;
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        if (22.0..45.0).contains(&ms) && start.elapsed().as_millis() > 1500 || start.elapsed().as_secs() > 10 && ms < 200.0 { break; }
        if i == 199 || start.elapsed().as_secs() > 60 { return Err("Die Grafikkarte ist für diesen Test zu langsam.".into()); }
        if ms > 45.0 && tiefe <= 64 { gruppen = (gruppen / 2).max(1); } else { tiefe = ((tiefe as f32 * (30.0 / ms.max(0.1)).clamp(0.25, 4.0)) as u32).clamp(64, 1 << 20); }
    }
    // Der letzte Durchlauf ist die Vorgabe, alle weiteren müssen Bit für Bit dasselbe ergeben
    k.warten(auftrag(gruppen, None))?;
    if kaputt { k.q.write_buffer(&soll, 40, &[1, 2, 3, 4]); }
    s.bereit.store(true, Relaxed);
    // immer zwei Aufträge vorhalten, damit die Karte keine Pause hat
    let mut offen: std::collections::VecDeque<(usize, wgpu::SubmissionIndex)> = Default::default();
    let mut i = 0;
    while !s.stopp.load(Relaxed) {
        while offen.len() < 2 { offen.push_back((i, auftrag(gruppen, Some(&lesen[i])))); i ^= 1; }
        let (j, x) = offen.pop_front().unwrap();
        let f = k.zahl(&lesen[j], x)?;
        s.fehler.fetch_add(f as u64, Relaxed);
        s.runden.fetch_add(1, Relaxed);
        s.arbeit.fetch_add(gruppen as u64 * 256 * 3 * tiefe as u64, Relaxed);
    }
    for (_, x) in offen { k.warten(x)?; }
    Ok(())
}

/// Beschreibt Grafikspeicher mit Mustern und liest ihn zurück. Ergebnis: falsche Stellen (je 32 Bit) und geprüfte Bytes.
pub fn speicher(name: &str, bytes: u64, runden: u32, f: &Fortschritt, halt: impl Fn() -> Option<String>, kaputt: bool) -> Erg<(u64, u64)> {
    use wgpu::BufferUsages as U;
    f.sag("Grafikspeicher wird belegt …");
    let k = Karte::oeffnen(name)?;
    let stueck = k.max.min(512 << 20) & !0x3FFF;
    let (l, p) = k.teile(SPEICHER, 3, &["schreiben", "pruefen"]);
    let (falsch, lesen) = (k.puffer(4, U::STORAGE | U::COPY_SRC | U::COPY_DST), k.puffer(4, U::MAP_READ | U::COPY_DST));
    let mut v = vec![];
    let mut rest = bytes & !0x3FFF;
    while rest > 0 {
        let n = rest.min(stueck);
        let sc = k.d.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let b = k.puffer(n, U::STORAGE | U::COPY_DST);
        if pollster::block_on(sc.pop()).is_some() { break; }
        let u = k.puffer(16, U::UNIFORM | U::COPY_DST);
        v.push((k.gruppe(&l, &[&u, &b, &falsch]), u, b, n));
        rest -= n;
    }
    let ges: u64 = v.iter().map(|x| x.3).sum();
    if ges == 0 { return Err("Es ist kein Grafikspeicher frei. Bitte Programme schließen.".into()); }
    k.heil()?;
    let mut fehler = 0u64;
    let schritte = (runden as usize * v.len() * 2) as f32;
    let mut z = 0;
    for r in 0..runden {
        for pr in [0, 1] {
            // erst alles beschreiben, dann alles lesen: sonst prüft man nur den Zwischenspeicher der Karte
            let mut ab = 0u32;
            for (i, (g, u, b, n)) in v.iter().enumerate() {
                if f.ab() { return if fehler > 0 { Ok((fehler, ges)) } else { Err("Abgebrochen. Bis dahin war kein Fehler dabei.".into()) }; }
                if let Some(h) = halt() { return if fehler > 0 { Ok((fehler, ges)) } else { Err(h) }; }
                k.q.write_buffer(u, 0, &worte([r, ab, 0, 0]));
                let mut e = k.d.create_command_encoder(&Default::default());
                if pr == 1 { e.clear_buffer(&falsch, 0, None); }
                schicht(&mut e, &p[pr], g, (n / 0x4000) as u32);
                if pr == 1 { e.copy_buffer_to_buffer(&falsch, 0, &lesen, 0, 4); fehler += k.zahl(&lesen, k.q.submit([e.finish()]))? as u64; }
                else { k.warten(k.q.submit([e.finish()]))?; if kaputt && i == v.len() - 1 { k.q.write_buffer(b, n - 8, &[0x12, 0x34, 0x56, 0x78]); } }
                ab = ab.wrapping_add((n / 4) as u32);
                z += 1;
                f.anteil(z as f32 / schritte);
                f.sag(format!("Durchgang {} von {runden} · {} Grafikspeicher · {fehler} Fehler", r + 1, gib(ges)));
            }
        }
    }
    Ok((fehler, ges))
}

#[cfg(test)]
pub fn erste() -> Option<String> {
    let mut i = wgpu::InstanceDescriptor::new_without_display_handle();
    i.backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12;
    pollster::block_on(wgpu::Instance::new(i).enumerate_adapters(wgpu::Backends::all())).first().map(|a| a.get_info().name)
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let Some(n) = erste() else { return vec![("Grafik", Err("keine Karte".into()))] };
    let lauf = |kaputt| -> Erg<(u64, u64)> {
        let s = Arc::new(Stand::default());
        let (s2, n2) = (s.clone(), n.clone());
        let t = std::thread::spawn(move || last(&n2, &s2, kaputt));
        let st = Instant::now();
        while !t.is_finished() && s.runden.load(Relaxed) < 20 && st.elapsed().as_secs() < 90 { std::thread::sleep(Duration::from_millis(50)); }
        s.stopp.store(true, Relaxed);
        t.join().map_err(|_| "Absturz".to_string())??;
        Ok((s.runden.load(Relaxed), s.fehler.load(Relaxed)))
    };
    let sp = |kaputt| speicher(&n, 48 << 20, 8, &Fortschritt::neu(), || None, kaputt);
    let muss = |r: Erg<String>, ok: bool| r.and_then(|t| if ok { Ok(t) } else { Err(t) });
    let (a, b, c, d) = (lauf(false), lauf(true), sp(false), sp(true));
    vec![("Grafiklast", muss(a.clone().map(|x| format!("{n}: {x:?}")), a.is_ok_and(|x| x.0 >= 5 && x.1 == 0))), ("Grafiklast mit Fehler", muss(b.clone().map(|x| format!("{x:?}")), b.is_ok_and(|x| x.0 > 0 && x.1 == x.0))),
        ("Grafikspeicher", muss(c.clone().map(|x| format!("{x:?}")), c.is_ok_and(|x| x == (0, 48 << 20)))), ("Grafikspeicher mit Fehler", muss(d.clone().map(|x| format!("{x:?}")), d.is_ok_and(|x| x.0 == 8)))]
}
#[cfg(test)]
mod tests {
    #[test]
    fn grafik_rechnet_und_findet_fehler() {
        if super::erste().is_none() { println!("keine Grafikkarte, übersprungen"); return; }
        for (n, r) in super::echt() { println!("{n}: {r:?}"); assert!(r.is_ok(), "{n}: {r:?}"); }
    }
}
