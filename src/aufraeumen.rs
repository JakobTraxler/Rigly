//! Speicher aufräumen, große Ordner finden, doppelte Dateien, Registry-Bereinigung.
use crate::reg::{self, Wurzel, Ziel};
use crate::ui::*;
use crate::updates::haken;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use egui_extras::Column;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

// ------------------------------------------------------------------ Aufräum-Kategorien
#[derive(Clone)]
pub struct Kat {
    pub titel: &'static str,
    pub info: &'static str,
    pub an: bool,
    /// (Pfad, Mindestalter in Tagen)
    pub orte: Vec<(PathBuf, f64)>,
    pub papierkorb: bool,
    pub groesse: u64,
    pub zahl: usize,
}
/// Es werden nur Ordner geleert, die auch nach Zwischenspeicher heißen. Falsch gesetzte Umgebungsvariablen (TEMP=C:\) richten so nichts an.
pub fn cache_ok(p: &Path) -> bool {
    let Some(n) = norm(p) else { return false };
    let l = n.rsplit('\\').next().unwrap_or("").to_string();
    n.split('\\').count() >= 2 && (["temp", "tmp", "download", "crashdumps", "minidump", "memory.dmp", "reportarchive", "reportqueue", "cache", "cache_data", "code cache", "cache2", "gpucache", "dxcache", "glcache", "d3dscache"].contains(&l.as_str())
        || l.starts_with("thumbcache_") && l.ends_with(".db"))
}
fn kategorien() -> Vec<Kat> {
    let (l, w, pd) = (env("LOCALAPPDATA"), windir(), env("ProgramData"));
    let k = |titel, info, an, orte: Vec<(PathBuf, f64)>| Kat { titel, info, an, orte: orte.into_iter().filter(|o| cache_ok(&o.0) && o.0.exists()).collect(), papierkorb: false, groesse: 0, zahl: 0 };
    let mut b = vec![];
    for u in [r"Google\Chrome\User Data", r"Microsoft\Edge\User Data", r"BraveSoftware\Brave-Browser\User Data", r"Vivaldi\User Data"] {
        for e in std::fs::read_dir(l.join(u)).into_iter().flatten().flatten() {
            for c in [r"Cache\Cache_Data", "Code Cache", "GPUCache"] { b.push((e.path().join(c), 0.0)); }
        }
    }
    for e in std::fs::read_dir(l.join(r"Mozilla\Firefox\Profiles")).into_iter().flatten().flatten() { b.push((e.path().join("cache2"), 0.0)); }
    let thumbs = std::fs::read_dir(l.join(r"Microsoft\Windows\Explorer")).into_iter().flatten().flatten().map(|e| (e.path(), 0.0)).collect();
    let mut v = vec![
        k("Temporäre Dateien", "Reste von Programmen und Installern, älter als ein Tag", true, vec![(env("TEMP"), 1.0), (w.join("Temp"), 1.0)]),
        k("Geladene Windows-Updates", "Bereits installierte Update-Pakete, älter als 5 Tage", true, vec![(w.join(r"SoftwareDistribution\Download"), 5.0)]),
        k("Browser-Zwischenspeicher", "Chrome, Edge, Brave, Vivaldi, Firefox. Anmeldungen und Lesezeichen bleiben. Browser vorher schließen", true, b),
        k("Übermittlungsoptimierung", "Update-Dateien, die Windows für andere PCs aufhebt", true, vec![(w.join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"), 0.0)]),
        k("Absturzberichte", "Werden für die Absturz-Analyse gebraucht. Nur löschen, wenn alles läuft", false, vec![(l.join("CrashDumps"), 0.0), (w.join("Minidump"), 0.0), (w.join("MEMORY.DMP"), 0.0), (pd.join(r"Microsoft\Windows\WER\ReportArchive"), 0.0), (pd.join(r"Microsoft\Windows\WER\ReportQueue"), 0.0)]),
        k("Grafik-Zwischenspeicher", "Wird neu aufgebaut, Spiele und CAD ruckeln danach anfangs kurz", false, vec![(l.join(r"NVIDIA\DXCache"), 0.0), (l.join(r"NVIDIA\GLCache"), 0.0), (l.join("D3DSCache"), 0.0)]),
        k("Vorschaubilder", "Explorer-Vorschauen, werden bei Bedarf neu erstellt", false, thumbs),
    ];
    v.push(Kat { titel: "Papierkorb", info: "Leert den Papierkorb aller Laufwerke endgültig", an: false, orte: vec![], papierkorb: true, groesse: 0, zahl: 0 });
    v
}
/// Geht alle Dateien durch, ohne Verknüpfungen zu folgen.
fn dateien(p: &Path, tage: f64, f: &Fortschritt, tu: &mut dyn FnMut(&Path, &std::fs::Metadata)) {
    let Ok(m) = p.symlink_metadata() else { return };
    if f.ab() || verknuepfung(&m) { return; }
    if m.is_file() {
        if alter_tage(&m) >= tage { tu(p, &m); }
    } else if let Ok(d) = std::fs::read_dir(p) {
        for e in d.flatten() { dateien(&e.path(), tage, f, tu); }
    }
}
pub fn messen(f: &Fortschritt) -> Erg<Vec<Kat>> {
    let mut v = kategorien();
    for k in &mut v {
        f.sag(format!("{} …", k.titel));
        if k.papierkorb {
            use windows::Win32::UI::Shell::*;
            let mut i = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
            if unsafe { SHQueryRecycleBinW(windows::core::PCWSTR::null(), &mut i) }.is_ok() { k.groesse = i.i64Size.max(0) as u64; k.zahl = i.i64NumItems.max(0) as usize; }
            continue;
        }
        let (mut g, mut n) = (0, 0);
        for (o, t) in &k.orte { dateien(o, *t, f, &mut |_, m| { g += m.len(); n += 1; }); }
        k.groesse = g;
        k.zahl = n;
    }
    if f.ab() { return Err("Abgebrochen.".into()); }
    Ok(v)
}
fn leere_ordner(p: &Path, tage: f64, selbst: bool) {
    let Ok(m) = p.symlink_metadata() else { return };
    if !m.is_dir() || verknuepfung(&m) { return; }
    for e in std::fs::read_dir(p).into_iter().flatten().flatten() { leere_ordner(&e.path(), tage, true); }
    if selbst && alter_tage(&m) >= tage { let _ = std::fs::remove_dir(p); }
}
fn saeubern(v: Vec<Kat>, f: &Fortschritt) -> Erg<String> {
    let (mut g, mut n, mut fest) = (0u64, 0usize, 0usize);
    for k in &v {
        f.sag(format!("{} wird aufgeräumt …", k.titel));
        if k.papierkorb {
            use windows::Win32::UI::Shell::*;
            if unsafe { SHEmptyRecycleBinW(None, windows::core::PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) }.is_ok() { g += k.groesse; n += k.zahl; }
            continue;
        }
        for (o, t) in &k.orte {
            if !cache_ok(o) { continue; }
            dateien(o, *t, f, &mut |p, m| if std::fs::remove_file(p).is_ok() { g += m.len(); n += 1; } else { fest += 1; });
            if o.is_dir() { leere_ordner(o, *t, false); }
        }
        log(&format!("Aufgeräumt: {}", k.titel));
    }
    Ok(format!("{} frei gemacht, {n} Dateien gelöscht.{}", gr(g), if fest > 0 { format!(" {fest} Dateien waren in Verwendung und sind geblieben.") } else { String::new() }))
}

// ------------------------------------------------------------------ Große Ordner
#[derive(Default, Clone)]
pub struct Knoten { pub name: String, pub pfad: PathBuf, pub groesse: u64, pub zahl: usize, pub kinder: Vec<Knoten> }
#[derive(Clone, Debug, PartialEq)]
pub struct Datei { pub pfad: PathBuf, pub groesse: u64, pub zeit: SystemTime }
pub struct Karte { pub baum: Knoten, pub gross: Vec<Datei>, pub gesperrt: usize }
fn vermessen(p: &Path, f: &Fortschritt, gross: &mut Vec<Datei>, gesperrt: &mut usize, n: &mut usize) -> Knoten {
    let mut k = Knoten { name: p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into(), pfad: p.into(), ..Default::default() };
    let Ok(d) = std::fs::read_dir(p) else { *gesperrt += 1; return k };
    for e in d.flatten() {
        if f.ab() { break; }
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            if verknuepfung(&m) && !nur_cloud(&m) { continue; }
            let u = vermessen(&e.path(), f, gross, gesperrt, n);
            k.groesse += u.groesse;
            k.zahl += u.zahl;
            if u.groesse > 5_000_000 { k.kinder.push(u); }
        } else {
            *n += 1;
            if *n % 5000 == 0 { f.sag(format!("{} Dateien gelesen · {}", *n, p.display().to_string().chars().take(70).collect::<String>())); }
            k.zahl += 1;
            // OneDrive-Platzhalter belegen keinen Platz
            if nur_cloud(&m) { continue; }
            k.groesse += m.len();
            if m.len() > 50_000_000 {
                gross.push(Datei { pfad: e.path(), groesse: m.len(), zeit: m.modified().unwrap_or(SystemTime::UNIX_EPOCH) });
                if gross.len() > 2000 { gross.sort_by_key(|d| std::cmp::Reverse(d.groesse)); gross.truncate(500); }
            }
        }
    }
    k.kinder.sort_by_key(|x| std::cmp::Reverse(x.groesse));
    k
}
fn karte_laden(p: PathBuf, f: &Fortschritt) -> Erg<Karte> {
    let (mut g, mut s, mut n) = (vec![], 0, 0);
    let baum = vermessen(&p, f, &mut g, &mut s, &mut n);
    if f.ab() { return Err("Abgebrochen.".into()); }
    g.sort_by_key(|d| std::cmp::Reverse(d.groesse));
    g.truncate(500);
    Ok(Karte { baum, gross: g, gesperrt: s })
}
fn downloads() -> PathBuf {
    use windows::Win32::UI::Shell::*;
    unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KNOWN_FOLDER_FLAG(0), None).ok().and_then(|p| { let s = p.to_string().ok(); windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _)); s }) }
        .map(PathBuf::from).unwrap_or(env("USERPROFILE").join("Downloads"))
}
pub fn downloads_laden(f: &Fortschritt) -> Erg<Vec<Datei>> {
    let mut v = vec![];
    for e in std::fs::read_dir(downloads()).map_err(txt)?.flatten() {
        let Ok(m) = e.metadata() else { continue };
        if e.file_name().eq_ignore_ascii_case("desktop.ini") { continue; }
        v.push(Datei { groesse: if nur_cloud(&m) { 0 } else { crate::programme::ordnergroesse(&e.path(), f) }, pfad: e.path(), zeit: m.modified().unwrap_or(SystemTime::UNIX_EPOCH) });
    }
    v.sort_by_key(|d| std::cmp::Reverse(d.groesse));
    Ok(v)
}

