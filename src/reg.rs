//! Registry mit Sicherung: gelöscht wird erst, wenn der Export wirklich auf der Platte liegt.
use crate::util::*;
use std::path::{Path, PathBuf};
use windows_registry::{Key, CURRENT_USER, LOCAL_MACHINE};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize, Hash)]
pub enum Wurzel {
    Hkcu,
    Hklm,
}
impl Wurzel {
    pub fn key(self) -> &'static Key {
        match self { Wurzel::Hkcu => CURRENT_USER, Wurzel::Hklm => LOCAL_MACHINE }
    }
    pub fn name(self) -> &'static str {
        match self { Wurzel::Hkcu => "HKCU", Wurzel::Hklm => "HKLM" }
    }
}
pub fn auf(w: Wurzel, p: &str) -> Option<Key> {
    w.key().open(p).ok()
}
pub fn text(k: &Key, n: &str) -> String {
    k.get_string(n).unwrap_or_default().trim_end_matches('\0').trim().to_string()
}
pub fn unter(w: Wurzel, p: &str) -> Vec<String> {
    auf(w, p).and_then(|k| k.keys().ok().map(|i| i.collect())).unwrap_or_default()
}
pub fn werte(w: Wurzel, p: &str) -> Vec<String> {
    auf(w, p).and_then(|k| k.values().ok().map(|i| i.map(|x| x.0).collect())).unwrap_or_default()
}

