//! Gemeinsame Helfer: Hintergrundaufgaben, Systemprogramme, Papierkorb, Schutz vor falschem Löschen, Protokoll.
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

pub const OHNE_FENSTER: u32 = 0x0800_0000;
pub type Erg<T> = Result<T, String>;

pub fn sperre<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn txt<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}
pub fn weit(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

// ------------------------------------------------------------------ Hintergrundaufgaben
#[derive(Clone)]
pub struct Fortschritt {
    pub text: Arc<Mutex<String>>,
    pub anteil: Arc<Mutex<Option<f32>>>,
    pub stopp: Arc<AtomicBool>,
    /// zweiter Knopf neben „Abbrechen“, der nur den laufenden Schritt überspringt
    pub knopf: Arc<Mutex<Option<(String, bool)>>>,
}
impl Fortschritt {
    pub fn neu() -> Self {
        Self { text: Default::default(), anteil: Default::default(), stopp: Default::default(), knopf: Default::default() }
    }
    /// Knopf anbieten (Some) oder wegnehmen (None)
    pub fn biete(&self, t: Option<&str>) { *sperre(&self.knopf) = t.map(|t| (t.to_string(), false)); }
    pub fn weiter(&self) -> bool { sperre(&self.knopf).as_ref().is_some_and(|k| k.1) }
    pub fn sag(&self, t: impl Into<String>) {
        *sperre(&self.text) = t.into();
    }
    pub fn anteil(&self, a: f32) {
        *sperre(&self.anteil) = Some(a);
    }
    pub fn ab(&self) -> bool {
        self.stopp.load(Relaxed)
    }
}
pub struct Job<T> {
    pub p: Fortschritt,
    erg: Arc<Mutex<Option<Erg<T>>>>,
}
impl<T: Send + 'static> Job<T> {
    pub fn start(f: impl FnOnce(&Fortschritt) -> Erg<T> + Send + 'static) -> Self {
        let p = Fortschritt::neu();
        let erg = Arc::new(Mutex::new(None));
        let (p2, e2) = (p.clone(), erg.clone());
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&p2)))
                .unwrap_or_else(|_| Err("Interner Fehler, Details im Protokoll.".into()));
            if let Err(e) = &r {
                log(&format!("Aufgabe fehlgeschlagen: {e}"));
            }
            *sperre(&e2) = Some(r);
        });
        Self { p, erg }
    }
    pub fn fertig(&self) -> Option<Erg<T>> {
        sperre(&self.erg).take()
    }
}
/// Ein Ergebnis, das im Hintergrund geladen wird und danach stehen bleibt.
pub struct Laden<T> {
    pub job: Option<Job<T>>,
    pub da: Option<T>,
    pub fehler: Option<String>,
    /// in diesem Lauf schon geladen (sonst höchstens der Stand vom letzten Mal)
    pub frisch: bool,
    ablage: Option<(PathBuf, fn(&T) -> Option<Vec<u8>>)>,
}
impl<T> Default for Laden<T> {
    fn default() -> Self {
        Self { job: None, da: None, fehler: None, frisch: cfg!(feature = "demo"), ablage: None }
    }
}
impl<T: Send + 'static> Laden<T> {
    pub fn start(&mut self, f: impl FnOnce(&Fortschritt) -> Erg<T> + Send + 'static) {
        if self.job.is_none() {
            self.fehler = None;
            self.job = Some(Job::start(f));
        }
    }
    /// true, wenn gerade ein neues Ergebnis eingetroffen ist
    pub fn pruef(&mut self) -> bool {
        let Some(r) = self.job.as_ref().and_then(|j| j.fertig()) else { return false };
        self.job = None;
        match r {
            Ok(v) => {
                if let Some((p, f)) = &self.ablage { if let Some(b) = f(&v) { let _ = std::fs::write(p, b); } }
                self.da = Some(v);
                self.frisch = true;
            }
            Err(e) => self.fehler = Some(e),
        }
        true
    }
    pub fn laeuft(&self) -> bool {
        self.job.is_some()
    }
    pub fn nie(&self) -> bool {
        self.job.is_none() && !self.frisch && self.fehler.is_none()
    }
}

