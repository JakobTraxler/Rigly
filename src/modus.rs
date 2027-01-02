//! Die drei Leistungsmodi von Windows und der Hinweis auf das Programm des Herstellers.
use crate::reg::{self, Wurzel};
use crate::util::*;
use windows::core::{GUID, PCSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const SPAR: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const MITTE: GUID = GUID::from_u128(0);
const VOLL: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);
const BESSER: GUID = GUID::from_u128(0x3af9b8d9_7c97_431d_ad78_34a8bfea439f);
/// Energiepläne von früher: Energiesparmodus, Ausbalanciert, Höchstleistung
const PLAENE: [&str; 3] = ["a1841308-3541-4fab-bc81-f71556f20b4a", "381b4222-f694-41f0-9685-ff5bb260df2e", "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"];

fn funktion(n: &str) -> Option<unsafe extern "system" fn() -> isize> {
    let l = weit(sys32("powrprof.dll"));
    let n = format!("{n}\0");
    unsafe { GetProcAddress(LoadLibraryW(windows::core::PCWSTR(l.as_ptr())).ok()?, PCSTR(n.as_ptr())) }
}
fn regler() -> Option<GUID> {
    let mut g = GUID::zeroed();
    for n in ["PowerGetActualOverlayScheme", "PowerGetEffectiveOverlayScheme"] {
        let Some(f) = funktion(n) else { continue };
        let f: unsafe extern "system" fn(*mut GUID) -> u32 = unsafe { std::mem::transmute(f) };
        if unsafe { f(&mut g) } == 0 { return Some(g); }
    }
    None
}
fn regler_setzen(g: &GUID) -> Erg<()> {
    let f = funktion("PowerSetActiveOverlayScheme").ok_or("Dieses Windows kennt keinen Leistungsmodus.")?;
    let f: unsafe extern "system" fn(GUID) -> u32 = unsafe { std::mem::transmute(f) };
    match unsafe { f(*g) } { 0 => Ok(()), c => Err(format!("Windows hat den Leistungsmodus nicht angenommen (Code {c}).")) }
}
fn plan_an(id: &str) -> bool { still(sys32("powercfg.exe")).args(["/setactive", id]).output().is_ok_and(|o| o.status.success()) }
/// 0 = Energie sparen, 1 = Ausbalanciert, 2 = Volle Leistung
pub fn lesen() -> Erg<u8> {
    let p = crate::windows_seite::plaene().unwrap_or_default();
    let an = p.iter().find(|p| p.an);
    if let Some(a) = an { if a.id.eq_ignore_ascii_case(PLAENE[0]) { return Ok(0); } if a.id.eq_ignore_ascii_case(PLAENE[2]) || a.name.contains("Ultimat") { return Ok(2); } }
    Ok(match regler() { Some(g) if g == SPAR => 0, Some(g) if g == VOLL || g == BESSER => 2, _ => 1 })
}
pub fn setzen(m: u8) -> Erg<u8> {
    // Der Regler wirkt nur zusammen mit dem Plan „Ausbalanciert“
    let da = crate::windows_seite::plaene().unwrap_or_default();
    let gibt = |i: usize| da.iter().any(|p| p.id.eq_ignore_ascii_case(PLAENE[i]));
    if gibt(1) && !da.iter().any(|p| p.an && p.id.eq_ignore_ascii_case(PLAENE[1])) { plan_an(PLAENE[1]); }
    let r = regler_setzen(&[SPAR, MITTE, VOLL][m as usize]);
    if r.is_err() || lesen()? != m {
        // PC ohne Regler: dann über die alten Energiepläne
        if !gibt(m as usize) || !plan_an(PLAENE[m as usize]) { r?; }
    }
    let ist = lesen()?;
    log(&format!("Leistungsmodus: {m} gewünscht, {ist} aktiv"));
    if ist == m { Ok(ist) } else { Err("Windows hat den Modus nicht übernommen. Vielleicht ist gerade der Energiesparmodus aktiv oder das Programm des Laptop-Herstellers steuert ihn.".into()) }
}
/// Hersteller und Modell, dazu das Programm, in dem der Hersteller seine eigenen Modi versteckt
pub fn hersteller() -> (String, Option<&'static str>) {
    let k = reg::auf(Wurzel::Hklm, r"HARDWARE\DESCRIPTION\System\BIOS");
    let t = |n: &str| k.as_ref().map(|k| reg::text(k, n)).unwrap_or_default();
    let (h, m) = (t("SystemManufacturer"), t("SystemProductName"));
    let p = programm(&h);
    (if m.to_lowercase().starts_with(&h.to_lowercase()) { m } else { format!("{h} {m}").trim().to_string() }, p)
}
fn programm(h: &str) -> Option<&'static str> {
    let h = h.to_lowercase();
    [("asus", "Armoury Crate oder MyASUS"), ("lenovo", "Lenovo Vantage"), ("micro-star", "MSI Center"), ("msi", "MSI Center"), ("acer", "NitroSense oder PredatorSense"), ("dell", "Alienware Command Center oder MyDell"), ("alienware", "Alienware Command Center"), ("hp", "OMEN Gaming Hub"), ("hewlett", "OMEN Gaming Hub"), ("gigabyte", "Gigabyte Control Center"), ("razer", "Razer Synapse"), ("samsung", "Samsung Settings"), ("medion", "Medion Control Center"), ("schenker", "Control Center"), ("tuxedo", "Control Center"), ("huawei", "PC Manager"), ("lg ", "LG Smart Assistant")]
        .iter().find(|x| h.starts_with(x.0)).map(|x| x.1)
}
// ---- Lenovo Legion / LOQ: eigene Stufen für Lüfter und Leistungsgrenzen ----
/// Stand der Lenovo-Stufe. Werte: 1 leise, 2 ausbalanciert, 3 Leistung, 255 eigene Einstellung
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
pub struct Lenovo { pub stufe: u32, pub netz: bool }
pub fn stufe_name(s: u32) -> &'static str { match s { 1 => "Leise", 2 => "Ausbalanciert", 3 => "Leistung", 255 => "Benutzerdefiniert", _ => "unbekannt" } }
pub const LENOVO_LESEN: &str = "$ErrorActionPreference='Stop';$o=Get-CimInstance -Namespace root/WMI -ClassName LENOVO_GAMEZONE_DATA|Select-Object -First 1;if(!$o){throw 'keine Lenovo-Steuerung'};\
    function W($m){$r=Invoke-CimMethod -InputObject $o -MethodName $m;[uint32]$r.Data};\
    if((W 'IsSupportSmartFan') -lt 1){throw 'keine Lenovo-Stufen'};Add-Type -AssemblyName System.Windows.Forms;\
    $n=[System.Windows.Forms.SystemInformation]::PowerStatus.PowerLineStatus -eq 'Online';";
