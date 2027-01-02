//! Rigly aktualisiert sich über die GitHub-Releases: beim Start nachsehen, im Hintergrund laden, prüfen, auf Klick installieren.
use crate::util::*;
use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const SEITE: &str = "https://github.com/JakobTraxler/Rigly/releases";
const API: &str = "https://api.github.com/repos/JakobTraxler/Rigly/releases/latest";
const LADEN: &str = "https://github.com/JakobTraxler/Rigly/releases/download/";
const SETUP: &str = "Rigly-Setup.exe";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Neu { pub version: String, pub text: String, pub url: String, pub sha: String, pub groesse: u64 }
#[derive(Clone, Debug)]
pub enum Ergebnis { Aktuell, Bereit(Neu, PathBuf) }

fn zahlen(v: &str) -> Option<[u32; 3]> {
    let t: Vec<u32> = v.trim().trim_start_matches(['v', 'V']).split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    (t.len() == 3).then(|| [t[0], t[1], t[2]])
}
pub fn neuer(fern: &str, hier: &str) -> bool {
    matches!((zahlen(fern), zahlen(hier)), (Some(a), Some(b)) if a > b)
}
/// Antwort von GitHub lesen. Nur ein Installer aus dem eigenen Repository mit Prüfsumme wird angenommen.
pub fn lesen(json: &str) -> Erg<Neu> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "GitHub hat keine lesbare Antwort geschickt.".to_string())?;
    let s = |x: &serde_json::Value| x.as_str().unwrap_or("").to_string();
    let tag = s(&v["tag_name"]);
    if zahlen(&tag).is_none() { return Err("Auf GitHub gibt es noch keine Version.".into()); }
    let a = v["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"] == SETUP)).ok_or("Bei der neuen Version fehlt der Installer.")?;
    let (url, sha) = (s(&a["browser_download_url"]), s(&a["digest"]).trim_start_matches("sha256:").to_lowercase());
    if url != format!("{LADEN}{tag}/{SETUP}") { return Err("Die Download-Adresse der neuen Version passt nicht.".into()); }
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("Der neuen Version fehlt die Prüfsumme.".into()); }
    Ok(Neu { version: tag.trim_start_matches(['v', 'V']).into(), text: s(&v["body"]), url, sha, groesse: a["size"].as_u64().unwrap_or(0) })
}
fn curl(args: &[&str]) -> Erg<std::process::Output> {
    // curl gehört seit Windows 10 zum System
    still(sys32("curl.exe")).args(["-sSfL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "10", "-A", "Rigly"]).args(args).output().map_err(|e| format!("curl startet nicht: {e}"))
}
/// Neben der EXE in „Programme“: dort kommen nur Administratoren hin, niemand kann die Datei zwischen Prüfen und Starten austauschen.
fn ablage() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("Update")
}
pub fn aufraeumen() {
    let _ = std::fs::remove_dir_all(ablage());
}
fn sha256(p: &Path) -> Erg<String> {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    std::io::copy(&mut std::fs::File::open(p).map_err(txt)?, &mut h).map_err(txt)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
pub fn holen(f: &Fortschritt) -> Erg<Ergebnis> {
    holen_ab(VERSION, f)
}
fn holen_ab(hier: &str, f: &Fortschritt) -> Erg<Ergebnis> {
    f.sag("Nach Updates suchen …");
    let o = curl(&["--max-time", "20", "-H", "Accept: application/vnd.github+json", API])?;
    if !o.status.success() {
        let e = entziffern(&o.stderr);
        return Err(if e.contains("404") { "Auf GitHub gibt es noch keine Version.".into() } else { "GitHub ist gerade nicht erreichbar.".into() });
    }
    let n = lesen(&entziffern(&o.stdout))?;
    if !neuer(&n.version, hier) { return Ok(Ergebnis::Aktuell); }
    f.sag(format!("Rigly {} wird geladen …", n.version));
    let d = ablage();
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).map_err(|e| format!("Der Update-Ordner lässt sich nicht anlegen: {e}"))?;
    let z = d.join(SETUP);
    let o = curl(&["--max-time", "900", "-o", &z.to_string_lossy(), &n.url])?;
    if !o.status.success() { aufraeumen(); return Err("Das Update konnte nicht geladen werden.".into()); }
    if sha256(&z)? != n.sha { aufraeumen(); return Err("Die Prüfsumme des Updates stimmt nicht. Es wurde verworfen.".into()); }
    log(&format!("Update {} geladen und geprüft", n.version));
    Ok(Ergebnis::Bereit(n, z))
}
/// Startet den Installer. Er wartet, bis Rigly zu ist, und öffnet danach die neue Version.
pub fn installieren(n: &Neu, p: &Path) -> Erg<()> {
    if sha256(p)? != n.sha { return Err("Das geladene Update hat sich verändert und wird nicht gestartet.".into()); }
    log(&format!("Update auf {} startet", n.version));
    std::process::Command::new(p).args(["/S", "/UPDATE"]).current_dir(windir()).spawn().map(|_| ()).map_err(|e| format!("Der Installer startet nicht: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versionen() {
        assert!(neuer("v0.2.0", "0.1.9") && neuer("0.1.10", "0.1.9") && neuer("1.0.0", "0.99.99"));
        assert!(!neuer("0.1.1", "0.1.1") && !neuer("0.1.0", "0.1.1") && !neuer("kaputt", "0.1.0") && !neuer("0.2", "0.1.0"));
    }
    #[test]
    fn antwort() {
        let j = |url: &str, sha: &str| format!(r#"{{"tag_name":"v0.2.0","body":"Neu","assets":[{{"name":"x"}},{{"name":"Rigly-Setup.exe","size":5,"browser_download_url":"{url}","digest":"{sha}"}}]}}"#);
        let gut = "https://github.com/JakobTraxler/Rigly/releases/download/v0.2.0/Rigly-Setup.exe";
        let s = format!("sha256:{}", "ab".repeat(32));
        let n = lesen(&j(gut, &s)).unwrap();
        assert_eq!((n.version.as_str(), n.sha.len(), n.groesse), ("0.2.0", 64, 5));
        assert!(lesen(&j("https://boese.example/Rigly-Setup.exe", &s)).is_err());
        assert!(lesen(&j(gut, "")).is_err() && lesen(&j(gut, "sha256:xyz")).is_err());
        assert!(lesen(r#"{"message":"Not Found"}"#).is_err() && lesen("<html>").is_err());
    }
    /// Holt die zuletzt veröffentlichte Version wirklich von GitHub (läuft beim Bau auf GitHub).
    #[test]
    #[ignore]
    fn echtes_windows_update() {
        let f = Fortschritt::neu();
        // GitHub bremst die gemeinsam genutzten Testrechner manchmal kurz aus
        let mut r = holen_ab("0.0.1", &f);
        for _ in 0..8 { if r.is_ok() { break; } std::thread::sleep(std::time::Duration::from_secs(20)); r = holen_ab("0.0.1", &f); }
        match r.unwrap() {
            Ergebnis::Bereit(n, p) => { println!("OK     Update: {} · {} Bytes", n.version, std::fs::metadata(&p).unwrap().len()); assert_eq!(std::fs::metadata(&p).unwrap().len(), n.groesse); assert_eq!(sha256(&p).unwrap(), n.sha); }
            Ergebnis::Aktuell => panic!("nichts gefunden"),
        }
        assert!(matches!(holen_ab("99.0.0", &f).unwrap(), Ergebnis::Aktuell));
        aufraeumen();
    }
    #[test]
    fn pruefsumme() {
        let p = daten().join("t.bin");
        std::fs::write(&p, "abc").unwrap();
        assert_eq!(sha256(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let _ = std::fs::remove_file(p);
    }
}
