//! Hardware-Details, Verbindungen, Reparatur, Abstürze, Entrümpeln, Akku & Energie.
use crate::reg::{self, Wurzel};
use crate::ui::*;
use crate::updates::schalter;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use egui_extras::Column;
use std::collections::HashMap;

// ------------------------------------------------------------------ Verbindungen
#[derive(Clone, Debug)]
pub struct Verbindung { pub pid: u32, pub hier: String, pub fern: String, pub zustand: String }
pub fn verbindungen() -> Erg<Vec<Verbindung>> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    let zust = |z: u32| match z { 2 => "wartet", 3 => "baut auf", 5 => "verbunden", 8 => "wird beendet", 11 => "beendet", _ => "schließt" }.to_string();
    let mut v = vec![];
    for (af, breite) in [(2u32, 24usize), (23, 56)] {
        let mut n = 0u32;
        let mut b = vec![];
        for _ in 0..4 {
            b = vec![0u8; n as usize];
            let r = unsafe { GetExtendedTcpTable((n > 0).then_some(b.as_mut_ptr() as _), &mut n, false, af, TCP_TABLE_OWNER_PID_ALL, 0) };
            if r == 0 && !b.is_empty() { break; }
            n += 4096;
        }
        if b.len() < 4 { continue; }
        let z = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        for r in b[4..].chunks_exact(breite).take(z) {
            let u = |o: usize| u32::from_le_bytes(r[o..o + 4].try_into().unwrap());
            let port = |o: usize| u16::from_be_bytes([r[o], r[o + 1]]);
            let (l, f, lp, fp, st, pid) = if af == 2 {
                let ip = |o: usize| std::net::Ipv4Addr::new(r[o], r[o + 1], r[o + 2], r[o + 3]).to_string();
                (ip(4), ip(12), port(8), port(16), u(0), u(20))
            } else {
                let ip = |o: usize| format!("[{}]", std::net::Ipv6Addr::from(<[u8; 16]>::try_from(&r[o..o + 16]).unwrap()));
                (ip(0), ip(24), port(20), port(44), u(48), u(52))
            };
            v.push(Verbindung { pid, hier: format!("{l}:{lp}"), fern: if st == 2 { "–".into() } else { format!("{f}:{fp}") }, zustand: zust(st) });
        }
    }
    v.sort_by_key(|x| (x.zustand != "verbunden", x.pid));
    Ok(v)
}

// ------------------------------------------------------------------ Wiederherstellungspunkte
/// Windows erlaubt sonst nur einen Punkt pro Tag; die Sperre wird dafür kurz aufgehoben und danach zurückgestellt.
pub fn punkt_skript(name: &str) -> String {
    format!("$k='HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\SystemRestore';$n='SystemRestorePointCreationFrequency';$a=(Get-ItemProperty $k -EA SilentlyContinue).$n;Set-ItemProperty $k $n 0 -Type DWord;\
        try{{Checkpoint-Computer -Description {} -RestorePointType MODIFY_SETTINGS -ErrorAction Stop;'Wiederherstellungspunkt angelegt.'}}finally{{if($null -eq $a){{Remove-ItemProperty $k $n -EA SilentlyContinue}}else{{Set-ItemProperty $k $n $a -Type DWord}}}}", ps_text(name))
}
#[derive(Clone, serde::Deserialize, Default)]
#[serde(default)]
pub struct Punkt { nr: u32, zeit: String, name: String }
/// Wiederherstellungspunkt vor einer Deinstallation. „Ohne Punkt weiter“ überspringt nur ihn, „Abbrechen“ stoppt alles (Err).
pub fn punkt_anlegen(name: &str, f: &Fortschritt) -> Erg<()> { punkt_mit(&punkt_skript(name), f) }
fn punkt_mit(skript: &str, f: &Fortschritt) -> Erg<()> {
    const K: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";
    const N: &str = "SystemRestorePointCreationFrequency";
    let alt = reg::auf(Wurzel::Hklm, K).and_then(|k| k.get_u32(N).ok());
    f.sag("Wiederherstellungspunkt wird angelegt, das dauert etwa eine Minute …");
    f.biete(Some("Ohne Punkt weiter"));
    let r = powershell_bis(skript, || f.ab() || f.weiter());
    f.biete(None);
    match r {
        Ok(Some(_)) => {}
        Ok(None) => {
            // Das abgebrochene Skript konnte seine Einstellung nicht mehr zurückstellen
            if let Ok(k) = Wurzel::Hklm.key().create(K) { let _ = match alt { Some(a) => k.set_u32(N, a), None => k.remove_value(N) }; }
            log("Wiederherstellungspunkt übersprungen");
        }
        Err(e) => log(&format!("Kein Wiederherstellungspunkt: {e}")),
    }
    if f.ab() { Err("Abgebrochen. Es wurde nichts deinstalliert.".into()) } else { Ok(()) }
}
pub fn punkte() -> Erg<Vec<Punkt>> {
    let mut v: Vec<Punkt> = ps_json("@(Get-ComputerRestorePoint -EA SilentlyContinue|%{[pscustomobject]@{nr=[int]$_.SequenceNumber;zeit=$_.ConvertToDateTime($_.CreationTime).ToString('yyyy-MM-dd HH:mm');name=\"$($_.Description)\"}})|ConvertTo-Json -Compress")?;
    v.reverse();
    Ok(v)
}