impl<T: Send + 'static + serde::Serialize + serde::de::DeserializeOwned> Laden<T> {
    /// Zeigt sofort den Stand vom letzten Mal; der frische kommt im Hintergrund nach.
    pub fn merken(&mut self, name: &str) {
        let d = daten().join("Zwischenstand");
        let _ = std::fs::create_dir_all(&d);
        let p = d.join(format!("{name}.json"));
        self.da = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok());
        self.ablage = Some((p, |v| serde_json::to_vec(v).ok()));
    }
}

// ------------------------------------------------------------------ Ordner
pub fn env(n: &str) -> PathBuf {
    std::env::var_os(n).map(PathBuf::from).unwrap_or_default()
}
pub fn windir() -> PathBuf {
    let w = env("SystemRoot");
    if w.as_os_str().is_empty() { r"C:\Windows".into() } else { w }
}
pub fn sys32(n: &str) -> PathBuf {
    windir().join("System32").join(n)
}
pub fn daten() -> PathBuf {
    let p = env("LOCALAPPDATA").join("Rigly");
    let _ = std::fs::create_dir_all(&p);
    p
}
pub fn sicherungen() -> PathBuf {
    let p = daten().join("Registry-Sicherungen");
    let _ = std::fs::create_dir_all(&p);
    p
}
pub fn log(t: &str) {
    static M: OnceLock<Mutex<()>> = OnceLock::new();
    let _g = sperre(M.get_or_init(Default::default));
    let p = daten().join("rigly.log");
    if std::fs::metadata(&p).map(|m| m.len() > 2_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&p, daten().join("rigly.alt.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} {}", jetzt(), t);
    }
}
pub fn jetzt() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

// ------------------------------------------------------------------ Anzeige
/// Wie im Explorer: Schritte von 1024
pub fn gr(b: u64) -> String {
    let (mut x, mut i) = (b as f64, 0);
    while x >= 1000.0 && i < 4 { x /= 1024.0; i += 1; }
    if i == 0 { return format!("{b} B"); }
    let s = if x >= 99.95 { format!("{x:.0}") } else { format!("{x:.1}") };
    format!("{} {}", s.replace('.', ","), ["B", "KB", "MB", "GB", "TB"][i])
}
/// Herstellerangaben von Laufwerken (1 TB = 1000 GB)
pub fn gr_dez(b: u64) -> String {
    let x = b as f64;
    let (w, e) = if x >= 1e12 { (x / 1e12, "TB") } else if x >= 1e9 { (x / 1e9, "GB") } else if x >= 1e6 { (x / 1e6, "MB") } else if x >= 1e3 { (x / 1e3, "KB") } else { return format!("{b} B") };
    let s = if w >= 100.0 { format!("{w:.0}") } else { format!("{w:.1}") };
    format!("{} {e}", s.replace('.', ","))
}
/// Arbeitsspeicher wird üblicherweise in 1024er-Schritten angegeben.
pub fn gib(b: u64) -> String {
    let x = b as f64 / 1048576.0;
    if x >= 1024.0 { format!("{:.1} GB", x / 1024.0).replace('.', ",") } else { format!("{x:.0} MB") }
}
pub fn zahl(x: f64, n: usize) -> String {
    format!("{x:.n$}").replace('.', ",")
}