// ------------------------------------------------------------------ Doppelte Dateien
#[derive(Clone, Debug)]
pub struct Gruppe { pub groesse: u64, pub dateien: Vec<(Datei, bool)> }
fn hash(p: &Path, max: u64, f: &Fortschritt) -> Option<blake3::Hash> {
    use std::io::Read;
    let mut d = std::fs::File::open(p).ok()?.take(max);
    let mut h = blake3::Hasher::new();
    let mut b = vec![0u8; 1 << 20];
    loop {
        if f.ab() { return None; }
        let n = d.read(&mut b).ok()?;
        if n == 0 { return Some(h.finalize()); }
        h.update(&b[..n]);
    }
}
/// Eindeutige Nummer der Datei auf dem Laufwerk: Hardlinks sind keine Kopien.
fn datei_id(p: &Path) -> Option<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Storage::FileSystem::*;
    let d = std::fs::File::open(p).ok()?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(windows::Win32::Foundation::HANDLE(d.as_raw_handle()), &mut i).ok()?; }
    Some((i.dwVolumeSerialNumber, (i.nFileIndexHigh as u64) << 32 | i.nFileIndexLow as u64))
}
pub fn doppelte(ordner: &[PathBuf], min: u64, f: &Fortschritt) -> Erg<(Vec<Gruppe>, usize)> {
    fn sammeln(p: &Path, min: u64, s: &Schutz, v: &mut HashMap<u64, Vec<Datei>>, cloud: &mut usize, n: &mut usize, f: &Fortschritt) {
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            if f.ab() { return; }
            let Ok(m) = e.metadata() else { continue };
            let x = e.path();
            if m.is_dir() {
                let nm = e.file_name().to_string_lossy().to_lowercase();
                // Programme, Windows und Projektinterna bleiben außen vor: dort sind Kopien Absicht
                if (verknuepfung(&m) && !nur_cloud(&m)) || [".git", "node_modules", "appdata", "$recycle.bin", "program files", "program files (x86)", "programdata", "windows", "windows.old"].contains(&nm.as_str()) { continue; }
                sammeln(&x, min, s, v, cloud, n, f);
            } else if m.len() >= min {
                if nur_cloud(&m) { *cloud += 1; continue; }
                *n += 1;
                if *n % 500 == 0 { f.sag(format!("{} Dateien gefunden …", *n)); }
                if s.erlaubt(&x) { v.entry(m.len()).or_default().push(Datei { pfad: x, groesse: m.len(), zeit: m.modified().unwrap_or(SystemTime::UNIX_EPOCH) }); }
            }
        }
    }
    let schutz = Schutz::system();
    let (mut v, mut cloud, mut n) = (HashMap::new(), 0, 0);
    let mut da: Vec<String> = vec![];
    let mut o: Vec<_> = ordner.iter().filter_map(|p| norm(p).map(|s| (s, p))).collect();
    o.sort_by_key(|x| x.0.len());
    for (s, p) in o {
        // Unterordner eines schon gewählten Ordners nicht doppelt zählen
        if da.iter().any(|d| s == *d || s.starts_with(&format!(r"{d}\"))) { continue; }
        da.push(s);
        sammeln(p, min.max(1), &schutz, &mut v, &mut cloud, &mut n, f);
    }
    let kand: Vec<Vec<Datei>> = v.into_values().filter(|x| x.len() > 1).collect();
    let ges: u64 = kand.iter().map(|x| x[0].groesse * x.len() as u64).sum::<u64>().max(1);
    let mut fertig = 0u64;
    let mut aus = vec![];
    for g in kand {
        if f.ab() { return Err("Abgebrochen.".into()); }
        f.sag(format!("Inhalte vergleichen: {} …", g[0].pfad.file_name().unwrap_or_default().to_string_lossy()));
        let gr = g[0].groesse;
        fertig += gr * g.len() as u64;
        let mut ids = HashSet::new();
        let g: Vec<Datei> = g.into_iter().filter(|d| datei_id(&d.pfad).is_none_or(|i| ids.insert(i))).collect();
        let mut kurz: HashMap<_, Vec<Datei>> = HashMap::new();
        for d in g { if let Some(h) = hash(&d.pfad, 65536, f) { kurz.entry(h).or_default().push(d); } }
        for (_, g) in kurz.into_iter().filter(|x| x.1.len() > 1) {
            let mut voll: HashMap<_, Vec<Datei>> = HashMap::new();
            for d in g { if let Some(h) = hash(&d.pfad, u64::MAX, f) { voll.entry(h).or_default().push(d); } }
            for (_, mut g) in voll.into_iter().filter(|x| x.1.len() > 1) {
                g.sort_by(|a, b| a.zeit.cmp(&b.zeit).then(a.pfad.cmp(&b.pfad)));
                aus.push(Gruppe { groesse: gr, dateien: g.into_iter().map(|d| (d, false)).collect() });
            }
        }
        f.anteil(fertig as f32 / ges as f32);
    }
    if f.ab() { return Err("Abgebrochen.".into()); }
    aus.sort_by_key(|g| std::cmp::Reverse(g.groesse * (g.dateien.len() as u64 - 1)));
    Ok((aus, cloud))
}
/// Löscht nur, wenn von jeder Gruppe nachweislich eine unveränderte Kopie übrig bleibt.
pub fn doppelte_weg(v: Vec<Gruppe>) -> Erg<String> {
    let mut weg = vec![];
    let (mut frei, mut aus) = (0, 0);
    let gleich = |d: &Datei| std::fs::metadata(&d.pfad).map(|m| m.len() == d.groesse && m.modified().ok() == Some(d.zeit)).unwrap_or(false);
    for g in &v {
        let w: Vec<_> = g.dateien.iter().filter(|x| x.1).collect();
        if w.is_empty() { continue; }
        if !g.dateien.iter().any(|x| !x.1 && gleich(&x.0)) { aus += w.len(); continue; }
        for x in w { if gleich(&x.0) { weg.push(x.0.pfad.clone()); frei += g.groesse; } else { aus += 1; } }
    }
    papierkorb(&weg)?;
    Ok(format!("{} Dateien ({}) im Papierkorb.{}", weg.len(), gr(frei), if aus > 0 { format!(" {aus} übersprungen, weil sich etwas geändert hat oder keine Kopie übrig geblieben wäre.") } else { String::new() }))
}

// ------------------------------------------------------------------ Registry
#[derive(Clone, Debug)]
pub struct Fund { pub ziel: Ziel, pub art: &'static str, pub grund: String, pub an: bool, pub vorsicht: bool }
/// Sicher weg ist eine Datei nur, wenn das Laufwerk da ist und auch die 32-Bit-Sicht sie nicht kennt.
pub fn fehlt(p: &str) -> bool {
    let s = crate::programme::ausschreiben(p.trim().trim_matches('"'));
    let b = s.as_bytes();
    if b.len() < 4 || b[1] != b':' || b[2] != b'\\' || !b[0].is_ascii_alphabetic() || s.contains('%') { return false; }
    let fest = { let w = weit(&s[..3]); unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(windows::core::PCWSTR(w.as_ptr())) == 3 } };
    if !fest || !Path::new(&s[..3]).exists() { return false; }
    let da = |x: &str| match Path::new(x).try_exists() { Ok(j) => j, Err(_) => true };
    let l = s.to_lowercase();
    !(da(&s) || l.contains(r"\system32\") && da(&l.replace(r"\system32\", r"\syswow64\")) || l.contains(r"\sysnative\"))
}
/// Zeigt eine Befehlszeile auf ein Programm, das es sicher nicht mehr gibt?
pub fn befehl_tot(b: &str) -> bool {
    if crate::programme::zerlegen(b, |x| x.is_file()).is_some_and(|(e, _)| e.is_file()) { return false; }
    let b = crate::programme::ausschreiben(b.trim().trim_start_matches('"'));
    // Suche ohne to_lowercase, damit die Byte-Stellen stimmen
    let Some(i) = b.as_bytes().windows(4).position(|w| w.eq_ignore_ascii_case(b".exe")) else { return false };
    fehlt(&b[..i + 4])
}
fn registry_suchen(f: &Fortschritt) -> Erg<Vec<Fund>> {
    let mut v = vec![];
    let schl = |w, pfad: String, wert: Option<String>| Ziel { w, pfad, wert };
    f.sag("Programmliste …");
    for p in crate::programme::liste() {
        let w = if p.hklm { Wurzel::Hklm } else { Wurzel::Hkcu };
        let b = p.befehl.to_lowercase();
        if b.contains("msiexec") || b.is_empty() { continue; }
        if befehl_tot(&p.befehl) && (p.ort.is_empty() || fehlt(&p.ort)) {
            v.push(Fund { ziel: schl(w, p.schluessel.clone(), None), art: "Programmliste", grund: format!("{}: Programm und Deinstaller sind weg", p.name), an: true, vorsicht: false });
        }
    }
    f.sag("Programmpfade …");
    let ap = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    for w in [Wurzel::Hkcu, Wurzel::Hklm] {
        for k in reg::unter(w, ap) {
            let pf = format!(r"{ap}\{k}");
            let p = reg::auf(w, &pf).map(|x| reg::text(&x, "")).unwrap_or_default();
            if fehlt(&p) { v.push(Fund { ziel: schl(w, pf, None), art: "Programmpfad", grund: format!("{p} gibt es nicht mehr"), an: true, vorsicht: false }); }
        }
    }
    f.sag("Autostart …");
    for a in crate::updates::autostart_reg() {
        if let crate::updates::Ort::Reg { w, pfad, .. } = a.ort {
            if a.fehlt { v.push(Fund { ziel: schl(w, pfad.into(), Some(a.name.clone())), art: "Autostart", grund: format!("{} gibt es nicht mehr", a.befehl), an: true, vorsicht: false }); }
        }
    }
    f.sag("Gemeinsame Dateien …");
    let sd = r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs";
    for n in reg::werte(Wurzel::Hklm, sd) {
        if fehlt(&n) { v.push(Fund { ziel: schl(Wurzel::Hklm, sd.into(), Some(n)), art: "Gemeinsame DLL", grund: "Datei gibt es nicht mehr".into(), an: true, vorsicht: false }); }
    }
    f.sag("Merklisten …");
    let mu = r"SOFTWARE\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
    for n in reg::werte(Wurzel::Hkcu, mu) {
        if let Some(p) = n.strip_suffix(".FriendlyAppName").or(n.strip_suffix(".ApplicationCompany")) {
            if fehlt(p) { v.push(Fund { ziel: schl(Wurzel::Hkcu, mu.into(), Some(n.clone())), art: "Merkliste", grund: "Name eines entfernten Programms".into(), an: true, vorsicht: false }); }
        }
    }
    let co = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store";
    for n in reg::werte(Wurzel::Hkcu, co) {
        if fehlt(&n) { v.push(Fund { ziel: schl(Wurzel::Hkcu, co.into(), Some(n)), art: "Merkliste", grund: "Kompatibilitätsnotiz zu einem entfernten Programm".into(), an: true, vorsicht: false }); }
    }
    f.sag("COM-Einträge …");
    for w in [Wurzel::Hkcu, Wurzel::Hklm] {
        for k in reg::unter(w, r"SOFTWARE\Classes\CLSID") {
            if f.ab() { return Err("Abgebrochen.".into()); }
            let pf = format!(r"SOFTWARE\Classes\CLSID\{k}");
            for u in ["InprocServer32", "LocalServer32"] {
                let p = reg::auf(w, &format!(r"{pf}\{u}")).map(|x| reg::text(&x, "")).unwrap_or_default();
                let p = if u == "LocalServer32" { p.trim_start_matches('"').to_lowercase().split(".exe").next().filter(|x| !x.is_empty()).map(|x| format!("{x}.exe")).unwrap_or_default() } else { p };
                if fehlt(&p) { v.push(Fund { ziel: schl(w, pf.clone(), None), art: "COM", grund: format!("{p} gibt es nicht mehr"), an: false, vorsicht: true }); break; }
            }
        }
    }
    v.retain(|x| reg::erlaubt(&x.ziel));
    Ok(v)
}

// ------------------------------------------------------------------ Seiten
#[derive(Default)]
pub struct SeiteAufraeumen {
    tab: usize,
    pub kat: Laden<Vec<Kat>>,
    lauf: Option<Job<String>>,
    lw: String,
    pub karte: Laden<Karte>,
    pub weg: Vec<usize>,
    pub down: Laden<Vec<Datei>>,
    wahl: HashSet<String>,
    pub ordner: Vec<PathBuf>,
    min: usize,
    pub dop: Laden<(Vec<Gruppe>, usize)>,
    pub reg: Laden<Vec<Fund>>,
    sich: Option<Vec<PathBuf>>,
    regtab: usize,
    korb_ok: bool,
}
fn dateitabelle(ui: &mut Ui, id: &str, v: &[Datei], wahl: &mut HashSet<String>) {
    egui_tabelle(ui, id, &[Column::exact(34.0), Column::initial(300.0).clip(true), Column::remainder().clip(true), Column::initial(90.0), Column::initial(110.0)])
        .header(26.0, |mut h| for t in ["", "Name", "Ordner", "Größe", "Alter"] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
        .body(|b| b.rows(28.0, v.len(), |mut r| {
            let d = &v[r.index()];
            r.col(|ui| haken(ui, wahl, &d.pfad.to_string_lossy(), true));
            r.col(|ui| { ui.add(Label::new(d.pfad.file_name().unwrap_or_default().to_string_lossy()).truncate()); });
            r.col(|ui| { let c = schwach(ui); if ui.add(Label::new(RichText::new(d.pfad.parent().unwrap_or(Path::new("")).display().to_string()).color(c)).truncate().sense(Sense::click())).on_hover_text("Klick zeigt die Datei im Explorer").clicked() { zeigen(&d.pfad); } });
            r.col(|ui| { ui.label(gr(d.groesse)); });
            r.col(|ui| { let t = d.zeit.elapsed().map(|e| e.as_secs() / 86400).unwrap_or(0); ui.label(if t > 730 { format!("{} Jahre", t / 365) } else if t > 60 { format!("{} Monate", t / 30) } else { format!("{t} Tage") }); });
        }));
}
impl SeiteAufraeumen {
    /// Ergebnis der laufenden Lösch-Aufgabe; true = Listen neu laden
    fn fertig(&mut self, g: &mut Gemeinsam) -> bool {
        let Some(r) = self.lauf.as_ref().and_then(|j| j.fertig()) else { return false };
        self.lauf = None;
        match r { Ok(t) => g.sag(t, true), Err(e) => g.sag(e, false) }
        true
    }
    fn korb_knopf(&mut self, ui: &mut Ui) {
        if rot(ui, !self.wahl.is_empty() && self.lauf.is_none(), &format!("{} in den Papierkorb", self.wahl.len())).clicked() {
            let v: Vec<PathBuf> = self.wahl.drain().map(PathBuf::from).collect();
            self.lauf = Some(Job::start(move |_| { let n = v.len(); papierkorb(&v).map(|_| format!("{n} Einträge im Papierkorb. Platz wird frei, sobald er geleert ist.")) }));
        }
    }
    pub fn speicher(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Speicher", "Platz schaffen und sehen, was ihn belegt.");
        if self.fertig(g) {
            self.kat.start(messen);
            self.down.start(downloads_laden);
            if let Some(k) = &mut self.karte.da { k.gross.retain(|d| d.pfad.exists()); }
        }
        if reiter(ui, &mut self.tab, &[(0, "Aufräumen"), (1, "Große Ordner"), (2, "Große Dateien"), (3, "Downloads")]) { self.wahl.clear(); }
        match self.tab {
            0 => {
                self.kat.pruef();
                if self.kat.nie() { self.kat.start(messen); }
                let mut v = self.kat.da.take().unwrap_or_default();
                let s: u64 = v.iter().filter(|k| k.an).map(|k| k.groesse).sum();
                ui.horizontal(|ui| {
                    if let Some(j) = &self.kat.job { warten(ui, &j.p); } else if let Some(j) = &self.lauf { warten(ui, &j.p); } else if ui.button("Neu messen").clicked() { self.kat.start(messen); }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if haupt_an(ui, s > 0 && self.lauf.is_none() && !self.kat.laeuft(), &format!("{} aufräumen", gr(s))).clicked() {
                            let k: Vec<Kat> = v.iter().filter(|k| k.an && k.groesse > 0).cloned().collect();
                            if k.iter().any(|k| k.papierkorb) && !self.korb_ok { self.korb_ok = true; g.sag("Der Papierkorb wird dabei endgültig geleert. Zum Bestätigen noch einmal auf „aufräumen“ klicken.", false); }
                            else { self.korb_ok = false; self.lauf = Some(Job::start(move |f| saeubern(k, f))); }
                        }
                    });
                });
                if let Some(f) = &self.kat.fehler { hinweis(ui, MITTEL, f); }
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    karte(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (i, k) in v.iter_mut().enumerate() {
                            if i > 0 { ui.separator(); }
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut k.an, "");
                                ui.vertical(|ui| { ui.set_width((ui.available_width() - 190.0).max(200.0)); ui.spacing_mut().item_spacing.y = 1.0; ui.label(fett(k.titel, 14.5)); leise(ui, k.info); });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| { ui.vertical(|ui| { ui.with_layout(Layout::top_down(Align::RIGHT), |ui| { ui.label(fett(gr(k.groesse), 15.0)); let c = schwach(ui); ui.label(RichText::new(format!("{} Dateien", k.zahl)).size(12.0).color(c)); }); }); });
                            });
                        }
                    });
                    leise(ui, "Diese Dateien werden endgültig gelöscht, nicht in den Papierkorb gelegt. Es sind nur Zwischenspeicher, keine eigenen Dateien.");
                    if windir().with_file_name("Windows.old").exists() {
                        hinweis(ui, BLAU, "Es gibt noch eine alte Windows-Version (Windows.old). Die entfernt am besten Windows selbst, unter Speicher > Temporäre Dateien.");
                        if ui.button("Windows-Speichereinstellungen öffnen").clicked() { oeffnen("ms-settings:storagesense"); }
                    }
                });
                if !self.kat.laeuft() || !v.is_empty() { self.kat.da = Some(v); }
            }
            1 | 2 => {
                if self.karte.pruef() { self.weg.clear(); }
                let vol = sperre(&g.live.d).volumen.clone();
                if self.lw.is_empty() { self.lw = vol.first().map(|v| v.pfad.clone()).unwrap_or(r"C:\".into()); }
                ui.horizontal(|ui| {
                    ComboBox::from_id_salt("lw").selected_text(self.lw.trim_end_matches('\\')).width(120.0).show_ui(ui, |ui| for v in &vol { ui.selectable_value(&mut self.lw, v.pfad.clone(), format!("{} {}", v.pfad.trim_end_matches('\\'), v.name)); });
                    if haupt_an(ui, !self.karte.laeuft(), "Durchsuchen").clicked() { let p = PathBuf::from(&self.lw); self.wahl.clear(); self.karte.start(move |f| karte_laden(p, f)); }
                    if ui.add_enabled(!self.karte.laeuft(), Button::new("Ordner wählen …")).clicked() { if let Some(p) = rfd::FileDialog::new().pick_folder() { self.wahl.clear(); self.karte.start(move |f| karte_laden(p, f)); } }
                    if self.tab == 2 { ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.korb_knopf(ui)); }
                });
                if let Some(j) = &self.karte.job { warten(ui, &j.p); }
                if let Some(f) = &self.karte.fehler { hinweis(ui, MITTEL, f); }
                let Some(k) = &self.karte.da else { if !self.karte.laeuft() { leise(ui, "Laufwerk wählen und durchsuchen. Bei einer vollen Systemplatte dauert das etwa eine Minute."); } return };
                if self.tab == 2 { return dateitabelle(ui, "gross", &k.gross, &mut self.wahl); }
                let mut n = &k.baum;
                let mut kette = vec![n];
                for i in &self.weg { if let Some(x) = n.kinder.get(*i) { n = x; kette.push(n); } }
                ui.horizontal_wrapped(|ui| {
                    for (i, x) in kette.iter().enumerate() {
                        if i > 0 { leise(ui, "›"); }
                        if ui.add(Button::new(x.name.trim_end_matches('\\')).frame(false)).clicked() { self.weg.truncate(i); }
                    }
                    if ui.button("Im Explorer öffnen").clicked() { oeffnen(&n.pfad); }
                });
                leise(ui, format!("{} in {} Dateien{}", gr(n.groesse), n.zahl, if k.gesperrt > 0 { format!(" · {} Ordner sind auch für Administratoren gesperrt", k.gesperrt) } else { String::new() }));
                let ak = akzent(ui);
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let rest = n.groesse.saturating_sub(n.kinder.iter().map(|x| x.groesse).sum());
                    for (i, x) in n.kinder.iter().enumerate() {
                        let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                        let t = x.groesse as f32 / n.groesse.max(1) as f32;
                        let bg = if a.hovered() { ui.visuals().widgets.hovered.bg_fill } else { kartenfarbe(ui) };
                        ui.painter().rect_filled(r, 6.0, bg);
                        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width() * t, r.height())), 6.0, ak.gamma_multiply(0.25));
                        let c = ui.visuals().override_text_color.unwrap();
                        ui.painter().text(r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, &x.name, FontId::proportional(14.0), c);
                        ui.painter().text(r.right_center() - vec2(70.0, 0.0), Align2::RIGHT_CENTER, gr(x.groesse), FontId::new(14.0, FontFamily::Name("fett".into())), c);
                        ui.painter().text(r.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, format!("{:.0} %", t * 100.0), FontId::proportional(13.0), schwach(ui));
                        a.context_menu(|ui| if ui.button("Im Explorer öffnen").clicked() { oeffnen(&x.pfad); ui.close(); });
                        if a.on_hover_cursor(CursorIcon::PointingHand).clicked() { self.weg.push(i); }
                    }
                    if rest > 0 { leise(ui, format!("Einzelne Dateien und kleine Ordner: {}", gr(rest))); }
                });
            }
            _ => {
                self.down.pruef();
                if self.down.nie() { self.down.start(downloads_laden); }
                let v = self.down.da.clone().unwrap_or_default();
                ui.horizontal(|ui| {
                    if ui.button("Neu laden").clicked() { self.wahl.clear(); self.down.start(downloads_laden); }
                    if self.down.laeuft() { ui.spinner(); }
                    leise(ui, format!("{} Einträge, {}", v.len(), gr(v.iter().map(|d| d.groesse).sum())));
                    if ui.button("Älter als 3 Monate auswählen").clicked() { self.wahl = v.iter().filter(|d| d.zeit.elapsed().map(|e| e.as_secs() > 90 * 86400).unwrap_or(false)).map(|d| d.pfad.to_string_lossy().into()).collect(); }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.korb_knopf(ui));
                });
                if let Some(f) = &self.down.fehler { hinweis(ui, SCHLECHT, f); }
                dateitabelle(ui, "down", &v, &mut self.wahl);
            }
        }
    }
    pub fn doppelte(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Doppelte Dateien", "Vergleicht den Inhalt, nicht nur den Namen. Durchsucht werden nur die Ordner, die du hinzufügst.");
        const MIN: [(u64, &str); 4] = [(1, "alle Größen"), (1_000_000, "ab 1 MB"), (10_000_000, "ab 10 MB"), (100_000_000, "ab 100 MB")];
        self.dop.pruef();
        if self.fertig(g) { if let Some((v, _)) = &mut self.dop.da { for x in v.iter_mut() { x.dateien.retain(|d| d.0.pfad.exists()); x.dateien.iter_mut().for_each(|d| d.1 = false); } v.retain(|x| x.dateien.len() > 1); } }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Ordner hinzufügen …").clicked() { if let Some(v) = rfd::FileDialog::new().pick_folders() { for p in v { if !self.ordner.contains(&p) { self.ordner.push(p); } } } }
            ComboBox::from_id_salt("min").selected_text(MIN[self.min].1).width(110.0).show_ui(ui, |ui| for (i, m) in MIN.iter().enumerate() { ui.selectable_value(&mut self.min, i, m.1); });
            if haupt_an(ui, !self.ordner.is_empty() && !self.dop.laeuft() && self.lauf.is_none(), "Suchen").clicked() { let (o, m) = (self.ordner.clone(), MIN[self.min].0); self.dop.start(move |f| doppelte(&o, m, f)); }
        });
        let mut raus = None;
        for (i, p) in self.ordner.iter().enumerate() { ui.horizontal(|ui| { sym_ui(ui, Sym::Platte, 16.0, schwach(ui)); ui.label(p.display().to_string()); if ui.small_button("Entfernen").clicked() { raus = Some(i); } }); }
        if let Some(i) = raus { self.ordner.remove(i); }
        if let Some(j) = &self.dop.job { warten(ui, &j.p); }
        if let Some(f) = &self.dop.fehler { hinweis(ui, MITTEL, f); }
        let Some((v, cloud)) = &mut self.dop.da else { return };
        if *cloud > 0 { hinweis(ui, BLAU, &format!("{cloud} Dateien liegen nur in der Cloud (OneDrive) und wurden ausgelassen, damit nichts heruntergeladen wird.")); }
        if v.is_empty() { return hinweis(ui, GUT, "Keine doppelten Dateien gefunden."); }
        let frei: u64 = v.iter().map(|g| g.groesse * g.dateien.iter().filter(|d| d.1).count() as u64).sum();
        let n: usize = v.iter().map(|g| g.dateien.iter().filter(|d| d.1).count()).sum();
        ui.horizontal(|ui| {
            leise(ui, format!("{} Gruppen, bis zu {} doppelt", v.len(), gr(v.iter().map(|g| g.groesse * (g.dateien.len() as u64 - 1)).sum())));
            if ui.button("Älteste behalten").clicked() { for g in v.iter_mut() { for (i, d) in g.dateien.iter_mut().enumerate() { d.1 = i > 0; } } }
            if ui.button("Neueste behalten").clicked() { for g in v.iter_mut() { let l = g.dateien.len(); for (i, d) in g.dateien.iter_mut().enumerate() { d.1 = i + 1 < l; } } }
            if ui.button("Nichts").clicked() { for g in v.iter_mut() { g.dateien.iter_mut().for_each(|d| d.1 = false); } }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if rot(ui, n > 0 && self.lauf.is_none(), &format!("{n} in den Papierkorb ({})", gr(frei))).clicked() { let w = v.clone(); self.lauf = Some(Job::start(move |_| doppelte_weg(w))); });
        });
        ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 0.0, v.len().min(400), |ui, r| {
            for g in &mut v[r] {
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(fett(format!("{} · {}× {}", g.dateien[0].0.pfad.file_name().unwrap_or_default().to_string_lossy(), g.dateien.len(), gr(g.groesse)), 14.0));
                    for i in 0..g.dateien.len() {
                        // eine Kopie muss immer übrig bleiben
                        let letzte = !g.dateien[i].1 && g.dateien.iter().filter(|d| !d.1).count() == 1;
                        ui.horizontal(|ui| {
                            let d = &mut g.dateien[i];
                            ui.add_enabled(!letzte, Checkbox::without_text(&mut d.1)).on_disabled_hover_text("Eine Kopie bleibt immer");
                            if ui.add(Label::new(d.0.pfad.display().to_string()).truncate().sense(Sense::click())).clicked() { zeigen(&d.0.pfad); }
                        });
                    }
                });
            }
        });
    }
    pub fn registry(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Registry", "Findet Einträge, deren Datei es nicht mehr gibt. Schneller wird Windows dadurch kaum, nur ordentlicher.");
        if self.fertig(g) { self.sich = None; self.reg.start(registry_suchen); }
        reiter(ui, &mut self.regtab, &[(0, "Bereinigen"), (1, "Sicherungen")]);
        if self.regtab == 1 {
            if self.sich.is_none() { let mut v: Vec<PathBuf> = std::fs::read_dir(sicherungen()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect(); v.sort(); v.reverse(); self.sich = Some(v); }
            ui.horizontal(|ui| { if ui.button("Neu laden").clicked() { self.sich = None; } if ui.button("Ordner öffnen").clicked() { oeffnen(sicherungen()); } });
            let v = self.sich.clone().unwrap_or_default();
            if v.is_empty() { leise(ui, "Noch keine Sicherungen. Rigly legt vor jedem Löschen automatisch eine an."); }
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| for p in v {
                karte(ui, |ui| { ui.set_width(ui.available_width()); ui.horizontal(|ui| {
                    let n = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                    ui.label(&n);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button("Zurückspielen").clicked() {
                        g.frag("Sicherung zurückspielen?", format!("„{n}“ stellt die gelöschten Einträge wieder her."), "Zurückspielen", false, move |g| match reg::zurueckspielen(&p) { Ok(_) => g.sag("Sicherung ist zurückgespielt.", true), Err(e) => g.sag(e, false) });
                    });
                }); });
            });
            return;
        }
        self.reg.pruef();
        let mut v = self.reg.da.take();
        ui.horizontal(|ui| {
            if haupt_an(ui, !self.reg.laeuft() && self.lauf.is_none(), "Registry durchsuchen").clicked() { self.reg.start(registry_suchen); v = None; }
            if let Some(v) = &mut v {
                if ui.button("Sichere auswählen").clicked() { v.iter_mut().for_each(|f| f.an = !f.vorsicht); }
                if ui.button("Nichts").clicked() { v.iter_mut().for_each(|f| f.an = false); }
                let z: Vec<Ziel> = v.iter().filter(|f| f.an).map(|f| f.ziel.clone()).collect();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| if rot(ui, !z.is_empty() && self.lauf.is_none(), &format!("{} sichern und entfernen", z.len())).clicked() {
                    self.lauf = Some(Job::start(move |_| reg::sichern_und_loeschen(&z, "Bereinigung").map(|(_, n, f)| format!("{n} Einträge entfernt und gesichert.{}", if f.is_empty() { String::new() } else { format!(" {} sind von Windows gesperrt und bleiben.", f.len()) }))));
                });
            }
        });
        if let Some(j) = self.reg.job.as_ref() { warten(ui, &j.p); }
        if let Some(j) = &self.lauf { warten(ui, &j.p); }
        if let Some(f) = &self.reg.fehler { hinweis(ui, SCHLECHT, f); }
        if let Some(v) = &mut v {
            if v.is_empty() { hinweis(ui, GUT, "Nichts gefunden. Die Registry ist sauber."); }
            else { leise(ui, "COM-Einträge sind nicht angehakt: Hier täuscht sich jeder Reiniger gelegentlich. Nur entfernen, wenn du das Programm kennst."); }
            egui_tabelle(ui, "reg", &[Column::exact(34.0), Column::initial(130.0), Column::remainder().clip(true), Column::initial(330.0).clip(true)])
                .header(26.0, |mut h| for t in ["", "Art", "Eintrag", "Warum"] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
                .body(|b| b.rows(28.0, v.len(), |mut r| {
                    let f = &mut v[r.index()];
                    r.col(|ui| { ui.checkbox(&mut f.an, ""); });
                    r.col(|ui| marke(ui, f.art, if f.vorsicht { MITTEL } else { BLAU }));
                    r.col(|ui| { ui.add(Label::new(f.ziel.anzeige()).truncate()); });
                    r.col(|ui| { let c = schwach(ui); ui.add(Label::new(RichText::new(&f.grund).color(c)).truncate()); });
                }));
        }
        if !self.reg.laeuft() { self.reg.da = v; }
    }
}

