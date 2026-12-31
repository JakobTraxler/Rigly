//! Was der Laptop selbst kann: Huawei-Leistungsmodus, Ladegrenze (Huawei, Lenovo), dazu Deckel- und Bildschirmzeiten von Windows.
//! Jede Funktion wird erst nur gelesen. Schreiben gibt es nur, wenn die Antwort passt, und danach wird zurückgelesen.
use crate::reg::{self, Wurzel};
use crate::util::*;

fn bios(n: &str) -> String { reg::auf(Wurzel::Hklm, r"HARDWARE\DESCRIPTION\System\BIOS").map(|k| reg::text(&k, n)).unwrap_or_default() }
pub fn thinkpad() -> bool { bios("SystemManufacturer").to_lowercase().starts_with("lenovo") && ["SystemVersion", "SystemFamily"].iter().any(|n| bios(n).to_lowercase().starts_with("thinkpad")) }
fn ist(h: &str) -> bool { bios("SystemManufacturer").to_lowercase().starts_with(h) }

// ------------------------------------------------------------------ Huawei
/// Befehle an die Firmware-Schnittstelle. Eingabe immer 64 Byte, erstes Byte der Antwort 0 = in Ordnung.
/// Manche Modelle antworten erst beim zweiten Mal.
const HUAWEI: &str = "$ErrorActionPreference='Stop';$o=Get-CimInstance -Namespace root/WMI -ClassName OemWMIMethod|Select-Object -First 1;if(!$o){throw 'keine Huawei-Steuerung'};\
    function Ruf([int[]]$b){$e=New-Object 'byte[]' 64;for($i=0;$i -lt $b.Length;$i++){$e[$i]=[byte]$b[$i]};for($n=0;$n -lt 2;$n++){try{$r=@((Invoke-CimMethod -InputObject $o -MethodName OemWMIfun -Arguments @{u8Input=[byte[]]$e}).u8Output)}catch{return $null};if($r.Count -gt 8 -and $r[0] -eq 0){return ,$r}};return $null};\
    function Z($r,$i){if($null -eq $r){-1}else{[int]$r[$i]}};";
const HUAWEI_AUS: &str = "$m=Ruf 4,16;$t=Ruf 4,14;$g=Ruf 3,17;$s=Ruf 3,22;$lo=-1;$hi=-1;if($g){$p=@();for($i=$g.Count-1;$i -ge 1;$i--){if($g[$i] -ne 0){$p+=[int]$g[$i];if($p.Count -eq 2){break}}};if($p.Count -eq 2){$hi=$p[0];$lo=$p[1]}elseif($p.Count -eq 1){$hi=$p[0];$lo=0}};\
    [pscustomobject]@{modus=(Z $m 1);turbo=(Z $t 1);grenze=[bool]$g;von=$lo;bis=$hi;klug=(Z $s 1);klug_von=(Z $s 3);klug_bis=(Z $s 4)}|ConvertTo-Json -Compress";
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Huawei { pub modus: i32, pub turbo: i32, pub grenze: bool, pub von: i32, pub bis: i32, pub klug: i32, pub klug_von: i32, pub klug_bis: i32 }
impl Huawei {
    /// Kennt der Laptop drei Stufen, nur „Leistung an/aus“ oder gar nichts?
    pub fn stufen(&self) -> u8 { if (0..=2).contains(&self.modus) { 3 } else if (0..=1).contains(&self.turbo) { 2 } else { 0 } }
    pub fn name(&self) -> &'static str { match (self.stufen(), self.modus, self.turbo) { (3, 1, _) | (2, _, 1) => "Leistung", (3, 2, _) => "Energie sparen", (0, ..) => "unbekannt", _ => "Ausbalanciert" } }
    /// Passt die Stufe zum Windows-Modus (0 sparen, 1 ausbalanciert, 2 voll)?
    pub fn passt(&self, m: u8) -> bool { match self.stufen() { 3 => self.modus == soll(m), 2 => self.turbo == (m == 2) as i32, _ => true } }
}
/// Rigly-Modus → Huawei-Stufe (0 ausbalanciert, 1 Leistung, 2 sparen)
fn soll(m: u8) -> i32 { match m { 0 => 2, 1 => 0, _ => 1 } }
pub fn huawei() -> Option<Huawei> {
    if !ist("huawei") && !ist("honor") { return None; }
    match ps_json::<Huawei>(&format!("{HUAWEI}{HUAWEI_AUS}")) {
        Ok(v) => { let h = v.into_iter().next(); log(&format!("Huawei-Steuerung: {h:?}")); h.filter(|h| h.stufen() > 0 || h.grenze) }
        Err(e) => { log(&format!("Huawei-Steuerung: {e}")); None }
    }
}
fn huawei_schritte(h: &Huawei, m: u8) -> String {
    let mut s = String::new();
    if h.stufen() == 3 { s += &format!("$null=Ruf 4,17,{};Start-Sleep -Milliseconds 300;", soll(m)); }
    if (0..=1).contains(&h.turbo) { s += &format!("$null=Ruf 4,15,{};Start-Sleep -Milliseconds 300;", (m == 2) as u8); }
    s
}
pub fn huawei_setzen(m: u8) -> Erg<()> {
    let h = huawei().ok_or("Die Huawei-Stufen sind nicht erreichbar.")?;
    if h.stufen() == 0 { return Err("Dieses Huawei-Modell hat keinen eigenen Leistungsmodus.".into()); }
    let n = ps_json::<Huawei>(&format!("{HUAWEI}{}{HUAWEI_AUS}", huawei_schritte(&h, m)))?.into_iter().next().unwrap_or_default();
    log(&format!("Huawei-Stufe: {m} gewünscht, danach {n:?}"));
    if n.passt(m) { Ok(()) } else { Err(format!("Windows ist umgestellt, der Laptop ist aber auf der Stufe „{}“ geblieben.{}", n.name(), if m == 2 { " Huawei erlaubt „Leistung“ oft nur mit angestecktem Netzteil und genug Akku." } else { "" })) }
}