const LENOVO_AUS: &str = "[pscustomobject]@{stufe=(W 'GetSmartFanMode');netz=$n}|ConvertTo-Json -Compress";
fn ist_lenovo() -> bool { reg::auf(Wurzel::Hklm, r"HARDWARE\DESCRIPTION\System\BIOS").is_some_and(|k| reg::text(&k, "SystemManufacturer").to_lowercase().starts_with("lenovo")) }
/// None, wenn dieser PC keine Lenovo-Stufen hat oder sie unbekannte Werte melden
pub fn lenovo() -> Option<Lenovo> {
    if !ist_lenovo() { return None; }
    match ps_json::<Lenovo>(&format!("{LENOVO_LESEN}{LENOVO_AUS}")) {
        Ok(v) => v.into_iter().next().filter(|l| matches!(l.stufe, 1..=3 | 255)),
        Err(e) => { log(&format!("Lenovo-Stufen: {e}")); None }
    }
}
/// Der Reihe nach zu setzende Stufen. Zwischen Leise und Leistung geht es über Ausbalanciert, manche Geräte springen sonst nicht um.
fn weg(ist: u32, soll: u32) -> Vec<u32> { if ist == soll { vec![] } else if ist != 2 && soll != 2 { vec![2, soll] } else { vec![soll] } }
fn lenovo_setzen(soll: u32) -> Erg<()> {
    let l = lenovo().ok_or("Die Lenovo-Stufen sind nicht erreichbar.")?;
    if soll == 3 && !l.netz { return Err("Lenovo erlaubt die Stufe „Leistung“ nur mit angestecktem Netzteil. Windows ist umgestellt, die Lüfterstufe bleibt.".into()); }
    let s = schritte(l.stufe, soll);
    if s.is_empty() { return Ok(()); }
    let r = ps_json::<Lenovo>(&format!("{LENOVO_LESEN}{s}{LENOVO_AUS}"))?;
    let ist = r.first().map(|l| l.stufe).unwrap_or(0);
    log(&format!("Lenovo-Stufe: {} → {soll} gewünscht, {ist} aktiv", l.stufe));
    if ist == soll { Ok(()) } else { Err(format!("Windows ist umgestellt, Lenovo ist aber auf der Stufe „{}“ geblieben.", stufe_name(ist))) }
}
fn schritte(ist: u32, soll: u32) -> String {
    weg(ist, soll).iter().map(|s| format!("$null=Invoke-CimMethod -InputObject $o -MethodName SetSmartFanMode -Arguments @{{Data=[uint32]{s}}};Start-Sleep -Milliseconds 600;")).collect()
}
/// Modi (als Bits), für die der Nutzer eine eigene Lüfterkurve benutzt. Lenovo steht dann auf „Benutzerdefiniert“.
pub static KURVEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
#[derive(Clone, Copy)]
pub struct Stand { pub windows: u8, pub lenovo: Option<Lenovo>, pub huawei: Option<crate::laptop::Huawei> }
impl Stand {
    pub fn eigene(&self) -> bool { self.lenovo.is_some() || self.huawei.is_some() }
    /// Steht der Laptop noch auf einer anderen Stufe als Windows?
    pub fn anders(&self, m: u8) -> bool { self.lenovo.is_some_and(|l| l.stufe != m as u32 + 1 && !(l.stufe == 255 && KURVEN.load(std::sync::atomic::Ordering::Relaxed) >> m & 1 == 1) && (m != 2 || l.netz)) || self.huawei.is_some_and(|h| !h.passt(m)) }
}
pub fn stand() -> Erg<Stand> { Ok(Stand { windows: lesen()?, lenovo: lenovo(), huawei: crate::laptop::huawei().filter(|h| h.stufen() > 0) }) }
/// Schaltet Windows und, wo vorhanden, die Stufe von Lenovo. Der zweite Wert ist ein Hinweis, wenn nur ein Teil ging.
pub fn alles_setzen(m: u8, vor: Option<Stand>) -> Erg<(Stand, Option<String>)> {
    // Erst Lenovo: dessen Dienst stellt danach manchmal selbst den Windows-Regler um
    let l = match vor { Some(s) if s.lenovo.is_some() => lenovo_setzen(m as u32 + 1).err(), Some(s) if s.huawei.is_some() => crate::laptop::huawei_setzen(m).err(), _ => None };
    setzen(m)?;
    Ok((stand()?, l))
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let vor = lesen();
    let r: Vec<String> = [0u8, 2, 1].iter().map(|m| format!("{m}: {:?}", setzen(*m))).collect();
    if let Ok(v) = vor { let _ = setzen(v); }
    // Das Skript gegen eine nachgestellte Lenovo-Steuerung: von Leise auf Leistung über Ausbalanciert
    let spiel = "$script:st=1;function Get-CimInstance{[pscustomobject]@{x=1}};function Invoke-CimMethod($InputObject,$MethodName,$Arguments){switch($MethodName){'IsSupportSmartFan'{[pscustomobject]@{Data=1}}'GetSmartFanMode'{[pscustomobject]@{Data=$script:st}}'SetSmartFanMode'{if($Arguments.Data -isnot [uint32]){throw 'Typ'};if([Math]::Abs($script:st-$Arguments.Data) -eq 1){$script:st=$Arguments.Data}}}};";
    let nach = ps_json::<Lenovo>(&format!("{spiel}{LENOVO_LESEN}{}{LENOVO_AUS}", schritte(1, 3))).and_then(|v| match v.first() { Some(l) if l.stufe == 3 => Ok(format!("{l:?}")), x => Err(format!("{x:?}")) });
    vec![("Lenovo-Skript (nachgestellt)", nach), ("Leistungsmodus", Ok(format!("vorher {vor:?}, Regler {:?}, {r:?}, {:?}", regler(), hersteller()))), ("Lenovo-Stufen", Ok(format!("{:?}", lenovo())))]
}
#[cfg(test)]
mod tests {
    #[test]
    fn lenovo_weg() {
        assert_eq!(super::weg(1, 3), [2, 3]);
        assert_eq!(super::weg(3, 1), [2, 1]);
        assert_eq!(super::weg(255, 3), [2, 3]);
        assert_eq!(super::weg(2, 3), [3]);
        assert_eq!(super::weg(3, 2), [2]);
        assert!(super::weg(2, 2).is_empty());
    }
    #[test]
    fn hersteller() {
        assert_eq!(super::programm("Micro-Star International Co., Ltd."), Some("MSI Center"));
        assert_eq!(super::programm("LENOVO"), Some("Lenovo Vantage"));
        assert_eq!(super::programm("Eigenbau"), None);
    }
}