// ------------------------------------------------------------------ Programme starten
pub fn still(p: impl AsRef<OsStr>) -> Command {
    let mut c = Command::new(p);
    c.creation_flags(OHNE_FENSTER).stdin(Stdio::null());
    c
}
fn oem(b: &[u8]) -> String {
    use windows::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    if b.is_empty() {
        return String::new();
    }
    let mut w = vec![0u16; b.len() * 2];
    let n = unsafe { MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w)) };
    String::from_utf16_lossy(&w[..n.max(0) as usize])
}
/// Windows-Programme geben UTF-8, UTF-16 (sfc) oder die alte DOS-Zeichentabelle aus.
pub fn entziffern(b: &[u8]) -> String {
    let nullen = b.iter().filter(|x| **x == 0).count();
    if nullen * 3 > b.len() {
        let b = if b.first() == Some(&0) { &b[1..] } else { b };
        let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&w).trim_start_matches('\u{feff}').to_string();
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
        Err(_) => oem(b),
    }
}
/// Text sicher in einfache PowerShell-Anführungszeichen setzen (auch typografische zählen dort als Anführung).
pub fn ps_text(s: &str) -> String {
    let mut o = String::from("'");
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            o.push(c);
        }
        o.push(c);
    }
    o.push('\'');
    o
}
fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    o
}
pub fn ps_befehl(skript: &str) -> (PathBuf, Vec<String>) {
    #[cfg(test)]
    {
        // für die Syntaxprüfung mit echter PowerShell
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let _ = std::fs::create_dir(r"Z:\tmp\ps");
        let _ = std::fs::write(format!(r"Z:\tmp\ps\{:02}.ps1", N.fetch_add(1, Relaxed)), format!("\u{feff}{skript}"));
    }
    let s = format!("$ProgressPreference='SilentlyContinue';[Console]::OutputEncoding=New-Object Text.UTF8Encoding $false;{skript}");
    let b: Vec<u8> = s.encode_utf16().flat_map(|x| x.to_le_bytes()).collect();
    (sys32(r"WindowsPowerShell\v1.0\powershell.exe"),
     ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand"].iter().map(|x| x.to_string()).chain(Some(base64(&b))).collect())
}
pub fn powershell(skript: &str) -> Erg<String> {
    let (p, a) = ps_befehl(skript);
    let o = still(p).args(a).output().map_err(|e| format!("PowerShell startet nicht: {e}"))?;
    let aus = entziffern(&o.stdout);
    if !o.status.success() && aus.trim().is_empty() {
        let f = entziffern(&o.stderr);
        return Err(if f.contains("CLIXML") { "PowerShell meldet einen Fehler.".into() } else { f.trim().chars().take(300).collect() });
    }
    Ok(aus)
}
/// Wie `powershell`, lässt sich aber jederzeit abbrechen. None = abgebrochen.
pub fn powershell_bis(skript: &str, halt: impl Fn() -> bool) -> Erg<Option<String>> {
    let (p, a) = ps_befehl(&format!("$ErrorActionPreference='Stop';try{{{skript}}}catch{{Write-Output ('Fehler: '+$_.Exception.Message);exit 1}}"));
    let mut k = still(p).args(a).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("PowerShell startet nicht: {e}"))?;
    let mut aus = k.stdout.take().unwrap();
    let t = std::thread::spawn(move || { let mut b = vec![]; let _ = aus.read_to_end(&mut b); b });
    let st = loop {
        if let Some(s) = k.try_wait().map_err(txt)? { break s; }
        if halt() { let _ = k.kill(); let _ = k.wait(); return Ok(None); }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let a = entziffern(&t.join().unwrap_or_default()).trim().to_string();
    if st.success() { Ok(Some(a)) } else { Err(a) }
}
/// Skript, das genau ein JSON ausgibt; einzelne Objekte werden zur Liste.
pub fn ps_json<T: serde::de::DeserializeOwned>(skript: &str) -> Erg<Vec<T>> {
    let s = powershell(skript)?;
    let s = s.trim();
    if s.is_empty() {
        return Ok(vec![]);
    }
    // Leere Ergebnisse schreibt PowerShell als {} statt null
    fn leer(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) if m.is_empty() => *v = serde_json::Value::Null,
            serde_json::Value::Object(m) => m.values_mut().for_each(leer),
            serde_json::Value::Array(a) => a.iter_mut().for_each(leer),
            _ => {}
        }
    }
    let mut v: serde_json::Value = serde_json::from_str(s).map_err(|e| format!("Antwort von Windows nicht lesbar: {e}"))?;
    leer(&mut v);
    if !v.is_array() { v = serde_json::Value::Array(vec![v]); }
    serde_json::from_value(v)
        .map_err(|e| format!("Antwort von Windows nicht lesbar: {e}"))
}
pub fn oeffnen(p: impl AsRef<OsStr>) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let (w, o) = (weit(p), weit("open"));
    unsafe { ShellExecuteW(None, PCWSTR(o.as_ptr()), PCWSTR(w.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
}
pub fn zeigen(p: &Path) {
    let _ = Command::new(windir().join("explorer.exe")).raw_arg(format!("/select,\"{}\"", p.display())).spawn();
}

// ------------------------------------------------------------------ Konsole: lange Befehle mit laufender Ausgabe
#[derive(Clone)]
pub struct Schritt {
    pub titel: String,
    pub prog: PathBuf,
    pub args: Vec<String>,
    /// Rückgabewerte neben 0, die auch Erfolg bedeuten
    pub gut: Vec<i32>,
}
pub fn schritt(titel: &str, prog: impl Into<PathBuf>, args: &[&str]) -> Schritt {
    Schritt { titel: titel.into(), prog: prog.into(), args: args.iter().map(|x| x.to_string()).collect(), gut: vec![] }
}
pub fn ps_schritt(titel: &str, skript: &str) -> Schritt {
    let (prog, args) = ps_befehl(&format!("$ErrorActionPreference='Stop';try{{{skript}}}catch{{Write-Output ('Fehler: '+$_.Exception.Message);exit 1}}"));
    Schritt { titel: titel.into(), prog, args, gut: vec![] }
}
#[derive(Default)]
pub struct KonsolenStand {
    pub titel: String,
    pub zeilen: Vec<String>,
    pub laeuft: bool,
    pub fehler: usize,
}
#[derive(Clone, Default)]
pub struct Konsole {
    pub s: Arc<Mutex<KonsolenStand>>,
    stopp: Arc<AtomicBool>,
    kind: Arc<Mutex<Option<Child>>>,
}
impl Konsole {
    pub fn laeuft(&self) -> bool {
        sperre(&self.s).laeuft
    }
    pub fn abbrechen(&self) {
        self.stopp.store(true, Relaxed);
        if let Some(k) = sperre(&self.kind).as_mut() {
            let _ = k.kill();
        }
    }
    pub fn start(&self, titel: &str, schritte: Vec<Schritt>) -> bool {
        {
            let mut s = sperre(&self.s);
            if s.laeuft {
                return false;
            }
            *s = KonsolenStand { titel: titel.into(), laeuft: true, ..Default::default() };
        }
        self.stopp.store(false, Relaxed);
        let me = self.clone();
        std::thread::spawn(move || {
            for x in schritte {
                if me.stopp.load(Relaxed) {
                    break;
                }
                me.zeile(format!("Schritt: {}", x.titel));
                log(&format!("Start: {}", x.titel));
                let r = me.einer(&x);
                let mut s = sperre(&me.s);
                match r {
                    Ok(c) if c == 0 || x.gut.contains(&c) => s.zeilen.push("Fertig.".into()),
                    Ok(c) => {
                        s.fehler += 1;
                        s.zeilen.push(format!("Fehler: Beendet mit Code {c} (0x{:08X})", c as u32));
                    }
                    Err(e) => {
                        s.fehler += 1;
                        s.zeilen.push(format!("Fehler: {e}"));
                    }
                }
                log(s.zeilen.last().map(|x| x.as_str()).unwrap_or(""));
            }
            let mut s = sperre(&me.s);
            if me.stopp.load(Relaxed) {
                s.zeilen.push("Abgebrochen.".into());
            }
            s.laeuft = false;
        });
        true
    }
    fn zeile(&self, z: String) {
        let mut s = sperre(&self.s);
        s.zeilen.push(z);
        if s.zeilen.len() > 3000 {
            s.zeilen.drain(..1000);
        }
    }
    fn einer(&self, x: &Schritt) -> Erg<i32> {
        let mut k = still(&x.prog).args(&x.args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
            .map_err(|e| format!("{} startet nicht: {e}", x.prog.display()))?;
        let mut aus = k.stdout.take().unwrap();
        let mut err = k.stderr.take().unwrap();
        *sperre(&self.kind) = Some(k);
        let e2 = std::thread::spawn(move || {
            let mut b = vec![];
            let _ = err.read_to_end(&mut b);
            b
        });
        let mut rest: Vec<u8> = vec![];
        let mut buf = [0u8; 4096];
        while let Ok(n) = aus.read(&mut buf) {
            if n == 0 {
                break;
            }
            rest.extend_from_slice(&buf[..n]);
            // bis zum letzten Zeilenende übernehmen; bei UTF-16 folgt auf \n noch ein Nullbyte
            if let Some(i) = rest.iter().rposition(|c| *c == b'\n' || *c == b'\r') {
                let utf16 = rest.iter().take(200).filter(|c| **c == 0).count() * 3 > rest.len().min(200);
                let ende = if utf16 { (i + 2) & !1 } else { i + 1 };
                if ende <= rest.len() {
                    let teil: Vec<u8> = rest.drain(..ende).collect();
                    self.text(&entziffern(&teil));
                }
            }
        }
        self.text(&entziffern(&rest));
        let e = entziffern(&e2.join().unwrap_or_default());
        if !e.contains("CLIXML") {
            self.text(&e);
        }
        let mut g = sperre(&self.kind);
        let st = g.as_mut().unwrap().wait().map_err(txt)?;
        *g = None;
        Ok(st.code().unwrap_or(-1))
    }
    fn text(&self, t: &str) {
        for z in t.split(['\n', '\r']) {
            let z = z.trim_end().trim_matches('\0');
            // reine Balken- und Drehzeichen weglassen
            if z.trim().is_empty() || z.trim().chars().all(|c| "-\\|/█▒░ ".contains(c)) {
                continue;
            }
            let mut s = sperre(&self.s);
            let prozent = |x: &str| x.contains('%');
            if prozent(z) && s.zeilen.last().is_some_and(|l| prozent(l)) {
                *s.zeilen.last_mut().unwrap() = z.into();
            } else {
                drop(s);
                self.zeile(z.into());
            }
        }
    }
}

// ------------------------------------------------------------------ Schutz und Löschen
/// Vergleichsform eines Pfades: absolut, ohne „..“, kleingeschrieben. None, wenn der Pfad nicht vertrauenswürdig ist.
pub fn norm(p: &Path) -> Option<String> {
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return None;
    }
    let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).trim_end_matches('\\').to_string();
    // Kurznamen (PROGRA~1), Netzwerkpfade und alternative Datenströme nicht anfassen
    if s.starts_with('\\') || s.contains('~') && s.split('\\').any(|t| t.len() <= 12 && t.contains('~') && t.split('~').nth(1).is_some_and(|z| z.starts_with(|c: char| c.is_ascii_digit()))) || s[2.min(s.len())..].contains(':') {
        return None;
    }
    // Windows ignoriert Punkte und Leerzeichen am Ende eines Namens
    if s.split('\\').any(|t| t.ends_with('.') || t.ends_with(' ')) {
        return None;
    }
    Some(s)
}
pub struct Schutz {
    /// weder der Ordner selbst noch etwas darin
    alles: Vec<String>,
    /// nur der Ordner selbst (und was darüber liegt)
    selbst: Vec<String>,
}
impl Schutz {
    pub fn system() -> Self {
        let n = |p: PathBuf| if p.as_os_str().is_empty() { None } else { norm(&p) };
        let up = env("USERPROFILE");
        let mut alles: Vec<_> = [windir(), env("ProgramFiles").join("WindowsApps"), env("ProgramFiles").join("Windows Defender"),
            env("ProgramData").join(r"Microsoft\Windows Defender"), daten()].into_iter().filter_map(n).collect();
        for d in 'c'..='z' {
            for x in ["system volume information", "recovery", "$recycle.bin", "boot", "efi"] {
                alles.push(format!(r"{d}:\{x}"));
            }
        }
        let mut selbst: Vec<_> = [env("ProgramFiles"), env("ProgramFiles(x86)"), env("ProgramW6432"), env("CommonProgramFiles"), env("CommonProgramFiles(x86)"),
            env("ProgramData"), env("LOCALAPPDATA"), env("APPDATA"), env("TEMP"), env("PUBLIC"), env("OneDrive"), up.clone()].into_iter().filter_map(n).collect();
        for x in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "OneDrive", "AppData", r"AppData\LocalLow", r"AppData\Local\Programs", r"AppData\Local\Packages",
            r"AppData\Local\Microsoft", r"AppData\Roaming\Microsoft", r"AppData\Roaming\Microsoft\Windows\Start Menu", r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs"] {
            selbst.extend(n(up.join(x)));
        }
        for x in ["Microsoft", "Package Cache", r"Microsoft\Windows\Start Menu", r"Microsoft\Windows\Start Menu\Programs"] {
            selbst.extend(n(env("ProgramData").join(x)));
        }
        for v in ["ProgramFiles", "ProgramFiles(x86)"] {
            selbst.extend(n(env(v).join("Microsoft")));
        }
        Self { alles, selbst }
    }
    #[cfg(test)]
    pub fn test(alles: &[&str], selbst: &[&str]) -> Self {
        Self { alles: alles.iter().map(|x| x.to_lowercase()).collect(), selbst: selbst.iter().map(|x| x.to_lowercase()).collect() }
    }
    /// Darf dieser Pfad gelöscht werden?
    pub fn erlaubt(&self, p: &Path) -> bool {
        let Some(s) = norm(p) else { return false };
        // mindestens Laufwerk + ein Ordner/eine Datei
        if s.len() < 4 || s.as_bytes()[1] != b':' || !s.contains('\\') {
            return false;
        }
        let unter = |x: &str, o: &str| x == o || x.strip_prefix(o).is_some_and(|r| r.starts_with('\\'));
        // im geschützten Ordner, oder der Pfad enthält einen geschützten Ordner
        !self.alles.iter().any(|a| unter(&s, a) || unter(a, &s)) && !self.selbst.iter().any(|a| unter(a, &s))
    }
}
/// In den Papierkorb. Passt etwas nicht hinein, fragt Windows selbst nach.
pub fn papierkorb(pfade: &[PathBuf]) -> Erg<()> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::*;
    let schutz = Schutz::system();
    if let Some(p) = pfade.iter().find(|p| !schutz.erlaubt(p)) {
        return Err(format!("Geschützter Ort, wird nicht gelöscht: {}", p.display()));
    }
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
    let mut fehler = vec![];
    for p in pfade {
        if p.symlink_metadata().is_err() {
            continue;
        }
        let mut w = weit(p.as_os_str());
        w.push(0);
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(w.as_ptr()),
            fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0 | FOF_SILENT.0 | FOF_WANTNUKEWARNING.0) as u16,
            ..Default::default()
        };
        let r = unsafe { SHFileOperationW(&mut op) };
        if r != 0 || op.fAnyOperationsAborted.as_bool() || p.symlink_metadata().is_ok() {
            fehler.push(p.display().to_string());
        } else {
            log(&format!("Papierkorb: {}", p.display()));
        }
    }
    if fehler.is_empty() { Ok(()) } else {
        Err(format!("{} von {} nicht gelöscht (noch in Verwendung?), z. B. {}", fehler.len(), pfade.len(), fehler[0]))
    }
}

