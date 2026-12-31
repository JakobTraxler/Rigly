//! Speedtest: Download, Upload und Ping gegen die nächste Cloudflare-Messstelle. Startet nie von selbst.
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HOST: &str = "speed.cloudflare.com";
/// gleichzeitige Übertragungen, damit auch schnelle Leitungen ausgelastet sind
const FADEN: usize = 6;
const SEK: f64 = 9.0;
const VOLL: &str = "Die Messstelle lässt nach mehreren Tests kurz hintereinander keine weiteren zu. Bitte in ein paar Minuten noch einmal versuchen.";
/// Anlauf, der nicht zählt
const ANLAUF: f64 = 2.0;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Verbindung { pub name: Option<String>, pub karte: Option<String>, pub wlan: bool, pub router: Option<String>, pub getaktet: bool }
/// Worüber dieser PC gerade ins Internet geht
pub fn verbindung() -> Erg<Verbindung> {
    ps_json::<Verbindung>("$ErrorActionPreference='SilentlyContinue';$r=Get-NetRoute -DestinationPrefix '0.0.0.0/0' -AddressFamily IPv4|?{$_.NextHop -ne '0.0.0.0'}|Sort-Object {$_.RouteMetric+$_.InterfaceMetric}|Select-Object -First 1;\
        $a=if($r){Get-NetAdapter -InterfaceIndex $r.InterfaceIndex}else{$null};$p=$null;$k='';\
        try{$p=[Windows.Networking.Connectivity.NetworkInformation,Windows.Networking.Connectivity,ContentType=WindowsRuntime]::GetInternetConnectionProfile();$k=\"$($p.GetConnectionCost().NetworkCostType)\"}catch{};\
        [pscustomobject]@{name=\"$($p.ProfileName)\";karte=\"$($a.InterfaceDescription)\";wlan=[bool]($a.PhysicalMediaType -like '*802.11*' -or $p.IsWlanConnectionProfile);router=\"$($r.NextHop)\";getaktet=($k -eq 'Fixed' -or $k -eq 'Variable')}|ConvertTo-Json -Compress")?
        .into_iter().next().ok_or("Keine Verbindung gefunden.".into())
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SpeedErg {
    pub zeit: String, pub name: String, pub wlan: bool,
    /// Mbit/s
    pub down: f64, pub up: f64,
    /// Millisekunden
    pub ping: f64, pub schwankung: f64, pub ping_down: f64, pub ping_up: f64, pub router: Option<f64>,
    pub menge: u64,
}
#[derive(Default)]
pub struct Stand { pub phase: u8, pub kurve: VecDeque<f32>, pub jetzt: f64, pub ping: Option<f64>, pub down: Option<f64> }

fn mitte(v: &mut [f64]) -> Option<f64> { if v.is_empty() { return None; } v.sort_by(f64::total_cmp); Some(v[v.len() / 2]) }
/// Echo an eine Adresse, in Millisekunden
fn echo(a: Ipv4Addr) -> Option<f64> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    unsafe {
        let h = IcmpCreateFile().ok()?;
        let mut b = [0u8; 256];
        let t = Instant::now();
        let n = IcmpSendEcho(h, u32::from_ne_bytes(a.octets()), b"rigly".as_ptr() as _, 5, None, b.as_mut_ptr() as _, b.len() as u32, 1000);
        let d = t.elapsed().as_secs_f64() * 1000.0;
        let ok = n > 0 && u32::from_ne_bytes(b[4..8].try_into().unwrap()) == 0;
        let _ = IcmpCloseHandle(h);
        ok.then_some(d)
    }
}
/// Dauer eines Verbindungsaufbaus; geht auch dort, wo Pings gesperrt sind
fn anklopfen(a: SocketAddr) -> Option<f64> { let t = Instant::now(); TcpStream::connect_timeout(&a, Duration::from_secs(2)).ok()?; Some(t.elapsed().as_secs_f64() * 1000.0) }
fn ping(a: SocketAddr, icmp: bool) -> Option<f64> { match a { SocketAddr::V4(v) if icmp => echo(*v.ip()), _ => anklopfen(a) } }