#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let f = Fortschritt::neu();
    vec![("Registry", registry_suchen(&f).map(|v| format!("{} {:?}", v.len(), v.iter().take(6).map(|x| (x.art, &x.grund)).collect::<Vec<_>>()))), ("Aufräumen", messen(&f).map(|v| format!("{:?}", v.iter().map(|k| (k.titel, gr(k.groesse))).collect::<Vec<_>>())))]
}
#[cfg(test)]
mod tests {
    use super::*;
    fn dir(n: &str) -> PathBuf {
        let p = env("LOCALAPPDATA").join("RiglyT").join(n);
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }
    #[test]
    fn nur_zwischenspeicher() {
        for p in [r"C:\", r"C:\Windows", r"C:\Users\jakob", "", "temp", r"C:\Users\jakob\Documents", r"\\srv\temp", r"C:\x\..\temp"] { assert!(!cache_ok(Path::new(p)), "{p}"); }
        for p in [r"C:\Users\jakob\AppData\Local\Temp", r"D:\Temp", r"C:\Windows\SoftwareDistribution\Download"] { assert!(cache_ok(Path::new(p)), "{p}"); }
    }
    #[test]
    fn aufraeumen_alter_und_inhalt() {
        let t = dir("a").join("Temp");
        std::fs::create_dir_all(t.join("u")).unwrap();
        std::fs::write(t.join("neu.txt"), "x").unwrap();
        std::fs::write(t.join("u/alt.txt"), "12345").unwrap();
        let f = std::fs::File::options().write(true).open(t.join("u/alt.txt")).unwrap();
        f.set_modified(SystemTime::now() - std::time::Duration::from_secs(3 * 86400)).unwrap();
        drop(f);
        let k = Kat { titel: "t", info: "", an: true, orte: vec![(t.clone(), 1.0), (dir("wichtig"), 0.0)], papierkorb: false, groesse: 0, zahl: 0 };
        std::fs::write(env("LOCALAPPDATA").join(r"RiglyT\wichtig\d.txt"), "bleibt").unwrap();
        let r = saeubern(vec![k], &Fortschritt::neu()).unwrap();
        assert!(r.contains("1 Dateien"), "{r}");
        assert!(t.join("neu.txt").exists() && !t.join("u/alt.txt").exists());
        assert!(env("LOCALAPPDATA").join(r"RiglyT\wichtig\d.txt").exists(), "Ordner ohne Cache-Namen bleibt unberührt");
    }
    #[test]
    fn doppelte_finden_und_behalten() {
        let d = dir("dop");
        std::fs::create_dir_all(d.join("b")).unwrap();
        let gross = vec![7u8; 200_000];
        let mut anders = gross.clone();
        anders[150_000] = 8; // gleiche Größe, gleicher Anfang, anderer Inhalt
        std::fs::write(d.join("1.bin"), &gross).unwrap();
        std::fs::write(d.join("b/2.bin"), &gross).unwrap();
        std::fs::write(d.join("3.bin"), &anders).unwrap();
        // denselben Ordner zweimal angeben darf keine Schein-Kopien erzeugen
        let (mut v, _) = doppelte(&[d.clone(), d.join("b"), d.clone()], 1, &Fortschritt::neu()).unwrap();
        assert_eq!((v.len(), v[0].dateien.len()), (1, 2), "{v:#?}");
        // alle angehakt: nichts darf verschwinden
        v[0].dateien.iter_mut().for_each(|x| x.1 = true);
        doppelte_weg(v.clone()).unwrap();
        assert!(d.join("1.bin").exists() && d.join("b/2.bin").exists());
        // Kopie wurde inzwischen geändert: nichts löschen
        v[0].dateien[0].1 = false;
        let bleibt = v[0].dateien[0].0.pfad.clone();
        let weg = v[0].dateien[1].0.pfad.clone();
        std::fs::write(&bleibt, "geändert").unwrap();
        doppelte_weg(v.clone()).unwrap();
        assert!(weg.exists());
    }
    #[test]
    fn fehlende_dateien() {
        assert!(!fehlt(r"C:\windows\system32\kernel32.dll"));
        assert!(!fehlt(r"Q:\gibt\es\nicht.dll"), "Laufwerk nicht angesteckt");
        assert!(!fehlt("kernel32.dll") && !fehlt("") && !fehlt(r"%NIX%\a.dll") && !fehlt(r"\\srv\a\b.dll"));
        assert!(fehlt(r"C:\windows\gibtsnicht.dll"));
    }
    #[test]
    fn tote_befehle() {
        for b in [r"C:\weg\x.exe", r#""C:\weg da\x.exe" /a"#, r"C:\weg da\Ünï\x.EXE /b C:\windows\notepad.exe"] { assert!(befehl_tot(b), "{b}"); }
        for b in [r"C:\windows\notepad.exe /x", "notepad.exe", r"rundll32.exe C:\weg\a.dll,X", r"MsiExec.exe /X{1}", "", r"Q:\weg\x.exe", r"%NIX%\x.exe"] { assert!(!befehl_tot(b), "{b}"); }
    }
    #[test]
    fn ordner_vermessen() {
        let d = dir("mess");
        std::fs::create_dir_all(d.join("x")).unwrap();
        std::fs::write(d.join("x/a.bin"), vec![0u8; 6_000_000]).unwrap();
        std::fs::write(d.join("b.bin"), vec![0u8; 1000]).unwrap();
        let k = karte_laden(d, &Fortschritt::neu()).unwrap();
        assert_eq!((k.baum.groesse, k.baum.zahl, k.baum.kinder.len()), (6_001_000, 2, 1));
    }
}