// ------------------------------------------------------------------ Ladegrenze
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grenze {
    /// feste Grenze des Herstellers, nur an oder aus
    Fest { an: bool },
    /// frei wählbar; None = lädt bis 100 %
    Frei { bis: Option<u8> },
}
/// None: dieser Laptop bietet keine Ladegrenze an, die Rigly kennt
pub fn grenze() -> Option<Grenze> {
    if let Some(an) = lenovo_schonen() { return Some(Grenze::Fest { an }); }
    let h = huawei()?;
    h.grenze.then(|| Grenze::Frei { bis: u8::try_from(h.bis).ok().filter(|b| (20..100).contains(b)) })
}
pub fn grenze_setzen(g: Grenze) -> Erg<Grenze> {
    match g {
        Grenze::Fest { an } => { lenovo_schonen_setzen(an)?; }
        Grenze::Frei { bis } => {
            let (lo, hi) = match bis { Some(b) => { let b = b.clamp(50, 95); (b - 10, b) } None => (0, 100) };
            // Zum Abschalten brauchen manche Modelle erst 0/0
            let vor = if bis.is_none() { "$null=Ruf 3,16,0,0;Start-Sleep -Milliseconds 1000;" } else { "" };
            let r = ps_json::<Huawei>(&format!("{HUAWEI}{vor}$null=Ruf 3,16,{lo},{hi};Start-Sleep -Milliseconds 500;{HUAWEI_AUS}"))?.into_iter().next().unwrap_or_default();
            log(&format!("Ladegrenze Huawei: {lo} bis {hi} gewünscht, danach {r:?}"));
            if bis.is_some() && r.bis != hi as i32 { return Err("Der Laptop hat die Ladegrenze nicht übernommen. Vielleicht steuert der Huawei PC Manager sie gerade.".into()); }
        }
    }
    grenze().ok_or("Die Ladegrenze lässt sich nicht mehr lesen.".into())
}
fn lenovo_ruf(ein: u32) -> Option<u32> {
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
    let h = crate::hw::geraet(r"\\.\EnergyDrv", GENERIC_READ.0 | GENERIC_WRITE.0)?;
    let mut a = [0u8; 4];
    crate::hw::ioctl(&h, 0x8310_20F8, &ein.to_le_bytes(), &mut a)?;
    Some(u32::from_le_bytes(a))
}
/// (Schonmodus an, Schnellladen an)
fn lenovo_lesen(x: u32) -> Option<(bool, bool)> {
    let x = x.swap_bytes();
    if x >> 17 & 1 == 1 { Some((false, x >> 26 & 1 == 1)) } else if x >> 29 & 1 == 1 { Some((true, false)) } else { None }
}
fn lenovo_schonen() -> Option<bool> { if !ist("lenovo") || thinkpad() { return None; } lenovo_ruf(0xFF).and_then(lenovo_lesen).map(|x| x.0) }
fn lenovo_schonen_setzen(an: bool) -> Erg<()> {
    let (jetzt, schnell) = lenovo_ruf(0xFF).and_then(lenovo_lesen).ok_or("Der Lenovo-Energietreiber antwortet nicht.")?;
    if jetzt != an { for c in if !an { vec![5u32] } else if schnell { vec![8, 3] } else { vec![3] } { lenovo_ruf(c); } }
    let mut ist = jetzt;
    for _ in 0..15 { std::thread::sleep(std::time::Duration::from_millis(100)); if let Some((x, _)) = lenovo_ruf(0xFF).and_then(lenovo_lesen) { ist = x; } if ist == an { break; } }
    log(&format!("Lenovo Akku schonen: {jetzt} → {an} gewünscht, {ist} aktiv"));
    if ist != an { return Err("Der Laptop hat die Einstellung nicht übernommen.".into()); }
    // Lenovo Vantage merkt sich die Wahl selbst und stellte sie sonst beim nächsten Start zurück
    if let Ok(k) = Wurzel::Hkcu.key().options().read().write().open(r"Software\Lenovo\VantageService\AddinData\IdeaNotebookAddin") { if k.get_string("BatteryChargeMode").is_ok() { let _ = k.set_string("BatteryChargeMode", if an { "Storage" } else { "Normal" }); } }
    Ok(())
}