fn curl(arg: &[String]) -> std::process::Command {
    let mut c = still(sys32("curl.exe"));
    c.args(["-sS", "--fail", "--proto", "=https", "--connect-timeout", "8", "--max-time", "40", "-A", "Rigly"]).args(arg);
    c
}
/// Lässt FADEN Übertragungen SEK Sekunden laufen; gibt Mbit/s und den Ping unter Last zurück
fn phase(hoch: bool, ziel: SocketAddr, icmp: bool, f: &Fortschritt, st: &Arc<Mutex<Stand>>, menge: &AtomicU64) -> Erg<(f64, f64)> {
    let (z, aus, start) = (AtomicU64::new(0), AtomicBool::new(false), Instant::now());
    let fehler: Mutex<Option<String>> = Mutex::new(None);
    let gesperrt = AtomicBool::new(false);
    let pings: Mutex<Vec<f64>> = Mutex::new(vec![]);
    let kinder: Mutex<Vec<std::process::Child>> = Mutex::new(vec![]);
    let ende = || aus.load(Relaxed) || f.ab();
    let r = std::thread::scope(|s| {
        for _ in 0..FADEN {
            s.spawn(|| while !ende() {
                // Große Stücke: die Messstelle erlaubt nur etwa 30 Abfragen kurz hintereinander, je unter 100 MB
                const N: u64 = 95_000_000;
                let r = (|| -> Erg<()> {
                    let mut c = if hoch { curl(&["-X".into(), "POST".into(), "-H".into(), "Content-Type: application/octet-stream".into(), "-H".into(), "Expect:".into(), "-T".into(), "-".into(), "-o".into(), "NUL".into(), format!("https://{HOST}/__up?bytes={N}")]) }
                        // mehrere Stücke hintereinander über dieselbe Verbindung
                        else { curl(&["--fail-early".into(), format!("https://{HOST}/__down?bytes={N}&r=[1-9]")]) };
                    let mut k = c.stdin(if hoch { Stdio::piped() } else { Stdio::null() }).stdout(if hoch { Stdio::null() } else { Stdio::piped() }).stderr(Stdio::piped()).spawn().map_err(|e| format!("curl startet nicht: {e}"))?;
                    let (mut ein, mut heraus, mut err) = (k.stdin.take(), k.stdout.take(), k.stderr.take().unwrap());
                    let nr = k.id();
                    sperre(&kinder).push(k);
                    let mut b = vec![0u8; 1 << 16];
                    if hoch {
                        let mut x = 0x9E37_79B9_7F4A_7C15u64 ^ nr as u64;
                        for c in b.chunks_exact_mut(8) { x ^= x << 13; x ^= x >> 7; x ^= x << 17; c.copy_from_slice(&x.to_le_bytes()); }
                    }
                    let mut n = 0u64;
                    loop {
                        if ende() { break; }
                        let k = if hoch { if n >= N { break; } let k = b.len().min((N - n) as usize); match ein.as_mut().unwrap().write_all(&b[..k]) { Ok(_) => k, Err(_) => break } } else { match heraus.as_mut().unwrap().read(&mut b) { Ok(0) | Err(_) => break, Ok(k) => k } };
                        n += k as u64;
                        z.fetch_add(k as u64, Relaxed);
                    }
                    drop(ein.take());
                    if ende() { return Ok(()); }
                    let mut t = String::new();
                    let _ = err.read_to_string(&mut t);
                    let mut v = sperre(&kinder);
                    if let Some(i) = v.iter().position(|c| c.id() == nr) { let mut c = v.swap_remove(i); drop(v); if !c.wait().map_err(txt)?.success() && !ende() { return Err(t.trim().to_string()); } }
                    Ok(())
                })();
                if let Err(e) = r { if !ende() { let voll = e.contains("429") || e.contains("403"); *sperre(&fehler) = Some(e); if voll { gesperrt.store(true, Relaxed); return; } std::thread::sleep(Duration::from_millis(500)); } }
            });
        }
        s.spawn(|| while !ende() { if start.elapsed().as_secs_f64() > 1.0 { if let Some(p) = ping(ziel, icmp) { sperre(&pings).push(p); } } std::thread::sleep(Duration::from_millis(120)); });
        let mut proben: VecDeque<(f64, u64)> = VecDeque::new();
        let mut ab = None;
        let r = loop {
            std::thread::sleep(Duration::from_millis(100));
            let (t, n) = (start.elapsed().as_secs_f64(), z.load(Relaxed));
            if f.ab() { break Err("Abgebrochen.".to_string()); }
            // nicht weiter anklopfen; was bis dahin gemessen ist, zählt, wenn es lang genug war
            if gesperrt.load(Relaxed) {
                if let Some((t0, n0)) = ab { if t - t0 > 2.0 { break Ok((n - n0) as f64 * 8e-6 / (t - t0)); } }
                break Err(VOLL.into());
            }
            if t > 6.0 && n == 0 { break Err(match sperre(&fehler).clone() { Some(e) => format!("Die Messstelle antwortet nicht. {e}"), None => "Die Messstelle antwortet nicht. Bist du mit dem Internet verbunden?".into() }); }
            proben.push_back((t, n));
            while proben.len() > 8 { proben.pop_front(); }
            let (a, b) = (proben[0], (t, n));
            let v = if b.0 > a.0 { (b.1 - a.1) as f64 * 8e-6 / (b.0 - a.0) } else { 0.0 };
            { let mut s = sperre(st); s.jetzt = v; crate::live::dazu(&mut s.kurve, v as f32); }
            f.anteil((if hoch { 0.56 } else { 0.12 } + t / SEK * 0.44) as f32);
            if t >= ANLAUF && ab.is_none() { ab = Some((t, n)); }
            if t >= SEK { let (t0, n0) = ab.unwrap(); break Ok((n - n0) as f64 * 8e-6 / (t - t0)); }
        };
        aus.store(true, Relaxed);
        for k in sperre(&kinder).iter_mut() { let _ = k.kill(); let _ = k.wait(); }
        r
    });
    // Ein Faden kann beim Beenden gerade noch ein Kind gestartet haben
    for k in sperre(&kinder).iter_mut() { let _ = k.kill(); let _ = k.wait(); }
    menge.fetch_add(z.load(Relaxed), Relaxed);
    let e = r?;
    if e <= 0.0 { return Err("Während der Messung kamen keine Daten an.".into()); }
    let last = mitte(&mut sperre(&pings)).unwrap_or(0.0);
    Ok((e, last))
}
pub fn messen(v: &Verbindung, st: Arc<Mutex<Stand>>, f: &Fortschritt) -> Erg<SpeedErg> {
    f.sag("Ping wird gemessen …");
    f.anteil(0.02);
    let ziel = (HOST, 443).to_socket_addrs().map_err(|_| "Keine Verbindung zum Internet.".to_string())?.min_by_key(|a| a.is_ipv6()).ok_or("Die Messstelle ist nicht zu finden.")?;
    let icmp = (0..3).any(|_| ping(ziel, true).is_some()) && ziel.is_ipv4();
    let mut p: Vec<f64> = vec![];
    for i in 0..15 {
        if f.ab() { return Err("Abgebrochen.".into()); }
        if let Some(x) = ping(ziel, icmp) { p.push(x); }
        f.anteil(0.02 + i as f32 * 0.006);
        std::thread::sleep(Duration::from_millis(60));
    }
    // Schwankung: mittlerer Unterschied von einem Ping zum nächsten
    let schwankung = if p.len() > 1 { p.windows(2).map(|w| (w[0] - w[1]).abs()).sum::<f64>() / (p.len() - 1) as f64 } else { 0.0 };
    let leer = mitte(&mut p).ok_or("Die Messstelle antwortet nicht. Bist du mit dem Internet verbunden?")?;
    let router = v.router.as_deref().and_then(|r| r.parse::<Ipv4Addr>().ok()).and_then(|r| mitte(&mut (0..8).filter_map(|_| echo(r)).collect::<Vec<_>>()));
    let menge = AtomicU64::new(0);
    { let mut s = sperre(&st); s.ping = Some(leer); s.phase = 1; }
    f.sag("Download läuft …");
    let (down, ping_down) = phase(false, ziel, icmp, f, &st, &menge)?;
    { let mut s = sperre(&st); s.down = Some(down); s.phase = 2; s.kurve.clear(); s.jetzt = 0.0; }
    f.sag("Upload läuft …");
    let (up, ping_up) = phase(true, ziel, icmp, f, &st, &menge)?;
    Ok(SpeedErg { zeit: jetzt(), name: v.name.clone().unwrap_or_default(), wlan: v.wlan, down, up, ping: leer, schwankung, ping_down, ping_up, router, menge: menge.into_inner() })
}
/// Was die Zahlen bedeuten: (0 gut, 1 auffällig), Satz
pub fn urteil(e: &SpeedErg) -> Vec<(u8, String)> {
    let mut v = vec![];
    let last = e.ping_down.max(e.ping_up);
    let mehr = last - e.ping;
    v.push(if mehr > 100.0 { (1, format!("Unter Last steigt der Ping von {:.0} auf {last:.0} ms. Spiele und Videoanrufe ruckeln, sobald nebenbei etwas lädt. Oft hilft eine Einstellung wie „QoS“ im Router.", e.ping)) } else { (0, format!("Unter Last bleibt der Ping mit {last:.0} ms brauchbar.")) });
    if let Some(r) = e.router { v.push(if r > 12.0 { (1, format!("Schon bis zum Router dauert es {r:.0} ms. Es bremst also {}, nicht dein Anbieter.", if e.wlan { "das WLAN" } else { "etwas in deinem Netzwerk" })) } else { (0, format!("Bis zum Router sind es nur {} ms, dein {} arbeitet flott.", zahl(r, if r < 10.0 { 1 } else { 0 }), if e.wlan { "WLAN" } else { "Netzwerk" })) }); }
    v
}
pub fn mbit(x: f64) -> String { if x >= 100.0 { zahl(x, 0) } else { zahl(x, 1) } }

