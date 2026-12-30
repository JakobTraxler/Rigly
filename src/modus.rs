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
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let vor = lesen();
    let r: Vec<String> = [0u8, 2, 1].iter().map(|m| format!("{m}: {:?}", setzen(*m))).collect();
    if let Ok(v) = vor { let _ = setzen(v); }
    vec![("Leistungsmodus", Ok(format!("vorher {vor:?}, Regler {:?}, {r:?}, {:?}", regler(), hersteller())))]
}
#[cfg(test)]
mod tests {
    #[test]
    fn hersteller() {
        assert_eq!(super::programm("Micro-Star International Co., Ltd."), Some("MSI Center"));
        assert_eq!(super::programm("LENOVO"), Some("Lenovo Vantage"));
        assert_eq!(super::programm("Eigenbau"), None);
    }
}