// ------------------------------------------------------------------ Abstürze
#[derive(Clone, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub struct Ereignis { pub t: String, pub a: String, pub p: Option<String>, pub m: Option<String>, pub c: Option<String> }
pub fn ereignisse() -> Erg<Vec<Ereignis>> {
    ps_json("$s=(Get-Date).AddDays(-60);$o=New-Object Collections.ArrayList;\
        function E($f,$a,$b){try{Get-WinEvent -FilterHashtable $f -MaxEvents 300 -EA Stop|%{$e=$_;$q=$e.Properties;[void]$o.Add([pscustomobject](&$b $e $q $a))}}catch{}}\
        function Z($e){$e.TimeCreated.ToString('yyyy-MM-dd HH:mm')}\
        E @{LogName='Application';ProviderName='Application Error';Id=1000;StartTime=$s} 'absturz' {param($e,$q,$a)@{t=(Z $e);a=$a;p=\"$($q[0].Value)\";m=\"$($q[3].Value)\";c=\"$($q[6].Value)\"}};\
        E @{LogName='Application';ProviderName='Application Hang';Id=1002;StartTime=$s} 'haenger' {param($e,$q,$a)@{t=(Z $e);a=$a;p=\"$($q[0].Value)\"}};\
        E @{LogName='System';ProviderName='Microsoft-Windows-WER-SystemErrorReporting';Id=1001;StartTime=$s} 'bluescreen' {param($e,$q,$a)@{t=(Z $e);a=$a;c=\"$($q[0].Value)\";m=\"$($q[1].Value)\"}};\
        E @{LogName='System';ProviderName='Microsoft-Windows-Kernel-Power';Id=41;StartTime=$s} 'aus' {param($e,$q,$a)@{t=(Z $e);a=$a;c=('0x{0:x8}' -f [long]$q[0].Value)}};\
        E @{LogName='System';ProviderName='Microsoft-Windows-WHEA-Logger';Level=1,2,3;StartTime=$s} 'hardware' {param($e,$q,$a)@{t=(Z $e);a=$a;m=($e.Message -split \"`n\")[0]}};\
        E @{LogName='System';ProviderName='disk';Level=1,2,3;StartTime=$s} 'platte' {param($e,$q,$a)@{t=(Z $e);a=$a;c=\"$($e.Id)\";m=($e.Message -split \"`n\")[0]}};\
        @($o|Sort-Object t -Descending)|ConvertTo-Json -Compress")
}
/// Häufige Bluescreen-Codes in verständlichen Worten
pub fn stoppcode(c: &str) -> (u32, &'static str, &'static str) {
    let n = c.trim().split(|x: char| x.is_whitespace() || x == '(').next().unwrap_or("").trim_start_matches("0x").trim_start_matches("0X");
    let n = u32::from_str_radix(n, 16).unwrap_or(0);
    let (a, b) = match n {
        0x0A | 0xD1 => ("Treiber griff auf falschen Speicher zu", "Zuletzt geänderte Treiber aktualisieren, danach RAM-Test"),
        0x1A | 0x4E => ("Fehler in der Speicherverwaltung", "RAM-Test machen, XMP/EXPO-Profil im BIOS zurücknehmen"),
        0x1E | 0x3B | 0x7E | 0x8E => ("Unbehandelter Fehler in einem Treiber oder in Windows", "Treiber aktualisieren, Systemdateien reparieren"),
        0x24 => ("Fehler im Dateisystem", "Datenträger prüfen (chkdsk), SSD-Gesundheit ansehen"),
        0x50 => ("Speicherbereich nicht vorhanden", "RAM-Test, Treiber aktualisieren"),
        0x7A | 0x77 => ("Daten von der Platte nicht lesbar", "SSD-Gesundheit ansehen, Daten sichern"),
        0x9F => ("Treiber kam mit Standby oder Aufwachen nicht zurecht", "Chipsatz-, WLAN- und Grafiktreiber aktualisieren"),
        0xC2 | 0xC5 | 0x19 => ("Treiber hat Speicher beschädigt", "Treiber aktualisieren, danach RAM-Test"),
        0xEF => ("Wichtiger Windows-Prozess wurde beendet", "Systemdateien reparieren, SSD prüfen"),
        0xF4 => ("Wichtiger Prozess fiel aus, oft wegen der Platte", "SSD-Gesundheit und Kabel prüfen"),
        0x101 => ("Ein CPU-Kern reagierte nicht", "Übertaktung zurücknehmen, BIOS aktualisieren"),
        0x116 | 0x117 | 0x119 => ("Grafiktreiber reagierte nicht mehr", "Grafiktreiber neu installieren, GPU-Temperatur ansehen"),
        0x124 => ("Hardwarefehler, vom Prozessor gemeldet", "Temperaturen ansehen, Übertaktung zurücknehmen, BIOS aktualisieren"),
        0x133 => ("Treiber hat zu lange blockiert", "Latenz-Test in Rigly machen, SSD- und Chipsatztreiber aktualisieren"),
        0x139 => ("Windows hat beschädigte Daten im Kern erkannt", "Treiber aktualisieren, Systemdateien reparieren"),
        0x154 => ("Fehler im Speicher-Store, oft die SSD", "SSD-Gesundheit ansehen"),
        0x1CA | 0x1C8 => ("System hing vollständig", "BIOS und Treiber aktualisieren"),
        0 => ("Ohne Fehlercode", "Meist Stromausfall, leerer Akku oder langes Drücken der Einschalttaste"),
        _ => ("Seltener Fehlercode", "Nach dem Code suchen, zuerst Treiber aktualisieren"),
    };
    (n, a, b)
}

