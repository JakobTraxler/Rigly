//! Nur zum Fotografieren der Oberfläche mit Beispieldaten (Feature „demo“, nie im fertigen Programm).
use crate::live::*;
use crate::programme::*;
use crate::util::*;
use crate::*;
pub fn daten() -> Daten {
    let mut d = daten_roh();
    d.prozesse[1].gpu_nv = 18.0; d.prozesse[4].gpu_nv = 9.0;
    for p in &mut d.prozesse { p.watt = Some(p.cpu * 0.62 + p.gpu_nv * 0.3); }
    d.strom = crate::strom::Strom { programme: Some(d.prozesse.iter().filter_map(|p| p.watt).sum()), rest: Some(17.0) };
    if std::env::var("RIGLY_EDIT").is_ok_and(|x| !x.is_empty()) {
        d.bilanz = crate::leistung::Bilanz { netz: false, laden: 0.0, entladen: 40.0, verbrauch: Some(40.0), genau: true, eingang: None, gelernt: true };
        if let Some(a) = &mut d.akku { a.netz = false; a.watt = Some(-40.0); }
        d.usb = vec![("h".into(), "Handy".into(), crate::strom::UsbWatt::Watt(7.0))];
    }
    use crate::live::Sensor;
    let se = |t: &str, n: &str, w: f32| Sensor { g: "CPU".into(), a: "Cpu".into(), n: n.into(), t: t.into(), w };
    d.sensoren = vec![se("Temperature", "CPU Package", 58.0), se("Temperature", "Core Max", 61.0), se("Temperature", "P-Core #1", 57.0), se("Temperature", "P-Core #2", 61.0), se("Temperature", "E-Core #1", 52.0), se("Temperature", "P-Core #1 Distance to TjMax", 43.0), se("Voltage", "CPU Core", 1.082), se("Power", "CPU Package", 28.4), se("Power", "CPU Cores", 21.0), se("Power", "CPU Graphics", 1.2), se("Clock", "P-Core #1", 3910.0), se("Clock", "E-Core #1", 2700.0)];
    d.kern_schnell = (0..16).map(|i| i < 8).collect();
    d.kern_mhz = (0..16).map(|i| if i < 8 { 3900 } else { 2700 }).collect();
    d.limit = Some(100.0);
    d.luefter = vec![2400.0, 2300.0];
    d.ram = crate::mess::RamLage { da: true, standby: 9_800 << 20, leer: 6_100 << 20, geaendert: 420 << 20, zugesagt: 19_000 << 20, zusage_max: 40_000 << 20, kern_fest: 900 << 20, kern_lose: 1200 << 20, seiten: 12.0, datei: Some(3.0) };
    d.platten = vec![crate::mess::Tempo { nr: 0, lesen: 84e6, schreiben: 12e6, aktiv: 9.0, antwort: 0.2 }];
    d.ssds[0].mehr = vec![("Firmware".into(), "4B2QJXD7".into()), ("Reservespeicher".into(), "100 % übrig (Grenze 10 %)".into()), ("Hart ausgeschaltet".into(), "14-mal".into())];
    d.v.lesen = d.v.io.iter().map(|x| x * 2.0).collect();
    d.v.schreiben = d.v.io.iter().rev().map(|x| x * 0.5).collect();
    d.gpus[1].einheiten = vec![("3D".into(), 34.0), ("Video abspielen".into(), 6.0)];
    d.gpus[1].info = [("NVIDIA-Treiber", "610.47"), ("Höchster Takt", "3090 MHz"), ("Anbindung höchstens", "PCIe 5.0 x8"), ("Wattgrenze", "100 W"), ("Bremst ab", "87 °C"), ("Grafik-BIOS", "98.06.1F.00")].iter().map(|x| (x.0.into(), x.1.into())).collect();
    d.gpus[0].gemeinsam = Some(900 << 20);
    let mut w = vec![];
    for i in 0..60 { let mut x = d.clone(); x.cpu = d.v.cpu[i + 60]; for s in &mut x.sensoren { s.w *= 0.82 + 0.3 * ((i as f32 * 0.31).sin() * 0.5 + 0.5); } crate::mess::eintragen(&mut w, crate::mess::sammeln(&x)); }
    crate::mess::eintragen(&mut w, crate::mess::sammeln(&d));
    d.werte = std::sync::Arc::new(w);
    d
}
fn daten_roh() -> Daten {
    let w = |n: usize, a: f32, b: f32, s: f32| -> std::collections::VecDeque<f32> { (0..n).map(|i| { let x = i as f32; a + b * ((x * 0.13 + s).sin() * 0.6 + (x * 0.41 + s * 2.0).sin() * 0.3 + (x * 1.7 + s).sin() * 0.12) }).collect() };
    let p = |pid, name: &str, titel: &str, cpu, mb: u64, io, gpu, h| Proz { pid, eltern: 4, start: 1, name: name.into(), titel: titel.into(), cpu, ram: mb << 20, lesen: io, gpu, haengt: h, exe: Some(r"C:\x.exe".into()), ..Default::default() };
    Daten {
        takt: 9, cpu_name: "Beispiel-Prozessor".into(), cpu: 23.0, kerne: (0..16).map(|i| 12.0 + (i * 37 % 61) as f32).collect(), mhz: 3870, ram_ges: 32 << 30, ram_belegt: 14_400 << 20,
        cpu_temp: Some(58.0), ram_temp: Some(44.0), cpu_watt: Some(28.4), laufzeit: 3 * 86400 + 5 * 3600, sensor_status: "ok".into(),
        bilanz: crate::leistung::Bilanz { netz: true, laden: 38.4, entladen: 0.0, verbrauch: Some(46.0), genau: false, eingang: Some(84.4), gelernt: true },
        gpus: vec![Gpu { name: "Intel UHD Graphics".into(), last: 12.0, temp: None, ..Default::default() }, Gpu { nvidia: true, name: "NVIDIA GeForce RTX 5060 Laptop GPU".into(), last: 34.0, temp: Some(51.0), watt: Some(32.5), takt: Some(1755), luefter: None, vram: Some((2300 << 20, 8 << 30)), ..Default::default() }],
        akku: Some(Akku { prozent: 82.0, netz: true, watt: Some(38.4), volt: Some(16.9), neu_wh: 70.0, jetzt_wh: 64.8, zyklen: Some(112) }),
        ssds: vec![Ssd { name: "Beispiel-SSD 1 TB".into(), groesse: 1_024_000_000_000, art: "NVMe".into(), temp: Some(43.0), gesund: Some(97.0), geschrieben: Some(14_200_000_000_000), gelesen: Some(19_800_000_000_000), stunden: Some(1840), starts: Some(612), fehler: Some(0), ..Default::default() }],
        volumen: vec![Volumen { pfad: r"C:\".into(), name: "Windows".into(), ges: 1_022_000_000_000, frei: 365_000_000_000 }, Volumen { pfad: r"D:\".into(), name: "Daten".into(), ges: 499_000_000_000, frei: 47_000_000_000 }],
        netze: vec![Netz { name: "WLAN".into(), rein: 2_400_000.0, raus: 310_000.0, summe_rein: 18_300_000_000, summe_raus: 2_100_000_000 }],
        prozesse: vec![p(8120, "Bambu Studio.exe", "Halter_v3 – BambuStudio", 0.0, 1480, 0, 0.0, true), p(5216, "chrome.exe", "Onshape – Google Chrome", 7.8, 1920, 420_000, 18.0, false), Proz { eltern: 5216, ..p(5300, "chrome.exe", "", 1.1, 640, 0, 2.0, false) }, Proz { eltern: 5216, ..p(5340, "chrome.exe", "", 0.4, 310, 0, 0.0, false) }, p(9004, "Chiply.exe", "Chiply", 4.1, 310, 0, 9.0, false),
            p(3320, "Lightroom.exe", "Lightroom", 6.2, 3260, 18_400_000, 12.0, false), p(1520, "dwm.exe", "", 1.6, 190, 0, 6.0, false), p(7012, "Quittly.exe", "Quittly", 0.3, 240, 0, 0.0, false), p(2210, "explorer.exe", "Downloads", 0.5, 260, 90_000, 1.0, false),
            p(6400, "OneDrive.exe", "", 0.9, 180, 1_200_000, 0.0, false), p(1100, "svchost.exe", "", 0.4, 95, 12_000, 0.0, false), p(1188, "svchost.exe", "", 0.1, 48, 0, 0.0, false), p(4410, "Discord.exe", "Discord", 1.2, 520, 30_000, 2.0, false), p(4, "System", "", 0.7, 4, 240_000, 0.0, false), p(1890, "MsMpEng.exe", "", 0.8, 310, 600_000, 0.0, false), p(7740, "Spotify.exe", "Spotify", 0.6, 380, 0, 1.0, false), p(5588, "Pickly.exe", "Pickly", 0.2, 210, 0, 0.0, false)],
        v: Verlauf { lesen: Default::default(), schreiben: Default::default(), cpu: w(120, 24.0, 16.0, 0.0), io: w(120, 2.4e7, 1.8e7, 0.7), prog_watt: w(120, 24.0, 9.0, 1.7), ram: w(120, 45.0, 2.0, 1.0), cpu_temp: w(120, 57.0, 5.0, 0.5), gpus: vec![(w(120, 14.0, 9.0, 1.0), Default::default()), (w(120, 32.0, 14.0, 2.0), w(120, 50.0, 3.0, 2.4))], rein: w(120, 1_800_000.0, 1_400_000.0, 1.0), raus: w(120, 300_000.0, 200_000.0, 3.0), laden: w(120, 38.0, 1.0, 1.2), verbrauch: w(120, 46.0, 9.0, 0.3), eingang: w(120, 84.0, 9.5, 0.3) },
        ..Default::default()
    }
}
pub fn fuellen(a: &mut App) {
    let p = |n: &str, f: &str, v: &str, mb: u64, d: &str| Prg { name: n.into(), firma: f.into(), version: v.into(), groesse: mb * 1_000_000, datum: d.into(), schluessel: n.into(), ..Default::default() };
    a.pr.liste.da = Some(vec![p("Adobe Lightroom", "Adobe Inc.", "9.1", 2900, "2026-11-14"), p("Audacity", "Audacity Team", "3.7.5", 84, "2026-08-02"), p("Bambu Studio", "Bambu Lab", "2.4.0.70", 690, "2026-12-03"), p("Chiply", "Jakob Traxler", "0.19.1", 31, "2026-12-28"), p("Discord", "Discord Inc.", "1.0.9219", 410, "2026-10-19"), p("Estlcam 12", "Christian Knüll", "12.130", 64, "2026-11-22"),
        p("Google Chrome", "Google LLC", "143.0.7499", 620, "2026-12-18"), p("Pickly", "Jakob Traxler", "2.2.0", 92, "2026-12-22"), p("Quittly", "Jakob Traxler", "1.0.6", 430, "2026-12-30"), p("Revo Uninstaller", "VS Revo Group", "2.6.8", 46, "2026-12-29"), p("Spotify", "Spotify AB", "1.2.77", 380, "2026-09-07"), p("VLC media player", "VideoLAN", "3.0.23", 190, "2026-07-11")]);
    a.pr.gewaehlt = Some("Revo Uninstaller".into());
    mehr(a);
}
pub fn mehr(a: &mut App) {
    use crate::{aufraeumen::*, reg::*, updates::*, windows_seite::*};
    let u = |n: &str, i: &str, x: &str, y: &str| Upd { name: n.into(), id: i.into(), alt: x.into(), neu: y.into(), quelle: "winget".into() };
    a.up.upd.da = Some(vec![u("Audacity 3.7.5", "Audacity.Audacity", "3.7.5", "3.7.7"), u("Discord", "Discord.Discord", "1.0.9219", "1.0.9224"), u("VLC media player", "VideoLAN.VLC", "3.0.21", "3.0.23"), u("Google Chrome", "Google.Chrome", "143.0.7499", "143.0.7512")]);
    let au = |n: &str, b: &str, an, w: Option<Wurzel>| Auto { name: n.into(), befehl: b.into(), an, fehlt: n == "Altes Tool", ort: match w { Some(w) => Ort::Reg { w, zustand: "Run", pfad: "" }, None => Ort::Aufgabe { pfad: "".into() } } };
    a.up.auto.da = Some(vec![au("Altes Tool", r"C:\Program Files\Alt\tool.exe", true, Some(Wurzel::Hklm)), au("Discord", r"C:\Users\Beispiel\AppData\Local\Discord\Update.exe --processStart Discord.exe", false, Some(Wurzel::Hkcu)), au("OneDrive", r"C:\Program Files\Microsoft OneDrive\OneDrive.exe /background", true, Some(Wurzel::Hkcu)), au("SecurityHealth", r"C:\Windows\System32\SecurityHealthSystray.exe", true, Some(Wurzel::Hklm)), au("Spotify", r"C:\Users\Beispiel\AppData\Roaming\Spotify\Spotify.exe --autostart", false, Some(Wurzel::Hkcu)), au("GoogleUpdaterTask", r"C:\Program Files (x86)\Google\GoogleUpdater\updater.exe --wake", true, None)]);
    let k = |t, i, an, g, n| Kat { titel: t, info: i, an, orte: vec![], papierkorb: false, groesse: g, zahl: n };
    a.au.kat.da = Some(vec![k("Temporäre Dateien", "Reste von Programmen und Installern, älter als ein Tag", true, 4_820_000_000, 8312), k("Geladene Windows-Updates", "Bereits installierte Update-Pakete, älter als 5 Tage", true, 2_140_000_000, 418), k("Browser-Zwischenspeicher", "Chrome, Edge, Brave, Vivaldi, Firefox. Anmeldungen und Lesezeichen bleiben. Browser vorher schließen", true, 1_630_000_000, 9240), k("Übermittlungsoptimierung", "Update-Dateien, die Windows für andere PCs aufhebt", true, 610_000_000, 37), k("Absturzberichte", "Werden für die Absturz-Analyse gebraucht. Nur löschen, wenn alles läuft", false, 380_000_000, 21), k("Grafik-Zwischenspeicher", "Wird neu aufgebaut, Spiele und CAD ruckeln danach anfangs kurz", false, 940_000_000, 512), k("Papierkorb", "Leert den Papierkorb aller Laufwerke endgültig", false, 7_300_000_000, 143)]);
    let z = |w, p: &str, v: Option<&str>| Ziel { w, pfad: p.into(), wert: v.map(|x| x.into()) };
    a.au.reg.da = Some(vec![Fund { ziel: z(Wurzel::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\alt.exe", None), art: "Programmpfad", grund: r"C:\Program Files\Alt\alt.exe gibt es nicht mehr".into(), an: true, vorsicht: false }, Fund { ziel: z(Wurzel::Hkcu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", Some("Altes Tool")), art: "Autostart", grund: r"C:\Program Files\Alt\tool.exe gibt es nicht mehr".into(), an: true, vorsicht: false }, Fund { ziel: z(Wurzel::Hklm, r"SOFTWARE\Classes\CLSID\{0A1B2C3D-1111-2222-3333-444455556666}", None), art: "COM", grund: r"C:\Program Files\Alt\shell.dll gibt es nicht mehr".into(), an: false, vorsicht: true }]);
    let d = |p: &str| (Datei { pfad: p.into(), groesse: 0, zeit: std::time::SystemTime::now() }, false);
    a.au.ordner = vec![r"D:\Projekte".into()];
    a.au.dop.da = Some((vec![Gruppe { groesse: 184_000_000, dateien: vec![d(r"D:\Projekte\Halter\Halter_v3.step"), { let mut x = d(r"D:\Projekte\Alt\Halter_v3 - Kopie.step"); x.1 = true; x }] }, Gruppe { groesse: 42_000_000, dateien: vec![d(r"D:\Projekte\Bilder\Werkstatt.arw"), d(r"D:\Projekte\Sortiert\Werkstatt.arw"), d(r"D:\Projekte\Sortiert\Neu\Werkstatt.arw")] }], 12));
    let h = |g: &str, z: &[(&str, &str)]| Hw { g: g.into(), z: z.iter().map(|x| (x.0.into(), x.1.into())).collect() };
    a.wi.hw.da = Some(vec![h("Windows", &[("Version", "Microsoft Windows 11 Pro 25H2"), ("Build", "26200")]), h("Gerät", &[("Modell", "Beispiel Laptop"), ("BIOS", "1.14, 2026-09-02"), ("Secure Boot", "an")]), h("Prozessor", &[("Modell", "Beispiel-Prozessor"), ("Kerne", "8 Kerne, 16 Threads"), ("Grundtakt", "2600 MHz")]), h("Arbeitsspeicher", &[("Modul 1", "16 GB DDR5, 5600 MT/s"), ("Modul 2", "16 GB DDR5, 5600 MT/s")]), h("Grafik", &[("NVIDIA GeForce RTX 5060 Laptop GPU", "Treiber vom 2026-12-09, 2560 x 1600 @ 165 Hz")])]);
    a.wi.modus.da = Some(crate::modus::Stand { windows: 1, lenovo: Some(crate::modus::Lenovo { stufe: 2, netz: true }), huawei: None });
    a.pc_demo();
    a.wi.hersteller = Some(("Beispiel Laptop 16".into(), Some("Lenovo Vantage")));
    a.wi.erg.da = Some(vec![]);
    a.g.luefter.kann.da = Some(Some(crate::luefter::Art::Lenovo(crate::luefter::Lenovo { weg: "neu".into(), voll: 0, upm: vec![1500, 1800, 2100, 2400, 2700, 3000, 3300, 3700, 4200, 4800], temp: vec![40, 45, 50, 55, 60, 65, 70, 75, 80, 90] })));
    a.g.opt.kurven[1].an = true;
    a.g.modus = a.wi.modus.da;
    a.ges.demo();
    a.sich.v.da = Some(crate::sicherheit::Stand { dienst: true, echtzeit: true, alter: Some(0.0), schnell: Some("01.01.2027 18:20".into()), pua: true, cloud: true, ausnahmen: Some(vec![r"D:\Projekte\Arduino".into()]), ..Default::default() });
    let lw = |p: &str, n: &str, g: u64, f: u64, d| crate::optimieren::Lw { pfad: p.into(), name: n.into(), ges: g << 30, frei: f << 30, dreht: d, fs: "NTFS".into() };
    a.optim.v.da = Some(vec![lw(r"C:\", "Windows", 950, 340, Some(false)), lw(r"E:\", "Archiv", 1860, 700, Some(true))]);
    let k = |n: &str, v: &str, i: &str| crate::grafiktreiber::Karte { name: n.into(), version: Some(v.into()), datum: Some("14.10.2025".into()), id: i.into() };
    a.up.grafik.v.da = Some(vec![k("NVIDIA GeForce GTX 750 Ti", "32.0.15.8142", "PCI\\VEN_10DE"), k("AMD Radeon RX 6600", "32.0.21", "PCI\\VEN_1002")]);
    a.up.grafik.an.da = Some(crate::grafiktreiber::Angebot { version: "582.78".into(), groesse: "712 MB".into(), ..Default::default() });

    a.g.zahl_updates = Some(4);
    for (i, n) in ["notepad.exe", "regedit.exe", "explorer.exe"].iter().enumerate() { if let Some(b) = crate::icons::laden(&crate::util::windir().join(n).display().to_string()) { a.g.sym.setzen(&format!("demo{i}"), b); } }
    if let Some(v) = &mut a.pr.liste.da { for (i, p) in v.iter_mut().enumerate() { p.icon = format!("demo{}", i % 4); } }
    if std::env::var("RIGLY_EDIT").is_ok_and(|x| !x.is_empty()) { a.ub.bearbeiten = true; }
    speicher(a);
    a.pr.wahl = ["Revo Uninstaller", "Spotify", "Audacity"].iter().map(|x| x.to_string()).collect();
    a.g.opt.ausgeblendet = vec![("Discord.Discord".into(), "Discord".into())];
    let w = |a: &str, w: &str, g: &str| crate::strom::Wach { art: a.into(), wer: w.into(), grund: g.into() };
    let gp = |n: &str, mb, last| crate::strom::GpuProz { name: n.into(), exe: format!(r"C:\Programme\{n}"), mb, last };
    a.wi.fress.da = Some(crate::strom::Fresser { karte: Some(true), sperren: vec![w("Bildschirm bleibt an", "chrome.exe", "Video Wake Lock")], gpu: vec![gp("chrome.exe", 412.0, 18.0), gp("Chiply.exe", 260.0, 9.0), gp("Discord.exe", 96.0, 0.0)] });
}
fn speicher(a: &mut App) {
    use crate::aufraeumen::*;
    let k = |p: String, mb: u64, v: Vec<Knoten>| Knoten { name: std::path::Path::new(&p).file_name().unwrap_or(std::ffi::OsStr::new(&p)).to_string_lossy().into(), pfad: p.into(), groesse: mb << 20, zahl: mb as usize / 9, kinder: v };
    let (w, u) = (windir().display().to_string(), env("USERPROFILE").display().to_string());
    let pf = env("ProgramFiles").display().to_string();
    let nutzer = k(u.clone(), 318_000, vec![k(format!(r"{u}\Pictures"), 136_000, vec![]), k(format!(r"{u}\Videos"), 88_000, vec![]), k(format!(r"{u}\AppData"), 64_000, vec![]), k(format!(r"{u}\Downloads"), 17_400, vec![]), k(format!(r"{u}\Documents"), 12_300, vec![])]);
    let b = k(r"C:\".into(), 610_000, vec![nutzer, k(pf.clone(), 164_000, vec![k(format!(r"{pf}\Adobe"), 40_000, vec![]), k(format!(r"{pf}\Bambu Studio"), 9_000, vec![])]), k(w.clone(), 76_000, vec![k(format!(r"{w}\Temp"), 6_900, vec![])]), k(r"C:\ProgramData".into(), 21_000, vec![]), k(r"C:\Werkstatt".into(), 14_000, vec![]), k(r"C:\$Recycle.Bin".into(), 1_500, vec![])]);
    let d = k(r"D:\".into(), 420_000, vec![k(r"D:\Projekte".into(), 300_000, vec![])]);
    a.au.lw = r"C:\".into();
    a.au.karten = [(r"C:\".to_string(), Karte { baum: b, gross: vec![], gesperrt: 3 }), (r"D:\".to_string(), Karte { baum: d, gross: vec![], gesperrt: 0 })].into();
    use crate::platten::*;
    let t = |nr, b: &str, ab: u64, gb: f64, fs: &str, n: &str, frei: f64, art: &str| Teil { nr, buchstabe: (!b.is_empty()).then(|| b.into()), ab: ab * 1_000_000_000 + 1_048_576, groesse: (gb * 1e9) as u64, fs: Some(fs.into()), name: Some(n.into()), frei: Some((frei * 1e9) as u64), art: Some(art.into()), system: b == "C" };
    let p = |nr, n: &str, gb: f64, bus: &str, m: &str, w, stil: &str, teile| Platte { nr, name: Some(n.into()), groesse: (gb * 1e9) as u64, bus: Some(bus.into()), medium: Some(m.into()), stil: Some(stil.into()), zustand: Some("Healthy".into()), wechsel: w, teile, ..Default::default() };
    a.pl.v.da = Some(vec![p(10, "Beispiel NVMe 1 TB", 1024.0, "NVMe", "SSD", false, "GPT", vec![t(1, "", 0, 0.3, "FAT32", "", 0.1, "System"), t(2, "C", 1, 1022.0, "NTFS", "Windows", 365.0, "Basic")]), p(11, "Beispiel NVMe 500 GB", 500.0, "NVMe", "SSD", false, "GPT", vec![t(1, "D", 0, 499.9, "NTFS", "Daten", 47.0, "Basic")]), p(12, "Externe Festplatte", 2000.0, "USB", "HDD", false, "GPT", vec![t(1, "E", 0, 1999.0, "NTFS", "Archiv", 800.0, "Basic")]), p(13, "USB-Stick", 64.0, "USB", "", true, "MBR", vec![t(1, "G", 0, 48.0, "FAT32", "STICK", 35.6, "FAT32")])]);
    a.pl.wahl = Some(13);
    a.up.start.da = Some([("onedrive.exe", 1.3, 31.0), (r"c:\program files\alt\tool.exe", 3.8, 142.0), ("updater.exe", 0.7, 2.1), ("securityhealthsystray.exe", 0.1, 0.2)].iter().map(|x| crate::updates::Startwert { exe: x.0.into(), cpu: x.1, mb: x.2 }).collect());
    let g = |n: &str, k: &str, f: &str, v: &str, d: &str, c| crate::treiber::Geraet { id: n.into(), name: Some(n.into()), klasse: Some(k.into()), firma: Some(f.into()), version: Some(v.into()), datum: Some(d.into()), inf: Some("oem1.inf".into()), code: c };
    a.up.ger.da = Some(vec![g("Bluetooth-Adapter", "Bluetooth", "Beispiel", "22.40", "2025-02-03", 10), g("NVIDIA GeForce RTX 5060 Laptop GPU", "Display", "NVIDIA", "32.0.15", "2026-12-09", 0), g("Intel(R) Graphics", "Display", "Intel", "32.0.101", "2026-11-21", 0), g("Realtek(R) Audio", "MEDIA", "Realtek", "6.0.9", "2026-08-01", 0), g("Intel(R) Wi-Fi 6E AX211", "Net", "Intel", "23.1", "2026-09-10", 0), g("USB-SERIAL CH340", "Ports", "wch.cn", "3.9", "2024-02-01", 0), g("NVMe-Controller", "SCSIAdapter", "Beispiel", "4.1", "2025-05-05", 0), g("Chipsatz", "System", "Intel", "10.1", "2025-05-05", 0)]);
    a.up.ansicht.auf.insert(crate::treiber::Gr::Grafik);
    a.pr.apps.da = Some(["WhatsApp", "Spotify", "Clipchamp", "Xbox", "Rechner"].iter().map(|n| Apx { name: format!("X.{n}"), voll: n.to_string(), version: "2.2587.10".into(), ..Default::default() }).collect());
    *sperre(&a.pr.app_gr) = [("WhatsApp", 612, 2900), ("Spotify", 380, 1100), ("Clipchamp", 210, 0), ("Xbox", 145, 12)].iter().map(|x| (x.0.to_string(), ((x.1 as u64) << 20, (x.2 as u64) << 20))).collect();
}
/// Zustände, die man sonst nur durch Klicken sieht
fn ansicht(a: &mut App, n: u8) {
    use crate::{assistent::*, programme::*, reg::*};
    a.pl.demo_zu();
    a.ret.demo(n == 1);
    a.lv.tab = (n > 0) as usize; a.lv.was = (n as usize).saturating_sub(1).min(4);
    a.lv.speed.demo(n == 1);
    a.up.tab = [0, 2, 1, 3, 0, 0][n.min(5) as usize];
    a.te.demo(n == 1);
    a.pr.tab = (n == 5) as usize;
    a.au.ansicht = [0, 1, 0, 2, 3, 0][n.min(5) as usize];
    a.au.liste = n == 2;
    if n == 1 && matches!(a.seite, Pc(crate::mess::Teil::Platten, 6)) { a.pl.demo_dialog(); }
    if (1..5).contains(&n) && a.pr.ass.is_none() {
        let p = a.pr.liste.da.as_ref().unwrap().iter().find(|p| p.name == "Spotify").unwrap().clone();
        let r = |w, pf: &str, wert: Option<&str>, s, z| Rest { was: Was::Reg(Ziel { w, pfad: pf.into(), wert: wert.map(|x| x.into()) }), sicher: s, an: s, groesse: 0, zahl: z, grund: "Name passt zum Programm".into() };
        let d = |p: &str, mb: u64, s, z| Rest { was: Was::Datei(p.into()), sicher: s, an: s, groesse: mb << 20, zahl: z, grund: "Name passt zum Programm".into() };
        let v = vec![r(Wurzel::Hkcu, r"SOFTWARE\Spotify", None, true, 9), r(Wurzel::Hkcu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", Some("Spotify"), true, 1), r(Wurzel::Hkcu, r"SOFTWARE\Microsoft\Internet Explorer\Low Rights\Spotify", None, false, 1), r(Wurzel::Hklm, r"SOFTWARE\Classes\spotify", None, true, 3), d(r"C:\Users\Beispiel\AppData\Roaming\Spotify", 1126, true, 240), d(r"C:\Users\Beispiel\AppData\Local\Spotify", 96, true, 28), d(r"C:\Users\Beispiel\Documents\Spotify", 4, false, 3)];
        let ass = Assistent::demo(vec![p], n as usize, v);
        *sperre(&ass.stand) = Suchstand { ort: r"HKCU\SOFTWARE".into(), reg: 4, ordner: 3, dateien: 271, groesse: 1_285_000_000, zuletzt: vec![(true, r"HKCU\SOFTWARE\Spotify".into(), "9 Einträge".into()), (false, r"C:\Users\Beispiel\AppData\Roaming\Spotify".into(), "1,1 GB".into())] };
        a.pr.ass = Some(ass);
    }
    if n == 6 && a.jagd.is_none() { a.jagd = Some(crate::jagd::Jagd::demo(crate::jagd::Beute { titel: "Spotify".into(), exe: r"C:\x.exe".into(), art: crate::jagd::Art::Programm("Spotify".into()), rahmen: (0, 0, 1, 1) })); }
}
#[derive(Default)]
pub struct Foto { n: usize, warte: usize, fertig: bool, bild: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<ColorImage>>>> }
/// Geht alle Seiten hell und dunkel durch und legt PNG-Rohdaten ab.
pub fn foto(a: &mut App, ctx: &Context) {
    let Ok(ziel) = std::env::var("RIGLY_SHOT") else { return };
    if ziel.is_empty() || a.foto.fertig { return }
    let mut alle: Vec<(Seite, String)> = MENUE.iter().flat_map(|g| g.1.iter().map(|x| (x.0, x.3.to_string()))).chain([(Einstellungen, "einstellungen".to_string())]).collect();
    for (t, n) in crate::pc::TEILE.iter().skip(1) { let r = crate::pc::reiter_von(*t); for k in if r.is_empty() { vec![0] } else { r.iter().map(|x| x.0).collect() } { alle.push((Pc(*t, k), format!("pc_{}_{k}", n.split(' ').next().unwrap().to_lowercase()))); } }
    if let Ok(f) = std::env::var("RIGLY_NUR") { if !f.is_empty() { alle.retain(|x| x.1.contains(&f)); } }
    ctx.request_repaint();
    let bild = sperre(&a.foto.bild).take();
    if let Some(b) = bild {
        let (s, d) = (a.foto.n / 2, a.foto.n % 2);
        let mut v = format!("P6\n{} {}\n255\n", b.size()[0], b.size()[1]).into_bytes();
        for p in b.pixels().iter() { v.extend([p.r(), p.g(), p.b()]); }
        let _ = std::fs::write(format!("{ziel}/{}_{}.ppm", alle[s].1, if d == 0 { "hell" } else { "dunkel" }), v);
        a.foto.n += 1;
        a.foto.warte = 0;
        if a.foto.n / 2 >= alle.len() { a.foto.fertig = true; ctx.send_viewport_cmd(ViewportCommand::Close); return; }
    }
    let (s, d) = (a.foto.n / 2, a.foto.n % 2);
    a.seite = alle[s].0;
    ansicht(a, std::env::var("RIGLY_SICHT").ok().and_then(|t| t.parse().ok()).unwrap_or(0));
    thema(ctx, 1 + d as u8);
    a.foto.warte += 1;
    if a.foto.warte == 6 { let z = a.foto.bild.clone(); ctx.request_screenshot(move |b| *sperre(&z) = Some(b)); }
}
