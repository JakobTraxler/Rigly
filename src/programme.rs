//! Programme deinstallieren, Reste suchen, Windows-Apps entfernen.
use crate::reg::{self, Wurzel, Ziel};
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use egui_extras::Column;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const UNINST: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
pub const UNINST32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Clone, Default)]
pub struct Prg {
    pub name: String,
    pub version: String,
    pub firma: String,
    pub datum: String,
    pub groesse: u64,
    pub ort: String,
    pub befehl: String,
    pub schluessel: String,
    pub hklm: bool,
    pub icon: String,
}
impl Prg {
    fn w(&self) -> Wurzel {
        if self.hklm { Wurzel::Hklm } else { Wurzel::Hkcu }
    }
}
pub fn liste() -> Vec<Prg> {
    let mut v: Vec<Prg> = vec![];
    for (w, p) in [(Wurzel::Hklm, UNINST), (Wurzel::Hklm, UNINST32), (Wurzel::Hkcu, UNINST)] {
        for k in reg::unter(w, p) {
            let pf = format!(r"{p}\{k}");
            let Some(s) = reg::auf(w, &pf) else { continue };
            let t = |n: &str| reg::text(&s, n);
            let name = t("DisplayName");
            if name.is_empty() || s.get_u32("SystemComponent").unwrap_or(0) == 1 || !t("ParentKeyName").is_empty() || t("ReleaseType").contains("Update") {
                continue;
            }
            let mut b = t("UninstallString");
            if b.is_empty() && s.get_u32("WindowsInstaller").unwrap_or(0) == 1 {
                b = format!("MsiExec.exe /X{k}");
            }
            let d = t("InstallDate");
            let datum = if d.len() == 8 && d.bytes().all(|c| c.is_ascii_digit()) { format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]) } else { String::new() };
            let icon = symbol_von(&t("DisplayIcon"), &k, &t("InstallLocation"), &name, &b);
            v.push(Prg { icon, name, version: t("DisplayVersion"), firma: t("Publisher"), datum, groesse: s.get_u32("EstimatedSize").unwrap_or(0) as u64 * 1024, ort: t("InstallLocation").trim_matches('"').trim_end_matches('\\').into(), befehl: b, schluessel: pf, hklm: w == Wurzel::Hklm });
        }
    }
    v.sort_by_key(|p| p.name.to_lowercase());
    v.dedup_by(|a, b| a.name == b.name && a.version == b.version && a.befehl == b.befehl);
    v
}
fn exe_im_ordner(o: &Path, name: &str) -> Option<PathBuf> {
    if !Schutz::system().erlaubt(o) { return None; }
    let mut v: Vec<(bool, u64, PathBuf)> = std::fs::read_dir(o).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        .filter(|p| { let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase(); !n.contains("unins") && !n.contains("setup") && !n.contains("crash") && !n.contains("update") })
        .map(|p| (passt(&p.file_stem().unwrap_or_default().to_string_lossy(), name).is_some(), p.metadata().map(|m| m.len()).unwrap_or(0), p)).collect();
    v.sort();
    v.pop().map(|x| x.2)
}
/// MSI-Pakete legen ihr Symbol unter einer umgestellten Produktnummer ab
fn produktnummer(guid: &str) -> Option<String> {
    let g: Vec<char> = guid.trim_matches(['{', '}']).chars().filter(|c| *c != '-').collect();
    if g.len() != 32 || !g.iter().all(|c| c.is_ascii_hexdigit()) { return None; }
    let mut o = String::new();
    let mut i = 0;
    for l in [8, 4, 4, 2, 2, 2, 2, 2, 2, 2, 2] { o.extend(g[i..i + l].iter().rev()); i += l; }
    Some(o.to_uppercase())
}
/// Woher kommt das Symbol? Eintrag des Programms, sonst MSI, sonst die passende EXE im Installationsordner
fn symbol_von(eintrag: &str, schl: &str, ort: &str, name: &str, befehl: &str) -> String {
    let (p, n) = crate::icons::trennen(eintrag);
    if Path::new(&p).is_file() { return format!("{p},{n}"); }
    if let Some(m) = produktnummer(schl) {
        for (w, b) in [(Wurzel::Hklm, r"SOFTWARE\Classes\Installer\Products"), (Wurzel::Hkcu, r"SOFTWARE\Microsoft\Installer\Products")] {
            let i = reg::auf(w, &format!(r"{b}\{m}")).map(|k| reg::text(&k, "ProductIcon")).unwrap_or_default();
            if Path::new(&crate::icons::trennen(&i).0).is_file() { return i; }
        }
    }
    let ort = ort.trim_matches('"');
    if !ort.is_empty() { if let Some(e) = exe_im_ordner(Path::new(ort), name) { return e.display().to_string(); } }
    match zerlegen(befehl, |x| x.is_file()) {
        Some((e, _)) if e.is_file() && !e.starts_with(windir()) => e.parent().and_then(|o| exe_im_ordner(o, name)).unwrap_or(e).display().to_string(),
        _ => String::new(),
    }
}
/// Ordner zum Nachmessen, wenn das Programm keine Größe angibt. Nur, wenn er eindeutig zu diesem Programm gehört.
fn messordner(p: &Prg, alle: &[Prg]) -> Option<PathBuf> {
    let s = Schutz::system();
    let gut = |o: &Path| s.erlaubt(o) && o.is_dir() && !fremd(o, p, alle);
    if !p.ort.is_empty() { let o = PathBuf::from(&p.ort); if gut(&o) { return Some(o); } }
    let von = [crate::icons::trennen(&p.icon).0, zerlegen(&p.befehl, |x| x.is_file()).map(|x| x.0.display().to_string()).unwrap_or_default()];
    von.iter().filter(|x| !x.is_empty()).find_map(|x| Path::new(x).ancestors().skip(1).take(3).find(|o| passt(&name(o), &p.name).is_some() && gut(o)).map(|o| o.to_path_buf()))
}
/// Umgebungsvariablen wie %ProgramFiles% ersetzen
pub fn ausschreiben(s: &str) -> String {
    let mut o = String::new();
    let mut r = s;
    while let Some(a) = r.find('%') {
        let Some(e) = r[a + 1..].find('%') else { break };
        let n = &r[a + 1..a + 1 + e];
        match std::env::var(n) {
            Ok(w) if !n.is_empty() => {
                o.push_str(&r[..a]);
                o.push_str(&w);
                r = &r[a + e + 2..];
            }
            _ => {
                o.push_str(&r[..a + 1]);
                r = &r[a + 1..];
            }
        }
    }
    o + r
}
/// Befehlszeile in Programm und Argumente trennen, auch wenn Anführungszeichen fehlen
pub fn zerlegen(s: &str, da: impl Fn(&Path) -> bool) -> Option<(PathBuf, String)> {
    let s = ausschreiben(s.trim());
    if let Some(r) = s.strip_prefix('"') {
        let (p, a) = r.split_once('"')?;
        return Some((p.into(), a.trim().into()));
    }
    let klein = s.to_ascii_lowercase();
    if klein.starts_with("msiexec") {
        let a = s.split_once(' ').map(|x| x.1).unwrap_or("").trim();
        return Some((sys32("msiexec.exe"), a.into()));
    }
    if klein.starts_with("rundll32") {
        return Some((sys32("rundll32.exe"), s.split_once(' ')?.1.trim().into()));
    }
    let mut ab = 0;
    while let Some(i) = klein[ab..].find(".exe") {
        let e = ab + i + 4;
        if (e == s.len() || s.as_bytes()[e] == b' ') && da(Path::new(&s[..e])) {
            return Some((s[..e].into(), s[e..].trim().into()));
        }
        ab = e;
    }
    da(Path::new(&s)).then(|| (PathBuf::from(&s), String::new()))
}
/// Was eine (gesammelte) Deinstallation gebracht hat
#[derive(Default)]
pub struct Ausgang { pub weg: Vec<Prg>, pub offen: Vec<(String, String)> }
/// Mehrere Programme nacheinander, mit nur einem Wiederherstellungspunkt davor
pub fn alle_deinstallieren(v: &[Prg], punkt: bool, f: &Fortschritt) -> Erg<Ausgang> {
    if punkt { crate::windows_seite::punkt_anlegen(&if v.len() == 1 { format!("Rigly: vor {}", v[0].name) } else { format!("Rigly: vor {} Programmen", v.len()) }, f)?; }
    let mut a = Ausgang::default();
    for (i, p) in v.iter().enumerate() {
        if f.ab() { a.offen.push((p.name.clone(), "nicht mehr gestartet".into())); continue; }
        // ein Deinstaller nimmt manchmal Zusatzprogramme gleich mit
        if i > 0 && reg::auf(p.w(), &p.schluessel).is_none() { a.weg.push(p.clone()); continue; }
        if v.len() > 1 { f.anteil(i as f32 / v.len() as f32); f.biete(Some("Weiter zum nächsten")); }
        match deinstallieren(p, &if v.len() > 1 { format!("{} von {}: ", i + 1, v.len()) } else { String::new() }, f) {
            Ok(true) => a.weg.push(p.clone()),
            Ok(false) => a.offen.push((p.name.clone(), "steht noch in der Programmliste".into())),
            Err(e) => a.offen.push((p.name.clone(), e)),
        }
        f.biete(None);
    }
    Ok(a)
}
// ---- Steam: Spiele lassen sich sonst nur mit Anmeldung entfernen
/// Spielnummer, wenn das Programm über Steam läuft
pub fn steam_nr(befehl: &str) -> Option<u32> { let b = befehl.to_lowercase(); b.contains("steam").then(|| b.split_once("steam://uninstall/"))??.1.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok() }
/// Wert aus Steams Textformat: "name"  "Wert"
fn vdf(t: &str, n: &str) -> Vec<String> {
    t.lines().filter_map(|z| { let v: Vec<&str> = z.trim().split('"').collect(); (v.len() >= 5 && v[1].eq_ignore_ascii_case(n)).then(|| v[3].replace(r"\\", r"\")) }).collect()
}
/// Alles, was zu einem Spiel in Steams Bibliotheken liegt. Spielstände (userdata) bleiben.
pub fn steam_ordner(steam: &Path, nr: u32) -> Vec<PathBuf> {
    let mut b = vec![steam.to_path_buf()];
    for d in [r"steamapps\libraryfolders.vdf", r"config\libraryfolders.vdf"] { b.extend(vdf(&std::fs::read_to_string(steam.join(d)).unwrap_or_default(), "path").into_iter().map(PathBuf::from)); }
    let (mut v, mut da): (Vec<PathBuf>, HashSet<String>) = (vec![], HashSet::new());
    for o in b {
        let a = o.join("steamapps");
        if !da.insert(a.display().to_string().to_lowercase()) { continue; }
        let m = a.join(format!("appmanifest_{nr}.acf"));
        let Ok(t) = std::fs::read_to_string(&m) else { continue };
        // Der Ordnername kommt aus einer Datei: nur ein einzelner Name direkt unter „common“ zählt
        if let Some(n) = vdf(&t, "installdir").first().filter(|n| !n.trim().is_empty() && !n.contains(['\\', '/', ':']) && n.as_str() != "." && n.as_str() != "..") { v.push(a.join("common").join(n)); }
        v.extend([a.join("shadercache").join(nr.to_string()), a.join("workshop").join("content").join(nr.to_string()), a.join("downloading").join(nr.to_string()), m]);
    }
    v.retain(|p| p.symlink_metadata().is_ok());
    v
}
fn steam_weg(p: &Prg, nr: u32, vor: &str, f: &Fortschritt) -> Erg<bool> {
    let steam = [(Wurzel::Hklm, r"SOFTWARE\WOW6432Node\Valve\Steam", "InstallPath"), (Wurzel::Hkcu, r"SOFTWARE\Valve\Steam", "SteamPath")].iter().filter_map(|(w, k, n)| reg::auf(*w, k).map(|k| reg::text(&k, n).replace('/', "\\"))).chain(zerlegen(&p.befehl, |x| x.is_file()).and_then(|x| x.0.parent().map(|o| o.display().to_string())))
        .map(PathBuf::from).find(|o| o.join("steamapps").is_dir());
    let mut v = steam.as_deref().map(|s| steam_ordner(s, nr)).unwrap_or_default();
    // Ohne Eintrag bei Steam zählt der Ort aus der Programmliste, aber nur, wenn er wirklich ein Spielordner ist
    let ort = PathBuf::from(&p.ort);
    if !v.iter().any(|x| norm(x) == norm(&ort)) && ort.is_dir() && norm(&ort).is_some_and(|o| o.rsplit_once('\\').is_some_and(|x| x.0.ends_with(r"steamapps\common"))) { v.push(ort); }
    log(&format!("Steam-Spiel {nr} ({}): {v:?}", p.name));
    // Ein laufendes Steam schreibt seine Liste sonst wieder zurück
    let laeuft = || { let mut s = sysinfo::System::new().ok()?; s.refresh_processes(sysinfo::ProcessesToUpdate::All, true); Some(s.processes().values().any(|p| p.name().to_string_lossy().eq_ignore_ascii_case("steam.exe"))) };
    if laeuft() == Some(true) {
        f.sag(format!("{vor}Steam wird beendet …"));
        if let Some(s) = &steam { let _ = still(s.join("steam.exe")).arg("-shutdown").spawn(); }
        for _ in 0..60 { if f.ab() { return Err("Abgebrochen.".into()); } std::thread::sleep(std::time::Duration::from_millis(500)); if laeuft() != Some(true) { break; } }
        if laeuft() == Some(true) { return Err("Steam läuft noch. Bitte Steam ganz beenden (rechts unten neben der Uhr) und noch einmal versuchen.".into()); }
    }
    if f.ab() { return Err("Abgebrochen.".into()); }
    f.sag(format!("{vor}{} wird ohne Steam entfernt. Bei großen Spielen dauert das etwas …", p.name));
    if !v.is_empty() { papierkorb(&v)?; }
    if reg::auf(p.w(), &p.schluessel).is_some() { let (_, _, x) = reg::sichern_und_loeschen(&[Ziel { w: p.w(), pfad: p.schluessel.clone(), wert: None }], &format!("Steam {}", p.name))?; if !x.is_empty() { return Err(x.join("\n")); } }
    Ok(true)
}
fn deinstallieren(p: &Prg, vor: &str, f: &Fortschritt) -> Erg<bool> {
    if let Some(nr) = steam_nr(&p.befehl) { return steam_weg(p, nr, vor, f); }
    let halt = || f.ab() || f.weiter();
    let (exe, mut args) = zerlegen(&p.befehl, |x| x.is_file()).filter(|(e, _)| e.is_file())
        .ok_or("Der Deinstaller dieses Programms ist nicht mehr da. Du kannst direkt nach Resten suchen.")?;
    if exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("msiexec.exe")) {
        // /I öffnet nur „Ändern/Reparieren“, /X deinstalliert
        args = args.replace("/I{", "/X{").replace("/i{", "/X{").replace("/I {", "/X {");
    }
    f.sag(format!("{vor}Der Deinstaller von {} läuft. Bitte dort weiterklicken …", p.name));
    log(&format!("Deinstallation: {} → {} {}", p.name, exe.display(), args));
    use std::os::windows::process::CommandExt;
    let mut k = std::process::Command::new(&exe).raw_arg(&args).spawn().map_err(|e| format!("Deinstaller startet nicht: {e}"))?;
    loop {
        if k.try_wait().map_err(txt)?.is_some() { break; }
        if halt() { return Err("Warten beendet. Der Deinstaller läuft vielleicht noch.".into()); }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    // Viele Deinstaller starten sich als Kopie neu und melden sich sofort fertig
    f.sag(format!("{vor}{} – ich warte, bis der Deinstaller fertig ist. Falls du dort abgebrochen hast, klicke auch hier auf {}.", p.name, if vor.is_empty() { "Abbrechen" } else { "„Weiter zum nächsten“" }));
    for _ in 0..18_000 {
        if reg::auf(p.w(), &p.schluessel).is_none() { return Ok(true); }
        if halt() { break; }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    Ok(reg::auf(p.w(), &p.schluessel).is_none())
}

// ------------------------------------------------------------------ Reste
#[derive(Clone, Debug)]
pub enum Was { Datei(PathBuf), Reg(Ziel) }
#[derive(Clone, Debug)]
pub struct Rest {
    pub was: Was,
    pub sicher: bool,
    pub an: bool,
    pub groesse: u64,
    /// Dateien im Ordner oder Einträge im Schlüssel
    pub zahl: usize,
    pub grund: String,
}
/// Kern eines Namens: ohne Version, Klammern und Zusätze. „Foo Bar 2.1 (64-bit)“ → „foobar“
pub fn kern(n: &str) -> String {
    let mut t = 0;
    let ohne: String = n.chars().filter(|c| { match c { '(' | '[' => { t += 1; false } ')' | ']' => { t = (t - 1).max(0); false } _ => t == 0 } }).collect();
    ohne.split(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == ',')
        .filter(|w| {
            let l = w.to_lowercase();
            let v = l.trim_start_matches('v');
            !(l.is_empty() || !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.') && (v.contains('.') || v.len() >= 4)
                || ["version", "x64", "x86", "64", "32", "bit", "64bit", "32bit", "deutsch", "german", "de", "edition"].contains(&l.as_str()))
        })
        .flat_map(|w| w.chars()).filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}
const ZU_ALLGEMEIN: &[&str] = &["microsoft", "windows", "common", "commonfiles", "packages", "temp", "google", "programs", "program", "update", "updater", "setup", "installer", "driver", "drivers", "tools", "software", "system", "cache", "data", "local", "roaming", "intel", "nvidia", "nvidiacorporation", "amd", "adobe", "apple", "java", "python", "steam", "mozilla", "oracle", "autodesk", "internetexplorer", "windowsapps", "packagecache", "user", "users", "default", "config", "fonts", "desktop", "documents", "games", "media", "audio", "video", "editor", "viewer", "player", "browser", "studio", "office", "backup", "server", "client", "launcher", "runtime"];
fn firmenkern(f: &str) -> String {
    let weg = ["gmbh", "inc", "inc.", "llc", "ltd", "ltd.", "ag", "co", "co.", "kg", "corporation", "corp", "corp.", "software", "limited", "s.a.", "bv", "b.v.", "ab", "the", "team", "foundation"];
    f.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !weg.contains(&w.to_lowercase().as_str())).flat_map(|w| w.chars()).filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}
/// Wie gut passt ein Ordner- oder Schlüsselname zum Programm? Some(true) = eindeutig, Some(false) = vermutlich
pub fn passt(eintrag: &str, prg: &str) -> Option<bool> {
    let (e, p) = (kern(eintrag), kern(prg));
    if e.chars().count() < 4 || p.chars().count() < 4 || ZU_ALLGEMEIN.contains(&e.as_str()) {
        return None;
    }
    if e == p { return Some(true); }
    // Der Ordner heißt oft kürzer als das Programm („Foo“ für „Foo Studio Pro“) oder länger
    let wort = |lang: &str, kurz: &str| {
        // Übereinstimmung muss an einer Wortgrenze enden
        let mut k = String::new();
        kurz.chars().count() >= 5 && lang.split(|c: char| c.is_whitespace() || c == '-' || c == '_').any(|w| { k += &kern(w); k == kurz })
    };
    (wort(prg, &e) || wort(eintrag, &p)).then_some(false)
}
pub fn ordnergroesse(p: &Path, f: &Fortschritt) -> u64 {
    let Ok(m) = p.symlink_metadata() else { return 0 };
    if verknuepfung(&m) && !nur_cloud(&m) { return 0; }
    if m.is_file() { return m.len(); }
    std::fs::read_dir(p).map(|d| d.flatten().map(|e| if f.ab() { 0 } else { ordnergroesse(&e.path(), f) }).sum()).unwrap_or(0)
}
fn unterordner(p: &Path) -> Vec<PathBuf> {
    if p.as_os_str().is_empty() { return vec![]; }
    std::fs::read_dir(p).map(|d| d.flatten().filter(|e| e.metadata().map(|m| m.is_dir() && !verknuepfung(&m)).unwrap_or(false)).map(|e| e.path()).collect()).unwrap_or_default()
}
fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into()
}
/// Gehört der Ordner (auch) zu einem anderen, noch installierten Programm?
pub fn fremd(p: &Path, ich: &Prg, alle: &[Prg]) -> bool {
    let Some(s) = norm(p) else { return true };
    let k = kern(&name(p));
    alle.iter().filter(|a| a.schluessel != ich.schluessel).any(|a| {
        let ort = norm(Path::new(&a.ort)).unwrap_or_default();
        let bef = a.befehl.trim_matches('"').to_lowercase();
        (!ort.is_empty() && (ort == s || ort.starts_with(&format!(r"{s}\")))) || bef.starts_with(&format!(r"{s}\")) || kern(&a.name) == k
    })
}
/// Was die Suche gerade tut, live für die Anzeige
#[derive(Default)]
pub struct Suchstand { pub ort: String, pub reg: usize, pub ordner: usize, pub dateien: usize, pub groesse: u64, pub zuletzt: Vec<(bool, String, String)> }
pub type Stand = std::sync::Arc<std::sync::Mutex<Suchstand>>;
fn vermessen(p: &Path, f: &Fortschritt, st: &Stand) -> (u64, usize) {
    let Ok(m) = p.symlink_metadata() else { return (0, 0) };
    if verknuepfung(&m) && !nur_cloud(&m) || f.ab() { return (0, 0); }
    if m.is_file() { return (m.len(), 1); }
    sperre(st).ort = p.display().to_string();
    let (mut g, mut n) = (0, 0);
    for e in std::fs::read_dir(p).into_iter().flatten().flatten() { let x = vermessen(&e.path(), f, st); g += x.0; n += x.1; }
    (g, n)
}
/// Werte und Unterschlüssel zählen, höchstens ein paar tausend
fn reg_zahl(w: Wurzel, p: &str, tief: usize) -> usize {
    reg::werte(w, p).len() + if tief == 0 { 0 } else { reg::unter(w, p).iter().take(200).map(|u| 1 + reg_zahl(w, &format!(r"{p}\{u}"), tief - 1)).sum() }
}
/// Ordner, die sicher zu diesem Programm gehören (kleingeschrieben). Nur darüber werden Pfade in der Registry zugeordnet.
fn eigene_orte(p: &Prg, alle: &[Prg]) -> Vec<String> {
    let s = Schutz::system();
    let mut v: Vec<String> = [PathBuf::from(&p.ort), messordner(p, alle).unwrap_or_default()].iter()
        .filter(|o| s.erlaubt(o) && !fremd(o, p, alle) && passt(&name(o), &p.name).is_some()).filter_map(|o| norm(o)).collect();
    v.dedup();
    v
}
fn darin(befehl: &str, orte: &[String]) -> bool {
    let b = ausschreiben(befehl.trim()).trim_start_matches('"').replace('/', "\\").to_lowercase();
    let b = b.strip_prefix(r"\??\").unwrap_or(&b);
    orte.iter().any(|o| b.starts_with(&format!(r"{o}\")))
}
/// tiefe: 0 = nur Eindeutiges, 1 = übliche Orte, 2 = zusätzlich alles, was den Programmordner erwähnt
pub fn reste(p: &Prg, alle: &[Prg], tiefe: u8, st: &Stand, f: &Fortschritt) -> Erg<Vec<Rest>> {
    let schutz = Schutz::system();
    let mut v: Vec<Rest> = vec![];
    let mut da: HashSet<String> = HashSet::new();
    let ab = || if f.ab() { Err("Abgebrochen.".to_string()) } else { Ok(()) };
    let ort = |t: &str| sperre(st).ort = t.into();
    let mut ordner = |v: &mut Vec<Rest>, x: PathBuf, sicher: bool, grund: &str| {
        let Some(n) = norm(&x) else { return };
        if (sicher || tiefe > 0) && x.symlink_metadata().is_ok() && schutz.erlaubt(&x) && !fremd(&x, p, alle) && !da.iter().any(|d| n == *d || n.starts_with(&format!(r"{d}\"))) {
            da.insert(n);
            let (g, z) = vermessen(&x, f, st);
            { let mut s = sperre(st); if x.is_dir() { s.ordner += 1; } s.dateien += z; s.groesse += g; s.zuletzt.push((false, x.display().to_string(), gr(g))); }
            v.push(Rest { groesse: g, zahl: z, was: Was::Datei(x), sicher, an: sicher, grund: grund.into() });
        }
    };
    if !p.ort.is_empty() {
        let o = PathBuf::from(&p.ort);
        // Installationsordner nur dann als eindeutig werten, wenn er auch nach dem Programm heißt
        let s = passt(&name(&o), &p.name).is_some();
        ordner(&mut v, o, s, "Installationsordner");
    }
    let firma = firmenkern(&p.firma);
    let wurzeln = [env("ProgramFiles"), env("ProgramFiles(x86)"), env("ProgramData"), env("LOCALAPPDATA"), env("LOCALAPPDATA").join("Programs"), env("APPDATA"), env("USERPROFILE").join(r"AppData\LocalLow")];
    for (i, w) in wurzeln.iter().enumerate() {
        f.anteil(i as f32 / 7.0 * 0.4);
        for x in unterordner(w) {
            ab()?;
            ort(&x.display().to_string());
            if let Some(s) = passt(&name(&x), &p.name) {
                ordner(&mut v, x, s, "Name passt zum Programm");
            } else if firma.len() >= 3 && kern(&name(&x)) == firma {
                for u in unterordner(&x) {
                    if let Some(s) = passt(&name(&u), &p.name) { ordner(&mut v, u, s, "Im Ordner des Herstellers"); }
                }
            } else if tiefe > 1 && !["microsoft", "packages", "windowsapps", "temp"].contains(&name(&x).to_lowercase().as_str()) {
                for u in unterordner(&x) { if passt(&name(&u), &p.name) == Some(true) { ordner(&mut v, u, false, "Gleicher Name, tiefer gelegen"); } }
            }
        }
    }
    if tiefe > 1 {
        for w in [env("USERPROFILE").join("Documents"), env("USERPROFILE").join("Saved Games"), env("USERPROFILE"), env("TEMP")] {
            for x in unterordner(&w) { if passt(&name(&x), &p.name) == Some(true) { ordner(&mut v, x, false, "Vielleicht eigene Dateien von dir"); } }
        }
    }
    for w in [env("ProgramData").join(r"Microsoft\Windows\Start Menu\Programs"), env("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs"), env("USERPROFILE").join("Desktop"), env("PUBLIC").join("Desktop")] {
        for e in std::fs::read_dir(&w).into_iter().flatten().flatten() {
            let x = e.path();
            let lnk = x.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
            let im_menue = w.ends_with("Programs");
            if lnk || (im_menue && x.is_dir()) {
                let n = if lnk { x.file_stem().unwrap_or_default().to_string_lossy().to_string() } else { name(&x) };
                if passt(&n, &p.name) == Some(true) { ordner(&mut v, x, true, "Verknüpfung"); }
            }
        }
    }
    f.anteil(0.45);
    let mut schon: HashSet<String> = HashSet::new();
    let mut r = |v: &mut Vec<Rest>, w: Wurzel, pfad: String, wert: Option<String>, sicher: bool, grund: &str| {
        let z = Ziel { w, pfad, wert };
        if !(sicher || tiefe > 0) || !reg::erlaubt(&z) || !schon.insert(z.anzeige().to_lowercase()) { return; }
        let n = if z.wert.is_some() { 1 } else { reg_zahl(w, &z.pfad, 4).max(1) };
        { let mut s = sperre(st); s.reg += 1; s.zuletzt.push((true, z.anzeige(), eintraege(n))); }
        v.push(Rest { was: Was::Reg(z), sicher, an: sicher, groesse: 0, zahl: n, grund: grund.into() });
    };
    if reg::auf(p.w(), &p.schluessel).is_some() { r(&mut v, p.w(), p.schluessel.clone(), None, true, "Eintrag in der Programmliste"); }
    let andere: HashSet<String> = alle.iter().filter(|a| a.schluessel != p.schluessel).map(|a| kern(&a.name)).collect();
    for (w, b) in [(Wurzel::Hkcu, "SOFTWARE"), (Wurzel::Hklm, "SOFTWARE"), (Wurzel::Hklm, r"SOFTWARE\WOW6432Node")] {
        for k in reg::unter(w, b) {
            ab()?;
            ort(&format!(r"{}\{b}\{k}", w.name()));
            if andere.contains(&kern(&k)) { continue; }
            if let Some(s) = passt(&k, &p.name) {
                r(&mut v, w, format!(r"{b}\{k}"), None, s, "Name passt zum Programm");
            } else if firma.len() >= 3 && kern(&k) == firma {
                for u in reg::unter(w, &format!(r"{b}\{k}")) {
                    if andere.contains(&kern(&u)) { continue; }
                    if let Some(s) = passt(&u, &p.name) { r(&mut v, w, format!(r"{b}\{k}\{u}"), None, s, "Unter dem Hersteller"); }
                }
            }
        }
    }
    f.anteil(0.6);
    let orte = eigene_orte(p, alle);
    if orte.is_empty() { return Ok(v); }
    // Ab hier zählt nur, was auf den Ordner dieses Programms zeigt
    for (w, b) in [(Wurzel::Hkcu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"), (Wurzel::Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"), (Wurzel::Hklm, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run")] {
        if let Some(k) = reg::auf(w, b) { for n in reg::werte(w, b) { if darin(&reg::text(&k, &n), &orte) { r(&mut v, w, b.into(), Some(n), true, "Autostart aus dem Programmordner"); } } }
    }
    for w in [Wurzel::Hkcu, Wurzel::Hklm] {
        let b = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
        for k in reg::unter(w, b) { let pf = format!(r"{b}\{k}"); if reg::auf(w, &pf).is_some_and(|x| darin(&reg::text(&x, ""), &orte)) { r(&mut v, w, pf, None, true, "Programmpfad"); } }
    }
    for k in reg::unter(Wurzel::Hklm, r"SYSTEM\CurrentControlSet\Services") {
        ab()?;
        let pf = format!(r"SYSTEM\CurrentControlSet\Services\{k}");
        let Some(b) = reg::auf(Wurzel::Hklm, &pf).map(|x| reg::text(&x, "ImagePath")).filter(|b| darin(b, &orte)) else { continue };
        // Dienste, deren Datei noch da ist, laufen vielleicht noch
        let tot = zerlegen(&b, |x| x.is_file()).is_none_or(|(e, _)| !e.is_file());
        r(&mut v, Wurzel::Hklm, pf, None, tot, "Dienst aus dem Programmordner");
    }
    f.anteil(0.7);
    if tiefe > 1 {
        for w in [Wurzel::Hkcu, Wurzel::Hklm] {
            let c = r"SOFTWARE\Classes";
            for k in reg::unter(w, c) {
                ab()?;
                if k.starts_with('.') || k.starts_with('*') || k.eq_ignore_ascii_case("CLSID") { continue; }
                ort(&format!(r"{}\{c}\{k}", w.name()));
                let pf = format!(r"{c}\{k}");
                if reg::auf(w, &format!(r"{pf}\shell\open\command")).is_some_and(|x| darin(&reg::text(&x, ""), &orte)) { r(&mut v, w, pf, None, true, "Dateityp oder Link des Programms"); }
            }
            for k in reg::unter(w, &format!(r"{c}\Applications")) { let pf = format!(r"{c}\Applications\{k}"); if reg::auf(w, &format!(r"{pf}\shell\open\command")).is_some_and(|x| darin(&reg::text(&x, ""), &orte)) { r(&mut v, w, pf, None, true, "„Öffnen mit“"); } }
            f.anteil(0.8);
            for k in reg::unter(w, &format!(r"{c}\CLSID")) {
                ab()?;
                let pf = format!(r"{c}\CLSID\{k}");
                ort(&format!(r"{}\{pf}", w.name()));
                if ["InprocServer32", "LocalServer32"].iter().any(|u| reg::auf(w, &format!(r"{pf}\{u}")).is_some_and(|x| darin(&reg::text(&x, ""), &orte))) { r(&mut v, w, pf, None, true, "Baustein aus dem Programmordner"); }
            }
        }
        for b in [r"SOFTWARE\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache", r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers", r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store"] {
            for n in reg::werte(Wurzel::Hkcu, b) { if darin(&n, &orte) { r(&mut v, Wurzel::Hkcu, b.into(), Some(n), true, "Merkzettel von Windows"); } }
        }
    }
    Ok(v)
}
/// Reste mehrerer Programme in einer Liste, jeder Ort nur einmal
pub fn reste_mehrere(v: &[Prg], alle: &[Prg], tiefe: u8, st: &Stand, f: &Fortschritt) -> Erg<Vec<Rest>> {
    let mut aus: Vec<Rest> = vec![];
    let ort = |r: &Rest| match &r.was { Was::Datei(p) => norm(p).unwrap_or_default(), Was::Reg(z) => z.anzeige().to_lowercase() };
    for p in v {
        for mut r in reste(p, alle, tiefe, st, f)? {
            let o = ort(&r);
            if aus.iter().any(|a| { let x = ort(a); x == o || o.starts_with(&format!("{x}\\")) }) { continue; }
            if v.len() > 1 { r.grund = format!("{} · {}", p.name, r.grund); }
            aus.push(r);
        }
    }
    Ok(aus)
}

// ------------------------------------------------------------------ Windows-Apps
#[derive(Clone, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Apx {
    pub ordner: Option<String>,
    pub logo: String,
    pub name: String,
    pub voll: String,
    pub anzeige: Option<String>,
    pub version: String,
    pub familie: String,
}
impl Apx {
    pub fn ordner_daten(&self) -> Option<PathBuf> { (!self.familie.is_empty()).then(|| env("LOCALAPPDATA").join("Packages").join(&self.familie)).filter(|p| p.is_dir()) }
}
/// Sucht erst die Fassung, die jetzt installiert ist: Der Store tauscht sie sonst zwischen Anzeigen und Entfernen aus.
pub fn app_weg(a: &Apx) -> Schritt {
    ps_schritt(&app_name(a), &format!("$n={};$a=@(Get-AppxPackage -Name $n);if($a.Count -eq 0){{'War schon nicht mehr installiert.'}}else{{foreach($x in $a){{\"Entferne $($x.PackageFullName)\";try{{Remove-AppxPackage -Package $x.PackageFullName}}catch{{if(@(Get-AppxPackage -Name $n).Count -gt 0){{throw}}}}}};if(@(Get-AppxPackage -Name $n).Count -gt 0){{throw 'Die App ist noch da. Vielleicht läuft sie gerade oder Windows gibt sie nicht frei.'}};'Entfernt.'}}", ps_text(&a.name)))
}
const APPS: &[(&str, &str)] = &[("Microsoft.XboxGamingOverlay", "Xbox Game Bar"), ("Microsoft.XboxGameOverlay", "Xbox Game Bar (Plug-in)"), ("Microsoft.XboxIdentityProvider", "Xbox-Anmeldung"), ("Microsoft.XboxSpeechToTextOverlay", "Xbox Sprache zu Text"), ("Microsoft.Xbox.TCUI", "Xbox Live"), ("Microsoft.GamingApp", "Xbox"),
    ("Microsoft.BingNews", "Nachrichten"), ("Microsoft.BingWeather", "Wetter"), ("Microsoft.GetHelp", "Hilfe anfordern"), ("Microsoft.Getstarted", "Tipps"), ("Microsoft.MicrosoftSolitaireCollection", "Solitaire"), ("Microsoft.WindowsFeedbackHub", "Feedback-Hub"),
    ("Microsoft.YourPhone", "Smartphone-Link"), ("Microsoft.ZuneMusic", "Medienwiedergabe"), ("Microsoft.ZuneVideo", "Filme & TV"), ("Clipchamp.Clipchamp", "Clipchamp"), ("MSTeams", "Microsoft Teams"), ("Microsoft.People", "Kontakte"), ("Microsoft.Copilot", "Copilot"), ("Microsoft.OutlookForWindows", "Outlook (neu)"), ("Microsoft.Todos", "Microsoft To Do"), ("Microsoft.MicrosoftStickyNotes", "Kurznotizen"), ("Microsoft.PowerAutomateDesktop", "Power Automate"), ("MicrosoftCorporationII.QuickAssist", "Remotehilfe"), ("Microsoft.WindowsMaps", "Karten"), ("Microsoft.Windows.DevHome", "Dev Home")];
const APPS_BEHALTEN: &[&str] = &["Microsoft.WindowsStore", "Microsoft.StorePurchaseApp", "Microsoft.DesktopAppInstaller", "Microsoft.SecHealthUI", "Microsoft.Winget.Source", "Microsoft.WindowsNotepad", "Microsoft.WindowsCalculator", "Microsoft.Windows.Photos", "Microsoft.ScreenSketch", "Microsoft.WindowsTerminal", "Microsoft.Paint", "MicrosoftWindows.Client.WebExperience", "AppUp.IntelGraphicsExperience", "NVIDIACorp.NVIDIAControlPanel", "RealtekSemiconductorCorp"];
const APPS_GESPERRT: &[&str] = &["Microsoft.WindowsStore", "Microsoft.StorePurchaseApp", "Microsoft.DesktopAppInstaller", "Microsoft.SecHealthUI", "Microsoft.Winget.Source"];
pub fn apps_laden() -> Erg<Vec<Apx>> {
    let mut v: Vec<Apx> = ps_json("$s=@{};try{Get-StartApps|%{$i=$_.AppID.IndexOf('!');if($i -gt 0){$s[$_.AppID.Substring(0,$i)]=$_.Name}}}catch{};\
        @(Get-AppxPackage|?{-not $_.IsFramework -and -not $_.IsResourcePackage -and -not $_.NonRemovable -and $_.SignatureKind -ne 'System'}|\
        Select-Object @{n='Name';e={$_.Name}},@{n='Voll';e={$_.PackageFullName}},@{n='Anzeige';e={$s[$_.PackageFamilyName]}},@{n='Ordner';e={$_.InstallLocation}},@{n='Version';e={\"$($_.Version)\"}},@{n='Familie';e={$_.PackageFamilyName}})|ConvertTo-Json -Compress")?;
    v.retain(|a| !APPS_GESPERRT.contains(&a.name.as_str()));
    for a in &mut v { a.logo = a.ordner.as_deref().and_then(crate::icons::app_logo).unwrap_or_default(); }
    v.sort_by_key(|a| app_name(a).to_lowercase());
    Ok(v)
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let l = liste();
    let mit = l.iter().filter(|p| crate::icons::laden(&p.icon).is_some()).count();
    let ohne: Vec<&Prg> = l.iter().filter(|p| p.groesse == 0).collect();
    let mess = ohne.iter().filter_map(|p| messordner(p, &l).map(|o| (p.name.clone(), o.display().to_string()))).collect::<Vec<_>>();
    let logos = apps_laden().map(|v| (v.iter().filter(|a| crate::icons::laden(&a.logo).is_some()).count(), v.len()));
    vec![("Symbole", if mit * 2 > l.len() { Ok(format!("{mit} von {}, Apps {logos:?}", l.len())) } else { Err(format!("nur {mit} von {}", l.len())) }), ("Größen", Ok(format!("{} ohne Angabe, {} messbar: {:?}", ohne.len(), mess.len(), mess.iter().take(6).collect::<Vec<_>>()))),
        ("Apps", apps_laden().map(|v| format!("{} {:?}", v.len(), v.iter().take(6).map(app_name).collect::<Vec<_>>()))), ("Programme", Ok(format!("{} {:?}", liste().len(), liste().iter().take(4).map(|p| (p.name.clone(), zerlegen(&p.befehl, |x| x.is_file()).is_some())).collect::<Vec<_>>())))]
}
#[cfg(test)]
pub fn skripte() { let _ = apps_laden(); app_weg(&Apx { name: "Foo'x".into(), ..Default::default() }); }
pub fn app_name(a: &Apx) -> String {
    APPS.iter().find(|x| x.0 == a.name).map(|x| x.1.to_string()).or_else(|| a.anzeige.clone().filter(|x| !x.is_empty())).unwrap_or_else(|| a.name.rsplit('.').next().unwrap_or("").into())
}

// ------------------------------------------------------------------ Seite
#[derive(Default)]
pub struct SeiteProgramme {
    pub liste: Laden<Vec<Prg>>,
    suche: String,
    pub sort: (usize, bool),
    pub gewaehlt: Option<String>,
    pub tab: usize,
    pub wahl: HashSet<String>,
    pub ass: Option<crate::assistent::Assistent>,
    pub jagen: bool,
    steam_wartet: Vec<Prg>,
    steam_ok: bool,
    app_sort: (usize, bool),
    pub app_gr: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, (u64, u64)>>>,
    app_misst: Option<Job<()>>,
    pub apps: Laden<Vec<Apx>>,
    app_wahl: HashSet<String>,
    app_lief: bool,
    groessen: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, u64>>>,
    misst: Option<Job<()>>,
    gemessen: bool,
}
impl SeiteProgramme {
    /// Fehlende Größen im Hintergrund nachmessen und merken
    pub fn nachmessen(&mut self) {
        if self.misst.as_ref().is_some_and(|j| j.fertig().is_some()) { self.misst = None; self.gemessen = true; }
        if self.misst.is_some() || self.gemessen || !self.liste.frisch { return; }
        let (l, z) = (self.liste.da.clone().unwrap_or_default(), self.groessen.clone());
        self.misst = Some(Job::start(move |f| {
            let datei = daten().join("Zwischenstand").join("groessen.json");
            if let Some(m) = std::fs::read(&datei).ok().and_then(|b| serde_json::from_slice(&b).ok()) { *sperre(&z) = m; }
            for p in l.iter().filter(|p| p.groesse == 0) {
                if let Some(o) = messordner(p, &l) { let g = ordnergroesse(&o, f); sperre(&z).insert(p.schluessel.clone(), g); } else { sperre(&z).remove(&p.schluessel); }
            }
            let _ = std::fs::create_dir_all(datei.parent().unwrap());
            if let Ok(b) = serde_json::to_vec(&*sperre(&z)) { let _ = std::fs::write(datei, b); }
            Ok(())
        }));
    }
    pub fn app_markieren(&mut self, n: &str) { self.suche.clear(); self.app_wahl = self.apps.da.iter().flatten().filter(|a| a.name == n).map(|a| a.voll.clone()).collect(); if let Some(a) = self.apps.da.iter().flatten().find(|a| a.name == n) { self.suche = app_name(a); } }
    pub fn suche_reste(&mut self, v: Vec<Prg>) { self.ass = Some(crate::assistent::Assistent::nur_reste(v)); }
    pub fn groesse(&self, p: &Prg) -> u64 { if p.groesse > 0 { p.groesse } else { sperre(&self.groessen).get(&p.schluessel).copied().unwrap_or(0) } }
    /// Apps und ihre Daten im Hintergrund messen
    fn apps_messen(&mut self) {
        if self.app_misst.as_ref().is_some_and(|j| j.fertig().is_some()) { self.app_misst = None; }
        if self.app_misst.is_some() || !self.apps.frisch { return; }
        let v: Vec<Apx> = { let m = sperre(&self.app_gr); self.apps.da.iter().flatten().filter(|a| !m.contains_key(&a.voll)).cloned().collect() };
        if v.is_empty() { return; }
        let z = self.app_gr.clone();
        self.app_misst = Some(Job::start(move |f| {
            for a in v {
                let app = a.ordner.as_deref().map(|o| ordnergroesse(Path::new(o), f)).unwrap_or(0);
                let d = a.ordner_daten().map(|o| ordnergroesse(&o, f)).unwrap_or(0);
                sperre(&z).insert(a.voll.clone(), (app, d));
            }
            Ok(())
        }));
    }
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        self.liste.pruef();
        if self.liste.nie() { self.liste.start(|_| Ok(liste())); }
        if std::mem::take(&mut g.steam_ja) { self.steam_ok = true; let v = std::mem::take(&mut self.steam_wartet); self.start(v, g); }
        if let Some(a) = &mut self.ass {
            let zu = a.zeigen(ui, g);
            if a.neu { a.neu = false; self.liste.start(|_| Ok(liste())); }
            if let Some(w) = &a.ausgang { self.wahl.retain(|s| !w.weg.iter().any(|p| &p.schluessel == s)); }
            if zu { self.ass = None; self.liste.start(|_| Ok(liste())); }
            return;
        }
        kopf_mit(ui, "Deinstallieren", "Entfernt Programme samt Ordnern und Registry-Einträgen, die der Deinstaller übersieht.", |ui| {
            let (r, a) = ui.allocate_exact_size(vec2(148.0, 36.0), Sense::click());
            let v = ui.style().interact(&a).clone();
            ui.painter().rect(r, 7.0, v.weak_bg_fill, v.bg_stroke, StrokeKind::Inside);
            symbol(ui.painter(), Rect::from_center_size(r.left_center() + vec2(24.0, 0.0), Vec2::splat(20.0)), Sym::Ziel, akzent(ui));
            ui.painter().text(r.left_center() + vec2(44.0, 0.0), Align2::LEFT_CENTER, "Jagdmodus", FontId::proportional(14.0), ui.visuals().override_text_color.unwrap());
            a.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Jagdmodus"));
            if a.on_hover_text("Fadenkreuz auf ein Fenster oder Desktop-Symbol ziehen, und Rigly findet das Programm dazu").clicked() { self.jagen = true; }
        });
        reiter(ui, &mut self.tab, &[(0, "Programme"), (1, "Windows-Apps")]);
        if self.tab == 1 { return self.apps_seite(ui, g); }
        let frei = true;
        let q = self.suche.to_lowercase();
        let mut v: Vec<Prg> = self.liste.da.iter().flatten().filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.firma.to_lowercase().contains(&q)).cloned().collect();
        ui.horizontal(|ui| {
            suchfeld(ui, &mut self.suche, "Programm oder Hersteller suchen");
            if self.liste.laeuft() { ui.spinner(); }
            leise(ui, format!("{} Programme", v.len()));
            let sel = self.gewaehlt.as_ref().and_then(|s| v.iter().find(|p| &p.schluessel == s)).cloned();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.wahl.is_empty() {
                    if haupt_an(ui, sel.is_some() && frei, "Deinstallieren").clicked() { self.start(vec![sel.clone().unwrap()], g); }
                } else {
                    let m: Vec<Prg> = self.liste.da.iter().flatten().filter(|p| self.wahl.contains(&p.schluessel)).cloned().collect();
                    if haupt_an(ui, !m.is_empty() && frei, &format!("{} deinstallieren", m.len())).on_hover_text(m.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join("\n")).clicked() { self.start(m, g); }
                    if ui.button("Auswahl leeren").clicked() { self.wahl.clear(); }
                }
                if ui.add_enabled(sel.is_some() && frei, Button::new("Nur Reste suchen")).on_hover_text("Wenn der Deinstaller fehlt oder nicht funktioniert").clicked() { self.suche_reste(vec![sel.clone().unwrap()]); }
                if ui.add_enabled(sel.as_ref().is_some_and(|p| Path::new(&p.ort).is_dir()), Button::new("Ordner öffnen")).clicked() { oeffnen(&sel.unwrap().ort); }
            });
        });
        let nach = sperre(&self.groessen).clone();
        for p in v.iter_mut().filter(|p| p.groesse == 0) { p.groesse = nach.get(&p.schluessel).copied().unwrap_or(0); }
        let s = self.sort;
        v.sort_by(|a, b| {
            let o = match s.0 { 0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()), 1 => a.firma.to_lowercase().cmp(&b.firma.to_lowercase()), 2 => a.groesse.cmp(&b.groesse), 3 => a.datum.cmp(&b.datum), _ => a.version.cmp(&b.version) };
            if s.1 { o.reverse() } else { o }
        });
        let mut los = None;
        egui_tabelle(ui, "prg", &[Column::exact(30.0), Column::remainder().at_least(260.0).clip(true), Column::initial(190.0).clip(true), Column::initial(90.0), Column::initial(100.0), Column::initial(120.0).clip(true)])
            .sense(Sense::click())
            .header(28.0, |mut h| { h.col(|_| {}); for (i, t) in ["Name", "Hersteller", "Größe", "Installiert", "Version"].iter().enumerate() { h.col(|ui| sortkopf(ui, t, i, &mut self.sort, i == 2 || i == 3)); } })
            .body(|b| b.rows(30.0, v.len(), |mut r| {
                let p = &v[r.index()];
                r.set_selected(self.gewaehlt.as_ref() == Some(&p.schluessel));
                r.col(|ui| crate::updates::haken(ui, &mut self.wahl, &p.schluessel, frei && !p.name.starts_with("Rigly")));
                r.col(|ui| { g.sym.zeigen(ui, &p.icon, &p.name, 22.0); ui.add(Label::new(&p.name).truncate()); });
                r.col(|ui| { let c = schwach(ui); ui.add(Label::new(RichText::new(&p.firma).color(c)).truncate()); });
                r.col(|ui| { if p.groesse > 0 { ui.label(gr(p.groesse)); } else { leise(ui, if self.misst.is_some() { "…" } else { "–" }).on_hover_text("Das Programm gibt seine Größe nicht an, und sein Ordner ist nicht eindeutig."); } });
                r.col(|ui| { ui.label(if p.datum.is_empty() { "–" } else { &p.datum }); });
                r.col(|ui| { ui.add(Label::new(&p.version).truncate()); });
                let a = r.response();
                if a.clicked() || a.secondary_clicked() { self.gewaehlt = Some(p.schluessel.clone()); }
                a.context_menu(|ui| {
                    ui.set_min_width(190.0);
                    if ui.add_enabled(frei, Button::new("Deinstallieren")).clicked() { los = Some((p.clone(), true)); ui.close(); }
                    if ui.add_enabled(frei, Button::new("Nur Reste suchen")).clicked() { los = Some((p.clone(), false)); ui.close(); }
                    if Path::new(&p.ort).is_dir() && ui.button("Ordner öffnen").clicked() { oeffnen(&p.ort); ui.close(); }
                });
            }));
        match los {
            Some((p, true)) => self.start(vec![p], g),
            Some((p, false)) => self.suche_reste(vec![p]),
            None => {}
        }
    }
    pub fn start(&mut self, mut v: Vec<Prg>, g: &mut Gemeinsam) {
        if v.iter().any(|p| p.name.starts_with("Rigly")) {
            return g.sag("Rigly kann sich nicht selbst entfernen, während es läuft. Bitte über die Windows-Einstellungen deinstallieren.", false);
        }
        // Steam-Spiele räumt Rigly selbst weg, also muss auch Rigly nachfragen
        let spiele: Vec<String> = v.iter().filter(|p| steam_nr(&p.befehl).is_some()).map(|p| p.name.clone()).collect();
        if !spiele.is_empty() && !self.steam_ok {
            let t = format!("{}\n\nRigly entfernt Steam-Spiele ohne Steam, also auch ohne Anmeldung. Steam wird dafür beendet. Der Spielordner kommt in den Papierkorb; ist er dafür zu groß, fragt Windows, ob er endgültig gelöscht werden soll. Mods aus dem Workshop kommen mit weg. Spielstände im Spielordner gehen dabei verloren, die in der Cloud und im Ordner „userdata“ bleiben.", spiele.iter().map(|n| format!("• {n}")).collect::<Vec<_>>().join("\n"));
            self.steam_wartet = v;
            return g.frag(if spiele.len() == 1 { "Steam-Spiel entfernen?" } else { "Steam-Spiele entfernen?" }, t, "Entfernen", true, |g| g.steam_ja = true);
        }
        self.steam_ok = false;
        // Es öffnet sich der eigene Deinstaller des Programms, dort wird noch einmal bestätigt
        let alle = self.liste.da.clone().unwrap_or_default();
        // den Ordner jetzt merken: Nach dem Deinstallieren lässt er sich nicht mehr herleiten
        for p in &mut v { p.groesse = self.groesse(p); if p.ort.is_empty() { if let Some(o) = messordner(p, &alle) { p.ort = o.display().to_string(); } } }
        self.ass = Some(crate::assistent::Assistent::deinstallieren(v, g.opt.wiederherstellung));
    }
    fn apps_seite(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        self.apps.pruef();
        let laeuft = g.kon.laeuft();
        if self.apps.nie() || (self.app_lief && !laeuft) { self.app_lief = false; self.app_wahl.clear(); self.apps.start(|_| apps_laden()); }
        let q = self.suche.to_lowercase();
        ui.horizontal(|ui| {
            suchfeld(ui, &mut self.suche, "App suchen");
            if self.apps.laeuft() { ui.spinner(); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if rot(ui, !self.app_wahl.is_empty() && !laeuft, &format!("{} Apps entfernen", self.app_wahl.len())).clicked() {
                    let v: Vec<Apx> = self.apps.da.iter().flatten().filter(|a| self.app_wahl.contains(&a.voll)).cloned().collect();
                    let namen = v.iter().map(|a| format!("• {}", app_name(a))).collect::<Vec<_>>().join("\n");
                    self.app_lief = true;
                    g.frag("Apps entfernen?", format!("{namen}\n\nDie Apps werden für dein Benutzerkonto entfernt, samt ihren Einstellungen. Über den Microsoft Store lassen sie sich wieder installieren."), "Entfernen", true, move |g| {
                        g.befehl("Windows-Apps entfernen", v.iter().map(app_weg).collect());
                    });
                }
            });
        });
        if let Some(f) = &self.apps.fehler { fehler(ui, f); }
        let v: Vec<Apx> = self.apps.da.iter().flatten().filter(|a| q.is_empty() || app_name(a).to_lowercase().contains(&q) || a.name.to_lowercase().contains(&q)).cloned().collect();
        self.apps_messen();
        let gr_ = sperre(&self.app_gr).clone();
        let mut v = v;
        let s = self.app_sort;
        v.sort_by(|a, b| {
            let (x, y) = (gr_.get(&a.voll).copied().unwrap_or_default(), gr_.get(&b.voll).copied().unwrap_or_default());
            let o = match s.0 { 1 => x.0.cmp(&y.0), 2 => x.1.cmp(&y.1), 3 => (x.0 + x.1).cmp(&(y.0 + y.1)), 4 => a.version.cmp(&b.version), _ => app_name(a).to_lowercase().cmp(&app_name(b).to_lowercase()) };
            if s.1 { o.reverse() } else { o }
        });
        egui_tabelle(ui, "apps", &[Column::exact(34.0), Column::remainder().at_least(260.0).clip(true), Column::initial(100.0), Column::initial(120.0), Column::initial(110.0), Column::initial(150.0).clip(true)])
            .header(28.0, |mut h| { h.col(|_| {}); for (i, t) in ["App", "App-Größe", "Eigene Daten", "Zusammen", "Version"].iter().enumerate() { h.col(|ui| sortkopf(ui, t, i, &mut self.app_sort, (1..4).contains(&i))); } })
            .body(|b| b.rows(30.0, v.len(), |mut r| {
                let a = &v[r.index()];
                r.col(|ui| { let mut an = self.app_wahl.contains(&a.voll); if ui.checkbox(&mut an, "").changed() { if an { self.app_wahl.insert(a.voll.clone()); } else { self.app_wahl.remove(&a.voll); } } });
                r.col(|ui| { g.sym.zeigen(ui, &a.logo, &app_name(a), 22.0); ui.add(Label::new(app_name(a)).truncate()).on_hover_text(&a.name); if APPS_BEHALTEN.iter().any(|x| a.name.starts_with(x)) { marke(ui, "besser behalten", MITTEL); } });
                match gr_.get(&a.voll) {
                    Some(&(x, d)) => { r.col(|ui| { if x > 0 { ui.label(gr(x)); } else { leise(ui, "–").on_hover_text("Windows gibt den Ordner dieser App nicht frei"); } }); r.col(|ui| { ui.label(if d > 0 { gr(d) } else { "–".into() }); }); r.col(|ui| { if x + d > 0 { ui.label(fett(gr(x + d), 14.0)); } else { leise(ui, "–"); } }); }
                    None => for _ in 0..3 { r.col(|ui| { leise(ui, "…"); }); },
                }
                r.col(|ui| { ui.label(&a.version); });
            }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn namen() {
        assert_eq!(kern("Foo Bar 2.1 (64-bit)"), "foobar");
        assert_eq!(kern("7-Zip 24.08 (x64)"), "7zip");
        assert_eq!(kern("PDF24 Creator"), "pdf24creator");
        assert_eq!(passt("Audacity", "Audacity 3.7.1"), Some(true));
        assert_eq!(passt("obs-studio", "OBS Studio"), Some(true));
        assert_eq!(passt("Bambu", "Bambu Studio"), Some(false));
        // Allgemeines und Kurzes darf nie treffen
        for (e, p) in [("Microsoft", "Microsoft Teams"), ("Common Files", "Common Files"), ("Git", "Git"), ("Google", "Google Chrome"), ("Adobe", "Adobe Lightroom"), ("Temp", "Temp"), ("Foto", "Fotobuch Programm Deluxe"), ("Fotob", "Fotobuch Programm"), ("NVIDIA Corporation", "NVIDIA Corporation"), ("", "")] {
            assert_eq!(passt(e, p), None, "{e} / {p}");
        }
    }
    #[test]
    fn steam() {
        assert_eq!(steam_nr(r#""C:\Program Files (x86)\Steam\steam.exe" steam://uninstall/220"#), Some(220));
        assert_eq!(steam_nr(r#""C:\Program Files (x86)\Steam\uninstall.exe""#), None);
        let o = env("TEMP").join("RiglySteam");
        let _ = std::fs::remove_dir_all(&o);
        let (a, b) = (o.join("Steam"), o.join("Zweite"));
        for d in [a.join(r"steamapps\common\Half-Life 2"), b.join(r"steamapps\common\Spiel Zwei"), b.join(r"steamapps\workshop\content\33")] { std::fs::create_dir_all(d).unwrap(); }
        std::fs::write(a.join(r"steamapps\libraryfolders.vdf"), format!("\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}", b.display().to_string().replace('\\', r"\\"))).unwrap();
        for (x, nr, n) in [(&a, 220, "Half-Life 2"), (&b, 33, "Spiel Zwei"), (&b, 44, r"..\\.."), (&b, 55, "")] { std::fs::write(x.join(format!(r"steamapps\appmanifest_{nr}.acf")), format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{nr}\"\n\t\"installdir\"\t\t\"{n}\"\n}}")).unwrap(); }
        assert_eq!(steam_ordner(&a, 220), [a.join(r"steamapps\common\Half-Life 2"), a.join(r"steamapps\appmanifest_220.acf")]);
        assert_eq!(steam_ordner(&a, 33), [b.join(r"steamapps\common\Spiel Zwei"), b.join(r"steamapps\workshop\content\33"), b.join(r"steamapps\appmanifest_33.acf")]);
        // ein manipulierter oder leerer Ordnername darf nie mehr treffen als den Eintrag selbst
        for nr in [44, 55] { assert_eq!(steam_ordner(&a, nr), [b.join(format!(r"steamapps\appmanifest_{nr}.acf"))]); }
        let _ = std::fs::remove_dir_all(&o);
    }
    #[test]
    fn msi_nummer() {
        assert_eq!(produktnummer("{12345678-ABCD-EF01-2345-6789ABCDEF01}").unwrap(), "87654321DCBA10FE32547698BADCFE10");
        assert!(produktnummer("Foo").is_none());
    }
    #[test]
    fn nachmessen() {
        let o = env("LOCALAPPDATA").join(r"RiglyT\Messprogramm\bin");
        std::fs::create_dir_all(&o).unwrap();
        std::fs::write(o.join("messprogramm.exe"), [0u8; 3000]).unwrap();
        let p = Prg { name: "Messprogramm 1.0".into(), icon: o.join("messprogramm.exe").display().to_string(), schluessel: "a".into(), ..Default::default() };
        assert_eq!(messordner(&p, &[p.clone()]).unwrap(), o.parent().unwrap());
        // Teilt sich der Ordner mit einem anderen Programm oder heißt er anders, wird nichts behauptet
        let q = Prg { name: "Anderes".into(), ort: o.display().to_string(), schluessel: "b".into(), ..Default::default() };
        assert!(messordner(&p, &[p.clone(), q]).is_none());
        assert!(messordner(&Prg { name: "Ganz was anderes".into(), ..p.clone() }, &[]).is_none());
        assert_eq!(exe_im_ordner(&o, "Messprogramm").unwrap(), o.join("messprogramm.exe"));
    }
    #[test]
    fn befehle() {
        let da = |p: &Path| p == Path::new(r"C:\Program Files\Foo Bar\un.exe");
        assert_eq!(zerlegen(r#""C:\x y\u.exe" /S"#, da).unwrap(), (r"C:\x y\u.exe".into(), "/S".into()));
        assert_eq!(zerlegen(r"C:\Program Files\Foo Bar\un.exe /S /x", da).unwrap(), (r"C:\Program Files\Foo Bar\un.exe".into(), "/S /x".into()));
        assert!(zerlegen("MsiExec.exe /I{ABC}", da).unwrap().1 == "/I{ABC}");
        assert!(zerlegen(r"C:\gibt es nicht\a.exe", da).is_none());
        std::env::set_var("RIGLY_V", "wert");
        assert_eq!(ausschreiben("a%RIGLY_V%b%NIX%c%"), "awertb%NIX%c%");
    }
    #[test]
    fn fremde_ordner() {
        let p = |n: &str, o: &str, k: &str| Prg { name: n.into(), ort: o.into(), schluessel: k.into(), ..Default::default() };
        let ich = p("Foo Editor", r"C:\Program Files\Foo\Editor", "a");
        let alle = [ich.clone(), p("Foo Viewer", r"C:\Program Files\Foo\Viewer", "b")];
        assert!(fremd(Path::new(r"C:\Program Files\Foo"), &ich, &alle), "gemeinsamer Herstellerordner bleibt");
        assert!(!fremd(Path::new(r"C:\Program Files\Foo\Editor"), &ich, &alle));
        assert!(fremd(Path::new(r"C:\ProgramData\Foo Viewer"), &ich, &alle));
    }
    #[test]
    fn mehrere_auf_einmal() {
        // zwei Testprogramme: eines entfernt seinen Eintrag, das andere nicht
        let k = |n: &str| format!(r"{UNINST}\{n}");
        for n in ["RiglyMehrA", "RiglyMehrB"] { windows_registry::CURRENT_USER.create(k(n)).unwrap().set_string("DisplayName", n).unwrap(); }
        let cmd = sys32("cmd.exe").display().to_string();
        let p = |n: &str, a: &str| Prg { name: n.into(), schluessel: k(n), befehl: format!("\"{cmd}\" {a}"), ..Default::default() };
        let v = [p("RiglyMehrA", &format!(r#"/c reg delete "HKCU\{}" /f"#, k("RiglyMehrA"))), p("RiglyMehrB", "/c exit 0"), Prg { name: "RiglyMehrC".into(), schluessel: k("RiglyMehrA"), ..Default::default() }];
        let f = Fortschritt::neu();
        let f2 = f.clone();
        std::thread::spawn(move || for _ in 0..200 { std::thread::sleep(std::time::Duration::from_millis(100)); if sperre(&f2.text).contains("RiglyMehrB – ich warte") { if let Some(k) = sperre(&f2.knopf).as_mut() { k.1 = true; } } });
        let a = alle_deinstallieren(&v, false, &f).unwrap();
        assert_eq!(a.weg.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["RiglyMehrA", "RiglyMehrC"]);
        assert_eq!(a.offen.len(), 1);
        windows_registry::CURRENT_USER.remove_tree(k("RiglyMehrB")).unwrap();
    }
    #[test]
    fn restsuche_gruendlich() {
        let k = |p: &str, n: &str, w: &str| windows_registry::CURRENT_USER.create(p).unwrap().set_string(n, w).unwrap();
        let o = env("LOCALAPPDATA").join("Riglytiefprog");
        let e = format!(r#""{}\riglytief.exe" "%1""#, o.display());
        let fremd_exe = r#""C:\Program Files\Anderes\riglytief.exe" "%1""#;
        const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
        k(r"SOFTWARE\Classes\riglytief-link\shell\open\command", "", &e);
        k(r"SOFTWARE\Classes\riglyfremd-link\shell\open\command", "", fremd_exe);
        k(r"SOFTWARE\Classes\CLSID\{0A1B2C3D-0000-0000-0000-000000000001}\LocalServer32", "", &e);
        k(RUN, "RiglyTiefStart", &e);
        k(RUN, "RiglyTiefFremd", fremd_exe);
        let p = Prg { name: "Riglytiefprog".into(), schluessel: "x".into(), ort: o.display().to_string(), ..Default::default() };
        let such = |t: u8| { let r = reste(&p, &[p.clone()], t, &Stand::default(), &Fortschritt::neu()).unwrap(); let mut v: Vec<String> = r.iter().map(|r| match &r.was { Was::Reg(z) => z.anzeige(), Was::Datei(p) => p.display().to_string() }).collect(); v.sort(); v };
        assert_eq!(such(0).len(), 1, "nur der Autostart: {:?}", such(0));
        let v = such(2);
        assert_eq!(v.len(), 3, "{v:?}");
        assert!(!v.iter().any(|x| x.to_lowercase().contains("fremd")));
        for x in ["riglytief-link", "riglyfremd-link", r"CLSID\{0A1B2C3D-0000-0000-0000-000000000001}"] { windows_registry::CURRENT_USER.remove_tree(format!(r"SOFTWARE\Classes\{x}")).unwrap(); }
        let r = windows_registry::CURRENT_USER.create(RUN).unwrap();
        for x in ["RiglyTiefStart", "RiglyTiefFremd"] { r.remove_value(x).unwrap(); }
    }
    #[test]
    fn restsuche_echt() {
        // komplett mit Testdaten in der echten Umgebung (Wine)
        let l = env("LOCALAPPDATA");
        let o = l.join("Riglytestprog");
        std::fs::create_dir_all(o.join("a")).unwrap();
        std::fs::write(o.join("a/x.bin"), [0u8; 5000]).unwrap();
        std::fs::create_dir_all(l.join("Fremdprogramm")).unwrap();
        windows_registry::CURRENT_USER.create(r"SOFTWARE\Riglytestprog\K").unwrap();
        let p = Prg { name: "Riglytestprog 1.2.3".into(), schluessel: format!(r"{UNINST}\RiglyT"), ..Default::default() };
        windows_registry::CURRENT_USER.create(&p.schluessel).unwrap().set_string("DisplayName", &p.name).unwrap();
        let alle = liste();
        assert!(alle.iter().any(|a| a.name == p.name));
        let st = Stand::default();
        let r = reste(&p, &alle, 1, &st, &Fortschritt::neu()).unwrap();
        assert_eq!(r.len(), 3, "{r:#?}");
        assert_eq!({ let s = sperre(&st); (s.reg, s.ordner, s.dateien, s.groesse) }, (2, 1, 1, 5000));
        assert!(r.iter().all(|x| x.sicher) && r.iter().any(|x| x.groesse == 5000));
        let z: Vec<Ziel> = r.iter().filter_map(|r| match &r.was { Was::Reg(z) => Some(z.clone()), _ => None }).collect();
        reg::sichern_und_loeschen(&z, "Test").unwrap();
        papierkorb(&[o.clone()]).unwrap();
        assert!(!o.exists() && l.join("Fremdprogramm").exists());
        assert!(reg::auf(Wurzel::Hkcu, r"SOFTWARE\Riglytestprog").is_none() && !liste().iter().any(|a| a.name == p.name));
        let _ = std::fs::remove_dir(l.join("Fremdprogramm"));
    }
}