pub fn alter_tage(m: &std::fs::Metadata) -> f64 {
    m.modified().ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs_f64() / 86400.0).unwrap_or(0.0)
}
pub fn verknuepfung(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0
}
/// Datei liegt nur in der Cloud (OneDrive) – Lesen würde sie herunterladen.
pub fn nur_cloud(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & (0x400000 | 0x40000 | 0x1000) != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s() -> Schutz {
        Schutz::test(&[r"C:\Windows", r"C:\$recycle.bin"], &[r"C:\Program Files", r"C:\Program Files\Microsoft", r"C:\Users\jakob", r"C:\Users\jakob\Documents", r"C:\Users\jakob\AppData\Local"])
    }
    #[test]
    fn schutz_sperrt() {
        for p in [r"C:\", r"C:", r"C:\Windows", r"c:\windows\System32\x.dll", r"C:\WINDOWS\Temp", r"C:\Program Files", r"C:\program files\", r"C:\Users", r"C:\Users\Jakob",
            r"C:\Users\jakob\Documents", r"C:\Users\jakob\AppData", r"C:\Program Files\Foo\..", r"relativ\x", r"\\server\x\y", r"C:\PROGRA~1", r"C:\Program Files\Microsoft",
            r"C:\Windows.", r"C:\Windows \x", r"C:/Windows/x", r"\\?\C:\Windows\x", r"C:\a:b", ""] {
            assert!(!s().erlaubt(Path::new(p)), "{p} müsste gesperrt sein");
        }
    }
    #[test]
    fn schutz_erlaubt() {
        for p in [r"C:\Program Files\Foo", r"C:\Users\jakob\Documents\a.txt", r"C:\Windows.old", r"C:\WindowsX\a", r"D:\Fotos\x.arw", r"C:\Users\jakob\AppData\Local\Foo", r"C:\Program Files\Microsoft Foo"] {
            assert!(s().erlaubt(Path::new(p)), "{p} müsste erlaubt sein");
        }
    }
    #[test]
    fn texte() {
        assert_eq!(ps_text("a'b’c"), "'a''b’’c'");
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(gr(1_500_000), "1,4 MB");
        assert_eq!((gr(199_715_979_264), gr(1_021_128_474_624), gr(5), gr(1023), gr(1 << 40)), ("186 GB".into(), "951 GB".into(), "5 B".into(), "1,0 KB".into(), "1,0 TB".into()));
        assert_eq!(gr_dez(1_024_000_000_000), "1,0 TB");
        let u: Vec<u8> = "Prüfung 5 %".encode_utf16().flat_map(|x| x.to_le_bytes()).collect();
        assert_eq!(entziffern(&u), "Prüfung 5 %");
    }
    #[test]
    fn papierkorb_verweigert_system() {
        assert!(papierkorb(&[windir().join("notepad.exe")]).is_err());
        assert!(windir().join("notepad.exe").exists());
    }
}