#[derive(Clone, Debug)]
pub struct Ziel {
    pub w: Wurzel,
    pub pfad: String,
    /// None = ganzer Schlüssel
    pub wert: Option<String>,
}
impl Ziel {
    pub fn anzeige(&self) -> String {
        match &self.wert {
            Some(v) => format!(r"{}\{} : {}", self.w.name(), self.pfad, v),
            None => format!(r"{}\{}", self.w.name(), self.pfad),
        }
    }
}
/// Ganze Schlüssel nur ab einer gewissen Tiefe und nie die großen Sammelschlüssel.
pub fn erlaubt(z: &Ziel) -> bool {
    let p = z.pfad.trim_matches('\\').to_lowercase();
    if p != z.pfad.to_lowercase() || p.contains(r"\\") {
        return false;
    }
    if z.wert.is_some() {
        return p.starts_with(r"software\");
    }
    let t: Vec<_> = p.split('\\').collect();
    if t.first() == Some(&"system") {
        return t.len() == 4 && t[1] == "currentcontrolset" && t[2] == "services" && !t[3].is_empty();
    }
    if t.first() != Some(&"software") || t.len() < 2 {
        return false;
    }
    let rest = if t.get(1) == Some(&"wow6432node") { &t[2..] } else { &t[1..] };
    const NIE: &[&str] = &["microsoft", "classes", "policies", "clients", "registeredapplications", "windows", "wow6432node", "odbc", "khronos", "intel", "nvidia corporation", "amd", "openssh", ""];
    match rest.len() {
        0 => false,
        1 => !NIE.contains(&rest[0]),
        _ if rest[0] == "microsoft" => {
            // unter Microsoft nur einzelne Einträge dieser Listen
            let r = rest.join("\\");
            [r"microsoft\windows\currentversion\uninstall\", r"microsoft\windows\currentversion\app paths\"]
                .iter().any(|a| r.strip_prefix(a).is_some_and(|x| !x.is_empty() && !x.contains('\\')))
        }
        _ if rest[0] == "classes" => {
            let r = rest.join("\\");
            // eigene Dateityp- und Link-Namen eines Programms, nie Dateiendungen oder Sammelschlüssel
            const SAMMEL: &[&str] = &["clsid", "interface", "typelib", "appid", "applications", "directory", "folder", "drive", "file", "protocols", "network", "allfilesystemobjects", "unknown", "desktopbackground", "localsettings", "local settings", "http", "https", "mailto", "activatableclasses", "extensions", "component categories", "installer", "mime", "packagedcom", "wow6432node", "exefile", "lnkfile", "batfile", "cmdfile", "comfile", "regfile", "txtfile", "htmlfile", "shell"];
            r.strip_prefix(r"classes\clsid\").is_some_and(|x| x.starts_with('{') && !x.contains('\\'))
                || r.strip_prefix(r"classes\applications\").is_some_and(|x| x.ends_with(".exe") && !x.contains('\\'))
                || rest.len() == 2 && rest[1].chars().count() >= 4 && rest[1].starts_with(|c: char| c.is_alphanumeric()) && !SAMMEL.contains(&rest[1]) && !rest[1].starts_with("microsoft") && !rest[1].starts_with("windows")
        }
        _ => rest[0] != "policies" && rest[0] != "clients",
    }
}
/// .reg-Datei ist eine Klartextdatei; ihr Vorhandensein und Kopf werden geprüft.
fn exportieren(w: Wurzel, pfad: &str, ziel: &Path) -> Erg<()> {
    let o = still(sys32("reg.exe")).arg("export").arg(format!(r"{}\{}", w.name(), pfad)).arg(ziel).arg("/y").arg("/reg:64").output().map_err(txt)?;
    let ok = std::fs::metadata(ziel).map(|m| m.len() > 40).unwrap_or(false);
    if o.status.success() && ok { Ok(()) } else { Err(format!("Sicherung von {}\\{} fehlgeschlagen, nichts gelöscht.", w.name(), pfad)) }
}
/// Sichert alle Ziele in einen neuen Ordner und löscht sie danach. Rückgabe: Ordner, Zahl gelöscht, Fehler
pub fn sichern_und_loeschen(ziele: &[Ziel], anlass: &str) -> Erg<(PathBuf, usize, Vec<String>)> {
    if let Some(z) = ziele.iter().find(|z| !erlaubt(z)) {
        return Err(format!("Geschützter Registry-Bereich: {}", z.anzeige()));
    }
    let sauber: String = anlass.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).take(40).collect();
    let mut dir = sicherungen().join(format!("{} {}", jetzt(), sauber.trim()));
    let mut n = 1;
    while dir.exists() {
        n += 1;
        dir = sicherungen().join(format!("{} {} {n}", jetzt(), sauber.trim()));
    }
    std::fs::create_dir_all(&dir).map_err(txt)?;
    let mut schon: Vec<(Wurzel, String)> = vec![];
    for z in ziele {
        if schon.iter().any(|(w, p)| *w == z.w && p.eq_ignore_ascii_case(&z.pfad)) {
            continue;
        }
        if auf(z.w, &z.pfad).is_some() {
            exportieren(z.w, &z.pfad, &dir.join(format!("{:03}.reg", schon.len() + 1)))?;
        }
        schon.push((z.w, z.pfad.clone()));
    }
    let (mut ok, mut f) = (0, vec![]);
    for z in ziele {
        let r = match &z.wert {
            Some(v) => z.w.key().options().read().write().open(&z.pfad).and_then(|k| k.remove_value(v)),
            None => z.w.key().remove_tree(&z.pfad),
        };
        match r {
            Ok(_) => {
                ok += 1;
                log(&format!("Registry gelöscht: {}", z.anzeige()));
            }
            Err(e) => f.push(format!("{}: {}", z.anzeige(), e.message())),
        }
    }
    Ok((dir, ok, f))
}
pub fn zurueckspielen(dir: &Path) -> Erg<usize> {
    let mut n = 0;
    for e in std::fs::read_dir(dir).map_err(txt)?.flatten() {
        if e.path().extension().is_some_and(|x| x == "reg") {
            let o = still(sys32("reg.exe")).arg("import").arg(e.path()).arg("/reg:64").output().map_err(txt)?;
            if !o.status.success() {
                return Err(format!("{} konnte nicht eingespielt werden: {}", e.path().display(), entziffern(&o.stderr).trim()));
            }
            n += 1;
        }
    }
    log(&format!("Registry-Sicherung eingespielt: {}", dir.display()));
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn z(p: &str) -> Ziel {
        Ziel { w: Wurzel::Hkcu, pfad: p.into(), wert: None }
    }
    #[test]
    fn schutz() {
        for p in ["", "Software", r"Software\Microsoft", r"Software\Classes", r"Software\Wow6432Node", r"Software\WOW6432Node\Microsoft", r"Software\Microsoft\Windows\CurrentVersion\Run",
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall", r"Software\Microsoft\Windows\CurrentVersion\Uninstall\", r"System\CurrentControlSet\Services", r"System\CurrentControlSet",
            r"Software\Classes\CLSID", r"Software\Classes\.txt", r"Software\Classes\*", r"Software\Classes\Directory", r"Software\Classes\txtfile", r"Software\Classes\Applications", r"Software\Classes\Foo\shell", r"Software\Policies\X", r"\Software\Foo", r"Software\\Foo", r"SAM\x"] {
            assert!(!erlaubt(&z(p)), "{p}");
        }
        for p in [r"Software\Foo", r"Software\Foo\Bar", r"SOFTWARE\WOW6432Node\Foo", r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{1}", r"SYSTEM\CurrentControlSet\Services\foo", r"Software\Classes\CLSID\{abc}", r"Software\Classes\spotify", r"Software\Classes\Applications\foo.exe"] {
            assert!(erlaubt(&z(p)), "{p}");
        }
    }
    #[test]
    fn sichern_loeschen_zurueck() {
        let k = CURRENT_USER.create(r"Software\RiglyTest\Unter").unwrap();
        k.set_string("a", "Grüße").unwrap();
        k.set_u32("b", 7).unwrap();
        let (dir, n, f) = sichern_und_loeschen(&[z(r"Software\RiglyTest")], "Test: äö/").unwrap();
        assert_eq!((n, f.len()), (1, 0));
        assert!(auf(Wurzel::Hkcu, r"Software\RiglyTest").is_none());
        assert_eq!(zurueckspielen(&dir).unwrap(), 1);
        let k = auf(Wurzel::Hkcu, r"Software\RiglyTest\Unter").unwrap();
        assert_eq!((text(&k, "a"), k.get_u32("b").unwrap()), ("Grüße".into(), 7));
        // einzelner Wert
        let e = Ziel { w: Wurzel::Hkcu, pfad: r"Software\RiglyTest\Unter".into(), wert: Some("a".into()) };
        sichern_und_loeschen(&[e], "Wert").unwrap();
        let k = auf(Wurzel::Hkcu, r"Software\RiglyTest\Unter").unwrap();
        assert_eq!((text(&k, "a").as_str(), k.get_u32("b").unwrap()), ("", 7));
        CURRENT_USER.remove_tree(r"Software\RiglyTest").unwrap();
    }
}