// ------------------------------------------------------------------ Zeiten und Deckel (Windows)
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Zeiten { /// 0 nichts, 1 Energie sparen, 2 Ruhezustand, 3 herunterfahren; None = kein Deckel
    pub deckel: Option<u32>, /// Sekunden, 0 = nie
    pub schirm: u32, pub schlaf: u32 }
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Regler { pub netz: Zeiten, pub akku: Zeiten }
mod kennung {
    use windows::core::GUID;
    pub const KNOEPFE: GUID = GUID::from_u128(0x4f971e89_eebd_4455_a8de_9e59040e7347);
    pub const DECKEL: GUID = GUID::from_u128(0x5ca83367_6e45_459f_a27b_476b1d01c936);
    pub const BILD: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
    pub const BILD_AUS: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);
    pub const SCHLAF: GUID = GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20);
    pub const SCHLAF_NACH: GUID = GUID::from_u128(0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da);
}
pub fn regler() -> Erg<Regler> {
    use kennung::*;
    use windows::Win32::System::Power::*;
    unsafe {
        let mut s = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut s).0 != 0 { return Err("Windows nennt keinen Energieplan.".into()); }
        let l = |g: &windows::core::GUID, k: &windows::core::GUID, netz: bool| -> Option<u32> { let mut x = 0; let r = if netz { PowerReadACValueIndex(None, Some(s), Some(g), Some(k), &mut x).0 } else { PowerReadDCValueIndex(None, Some(s), Some(g), Some(k), &mut x) }; (r == 0).then_some(x) };
        let z = |n: bool| Zeiten { deckel: l(&KNOEPFE, &DECKEL, n), schirm: l(&BILD, &BILD_AUS, n).unwrap_or(0), schlaf: l(&SCHLAF, &SCHLAF_NACH, n).unwrap_or(0) };
        let r = Regler { netz: z(true), akku: z(false) };
        let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(s as _)));
        Ok(r)
    }
}
pub fn regler_setzen(r: Regler) -> Erg<Regler> {
    use kennung::*;
    use windows::Win32::System::Power::*;
    unsafe {
        let mut s = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut s).0 != 0 { return Err("Windows nennt keinen Energieplan.".into()); }
        let mut schlecht = 0;
        for (n, z) in [(true, r.netz), (false, r.akku)] {
            for (g, k, w) in [(&KNOEPFE, &DECKEL, z.deckel), (&BILD, &BILD_AUS, Some(z.schirm)), (&SCHLAF, &SCHLAF_NACH, Some(z.schlaf))] {
                let Some(w) = w else { continue };
                let e = if n { PowerWriteACValueIndex(None, &*s, Some(g), Some(k), w).0 } else { PowerWriteDCValueIndex(None, &*s, Some(g), Some(k), w) };
                if e != 0 { schlecht += 1; }
            }
        }
        let _ = PowerSetActiveScheme(None, Some(s));
        let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(s as _)));
        let ist = regler()?;
        log(&format!("Energieregler: {ist:?}"));
        if schlecht > 0 || ist != r { return Err("Windows hat nicht alles übernommen. Manchmal legt eine Richtlinie die Zeiten fest.".into()); }
        Ok(ist)
    }
}
/// Sekunden seit der letzten Eingabe
pub fn untaetig() -> u32 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let mut l = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { if GetLastInputInfo(&mut l).as_bool() { GetTickCount().wrapping_sub(l.dwTime) / 1000 } else { 0 } }
}
/// Meldung unten rechts in Windows, auch wenn Rigly minimiert ist
pub fn melden(titel: &str, text: &str) {
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    log(&format!("Meldung: {titel}. {text}"));
    let (t, x) = (titel.to_string(), text.to_string());
    std::thread::spawn(move || unsafe {
        let Some(h) = crate::frost::eigenes_fenster() else { return };
        let mut n = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 71, uFlags: NIF_ICON | NIF_INFO | NIF_TIP, hIcon: LoadIconW(None, IDI_INFORMATION).unwrap_or_default(), dwInfoFlags: NIIF_INFO, ..Default::default() };
        let fuell = |z: &mut [u16], s: &str| { let v: Vec<u16> = s.encode_utf16().take(z.len() - 1).collect(); z[..v.len()].copy_from_slice(&v); };
        fuell(&mut n.szTip, "Rigly");
        fuell(&mut n.szInfoTitle, &t);
        fuell(&mut n.szInfo, &x);
        let _ = Shell_NotifyIconW(NIM_ADD, &n);
        std::thread::sleep(std::time::Duration::from_secs(12));
        let _ = Shell_NotifyIconW(NIM_DELETE, &n);
    });
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    // Regler: umstellen, zurücklesen, alten Stand wiederherstellen
    let r = (|| -> Erg<String> {
        let vor = regler()?;
        let mut neu = vor;
        neu.akku.schirm = if vor.akku.schirm == 420 { 300 } else { 420 };
        neu.netz.schlaf = if vor.netz.schlaf == 2400 { 1800 } else { 2400 };
        let ist = regler_setzen(neu)?;
        let zurueck = regler_setzen(vor)?;
        if zurueck != vor { return Err("nicht zurückgestellt".into()); }
        Ok(format!("vorher {vor:?}, gesetzt {ist:?}"))
    })();
    // Huawei-Skript gegen eine nachgestellte Firmware: meldet beim ersten Aufruf jeweils „noch einmal“
    let spiel = "$script:n=0;$script:m=0;$script:t=0;$script:lo=0;$script:hi=100;function Get-CimInstance{[pscustomobject]@{x=1}};function Invoke-CimMethod($InputObject,$MethodName,$Arguments){$b=$Arguments.u8Input;if($b.Length -ne 64){throw 'Laenge'};$a=New-Object 'byte[]' 256;$script:n++;if($script:n % 3 -eq 1){$a[0]=1;return [pscustomobject]@{u8Output=$a}};switch(\"$($b[0]),$($b[1])\"){'4,16'{$a[1]=$script:m}'4,17'{$script:m=$b[2]}'4,14'{$a[1]=$script:t}'4,15'{$script:t=$b[2]}'3,17'{$a[2]=$script:lo;$a[3]=$script:hi}'3,16'{$script:lo=$b[2];$script:hi=$b[3]}default{$a[0]=2}};[pscustomobject]@{u8Output=$a}};";
    let lauf = |t: &str| ps_json::<Huawei>(&format!("{spiel}{HUAWEI}{t}{HUAWEI_AUS}")).and_then(|v| v.into_iter().next().ok_or("leer".into()));
    let h = (|| -> Erg<String> {
        let a = lauf("")?;
        let b = lauf(&huawei_schritte(&a, 2))?;
        let c = lauf(&huawei_schritte(&a, 0))?;
        let d = lauf("$null=Ruf 3,16,70,80;")?;
        if a.stufen() == 3 && a.name() == "Ausbalanciert" && b.passt(2) && b.turbo == 1 && c.passt(0) && (d.von, d.bis) == (70, 80) && a.klug == -1 { Ok(format!("{a:?} {b:?} {c:?} {d:?}")) } else { Err(format!("{a:?} {b:?} {c:?} {d:?}")) }
    })();
    vec![("Energieregler", r), ("Huawei-Skript (nachgestellt)", h), ("Laptop", Ok(format!("Huawei {:?}, Grenze {:?}, ThinkPad {}, untätig {} s", huawei(), grenze(), thinkpad(), untaetig())))]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stufen() {
        let h = Huawei { modus: -1, turbo: 0, ..Default::default() };
        assert_eq!((h.stufen(), h.name(), h.passt(1), h.passt(2)), (2, "Ausbalanciert", true, false));
        assert_eq!(huawei_schritte(&h, 2).matches("Ruf 4,").count(), 1);
        assert_eq!(Huawei { modus: -1, turbo: -1, ..Default::default() }.stufen(), 0);
        assert!(Huawei { modus: 2, turbo: 0, ..Default::default() }.passt(0));
    }
    #[test]
    fn lenovo_antwort() {
        assert_eq!(lenovo_lesen((1u32 << 17).swap_bytes()), Some((false, false)));
        assert_eq!(lenovo_lesen((1u32 << 17 | 1 << 26).swap_bytes()), Some((false, true)));
        assert_eq!(lenovo_lesen((1u32 << 29).swap_bytes()), Some((true, false)));
        assert_eq!(lenovo_lesen(0), None);
    }
}