#[derive(Default)]
pub struct Speed {
    pub verb: Laden<Verbindung>,
    lauf: Option<(Job<SpeedErg>, Arc<Mutex<Stand>>)>,
    pub alt: Vec<SpeedErg>,
    geladen: bool,
    fehler: Option<String>,
    pub verlauf: bool,
    pub los: Arc<AtomicBool>,
    /// Endstand von Download und Upload als Kurve bis zum nächsten Test
    pub kurve: VecDeque<f32>,
}
fn ablage() -> std::path::PathBuf { daten().join("Speedtests.json") }
impl Speed {
    #[cfg(feature = "demo")]
    pub fn demo(&mut self, laeuft: bool) {
        self.geladen = true;
        self.verb.da = Some(Verbindung { name: Some("Beispiel-WLAN".into()), karte: Some("Realtek WiFi 6".into()), wlan: true, router: Some("192.168.0.1".into()), getaktet: false });
        let e = |z: &str, n: &str, w, d, u, p, l| SpeedErg { zeit: z.into(), name: n.into(), wlan: w, down: d, up: u, ping: p, schwankung: 1.2, ping_down: l, ping_up: l * 0.8, router: Some(2.4), menge: 420_000_000 };
        self.alt = vec![e("2026-12-20 18.10.00", "Netzwerk", false, 248.0, 49.6, 11.0, 24.0), e("2026-12-31 11.40.00", "Beispiel-WLAN", true, 187.0, 46.2, 14.0, 131.0)];
        self.verlauf = !laeuft;
        if laeuft && self.lauf.is_none() {
            let st = Arc::new(Mutex::new(Stand { phase: 1, kurve: (0..70).map(|i| 190.0 * (1.0 - (-(i as f32) / 9.0).exp()) + 9.0 * (i as f32 * 0.9).sin()).collect(), jetzt: 187.4, ping: Some(14.0), down: None }));
            self.lauf = Some((Job::start(|f| { f.sag("Download läuft …"); f.anteil(0.46); std::thread::sleep(Duration::from_secs(600)); Err("".into()) }), st));
        }
        if !laeuft { self.lauf = None; }
    }
    pub fn stopp(&self) { if let Some((j, _)) = &self.lauf { j.p.stopp.store(true, Relaxed); for _ in 0..20 { if j.fertig().is_some() { break; } std::thread::sleep(Duration::from_millis(100)); } } }
    fn takt(&mut self) {
        if !self.geladen { self.geladen = true; if let Some(v) = std::fs::read(ablage()).ok().and_then(|b| serde_json::from_slice(&b).ok()) { self.alt = v; } }
        self.verb.pruef();
        if self.verb.nie() { self.verb.start(|_| verbindung()); }
        if let Some(r) = self.lauf.as_ref().and_then(|l| l.0.fertig()) {
            let l = self.lauf.take().unwrap();
            self.kurve = std::mem::take(&mut sperre(&l.1).kurve);
            match r {
                Ok(e) => { log(&format!("Speedtest: {e:?}")); self.alt.push(e); if self.alt.len() > 300 { self.alt.drain(..100); } if let Ok(b) = serde_json::to_vec_pretty(&self.alt) { let _ = std::fs::write(ablage(), b); } }
                Err(e) => self.fehler = Some(e),
            }
        }
        if self.los.swap(false, Relaxed) && self.lauf.is_none() {
            self.fehler = None;
            self.kurve.clear();
            let st: Arc<Mutex<Stand>> = Default::default();
            let s2 = st.clone();
            // Verbindung frisch lesen, vielleicht wurde seitdem umgesteckt
            self.lauf = Some((Job::start(move |f| { f.sag("Verbindung wird gelesen …"); let v = verbindung().unwrap_or_default(); messen(&v, s2, f) }), st));
        }
    }
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        self.takt();
        let laeuft = self.lauf.is_some();
        let alt = self.alt.last().cloned();
        let (mut start, mut stopp) = (false, false);
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            let v = self.verb.da.clone().unwrap_or_default();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.set_width(ui.available_width() - 330.0);
                    ui.label(fett("Speedtest", 16.0));
                    let n = v.name.clone().filter(|n| !n.is_empty()).unwrap_or("deine Verbindung".into());
                    leise(ui, match &self.lauf { Some((j, _)) => sperre(&j.p.text).clone(), None => format!("Über {}{n}{}", if v.wlan { "WLAN " } else { "" }, if v.getaktet { ", begrenztes Datenvolumen" } else { "" }) });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if laeuft { if ui.button("Abbrechen").clicked() { stopp = true; } }
                    else if haupt_an(ui, !self.verb.laeuft(), "Speedtest starten").clicked() { start = true; }
                    if ui.add_enabled(!self.alt.is_empty(), Button::new("Frühere Ergebnisse")).clicked() { self.verlauf = !self.verlauf; }
                });
            });
            let st = self.lauf.as_ref().map(|l| { let s = sperre(&l.1); (s.phase, s.jetzt, s.ping, s.down, s.kurve.clone()) });
            if let Some((j, _)) = &self.lauf { let c = akzent(ui); balken(ui, sperre(&j.p.anteil).unwrap_or(0.0), ui.available_width(), 6.0, c); }
            ui.add_space(4.0);
            let b = spaltenbreite(ui, 3);
            let ak = akzent(ui);
            let gross = |ui: &mut Ui, s: Sym, t: &str, w: String, e: &str, u: String, an: bool, c: Color32| {
                let (r, _) = ui.allocate_exact_size(vec2(b, 104.0), Sense::hover());
                let st = if an { Stroke::new(2.0, c) } else { Stroke::NONE };
                ui.painter().rect(r, 10.0, ui.visuals().widgets.inactive.weak_bg_fill, st, StrokeKind::Inside);
                symbol(ui.painter(), Rect::from_min_size(r.min + vec2(16.0, 14.0), Vec2::splat(18.0)), s, c);
                let text = ui.visuals().override_text_color.unwrap();
                ui.painter().text(r.min + vec2(42.0, 23.0), Align2::LEFT_CENTER, t, FontId::proportional(13.5), schwach(ui));
                let k = ui.painter().text(r.min + vec2(16.0, 57.0), Align2::LEFT_CENTER, w, FontId::new(32.0, FontFamily::Name("fett".into())), text);
                ui.painter().text(pos2(k.right() + 7.0, k.center().y + 6.0), Align2::LEFT_CENTER, e, FontId::proportional(14.0), schwach(ui));
                ui.painter_at(r.shrink(4.0)).text(r.min + vec2(16.0, 88.0), Align2::LEFT_CENTER, u, FontId::proportional(12.5), schwach(ui));
            };
            let e = alt.as_ref().filter(|_| !laeuft);
            let strich = || "–".to_string();
            ui.horizontal(|ui| {
                let (ph, jetzt_, pi, dn, _) = st.clone().unwrap_or((9, 0.0, None, None, VecDeque::new()));
                let mbs = |x: f64| format!("{} MB in der Sekunde", zahl(x / 8.0, 1));
                gross(ui, Sym::Update, "Download", if ph == 1 { mbit(jetzt_) } else { dn.or(e.map(|e| e.down)).map(mbit).unwrap_or_else(strich) }, "Mbit/s", e.map(|e| mbs(e.down)).unwrap_or_default(), ph == 1, ak);
                gross(ui, Sym::Hoch, "Upload", if ph == 2 { mbit(jetzt_) } else { e.map(|e| mbit(e.up)).unwrap_or_else(strich) }, "Mbit/s", e.map(|e| mbs(e.up)).unwrap_or_default(), ph == 2, GUT);
                gross(ui, Sym::Uhr, "Ping", pi.or(e.map(|e| e.ping)).map(|p| zahl(p, 0)).unwrap_or_else(strich), "ms", e.map(|e| format!("unter Last {:.0} ms, Schwankung {} ms", e.ping_down.max(e.ping_up), zahl(e.schwankung, 1))).unwrap_or_default(), ph == 0, BLAU);
            });
            if let Some((p, _, _, _, k)) = &st { if *p > 0 { let m = k.iter().copied().fold(1.0, f32::max) * 1.15; kurve(ui, &[(k, if *p == 1 { ak } else { GUT })], m, vec2(ui.available_width(), 70.0)); } }
            if let Some(f) = &self.fehler { if !laeuft { fehler(ui, f); } }
            if let Some(e) = e {
                for (s, t) in urteil(e) { ui.horizontal(|ui| { let (y, c) = if s == 0 { (Sym::Haken, GUT) } else { (Sym::Warnung, MITTEL) }; sym_ui(ui, y, 16.0, c); ui.add(Label::new(t).wrap()); }); }
                leise(ui, format!("Zuletzt am {}{}, {} übertragen. Gemessen gegen die nächste Cloudflare-Messstelle, sie sieht dabei deine IP-Adresse.", datum(&e.zeit), if e.name.is_empty() { String::new() } else { format!(" über {}", e.name) }, gr_dez(e.menge)));
            } else if !laeuft { leise(ui, "Dauert etwa 25 Sekunden und überträgt so viel, wie deine Leitung hergibt: bei 250 Mbit/s etwa 300 MB, bei Gigabit über 2 GB. Gemessen wird gegen die nächste Cloudflare-Messstelle, sie sieht dabei deine IP-Adresse."); }
            if self.verlauf && !self.alt.is_empty() {
                ui.separator();
                ScrollArea::vertical().id_salt("speedalt").max_height(170.0).auto_shrink([false, true]).show(ui, |ui| Grid::new("speedalt").num_columns(6).striped(true).spacing([26.0, 6.0]).show(ui, |ui| {
                    for t in ["Wann", "Verbindung", "Download", "Upload", "Ping", "Ping unter Last"] { ui.label(fett(t, 13.0)); }
                    ui.end_row();
                    for e in self.alt.iter().rev().take(100) {
                        ui.add(Label::new(RichText::new(datum(&e.zeit)).color(schwach(ui))).extend());
                        ui.label(format!("{}{}", if e.wlan { "WLAN " } else { "" }, e.name));
                        ui.label(format!("{} Mbit/s", mbit(e.down)));
                        ui.label(format!("{} Mbit/s", mbit(e.up)));
                        ui.label(format!("{:.0} ms", e.ping));
                        ui.label(format!("{:.0} ms", e.ping_down.max(e.ping_up)));
                        ui.end_row();
                    }
                }));
            }
        });
        if stopp { if let Some((j, _)) = &self.lauf { j.p.stopp.store(true, Relaxed); } }
        if start {
            let los = self.los.clone();
            if self.verb.da.as_ref().is_some_and(|v| v.getaktet) { g.frag("Trotzdem testen?", "Windows meldet für diese Verbindung ein begrenztes Datenvolumen, zum Beispiel einen Handy-Hotspot. Der Test kann mehrere hundert MB verbrauchen.", "Testen", false, move |_| los.store(true, Relaxed)); } else { los.store(true, Relaxed); }
        }
        if laeuft { ui.ctx().request_repaint_after(Duration::from_millis(100)); }
    }
}
/// „2026-12-31 11.40.00“ → „31.12.2026, 11:40“
fn datum(z: &str) -> String { let (Some(d), Some(u)) = (z.get(..10), z.get(11..16)) else { return z.into() }; let t: Vec<&str> = d.split('-').collect(); if t.len() != 3 { return z.into(); } format!("{}.{}.{}, {}", t[2], t[1], t[0], u.replace('.', ":")) }
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let v = verbindung();
    let r = messen(&v.clone().unwrap_or_default(), Default::default(), &Fortschritt::neu());
    // Gegenprobe ohne Rigly dazwischen: bremst das Mitzählen?
    let k: Vec<_> = (0..FADEN).filter_map(|_| curl(&["-o".into(), "NUL".into(), "-w".into(), "%{speed_download} ".into(), "--max-time".into(), "8".into(), format!("https://{HOST}/__down?bytes=99000000")]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()).collect();
    let probe: f64 = k.into_iter().filter_map(|k| String::from_utf8_lossy(&k.wait_with_output().ok()?.stdout).trim().parse::<f64>().ok()).sum::<f64>() * 8e-6;
    vec![("Gegenprobe Download", Ok(format!("{probe:.0} Mbit/s"))), ("Verbindung", v.map(|v| format!("{v:?}"))), ("Speedtest", r.and_then(|e| if e.down > 1.0 && e.up > 1.0 && e.ping > 0.0 { Ok(format!("{e:?}")) } else { Err(format!("{e:?}")) }))]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auswerten() {
        assert_eq!(mitte(&mut [5.0, 1.0, 3.0]), Some(3.0));
        assert_eq!(mitte(&mut []), None);
        assert_eq!(datum("2026-12-31 11.40.09"), "31.12.2026, 11:40");
        assert_eq!((mbit(187.4), mbit(46.24)), ("187".into(), "46,2".into()));
        let e = SpeedErg { ping: 14.0, ping_down: 20.0, ping_up: 131.0, router: Some(30.0), wlan: true, ..Default::default() };
        assert_eq!(urteil(&e).iter().map(|x| x.0).collect::<Vec<_>>(), [1, 1]);
        assert_eq!(urteil(&SpeedErg { ping: 14.0, ping_down: 30.0, router: Some(2.0), ..Default::default() }).iter().map(|x| x.0).collect::<Vec<_>>(), [0, 0]);
    }
}