// ------------------------------------------------------------------ Entrümpeln
#[derive(Clone, Copy)]
pub struct Tw { pub gr: &'static str, pub t: &'static str, pub i: &'static str, pub w: Wurzel, pub p: &'static str, pub n: &'static str, pub an: u32, pub empf: bool }
const CDM: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
pub const TW: &[Tw] = &[
    Tw { gr: "Datenschutz", t: "Werbe-ID ausschalten", i: "Apps können dich nicht mehr über eine gemeinsame Kennung wiedererkennen", w: Wurzel::Hkcu, p: r"SOFTWARE\Microsoft\Windows\CurrentVersion\AdvertisingInfo", n: "Enabled", an: 0, empf: true },
    Tw { gr: "Datenschutz", t: "Diagnosedaten auf das Minimum", i: "Nur noch die erforderlichen Daten. Ganz aus geht bei Home und Pro nicht", w: Wurzel::Hklm, p: r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", n: "AllowTelemetry", an: 1, empf: true },
    Tw { gr: "Datenschutz", t: "Keine Werbung aus Diagnosedaten", i: "Schaltet „maßgeschneiderte Erfahrungen“ ab", w: Wurzel::Hkcu, p: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Privacy", n: "TailoredExperiencesWithDiagnosticDataEnabled", an: 0, empf: true },
    Tw { gr: "Datenschutz", t: "Aktivitätsverlauf nicht senden", i: "Geöffnete Dateien und Programme werden nicht an Microsoft übertragen", w: Wurzel::Hklm, p: r"SOFTWARE\Policies\Microsoft\Windows\System", n: "UploadUserActivities", an: 0, empf: true },
    Tw { gr: "Datenschutz", t: "Recall sperren", i: "Windows speichert keine Bildschirmfotos für die KI-Suche", w: Wurzel::Hklm, p: r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI", n: "DisableAIDataAnalysis", an: 1, empf: true },
    Tw { gr: "Werbung", t: "Keine Vorschläge im Startmenü", i: "App-Werbung im Startmenü", w: Wurzel::Hkcu, p: CDM, n: "SubscribedContent-338388Enabled", an: 0, empf: true },
    Tw { gr: "Werbung", t: "Keine Apps ungefragt installieren", i: "Windows legt keine beworbenen Apps mehr an", w: Wurzel::Hkcu, p: CDM, n: "SilentInstalledAppsEnabled", an: 0, empf: true },
    Tw { gr: "Werbung", t: "Keine Tipps und Hinweise", i: "Benachrichtigungen mit Tipps zu Windows", w: Wurzel::Hkcu, p: CDM, n: "SubscribedContent-338389Enabled", an: 0, empf: true },
    Tw { gr: "Werbung", t: "Keine Vorschläge in den Einstellungen", i: "Hinweise auf Microsoft-Dienste", w: Wurzel::Hkcu, p: CDM, n: "SubscribedContent-353694Enabled", an: 0, empf: true },
    Tw { gr: "Werbung", t: "Keine Tipps am Sperrbildschirm", i: "Fakten und Werbung auf dem Sperrbild", w: Wurzel::Hkcu, p: CDM, n: "SubscribedContent-338387Enabled", an: 0, empf: true },
    Tw { gr: "Werbung", t: "Keine OneDrive-Werbung im Explorer", i: "Blendet Hinweise auf OneDrive aus. Synchronisieren geht weiter", w: Wurzel::Hkcu, p: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced", n: "ShowSyncProviderNotifications", an: 0, empf: true },
    Tw { gr: "Ballast", t: "Websuche im Startmenü aus", i: "Die Suche zeigt nur noch eigene Programme und Dateien, keine Bing-Ergebnisse", w: Wurzel::Hkcu, p: r"SOFTWARE\Policies\Microsoft\Windows\Explorer", n: "DisableSearchBoxSuggestions", an: 1, empf: true },
    Tw { gr: "Ballast", t: "Widgets ausschalten", i: "Wetter- und Nachrichtenleiste in der Taskleiste", w: Wurzel::Hklm, p: r"SOFTWARE\Policies\Microsoft\Dsh", n: "AllowNewsAndInterests", an: 0, empf: false },
    Tw { gr: "Ballast", t: "Spiele-Aufzeichnung ausschalten", i: "Die Xbox Game Bar nimmt nicht mehr im Hintergrund auf", w: Wurzel::Hkcu, p: r"SOFTWARE\Microsoft\Windows\CurrentVersion\GameDVR", n: "AppCaptureEnabled", an: 0, empf: false },
    Tw { gr: "Praktisch", t: "Dateiendungen anzeigen", i: "Zeigt .step, .exe und Co. im Explorer", w: Wurzel::Hkcu, p: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced", n: "HideFileExt", an: 0, empf: false },
    Tw { gr: "Praktisch", t: "Taskleiste linksbündig", i: "Startknopf links wie in Windows 10 (nur Windows 11)", w: Wurzel::Hkcu, p: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced", n: "TaskbarAl", an: 0, empf: false },
];
fn tw_wert(t: &Tw) -> Option<u32> { reg::auf(t.w, t.p)?.get_u32(t.n).ok() }
/// Der Wert von vorher wird gemerkt, damit Ausschalten genau den alten Zustand herstellt.
pub fn tw_setzen(t: &Tw, an: bool) -> Erg<()> {
    let datei = daten().join("entruempeln.json");
    let mut m: HashMap<String, Option<u32>> = std::fs::read(&datei).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let s = format!(r"{}\{}\{}", t.w.name(), t.p, t.n);
    let f = |e: windows::core::Error| e.message().to_string();
    let k = t.w.key().create(t.p).map_err(|e| e.message().to_string())?;
    if an {
        m.entry(s).or_insert_with(|| tw_wert(t).filter(|w| *w != t.an));
        std::fs::write(&datei, serde_json::to_vec(&m).map_err(txt)?).map_err(txt)?;
        k.set_u32(t.n, t.an).map_err(f)?;
    } else {
        match m.remove(&s).flatten() { Some(w) => k.set_u32(t.n, w).map_err(f)?, None => if tw_wert(t).is_some() { k.remove_value(t.n).map_err(f)? } }
        std::fs::write(&datei, serde_json::to_vec(&m).map_err(txt)?).map_err(txt)?;
    }
    log(&format!("Entrümpeln {}: {}", if an { "an" } else { "aus" }, t.t));
    Ok(())
}

// ------------------------------------------------------------------ Energiepläne
#[derive(Clone, Debug, PartialEq)]
pub struct Plan { pub id: String, pub name: String, pub an: bool }
pub fn plaene_lesen(t: &str) -> Vec<Plan> {
    t.lines().filter_map(|l| {
        let id = l.split_whitespace().find(|w| w.len() == 36 && w.bytes().filter(|b| *b == b'-').count() == 4 && w.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit()))?;
        let r = l.split_once(id)?.1.trim();
        let an = r.ends_with('*');
        let name = r.trim_end_matches('*').trim().strip_prefix('(')?.strip_suffix(')')?.to_string();
        Some(Plan { id: id.into(), name, an })
    }).collect()
}
pub fn plaene() -> Erg<Vec<Plan>> {
    let o = still(sys32("powercfg.exe")).arg("/list").output().map_err(txt)?;
    Ok(plaene_lesen(&entziffern(&o.stdout)))
}

// ------------------------------------------------------------------ Hardware
#[derive(Clone, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub struct Hw { pub g: String, pub z: Vec<(String, String)> }
pub fn hardware_laden() -> Erg<Vec<Hw>> {
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct R { g: String, n: String, w: Option<String> }
    let r: Vec<R> = ps_json("$o=New-Object Collections.ArrayList;function A($g,$n,$w){if($w){[void]$o.Add([pscustomobject]@{g=$g;n=$n;w=\"$w\".Trim()})}};function D($d){if($d){$d.ToString('yyyy-MM-dd')}};\
        $s=Get-CimInstance Win32_OperatingSystem;$v=(Get-ItemProperty 'HKLM:\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion').DisplayVersion;A 'Windows' 'Version' \"$($s.Caption) $v\";A 'Windows' 'Build' $s.BuildNumber;A 'Windows' 'Installiert' (D $s.InstallDate);\
        $c=Get-CimInstance Win32_ComputerSystem;A 'Gerät' 'Modell' \"$($c.Manufacturer) $($c.Model)\";$b=Get-CimInstance Win32_BaseBoard;A 'Gerät' 'Mainboard' \"$($b.Manufacturer) $($b.Product)\";$i=Get-CimInstance Win32_BIOS;A 'Gerät' 'BIOS' \"$($i.SMBIOSBIOSVersion), $(D $i.ReleaseDate)\";\
        try{A 'Gerät' 'Secure Boot' $(if(Confirm-SecureBootUEFI){'an'}else{'aus'})}catch{};try{$t=Get-Tpm;A 'Gerät' 'TPM' $(if($t.TpmReady){'bereit'}else{'nicht bereit'})}catch{};\
        foreach($p in Get-CimInstance Win32_Processor){A 'Prozessor' 'Modell' $p.Name;A 'Prozessor' 'Kerne' \"$($p.NumberOfCores) Kerne, $($p.NumberOfLogicalProcessors) Threads\";A 'Prozessor' 'Grundtakt' \"$($p.MaxClockSpeed) MHz\";A 'Prozessor' 'L3-Cache' \"$([math]::Round($p.L3CacheSize/1024)) MB\";A 'Prozessor' 'Sockel' $p.SocketDesignation;A 'Prozessor' 'Virtualisierung' $(if($p.VirtualizationFirmwareEnabled -or $c.HypervisorPresent){'an'}else{'aus'})};\
        $j=0;foreach($m in Get-CimInstance Win32_PhysicalMemory){$j++;$ty=@{20='DDR';21='DDR2';24='DDR3';26='DDR4';34='DDR5';35='LPDDR5';30='LPDDR4'}[[int]$m.SMBIOSMemoryType];A 'Arbeitsspeicher' \"Modul $j\" \"$([math]::Round($m.Capacity/1GB)) GB $ty, $($m.ConfiguredClockSpeed) MT/s, $(\"$($m.Manufacturer)\".Trim()) $(\"$($m.PartNumber)\".Trim()) ($($m.DeviceLocator))\"};\
        foreach($g in Get-CimInstance Win32_VideoController){A 'Grafik' $g.Name \"Treiber $($g.DriverVersion) vom $(D $g.DriverDate)$(if($g.CurrentHorizontalResolution){\", $($g.CurrentHorizontalResolution) x $($g.CurrentVerticalResolution) @ $($g.CurrentRefreshRate) Hz\"})\"};\
        foreach($d in Get-CimInstance Win32_DiskDrive){A 'Laufwerke' $d.Model \"$([math]::Round($d.Size/1e9)) GB, Firmware $($d.FirmwareRevision)\"};\
        foreach($a in Get-CimInstance Win32_SoundDevice){A 'Ton' 'Gerät' $a.Name};foreach($n in Get-CimInstance Win32_NetworkAdapter -Filter 'PhysicalAdapter=true'){A 'Netzwerk' $n.NetConnectionID \"$($n.Name), $($n.MACAddress)\"};@($o)|ConvertTo-Json -Compress")?;
    let mut v: Vec<Hw> = vec![];
    for x in r {
        let w = x.w.unwrap_or_default();
        match v.iter_mut().find(|h| h.g == x.g) { Some(h) => h.z.push((x.n, w)), None => v.push(Hw { g: x.g, z: vec![(x.n, w)] }) }
    }
    Ok(v)
}

// ------------------------------------------------------------------ Seiten
#[derive(Default)]
pub struct SeiteWindows {
    pub hw: Laden<Vec<Hw>>,
    tab: usize,
    pub erg: Laden<Vec<Ereignis>>,
    pub pkt: Laden<Vec<Punkt>>,
    pkt_lief: bool,
    pub modus: Laden<crate::modus::Stand>,
    modus_job: Option<Job<(crate::modus::Stand, Option<String>)>>,
    pub hersteller: Option<(String, Option<&'static str>)>,
    pub fress: Laden<crate::strom::Fresser>,
    fress_zeit: f64,
    pub tw: Option<Vec<bool>>,
}
impl SeiteWindows {
    pub fn hardware(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Geräteinformationen", "Was in diesem Rechner steckt.");
        self.hw.pruef();
        if self.hw.nie() { self.hw.start(|_| hardware_laden()); }
        ui.horizontal(|ui| {
            if ui.button("Neu laden").clicked() { self.hw.start(|_| hardware_laden()); }
            if let Some(v) = &self.hw.da { if ui.button("Alles kopieren").clicked() {
                ui.ctx().copy_text(v.iter().map(|h| format!("{}\n{}", h.g, h.z.iter().map(|z| format!("  {}: {}", z.0, z.1)).collect::<Vec<_>>().join("\n"))).collect::<Vec<_>>().join("\n\n"));
                g.sag("Hardware-Liste kopiert.", true);
            } }
            if self.hw.laeuft() { ui.spinner(); ui.label("Windows wird befragt …"); }
        });
        if let Some(f) = &self.hw.fehler { fehler(ui, f); }
        let v = self.hw.da.clone().unwrap_or_default();
        let akku = sperre(&g.live.d).akku.is_some();
        ui.columns(2, |c| {
            // Karten so verteilen, dass beide Spalten etwa gleich lang werden
            let mut h = [0usize; 2];
            for x in &v {
                let i = if h[0] <= h[1] { 0 } else { 1 };
                h[i] += x.z.len() + 2;
                karte(&mut c[i], |ui| { ui.set_width(ui.available_width()); ui.horizontal(|ui| {
                    let b = match x.g.as_str() { "Prozessor" => Some(Bild::Cpu), "Arbeitsspeicher" => Some(Bild::Ram), "Grafik" => Some(Bild::Gpu), "Laufwerke" => Some(Bild::Nvme), "Gerät" => Some(if akku { Bild::Laptop } else { Bild::Mainboard }), _ => None };
                    let c = akzent(ui);
                    match b { Some(b) => bild_ui(ui, b, vec2(72.0, 44.0)), None => { let (r, _) = ui.allocate_exact_size(vec2(72.0, 44.0), Sense::hover()); symbol(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(32.0)), match x.g.as_str() { "Windows" => Sym::Fenster, "Ton" => Sym::Ton, _ => Sym::Netz }, c); } }
                    ui.label(fett(&x.g, 17.0));
                }); ui.add_space(4.0); for (n, w) in &x.z { zeile(ui, n, w); } });
            }
        });
    }
    pub fn reparatur(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Reparatur & Abstürze", "Windows reparieren, zurücksetzen und verstehen, warum etwas abgestürzt ist.");
        reiter(ui, &mut self.tab, &[(0, "Reparieren"), (1, "Abstürze"), (2, "Wiederherstellung")]);
        let frei = !g.kon.laeuft();
        match self.tab {
            0 => { ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let dism = |a: &str, t: &str| schritt(t, sys32("Dism.exe"), &["/Online", "/Cleanup-Image", a]);
                let mut eintrag = |ui: &mut Ui, t: &str, i: &str, k: &str, frage: Option<&'static str>, neben: bool, s: Vec<Schritt>| {
                    karte(ui, |ui| { ui.set_width(ui.available_width()); ui.horizontal(|ui| {
                        ui.vertical(|ui| { ui.set_width(ui.available_width() - 170.0); ui.label(fett(t, 15.0)); leise(ui, i); });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let c = if neben { ui.add_enabled(frei, Button::new(k)) } else { haupt_an(ui, frei, k) };
                            if c.clicked() {
                                let ti = t.to_string();
                                match frage { Some(f) => g.frag(&format!("{t}?"), f, k, false, move |g| { g.befehl(&ti, s); }), None => { g.befehl(&ti, s); } }
                            }
                        });
                    }); });
                };
                eintrag(ui, "Windows reparieren", "Prüft den Komponentenspeicher, lädt beschädigte Teile von Microsoft nach und repariert danach die Systemdateien (DISM + sfc). Dauert 10 bis 30 Minuten.", "Reparieren", None, false,
                    vec![dism("/RestoreHealth", "Komponentenspeicher reparieren"), schritt("Systemdateien prüfen und reparieren", sys32("sfc.exe"), &["/scannow"])]);
                eintrag(ui, "Datenträger prüfen", "Prüft das Dateisystem von C: im laufenden Betrieb. Fehler werden beim nächsten Neustart behoben.", "Prüfen", None, true, vec![schritt("Dateisystem prüfen", sys32("chkdsk.exe"), &["C:", "/scan"])]);
                eintrag(ui, "Alte Update-Reste entfernen", "Verkleinert den Komponentenspeicher. Installierte Updates lassen sich danach weiterhin deinstallieren.", "Verkleinern", None, true, vec![dism("/StartComponentCleanup", "Komponentenspeicher verkleinern")]);
                eintrag(ui, "Windows Update zurücksetzen", "Wenn Updates hängen oder immer wieder fehlschlagen.", "Zurücksetzen", Some("Die Update-Dienste werden angehalten und der Update-Speicher umbenannt. Windows lädt fehlende Updates danach neu, der Update-Verlauf in den Einstellungen ist dann leer."), true, vec![
                    ps_schritt("Update-Speicher zurücksetzen", "$d='wuauserv','bits';Stop-Service $d -Force;try{$o=\"$env:SystemRoot\\SoftwareDistribution\";$a=\"$o.rigly-alt\";if(Test-Path $a){Remove-Item $a -Recurse -Force};if(Test-Path $o){Rename-Item $o $a};'Speicher umbenannt.'}finally{Start-Service $d};Remove-Item $a -Recurse -Force -EA SilentlyContinue;'Dienste laufen wieder.'")]);
                eintrag(ui, "Netzwerk zurücksetzen", "Wenn das Internet trotz Verbindung nicht geht. Danach Windows neu starten.", "Zurücksetzen", Some("Winsock und die TCP/IP-Einstellungen werden auf Standard gesetzt. Fest eingetragene IP-Adressen und manche VPN-Programme müssen danach neu eingerichtet werden."), true, vec![
                    schritt("DNS-Speicher leeren", sys32("ipconfig.exe"), &["/flushdns"]), schritt("Winsock zurücksetzen", sys32("netsh.exe"), &["winsock", "reset"]), Schritt { gut: vec![1], ..schritt("TCP/IP zurücksetzen", sys32("netsh.exe"), &["int", "ip", "reset"]) }]);
                eintrag(ui, "Explorer neu starten", "Wenn Taskleiste, Startmenü oder Symbole hängen. Offene Ordnerfenster schließen sich.", "Neu starten", None, true, vec![
                    ps_schritt("Explorer neu starten", "Stop-Process -Name explorer -Force;Start-Sleep 3;if(-not (Get-Process explorer -EA SilentlyContinue)){Start-Process explorer};'Explorer läuft wieder.'")]);
            }); }
            1 => {
                self.erg.pruef();
                if self.erg.nie() { self.erg.start(|_| ereignisse()); }
                let v = self.erg.da.clone().unwrap_or_default();
                ui.horizontal(|ui| {
                    if ui.button("Neu laden").clicked() { self.erg.start(|_| ereignisse()); }
                    if ui.button("Zuverlässigkeitsverlauf von Windows").clicked() { let _ = still(sys32("perfmon.exe")).arg("/rel").spawn(); }
                    if self.erg.laeuft() { ui.spinner(); ui.label("Ereignisse werden gelesen …"); }
                });
                if let Some(f) = &self.erg.fehler { fehler(ui, f); }
                if self.erg.da.is_none() { return; }
                if v.is_empty() { return hinweis(ui, GUT, "In den letzten 60 Tagen ist nichts abgestürzt."); }
                let mut z: HashMap<String, usize> = HashMap::new();
                for e in v.iter().filter(|e| e.a == "absturz" || e.a == "haenger") { *z.entry(e.p.clone().unwrap_or_default()).or_default() += 1; }
                let mut z: Vec<_> = z.into_iter().collect();
                z.sort_by_key(|x| (std::cmp::Reverse(x.1), x.0.clone()));
                let n = |a: &str| v.iter().filter(|e| e.a == a).count();
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(fett("Letzte 60 Tage", 16.0));
                    ui.horizontal_wrapped(|ui| {
                        for (a, t, c) in [("bluescreen", "Bluescreens", SCHLECHT), ("aus", "unerwartete Neustarts", MITTEL), ("absturz", "Programmabstürze", MITTEL), ("haenger", "Hänger", BLAU), ("hardware", "Hardwaremeldungen", SCHLECHT), ("platte", "Laufwerksmeldungen", SCHLECHT)] { let k = n(a); if k > 0 { marke(ui, &format!("{k} {t}"), c); } }
                    });
                    if let Some(x) = z.first().filter(|x| x.1 > 1) { ui.label(format!("Am häufigsten: {} ({}×)", x.0, x.1)); }
                });
                egui_tabelle(ui, "erg", &[Column::initial(130.0), Column::initial(150.0), Column::initial(210.0).clip(true), Column::remainder().clip(true)])
                    .header(26.0, |mut h| for t in ["Wann", "Was", "Programm", "Ursache und Tipp"] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
                    .body(|b| b.rows(30.0, v.len(), |mut r| {
                        let e = &v[r.index()];
                        r.col(|ui| { ui.label(&e.t); });
                        r.col(|ui| match e.a.as_str() { "bluescreen" => marke(ui, "Bluescreen", SCHLECHT), "aus" => marke(ui, "Neustart", MITTEL), "absturz" => marke(ui, "Absturz", MITTEL), "haenger" => marke(ui, "Hänger", BLAU), "hardware" => marke(ui, "Hardware", SCHLECHT), _ => marke(ui, "Laufwerk", SCHLECHT) });
                        r.col(|ui| { ui.add(Label::new(e.p.as_deref().unwrap_or("Windows")).truncate()); });
                        let t = match e.a.as_str() {
                            "bluescreen" | "aus" => { let s = stoppcode(e.c.as_deref().unwrap_or("")); if s.0 == 0 { format!("{}. {}", s.1, s.2) } else { format!("{} (0x{:X}). {}", s.1, s.0, s.2) } }
                            "absturz" => format!("Im Modul {}{}", e.m.as_deref().unwrap_or("?"), match e.c.as_deref().unwrap_or("").trim_start_matches("0x") { "c0000005" => ", unerlaubter Speicherzugriff", "c0000409" => ", vom Programm selbst abgebrochen", "e0434352" => ", Fehler in einem .NET-Programm", "c0000135" => ", eine Datei fehlt", _ => "" }),
                            "haenger" => "Hat nicht mehr reagiert und wurde beendet".into(),
                            _ => e.m.clone().unwrap_or_default(),
                        };
                        r.col(|ui| { ui.add(Label::new(&t).truncate()).on_hover_text(&t); });
                    }));
            }
            _ => {
                self.pkt.pruef();
                if self.pkt.nie() || (self.pkt_lief && frei) { self.pkt_lief = false; self.pkt.start(|_| punkte()); }
                ui.horizontal(|ui| {
                    if haupt_an(ui, frei, "Punkt jetzt anlegen").clicked() { self.pkt_lief = g.befehl("Wiederherstellungspunkt anlegen", vec![ps_schritt("Wiederherstellungspunkt anlegen", &punkt_skript("Rigly: von Hand"))]); }
                    if ui.button("Windows zurücksetzen auf …").on_hover_text("Öffnet den Assistenten von Windows").clicked() { let _ = still(sys32("rstrui.exe")).spawn(); }
                    if ui.add_enabled(frei, Button::new("Computerschutz für C: einschalten")).clicked() {
                        self.pkt_lief = true;
                        g.frag("Computerschutz einschalten?", "Windows belegt dafür einen kleinen Teil der Platte und kann danach auf frühere Stände zurück. Eigene Dateien sind davon nicht betroffen.", "Einschalten", false, |g| { g.befehl("Computerschutz einschalten", vec![ps_schritt("Computerschutz einschalten", "Enable-ComputerRestore -Drive 'C:\\';'Eingeschaltet.'")]); });
                    }
                    if self.pkt.laeuft() { ui.spinner(); }
                });
                if let Some(f) = &self.pkt.fehler { fehler(ui, f); }
                let v = self.pkt.da.clone().unwrap_or_default();
                if self.pkt.da.is_some() && v.is_empty() { hinweis(ui, MITTEL, "Es gibt keine Wiederherstellungspunkte. Vielleicht ist der Computerschutz ausgeschaltet."); }
                egui_tabelle(ui, "pkt", &[Column::initial(80.0), Column::initial(160.0), Column::remainder()])
                    .header(26.0, |mut h| for t in ["Nr.", "Wann", "Beschreibung"] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
                    .body(|b| b.rows(28.0, v.len(), |mut r| { let p = &v[r.index()]; r.col(|ui| { ui.label(p.nr.to_string()); }); r.col(|ui| { ui.label(&p.zeit); }); r.col(|ui| { ui.label(&p.name); }); }));
            }
        }
    }
    pub fn entruempeln(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Entrümpeln", "Werbung, Datensammeln und Ballast abschalten. Jeder Schalter stellt beim Ausschalten den alten Zustand wieder her.");
        let v = self.tw.get_or_insert_with(|| TW.iter().map(|t| tw_wert(t) == Some(t.an)).collect());
        let mut neu: Vec<(usize, bool)> = vec![];
        ui.horizontal(|ui| {
            let offen = TW.iter().zip(v.iter()).filter(|(t, a)| t.empf && !**a).count();
            if haupt_an(ui, offen > 0, &format!("{offen} empfohlene einschalten")).clicked() { neu = TW.iter().enumerate().filter(|(i, t)| t.empf && !v[*i]).map(|(i, _)| (i, true)).collect(); }
            if ui.button("Windows-Apps entfernen").clicked() { g.gehe = Some(crate::Seite::Programme); }
            leise(ui, "Manches wirkt erst nach dem nächsten Anmelden.");
        });
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for gr in ["Datenschutz", "Werbung", "Ballast", "Praktisch"] {
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(fett(gr, 16.0));
                    for (i, t) in TW.iter().enumerate().filter(|(_, t)| t.gr == gr) {
                        ui.horizontal(|ui| {
                            let mut a = v[i];
                            if schalter(ui, &mut a).changed() { neu.push((i, a)); }
                            ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 0.0; ui.label(t.t); let c = schwach(ui); ui.add(Label::new(RichText::new(t.i).size(12.5).color(c)).wrap()); });
                        });
                    }
                });
            }
        });
        if !neu.is_empty() {
            let f: Vec<String> = neu.iter().filter_map(|(i, a)| tw_setzen(&TW[*i], *a).err().map(|e| format!("{}: {e}", TW[*i].t))).collect();
            self.tw = None;
            if !f.is_empty() { g.sag(f.join("\n"), false); }
        }
    }
    fn fresser(&mut self, ui: &mut Ui, g: &mut Gemeinsam, d: &crate::live::Daten) {
        use crate::live::Art;
        self.fress.pruef();
        if !cfg!(feature = "demo") && !self.fress.laeuft() && (self.fress.nie() || g.zeit - self.fress_zeit > 10.0) { self.fress_zeit = g.zeit; let p = d.prozesse.clone(); self.fress.start(move |_| crate::strom::fresser(p)); }
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Akkufresser", 16.0));
            crate::s_live::strom_zeile(ui, d);
            if d.akku.is_some() && !d.bilanz.netz { if d.usb.is_empty() { leise(ui, "Tipp: Steck jetzt ein Handy an, dann zeigt Rigly nach etwa 30 Sekunden, wie viel es zieht."); } }
            else if d.akku.is_some() { leise(ui, "Was ein Gerät am USB-Anschluss zieht, kann Rigly nur im Akkubetrieb messen."); }
            let mut z = crate::live::gruppieren(&d.prozesse, &windir().to_string_lossy());
            z.retain(|z| z.watt.is_some_and(|w| w >= 0.1));
            z.sort_by(|a, b| b.watt.unwrap_or(0.0).total_cmp(&a.watt.unwrap_or(0.0)));
            let max = z.first().and_then(|z| z.watt).unwrap_or(1.0);
            for x in z.iter().take(5) {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(vec2(250.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(250.0);
                        g.sym.zeigen(ui, &x.haupt.exe.as_ref().map(|e| e.display().to_string()).unwrap_or_default(), &x.haupt.name, 18.0);
                        ui.add(Label::new(if x.art == Art::Windows { format!("{} (Windows)", x.haupt.name) } else { x.haupt.name.clone() }).truncate());
                    });
                    let c = akzent(ui);
                    balken(ui, x.watt.unwrap() / max, (ui.available_width() - 90.0).clamp(60.0, 380.0), 10.0, c);
                    ui.label(format!("{} W", zahl(x.watt.unwrap() as f64, 1)));
                });
            }
            let Some(f) = self.fress.da.clone() else { if let Some(e) = &self.fress.fehler { fehler(ui, e); } return };
            if f.karte.is_some() || !f.gpu.is_empty() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(fett("NVIDIA-Karte", 14.5));
                    match f.karte { Some(true) => marke(ui, "eingeschaltet", MITTEL), Some(false) => marke(ui, "schläft", GUT), None => {} }
                });
                if f.karte == Some(false) { leise(ui, "Die Karte ist ausgeschaltet und braucht praktisch keinen Strom."); }
                else if f.gpu.is_empty() { leise(ui, "Gerade benutzt kein Programm die Karte."); }
                else {
                    leise(ui, "Diese Programme benutzen die Karte und können sie im Akkubetrieb wach halten. „Sparsame Grafik“ stellt ein Programm in Windows auf die eingebaute Grafik um und wirkt nach seinem nächsten Start.");
                    for p in f.gpu.iter().take(12) {
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(vec2(250.0, 24.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(250.0); g.sym.zeigen(ui, &p.exe, &p.name, 18.0); ui.add(Label::new(&p.name).truncate()); });
                            ui.allocate_ui_with_layout(vec2(210.0, 24.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(210.0); leise(ui, format!("{:.0} MB{}", p.mb, if p.last >= 0.5 { format!(", arbeitet ({:.0} %)", p.last) } else { ", ruht".into() })); });
                            let win = p.exe.is_empty() || p.exe.to_lowercase().starts_with(&windir().to_string_lossy().to_lowercase());
                            if p.name.eq_ignore_ascii_case("dwm.exe") { leise(ui, "Windows-Oberfläche: Ein Bildschirm hängt an dieser Karte."); }
                            else if !win {
                                let an = crate::strom::sparsam(&p.exe);
                                if ui.button(if an { "Wieder automatisch" } else { "Sparsame Grafik" }).clicked() {
                                    match crate::strom::sparsam_setzen(&p.exe, !an) { Ok(_) => g.sag(format!("{} nutzt ab dem nächsten Start {}.", p.name, if an { "wieder die Karte, die Windows wählt" } else { "die sparsame Grafik" }), true), Err(e) => g.sag(e, false) }
                                }
                                if an { marke(ui, "sparsam ab nächstem Start", GUT); }
                            }
                        });
                    }
                }
            }
            ui.add_space(6.0);
            ui.label(fett("Verhindert Standby oder dunklen Bildschirm", 14.5));
            if f.sperren.is_empty() { leise(ui, "Nichts. Der Laptop darf von selbst schlafen gehen."); }
            for s in &f.sperren { ui.horizontal(|ui| { marke(ui, &s.art, MITTEL); ui.label(&s.wer); leise(ui, &s.grund); }); }
        });
    }
    pub fn energie(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Akku & Energie", "Wie viel Watt hereinkommen, wie viel der Laptop braucht und wie es dem Akku geht.");
        self.modus_karte(ui, g);
        let d = sperre(&g.live.d).clone();
        match &d.akku {
            None => hinweis(ui, BLAU, "In diesem Rechner steckt kein Akku."),
            Some(a) => {
                let ak = akzent(ui);
                let b = d.bilanz;
                karte(ui, |ui| {
                    ui.set_width(ui.available_width());
                    fluss(ui, &b, a.prozent);
                    let max = d.v.eingang.iter().chain(&d.v.verbrauch).chain(&d.v.laden).copied().fold(20.0, f32::max);
                    kurve(ui, &[(&d.v.eingang, BLAU), (&d.v.verbrauch, ak), (&d.v.laden, GUT)], max, vec2(ui.available_width(), 100.0));
                    ui.horizontal_wrapped(|ui| {
                        for (c, t) in [(BLAU, "Eingang vom Netzteil"), (ak, "Verbrauch Laptop"), (GUT, "in den Akku")] { let (r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover()); ui.painter().circle_filled(r.center(), 4.5, c); ui.label(RichText::new(t).size(12.5)); ui.add_space(8.0); }
                        leise(ui, format!("letzte 2 Minuten, bis {max:.0} W"));
                    });
                    if b.netz && b.verbrauch.is_none() {
                        hinweis(ui, MITTEL, "Die Ladeleistung ist gemessen. Für Verbrauch und Eingangsleistung fehlt Rigly noch die CPU-Leistung, dafür braucht es den Sensortreiber.");
                        if ui.button("Zum Sensortreiber").clicked() { g.gehe = Some(crate::Seite::Sensoren); }
                    } else if b.netz && !b.gelernt {
                        hinweis(ui, BLAU, "Verbrauch und Eingang sind noch grob geschätzt. Steck den Laptop einmal für etwa 2 Minuten ab, während Rigly läuft: Dann misst Rigly den echten Verbrauch und schätzt am Netzteil deutlich genauer.");
                    } else if b.netz {
                        leise(ui, "Laden ist gemessen. Den Verbrauch am Netzteil rechnet Rigly aus CPU, Grafikkarte und dem, was es im Akkubetrieb für den Rest gemessen hat. Eingang = Verbrauch + Laden, ohne die Verluste im Netzteil.");
                    } else {
                        leise(ui, "Im Akkubetrieb ist der Verbrauch gemessen. Rigly lernt dabei mit, um ihn auch am Netzteil schätzen zu können.");
                    }
                });
                ui.columns(2, |c| {
                    karte(&mut c[0], |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(fett("Ladestand", 16.0));
                        ui.horizontal(|ui| {
                            ring(ui, a.prozent / 100.0, 92.0, if a.prozent < 15.0 { SCHLECHT } else if a.prozent < 30.0 { MITTEL } else { GUT }, &format!("{:.0} %", a.prozent));
                            ui.vertical(|ui| {
                                ui.add_space(14.0);
                                let w = b.laden - b.entladen;
                                ui.label(fett(if w > 0.1 { "Lädt" } else if w < -0.1 { "Entlädt" } else { "Am Netz, lädt nicht" }, 15.0));
                                let inhalt = a.jetzt_wh * a.prozent / 100.0;
                                let std = if w < -0.5 { inhalt / -w } else if w > 0.5 { (a.jetzt_wh - inhalt) / w } else { 0.0 };
                                if std > 0.02 && std < 48.0 { leise(ui, format!("noch etwa {} Std. {} Min.{}", std as u32, (std.fract() * 60.0) as u32, if w > 0.0 { " bis voll" } else { "" })); }
                                if a.jetzt_wh > 0.0 { leise(ui, format!("{} von {} Wh", zahl(inhalt as f64, 1), zahl(a.jetzt_wh as f64, 1))); }
                            });
                        });
                    });
                    karte(&mut c[1], |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(fett("Zustand", 16.0));
                        let h = if a.neu_wh > 0.0 { a.jetzt_wh / a.neu_wh } else { 0.0 };
                        if h > 0.0 {
                            ui.horizontal(|ui| { ui.label("Kapazität gegenüber neu"); ui.label(fett(format!("{:.0} %", h * 100.0), 16.0)); });
                            balken(ui, h, ui.available_width(), 10.0, if h < 0.6 { SCHLECHT } else if h < 0.75 { MITTEL } else { GUT });
                            zeile(ui, "Volle Ladung", format!("{} Wh, neu waren es {} Wh", zahl(a.jetzt_wh as f64, 1), zahl(a.neu_wh as f64, 1)));
                        }
                        zeile(ui, "Ladezyklen", a.zyklen.map(|z| z.to_string()).unwrap_or("gibt der Laptop nicht aus".into()));
                        if let Some(v) = a.volt { zeile(ui, "Spannung", format!("{} V", zahl(v as f64, 2))); }
                        ui.add_space(4.0);
                        if ui.horizontal(|ui| ui.button("Akkubericht von Windows öffnen").on_hover_text("Verlauf der Kapazität und Nutzung").clicked()).inner {
                            let z = daten().join("Akkubericht.html");
                            match still(sys32("powercfg.exe")).arg("/batteryreport").arg("/output").arg(&z).output() { Ok(o) if o.status.success() => oeffnen(z), _ => g.sag("Windows konnte keinen Akkubericht erstellen.", false) }
                        }
                    });
                });
            }
        }
        self.fresser(ui, g, &d);
    }
    fn modus_karte(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        self.modus.pruef();
        if self.modus.nie() { self.modus.start(|_| crate::modus::stand()); }
        if let Some(r) = self.modus_job.as_ref().and_then(|j| j.fertig()) {
            self.modus_job = None;
            match r { Ok((s, h)) => { self.modus.da = Some(s); if let Some(h) = h { g.sag(h, false); } } Err(e) => { g.sag(e, false); self.modus.start(|_| crate::modus::stand()); } }
        }
        let ist = self.modus.da.map(|s| s.windows);
        let len = self.modus.da.and_then(|s| s.lenovo);
        let mut neu = None;
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(fett("Leistung", 16.0)); if self.modus_job.is_some() || self.modus.laeuft() { ui.spinner(); } });
            let b = spaltenbreite(ui, 3);
            ui.horizontal(|ui| for (i, (s, t, u, w)) in [(Sym::Blatt, "Energie sparen", "Leise und kühl, der Akku hält am längsten.", "Gut für unterwegs"), (Sym::Waage, "Ausbalanciert", "Schnell, wenn es nötig ist, sonst sparsam.", "Gut für jeden Tag"), (Sym::Blitz, "Volle Leistung", "Der Laptop gibt alles, der Lüfter wird lauter.", "Am besten am Netzteil")].into_iter().enumerate() {
                let an = ist == Some(i as u8);
                let a = wahlkarte(ui, an, None, vec2(b, 132.0), |ui| {
                    ui.horizontal(|ui| { let c = akzent(ui); sym_ui(ui, s, 24.0, c); if an { ui.with_layout(Layout::right_to_left(Align::Center), |ui| marke(ui, "aktiv", c)); } });
                    ui.label(fett(t, 15.5));
                    leise(ui, u);
                    ui.label(RichText::new(w).size(12.5));
                });
                // auch der aktive Modus lässt sich anklicken, wenn Lenovo noch auf einer anderen Stufe steht
                let anders = len.is_some_and(|l| l.stufe != i as u32 + 1 && (i != 2 || l.netz));
                if a.clicked() && (!an || anders) && self.modus_job.is_none() { neu = Some(i as u8); }
            });
            let (n, p) = self.hersteller.get_or_insert_with(crate::modus::hersteller).clone();
            leise(ui, match p {
                Some(_) if len.is_some() => { let l = len.unwrap(); format!("Rigly schaltet Windows und die Lüfterstufe von {n} gemeinsam um. Lenovo steht gerade auf „{}“.{}", crate::modus::stufe_name(l.stufe), if l.netz { "" } else { " Die Stufe „Leistung“ geht nur mit angestecktem Netzteil." }) }
                Some(p) => format!("Rigly schaltet den Leistungsmodus von Windows. {n} hat zusätzlich eigene Stufen für Lüfter und Höchstleistung. Die stellst du in {p} ein."),
                None => "Rigly schaltet den Leistungsmodus von Windows.".into(),
            });
            ui.horizontal(|ui| {
                if ui.button("Erweiterte Einstellungen").clicked() { let _ = still(sys32("control.exe")).arg("powercfg.cpl,,3").spawn(); }
                if ui.button("Windows-Energieeinstellungen").clicked() { oeffnen("ms-settings:powersleep"); }
            });
        });
        if let Some(m) = neu { self.modus_job = Some({ let l = len.is_some(); Job::start(move |_| crate::modus::alles_setzen(m, l)) }); }
    }
}

/// Netzteil → Laptop ↔ Akku mit den Watt dazwischen
fn fluss(ui: &mut Ui, b: &crate::leistung::Bilanz, prozent: f32) {
    use crate::uebersicht::{ca, watt};
    let ak = akzent(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.0), Sense::hover());
    let kb = (r.width() * 0.24).min(230.0);
    let p = ui.painter().clone();
    let text = ui.visuals().override_text_color.unwrap();
    let leer = schwach(ui);
    let hg = ui.visuals().extreme_bg_color;
    let kasten = |x: f32, s: Sym, t: &str, w: String, u: &str, c: Color32| {
        let k = Rect::from_min_size(pos2(x, r.top() + 4.0), vec2(kb, 110.0));
        p.rect(k, 11.0, hg, Stroke::new(1.5, c), StrokeKind::Inside);
        symbol(&p, Rect::from_center_size(k.center_top() + vec2(0.0, 20.0), Vec2::splat(20.0)), s, c);
        p.text(k.center_top() + vec2(0.0, 43.0), Align2::CENTER_CENTER, t, FontId::proportional(13.5), leer);
        p.text(k.center_top() + vec2(0.0, 68.0), Align2::CENTER_CENTER, w, FontId::new(24.0, FontFamily::Name("fett".into())), text);
        p.text(k.center_top() + vec2(0.0, 94.0), Align2::CENTER_CENTER, u, FontId::proportional(12.0), leer);
        k
    };
    let aus = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let m = r.center().x - kb / 2.0;
    let n = kasten(r.left(), Sym::Blitz, "Eingang vom Netzteil", if b.netz { ca(b.eingang, false) } else { "0 W".into() }, if !b.netz { "nicht angesteckt" } else if b.eingang.is_some() { "berechnet" } else { "noch nicht bekannt" }, if b.netz { BLAU } else { aus });
    let l = kasten(m, Sym::Chip, "Laptop verbraucht", ca(b.verbrauch, b.genau), if b.genau { "gemessen" } else if b.verbrauch.is_none() { "noch nicht bekannt" } else if b.gelernt { "geschätzt" } else { "grob geschätzt" }, ak);
    let laedt = b.laden > 0.1;
    let gibt = b.entladen > 0.1;
    let a = kasten(r.right() - kb, Sym::Akku, if laedt { "Akku wird geladen mit" } else if gibt { "Akku liefert" } else { "Akku" }, if laedt { watt(b.laden) } else if gibt { watt(b.entladen) } else { "0 W".into() }, &format!("gemessen · {prozent:.0} % voll"), if laedt { GUT } else if gibt { MITTEL } else { aus });
    // laufende Punkte zeigen die Richtung
    let t = (ui.input(|i| i.time) * 0.6).fract() as f32;
    let pfeil = |x0: f32, x1: f32, an: bool, c: Color32| {
        let (y, c) = (r.center().y, if an { c } else { aus });
        p.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(2.0, c.gamma_multiply(if an { 0.55 } else { 1.0 })));
        if !an { return; }
        let s = (x1 - x0).signum();
        p.add(Shape::convex_polygon(vec![pos2(x1, y), pos2(x1 - s * 9.0, y - 6.0), pos2(x1 - s * 9.0, y + 6.0)], c, Stroke::NONE));
        for k in 0..3 { let q = (t + k as f32 / 3.0).fract(); p.circle_filled(pos2(x0 + (x1 - x0) * q, y), 3.0, c); }
    };
    pfeil(n.right() + 5.0, l.left() - 5.0, b.netz, BLAU);
    if gibt { pfeil(a.left() - 5.0, l.right() + 5.0, true, MITTEL); } else { pfeil(l.right() + 5.0, a.left() - 5.0, laedt, GUT); }
    if b.netz || gibt { ui.ctx().request_repaint_after(std::time::Duration::from_millis(66)); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plaene_deutsch_und_englisch() {
        let t = "\nBestehende Energieschemen (* Aktiv)\n-----------------------------------\nGUID des Energieschemas: 381b4222-f694-41f0-9685-ff5bb260df2e  (Ausbalanciert) *\nPower Scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (High performance)\n";
        assert_eq!(plaene_lesen(t), [Plan { id: "381b4222-f694-41f0-9685-ff5bb260df2e".into(), name: "Ausbalanciert".into(), an: true }, Plan { id: "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".into(), name: "High performance".into(), an: false }]);
    }
    #[test]
    fn punkt_ueberspringen() {
        let lauf = |f: Fortschritt| { let t = std::time::Instant::now(); (punkt_mit("Start-Sleep 30", &f), t.elapsed().as_secs()) };
        let (a, b) = (Fortschritt::neu(), Fortschritt::neu());
        let a2 = a.clone();
        b.stopp.store(true, std::sync::atomic::Ordering::Relaxed);
        std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(400)); if let Some(k) = sperre(&a2.knopf).as_mut() { k.1 = true; } });
        let (r, t) = lauf(a);
        assert!(r.is_ok() && t < 10, "überspringen: {r:?} nach {t} s");
        let (r, t) = lauf(b);
        assert!(r.is_err() && t < 10, "abbrechen: {r:?} nach {t} s");
    }
    #[test]
    fn codes() {
        assert_eq!(stoppcode("0x0000009f (0x0000000000000003, 0xffff, 0x1, 0x2)").0, 0x9F);
        assert_eq!(stoppcode("0x00000000").0, 0);
        assert_eq!(stoppcode("").0, 0);
    }
    #[test]
    fn schalter_stellt_alten_zustand_her() {
        const T: Tw = Tw { gr: "", t: "Test", i: "", w: Wurzel::Hkcu, p: r"SOFTWARE\RiglyTw", n: "x", an: 0, empf: false };
        let k = windows_registry::CURRENT_USER.create(T.p).unwrap();
        // vorher nicht vorhanden
        tw_setzen(&T, true).unwrap();
        assert_eq!(tw_wert(&T), Some(0));
        tw_setzen(&T, false).unwrap();
        assert_eq!(tw_wert(&T), None);
        // vorher eigener Wert, zweimal einschalten darf ihn nicht vergessen
        k.set_u32("x", 5).unwrap();
        tw_setzen(&T, true).unwrap();
        tw_setzen(&T, true).unwrap();
        tw_setzen(&T, false).unwrap();
        assert_eq!(tw_wert(&T), Some(5));
        windows_registry::CURRENT_USER.remove_tree(T.p).unwrap();
    }
    #[test]
    fn verbindungen_lesen() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        let _c = std::net::TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let v = verbindungen().unwrap();
        assert!(v.iter().any(|x| x.hier == format!("127.0.0.1:{p}")) && v.iter().any(|x| x.fern == format!("127.0.0.1:{p}") && x.zustand == "verbunden"), "{v:?}");
    }
    #[test]
    fn alle_skripte() {
        let _ = (punkte(), ereignisse(), hardware_laden());
        ps_schritt("p", &punkt_skript("Rigly: vor O'Neil’s Tool"));
        crate::start::skripte();
        crate::updates::skripte();
        crate::programme::skripte();
    }
    /// Fragt alles einmal auf einem echten Windows ab (läuft beim Bau auf GitHub).
    #[test]
    #[ignore]
    fn echtes_windows() {
        let mut v = crate::tests_hw::echt();
        v.extend(crate::modus::echt());
        v.extend(crate::speed::echt());
        v.extend(crate::frost::echt());
        v.extend(crate::platten::echt());
        v.extend(crate::treiber::echt());
        v.extend(crate::jagd::echt());
        v.extend(crate::programme::echt());
        v.extend(crate::aufraeumen::echt());
        v.push(("Hardware", hardware_laden().map(|h| format!("{:?}", h.iter().map(|x| (&x.g, &x.z)).collect::<Vec<_>>()))));
        v.push(("Ereignisse", ereignisse().map(|e| format!("{} {:?}", e.len(), e.first().map(|x| (&x.t, &x.a, &x.p, &x.c))))));
        v.push(("Energiepläne", plaene().and_then(|p| if p.is_empty() { Err("keine".into()) } else { Ok(format!("{p:?}")) })));
        v.push(("Wiederherstellung", punkte().map(|p| p.len().to_string())));
        let mut cpu = crate::hw::CpuLast::neu();
        std::thread::sleep(std::time::Duration::from_secs(1));
        let c = cpu.lesen();
        v.push(("CPU", if c.1.is_empty() { Err("keine Kerne".into()) } else { Ok(format!("{c:?}, Takt {:?}", crate::hw::takt())) }));
        v.push(("Grafikkarten", Ok(format!("{:?} {:?}", crate::hw::karten(), crate::hw::GpuMesser::neu().lesen(&crate::hw::PdhGpu::neu().lesen().1).iter().map(|g| (g.name.clone(), g.last, g.temp)).collect::<Vec<_>>()))));
        v.push(("Energiezähler", Ok(format!("{:?}", crate::hw::Energiezaehler::neu().cpu()))));
        v.push(("Laufwerke", Ok(format!("{:?}", crate::hw::ssds().iter().map(|s| (s.name.clone(), s.art.clone(), gr(s.groesse), s.gesund)).collect::<Vec<_>>()))));
        v.push(("Volumen", Ok(format!("{:?}", crate::live::volumen().iter().map(|s| (s.pfad.clone(), gr(s.frei))).collect::<Vec<_>>()))));
        v.extend(crate::strom::echt());
        v.extend(crate::gpu::echt());
        v.extend(crate::updates::echt());
        let mut schlecht = vec![];
        for (n, r) in v {
            match r { Ok(t) => println!("OK     {n}: {}", t.chars().take(700).collect::<String>()), Err(e) => { println!("FEHLER {n}: {e}"); schlecht.push(n); } }
        }
        // winget und Windows Update gibt es auf dem Testrechner nicht immer
        schlecht.retain(|n| !["winget", "Treibersuche"].contains(n));
        assert!(schlecht.is_empty(), "{schlecht:?}");
    }
}
