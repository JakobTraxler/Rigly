//! Datenträgerverwaltung: ansehen, prüfen, einteilen, formatieren, löschen.
//! Schutz: Laufwerke mit Windows sind immer gesperrt. Vor jedem Eingriff wird geprüft, ob unter der Nummer noch dasselbe Laufwerk steckt.
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Teil { pub nr: u32, pub buchstabe: Option<String>, pub ab: u64, pub groesse: u64, pub art: Option<String>, pub fs: Option<String>, pub name: Option<String>, pub frei: Option<u64>, pub system: bool }
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct Platte { pub nr: u32, pub name: Option<String>, pub serie: Option<String>, pub kennung: Option<String>, pub groesse: u64, pub bus: Option<String>, pub stil: Option<String>, pub medium: Option<String>, pub zustand: Option<String>, pub wechsel: bool, pub boot: bool, pub offline: bool, pub schreibschutz: bool, pub teile: Vec<Teil> }
fn t(x: &Option<String>) -> &str { x.as_deref().unwrap_or("").trim() }
impl Platte {
    pub fn name(&self) -> String { let n = t(&self.name).trim_end_matches(" USB Device").to_string(); if n.is_empty() { format!("Datenträger {}", self.nr) } else { n } }
    fn extern_(&self) -> bool { matches!(t(&self.bus), "USB" | "SD" | "MMC" | "File Backed Virtual" | "1394") }
    /// Hier läuft Windows: nie anfassen
    pub fn gesperrt(&self) -> bool {
        let sys = env("SystemDrive").to_string_lossy().trim_end_matches(':').to_uppercase();
        self.boot || self.teile.iter().any(|x| x.system || t(&x.buchstabe).eq_ignore_ascii_case(&sys) || t(&x.buchstabe).eq_ignore_ascii_case("C")) || !cfg!(feature = "demo") && system_nummern().is_none_or(|v| v.contains(&self.nr))
    }
    pub fn bild(&self) -> Bild {
        match t(&self.bus) { "NVMe" => Bild::Nvme, "SD" | "MMC" => Bild::Sd, "USB" if self.wechsel => if self.name().to_lowercase().contains("sd") && self.name().to_lowercase().contains("card") { Bild::Sd } else { Bild::Stick }, _ => if t(&self.medium) == "HDD" { Bild::Hdd } else if t(&self.bus) == "USB" && t(&self.medium) != "SSD" && self.groesse < 300_000_000_000 { Bild::Stick } else { Bild::Ssd } }
    }
    fn beschreibung(&self) -> String { format!("{}, {}", match t(&self.bus) { "File Backed Virtual" => "virtuell", "" => "unbekannt", x => x }, gr_dez(self.groesse)) }
    fn gleich(&self, o: &Platte) -> bool { self.nr == o.nr && self.groesse == o.groesse && self.name == o.name && self.serie == o.serie && self.kennung == o.kennung }
    /// Partitionen und Lücken in ihrer Reihenfolge auf dem Laufwerk
    fn bereiche(&self) -> Vec<(Option<usize>, u64, u64)> {
        let (mut v, mut ab) = (vec![], 0u64);
        let mut i: Vec<usize> = (0..self.teile.len()).collect();
        i.sort_by_key(|x| self.teile[*x].ab);
        for x in i { let p = &self.teile[x]; if p.ab > ab + 8_000_000 { v.push((None, ab, p.ab - ab)); } v.push((Some(x), p.ab, p.groesse)); ab = p.ab + p.groesse; }
        if self.groesse > ab + 8_000_000 { v.push((None, ab, self.groesse - ab)); }
        v
    }
}
/// Auf welchen Laufwerken liegt C:? Direkt von Windows, unabhängig von PowerShell. None = nicht feststellbar, dann wird alles gesperrt.
pub fn system_nummern() -> Option<Vec<u32>> {
    static M: std::sync::OnceLock<Option<Vec<u32>>> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let d = env("SystemDrive").to_string_lossy().to_string();
        let h = crate::hw::geraet(&format!(r"\\.\{}", if d.is_empty() { "C:" } else { &d }), 0)?;
        let mut b = [0u8; 8 + 24 * 16];
        crate::hw::ioctl(&h, 0x560000, &[], &mut b)?; // IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS
        let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        (n > 0).then(|| (0..n.min(16)).map(|i| u32::from_le_bytes(b[8 + i * 24..12 + i * 24].try_into().unwrap())).collect())
    }).clone()
}
/// Laufwerksnummern hinter einem Buchstaben wie „C:\“
pub fn nummer_von(pfad: &str) -> Vec<u32> {
    let l = pfad.trim_end_matches('\\');
    if l.len() != 2 { return vec![]; }
    let Some(h) = crate::hw::geraet(&format!(r"\\.\{l}"), 0) else { return vec![] };
    let mut b = [0u8; 8 + 24 * 16];
    if crate::hw::ioctl(&h, 0x560000, &[], &mut b).is_none() { return vec![]; }
    let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
    (0..n.min(16)).map(|i| u32::from_le_bytes(b[8 + i * 24..12 + i * 24].try_into().unwrap())).collect()
}
pub fn laden() -> Erg<Vec<Platte>> {
    let mut v: Vec<Platte> = ps_json("$pd=@{};Get-PhysicalDisk -EA SilentlyContinue|%{$pd[\"$($_.DeviceId)\"]=$_};$wd=@{};Get-CimInstance Win32_DiskDrive|%{$wd[[int]$_.Index]=$_};\
        @(Get-Disk|Sort-Object Number|%{$d=$_;$p=$pd[\"$($d.Number)\"];[pscustomobject]@{nr=[int]$d.Number;name=\"$($d.FriendlyName)\";serie=\"$($d.SerialNumber)\";kennung=\"$($d.UniqueId)\";groesse=[uint64]$d.Size;bus=\"$($d.BusType)\";stil=\"$($d.PartitionStyle)\";medium=\"$($p.MediaType)\";zustand=\"$($d.HealthStatus)\";\
        wechsel=[bool](\"$($wd[[int]$d.Number].MediaType)\" -like 'Removable*');boot=[bool]($d.IsBoot -or $d.IsSystem);offline=[bool]$d.IsOffline;schreibschutz=[bool]$d.IsReadOnly;\
        teile=@(Get-Partition -DiskNumber $d.Number -EA SilentlyContinue|Sort-Object Offset|%{$q=$_;$w=$q|Get-Volume -EA SilentlyContinue;[pscustomobject]@{nr=[int]$q.PartitionNumber;buchstabe=$(if([int][char]$q.DriveLetter){\"$($q.DriveLetter)\"});ab=[uint64]$q.Offset;groesse=[uint64]$q.Size;art=\"$($q.Type)\";fs=$(if($w){\"$($w.FileSystemType)\"});name=$(if($w){\"$($w.FileSystemLabel)\"});frei=$(if($w){[uint64]$w.SizeRemaining});system=[bool]($q.IsBoot -or $q.IsSystem)}})}})|ConvertTo-Json -Depth 4 -Compress")?;
    v.retain(|p| p.groesse > 0);
    Ok(v)
}
/// Kurzer Fingerabdruck der angesteckten Laufwerke; ändert er sich, wird neu geladen
fn stand() -> String {
    (0..24).filter_map(|i| { let h = crate::hw::geraet(&format!(r"\\.\PhysicalDrive{i}"), 0)?; let mut b = [0u8; 32]; let n = crate::hw::ioctl(&h, 0x700A0, &[], &mut b[..32]).map(|_| u64::from_le_bytes(b[24..32].try_into().unwrap())).unwrap_or(0); Some(format!("{i}:{n}")) }).collect::<Vec<_>>().join(" ") + &format!(" {:x}", unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() })
}

// ------------------------------------------------------------------ Eingriffe
/// Prüfung am Anfang jedes Skripts: noch dasselbe Laufwerk, und garantiert keines mit Windows
fn wache(p: &Platte) -> String {
    format!("$d=Get-Disk -Number {} -EA Stop;if($d.IsBoot -or $d.IsSystem -or @(Get-Partition -DiskNumber {0} -EA SilentlyContinue|?{{$_.IsBoot -or $_.IsSystem -or \"$($_.DriveLetter):\" -eq $env:SystemDrive}}).Count -gt 0){{throw 'Auf diesem Laufwerk liegt Windows. Es wurde nichts verändert.'}};\
        if([uint64]$d.Size -ne {} -or \"$($d.UniqueId)\" -ne {} -or \"$($d.SerialNumber)\" -ne {} -or \"$($d.FriendlyName)\" -ne {}){{throw 'Unter dieser Nummer steckt jetzt ein anderes Laufwerk. Es wurde nichts verändert.'}};if($d.IsReadOnly){{throw 'Das Laufwerk ist schreibgeschützt.'}};",
        p.nr, p.groesse, ps_text(p.kennung.as_deref().unwrap_or("")), ps_text(p.serie.as_deref().unwrap_or("")), ps_text(p.name.as_deref().unwrap_or("")))
}
fn teilwache(x: &Teil) -> String { format!("$p=Get-Partition -DiskNumber $d.Number -PartitionNumber {} -EA Stop;if([uint64]$p.Offset -ne {} -or [uint64]$p.Size -ne {}){{throw 'Die Einteilung hat sich inzwischen geändert. Bitte neu laden.'}};", x.nr, x.ab, x.groesse) }
/// clean wie in Diskpart
fn leeren_ps(p: &Platte) -> String {
    format!("$f=[IO.Path]::GetTempFileName();Set-Content $f \"select disk {}`r`nclean\" -Encoding Ascii;$o=diskpart.exe /s $f;$c=$LASTEXITCODE;Remove-Item $f;if($c -ne 0){{Start-Sleep 2;try{{Clear-Disk -Number {0} -RemoveData -RemoveOEM -Confirm:$false -EA Stop}}catch{{throw (($o|?{{$_}})[-1])}}}};Update-Disk -Number {0} -EA SilentlyContinue;", p.nr)
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fs { Exfat, Ntfs, Fat32 }
impl Fs { fn name(self) -> &'static str { match self { Fs::Exfat => "exFAT", Fs::Ntfs => "NTFS", Fs::Fat32 => "FAT32" } } }
/// Bezeichnung auf das kürzen, was Windows erlaubt
fn label(n: &str, fs: Fs) -> String { n.trim().chars().filter(|c| !"*?/\\|.,;:+=<>[]\"".contains(*c) && !c.is_control()).take(if fs == Fs::Ntfs { 32 } else { 11 }).collect() }
/// Formatiert $p; danach steht der Buchstabe in $b. Große FAT32-Partitionen macht Rigly selbst, weil Windows bei 32 GB aufhört.
fn formatieren_ps(fs: Fs, name: &str, groesse: u64) -> String {
    let l = ps_text(&label(name, fs));
    if fs == Fs::Fat32 && groesse > 32 << 30 { return "'fat32';".into(); }
    format!("$p|Format-Volume -FileSystem {} -NewFileSystemLabel {l} -Confirm:$false -Force|Out-Null;", fs.name())
}
fn lauf(s: &str, f: &Fortschritt) -> Erg<String> { powershell_bis(s, || false).map(|x| x.unwrap_or_default()).map_err(|e| { f.sag(""); e.trim_start_matches("Fehler: ").to_string() }) }
/// Erneut lesen und sicherstellen, dass es noch dasselbe Laufwerk ist
fn dieselbe(p: &Platte) -> Erg<Platte> {
    let j = laden()?.into_iter().find(|x| x.nr == p.nr).ok_or("Das Laufwerk ist nicht mehr angesteckt.")?;
    if j.gesperrt() { return Err("Auf diesem Laufwerk liegt Windows. Es wurde nichts verändert.".into()); }
    if !j.gleich(p) { return Err("Unter dieser Nummer steckt jetzt ein anderes Laufwerk. Es wurde nichts verändert.".into()); }
    Ok(j)
}
#[derive(Clone, Debug, PartialEq)]
pub enum Tun {
    Leeren,
    Neu { fs: Fs, name: String, gpt: bool },
    Formatieren { teil: Teil, fs: Fs, name: String },
    Anlegen { groesse: u64, fs: Fs, name: String },
    Weg { teil: Teil },
    Groesse { teil: Teil, neu: u64 },
    Buchstabe { teil: Teil, neu: char },
    Nullen { pruefen: bool },
}
impl Tun {
    /// Gehen dabei Daten verloren?
    fn loescht(&self) -> bool { !matches!(self, Tun::Anlegen { .. } | Tun::Groesse { .. } | Tun::Buchstabe { .. }) }
}
pub fn ausfuehren(p: &Platte, was: &Tun, f: &Fortschritt) -> Erg<String> {
    f.sag("Das Laufwerk wird noch einmal geprüft …");
    let p = &dieselbe(p)?;
    log(&format!("Datenträger {} ({}, {}): {was:?}", p.nr, p.name(), gr_dez(p.groesse)));
    let w = wache(p);
    let fat = |teil: &Teil, name: &str| -> Erg<()> { f.sag("FAT32 wird angelegt …"); fat32(p, teil.nr, name) };
    let frisch = || -> Erg<Teil> { laden()?.into_iter().find(|x| x.nr == p.nr).and_then(|x| x.teile.into_iter().filter(|t_| t_.groesse > 8_000_000 && t(&t_.art) != "Reserved").max_by_key(|t_| t_.ab)).ok_or("Die neue Partition ist nicht zu finden.".into()) };
    let r = match was {
        Tun::Leeren => { f.sag("Alle Partitionen werden entfernt …"); lauf(&format!("{w}{}", leeren_ps(p)), f)?; "Das Laufwerk ist leer. Mit „Wie neu machen“ wird es wieder benutzbar.".to_string() }
        Tun::Neu { fs, name, gpt } => {
            f.sag("Das Laufwerk wird geleert und neu eingerichtet …");
            let stil = if *gpt { "GPT" } else { "MBR" };
            lauf(&format!("{w}{}$d=Get-Disk -Number {};if($d.PartitionStyle -eq 'RAW'){{Initialize-Disk -Number $d.Number -PartitionStyle {stil}}}elseif($d.PartitionStyle -ne '{stil}'){{Set-Disk -Number $d.Number -PartitionStyle {stil}}};$p=New-Partition -DiskNumber $d.Number -UseMaximumSize -AssignDriveLetter;Start-Sleep 1;{}", leeren_ps(p), p.nr, formatieren_ps(*fs, name, p.groesse)), f)?;
            if *fs == Fs::Fat32 && p.groesse > 32 << 30 { fat(&frisch()?, name)?; }
            "Fertig, das Laufwerk ist wie neu.".into()
        }
        Tun::Formatieren { teil, fs, name } => {
            f.sag("Formatieren …");
            lauf(&format!("{w}{}{}", teilwache(teil), formatieren_ps(*fs, name, teil.groesse)), f)?;
            if *fs == Fs::Fat32 && teil.groesse > 32 << 30 { fat(teil, name)?; }
            format!("Fertig, die Partition ist jetzt {}.", fs.name())
        }
        Tun::Anlegen { groesse, fs, name } => {
            f.sag("Partition wird angelegt …");
            let g = if *groesse == 0 { "-UseMaximumSize".to_string() } else { format!("-Size {}", groesse / 1048576 * 1048576) };
            let ziel = if *groesse == 0 { p.bereiche().iter().filter(|b| b.0.is_none()).map(|b| b.2).max().unwrap_or(0) } else { *groesse };
            let r = lauf(&format!("{w}if($d.PartitionStyle -eq 'RAW'){{Initialize-Disk -Number $d.Number -PartitionStyle {}}};$p=New-Partition -DiskNumber $d.Number {g} -AssignDriveLetter;Start-Sleep 1;{}\"nr=$($p.PartitionNumber)\"", if p.groesse > 2_000_000_000_000 || !p.wechsel { "GPT" } else { "MBR" }, formatieren_ps(*fs, name, ziel)), f)?;
            if *fs == Fs::Fat32 && ziel > 32 << 30 { let nr: u32 = r.rsplit("nr=").next().and_then(|x| x.trim().parse().ok()).ok_or("Die neue Partition ist nicht zu finden.")?; fat32(p, nr, name)?; }
            "Partition ist angelegt.".into()
        }
        Tun::Weg { teil } => { f.sag("Partition wird gelöscht …"); lauf(&format!("{w}{}$p|Remove-Partition -Confirm:$false;", teilwache(teil)), f)?; "Partition ist gelöscht.".into() }
        Tun::Groesse { teil, neu } => { f.sag("Größe wird geändert. Bitte nicht abstecken …"); lauf(&format!("{w}{}$s=$p|Get-PartitionSupportedSize;$n=[uint64]{};if($n -gt $s.SizeMax){{$n=$s.SizeMax}};if($n -lt $s.SizeMin){{throw 'So klein geht es nicht, dort liegen noch Daten.'}};$p|Resize-Partition -Size $n;", teilwache(teil), neu / 1048576 * 1048576), f)?; "Größe ist geändert.".into() }
        Tun::Buchstabe { teil, neu } => { if !neu.is_ascii_uppercase() { return Err("Ungültiger Buchstabe".into()); } lauf(&format!("{w}{}$p|Set-Partition -NewDriveLetter {neu};", teilwache(teil)), f)?; format!("Der Buchstabe ist jetzt {neu}:.") }
        Tun::Nullen { pruefen } => nullen(p, *pruefen, f)?,
    };
    log(&format!("Datenträger {}: {r}", p.nr));
    Ok(r)
}
/// Rohzugriff auf ein Laufwerk, nur nach nochmaliger Prüfung direkt bei Windows
fn roh(p: &Platte, schreiben: bool) -> Erg<std::fs::File> {
    if system_nummern().is_none_or(|v| v.contains(&p.nr)) && schreiben { return Err("Auf diesem Laufwerk liegt Windows. Es wurde nichts verändert.".into()); }
    let d = std::fs::OpenOptions::new().read(true).write(schreiben).share_mode(3).custom_flags(0x2000_0000 | 0x8000_0000).open(format!(r"\\.\PhysicalDrive{}", p.nr)).map_err(|e| format!("Das Laufwerk lässt sich nicht öffnen: {e}"))?;
    let g = groesse_von(&d).unwrap_or(0);
    if g != p.groesse { return Err(format!("Das Laufwerk meldet eine andere Größe als vorher ({} statt {}). Es wurde nichts verändert.", gr_dez(g), gr_dez(p.groesse))); }
    Ok(d)
}
fn ioctl_datei(d: &std::fs::File, code: u32, aus: &mut [u8]) -> Option<usize> {
    use std::os::windows::io::AsRawHandle;
    let mut n = 0;
    unsafe { windows::Win32::System::IO::DeviceIoControl(windows::Win32::Foundation::HANDLE(d.as_raw_handle()), code, None, 0, (!aus.is_empty()).then_some(aus.as_mut_ptr() as _), aus.len() as u32, Some(&mut n), None) }.ok()?;
    Some(n as usize)
}
fn groesse_von(d: &std::fs::File) -> Option<u64> { let mut b = [0u8; 8]; ioctl_datei(d, 0x7405C, &mut b)?; Some(u64::from_le_bytes(b)) }
const BLOCK: usize = 4 << 20;
fn dauer(s: f64) -> String { if s < 90.0 { format!("{s:.0} Sekunden") } else if s < 5400.0 { format!("{:.0} Minuten", s / 60.0) } else { format!("{} Stunden", zahl(s / 3600.0, 1)) } }
/// Alles mit Nullen beschreiben, auf Wunsch danach zurücklesen
fn nullen(p: &Platte, pruefen: bool, f: &Fortschritt) -> Erg<String> {
    f.sag("Alle Partitionen werden entfernt …");
    // Ohne Partitionen lässt Windows das Überschreiben überall zu
    lauf(&format!("{}{}", wache(p), leeren_ps(p)), f)?;
    std::thread::sleep(std::time::Duration::from_secs(1));
    let mut d = roh(p, true)?;
    let mut puf = crate::tests_hw::Puffer::neu(BLOCK, 1);
    let mut weise = "mit Nullen überschrieben";
    let mut fertig = false;
    if t(&p.bus) == "NVMe" {
        f.sag("Löschbefehl der SSD wird versucht …");
        if ioctl_datei(&d, 0x2D9640, &mut []).is_some() { // IOCTL_STORAGE_REINITIALIZE_MEDIA
            std::thread::sleep(std::time::Duration::from_secs(3));
            d = roh(p, true)?;
            // Dem Befehl nicht blind glauben: Stichproben müssen leer sein
            fertig = (0..400u64).all(|i| { let o = p.groesse / 400 * i / BLOCK as u64 * BLOCK as u64; d.seek_read(&mut puf.alles()[..65536], o).is_ok() && { let b = &puf.alles()[..65536]; b.iter().all(|x| *x == b[0]) } });
            if fertig { weise = "mit dem eingebauten Löschbefehl der SSD gelöscht"; }
        }
        log(if fertig { "SSD-Löschbefehl hat gewirkt" } else { "SSD lässt ihren Löschbefehl nicht zu, es wird überschrieben" });
    }
    let start = Instant::now();
    let mut schlecht: Vec<u64> = vec![];
    let teile = if pruefen { 2.0 } else { 1.0 };
    let mut durch = |lesen: bool, puf: &mut crate::tests_hw::Puffer| -> Erg<()> {
        if !lesen { puf.alles().fill(0); }
        let mut o = 0u64;
        while o < p.groesse {
            if f.ab() { return Err(format!("Abgebrochen bei {:.0} %. Das Laufwerk ist jetzt leer, aber nicht vollständig {}.", o as f64 / p.groesse as f64 * 100.0, if lesen { "geprüft" } else { "überschrieben" })); }
            let n = (BLOCK as u64).min(p.groesse - o) as usize;
            let gut = if lesen { d.seek_read(&mut puf.alles()[..n], o).is_ok_and(|k| k == n) && puf.alles()[..n].iter().all(|x| *x == 0) } else { d.seek_write(&puf.alles()[..n], o).is_ok_and(|k| k == n) };
            if !gut {
                // Nach dem Abstecken scheitert alles: dann nicht weiterzählen
                if groesse_von(&d) != Some(p.groesse) { return Err("Das Laufwerk wurde getrennt.".into()); }
                for k in (0..n).step_by(65536) { let m = 65536.min(n - k); let ok = if lesen { d.seek_read(&mut puf.alles()[..m], o + k as u64).is_ok_and(|x| x == m) && puf.alles()[..m].iter().all(|x| *x == 0) } else { d.seek_write(&puf.alles()[k..k + m], o + k as u64).is_ok_and(|x| x == m) }; if !ok { schlecht.push(o + k as u64); } }
                if schlecht.len() > 5000 { return Err("Zu viele defekte Stellen. Das Laufwerk ist kaputt.".into()); }
            }
            o += n as u64;
            let a = (if lesen { p.groesse + o } else { o }) as f64 / (p.groesse as f64 * teile);
            f.anteil(a as f32);
            let s = start.elapsed().as_secs_f64();
            f.sag(format!("{} {} von {} · {:.0} MB/s · noch etwa {}{}", if lesen { "Prüfen:" } else { "Überschreiben:" }, gr_dez(o), gr_dez(p.groesse), (p.groesse as f64 * teile * a) / s.max(0.1) / 1e6, dauer(s / a.max(1e-6) * (1.0 - a)), if schlecht.is_empty() { String::new() } else { format!(" · {} defekte Stellen", schlecht.len()) }));
        }
        Ok(())
    };
    if !fertig { durch(false, &mut puf)?; let _ = d.sync_all(); }
    if pruefen && !fertig { durch(true, &mut puf)?; }
    drop(d);
    let _ = lauf(&format!("Update-Disk -Number {} -EA SilentlyContinue", p.nr), f);
    schlecht.dedup();
    if !schlecht.is_empty() { return Err(format!("{} Stellen ließen sich nicht {}. Diesem Laufwerk solltest du keine Daten mehr anvertrauen.", schlecht.len(), if pruefen { "richtig beschreiben oder lesen" } else { "beschreiben" })); }
    Ok(format!("Fertig nach {}: {} ist {weise}{}. Mit „Wie neu machen“ wird es wieder benutzbar.", dauer(start.elapsed().as_secs_f64()), p.name(), if pruefen && !fertig { " und fehlerfrei zurückgelesen" } else { "" }))
}

// ------------------------------------------------------------------ FAT32 über 32 GB
/// Verwaltungsbereich eines FAT32-Dateisystems: (Startsektoren, Sektoren je FAT, reservierte Sektoren, Sektoren je Cluster)
fn fat32_kopf(sektoren: u64, sektor: u32, versatz: u64, name: &str, nummer: u32) -> Erg<(Vec<u8>, u32, u32, u32)> {
    if sektoren > u32::MAX as u64 { return Err("FAT32 geht nur bis 2 TB. Nimm exFAT.".into()); }
    let gib = sektoren * sektor as u64 >> 30;
    let cl = (if gib < 8 { 4096 } else if gib < 16 { 8192 } else if gib < 32 { 16384 } else if gib <= 128 { 32768 } else { 65536u32 }).max(sektor) / sektor;
    // Datenbereich auf 1 MB ausrichten
    let mut res = 32u32;
    let fat = |res: u32| { let s = sektoren - res as u64; (s * 4 / (cl as u64 * sektor as u64 + 8)) as u32 + 2 };
    let mib = (1 << 20) / sektor;
    let mut fz = fat(res);
    res += (mib - (res + 2 * fz) % mib) % mib;
    if res > 0xFFFF { res = 32; }
    fz = fz.max(fat(res));
    let cluster = (sektoren - res as u64 - 2 * fz as u64) / cl as u64;
    if !(65525..0x0FFF_FFF5).contains(&cluster) { return Err("Diese Größe passt nicht zu FAT32.".into()); }
    if (cluster + 2) * 4 > fz as u64 * sektor as u64 { return Err("FAT32 lässt sich für diese Größe nicht berechnen.".into()); }
    let s = sektor as usize;
    let mut k = vec![0u8; s * 8];
    let mut l = [b' '; 11];
    for (i, c) in label(name, Fs::Fat32).to_uppercase().chars().map(|c| if c.is_ascii() { c as u8 } else { b'_' }).take(11).enumerate() { l[i] = c; }
    if l == [b' '; 11] { l = *b"NO NAME    "; }
    {
        let b = &mut k[..512];
        b[..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
        b[3..11].copy_from_slice(b"MSWIN4.1");
        b[11..13].copy_from_slice(&(sektor as u16).to_le_bytes());
        b[13] = cl as u8;
        b[14..16].copy_from_slice(&(res as u16).to_le_bytes());
        b[16] = 2;
        b[21] = 0xF8;
        b[24..26].copy_from_slice(&63u16.to_le_bytes());
        b[26..28].copy_from_slice(&255u16.to_le_bytes());
        b[28..32].copy_from_slice(&((versatz / sektor as u64) as u32).to_le_bytes());
        b[32..36].copy_from_slice(&(sektoren as u32).to_le_bytes());
        b[36..40].copy_from_slice(&fz.to_le_bytes());
        b[44..48].copy_from_slice(&2u32.to_le_bytes());
        b[48..50].copy_from_slice(&1u16.to_le_bytes());
        b[50..52].copy_from_slice(&6u16.to_le_bytes());
        b[64] = 0x80;
        b[66] = 0x29;
        b[67..71].copy_from_slice(&nummer.to_le_bytes());
        b[71..82].copy_from_slice(&l);
        b[82..90].copy_from_slice(b"FAT32   ");
        b[510..512].copy_from_slice(&[0x55, 0xAA]);
    }
    let i = &mut k[s..s + 512];
    i[..4].copy_from_slice(b"RRaA");
    i[484..488].copy_from_slice(b"rrAa");
    i[488..492].copy_from_slice(&((cluster - 1) as u32).to_le_bytes());
    i[492..496].copy_from_slice(&3u32.to_le_bytes());
    i[508..512].copy_from_slice(&[0, 0, 0x55, 0xAA]);
    k[2 * s + 508..2 * s + 512].copy_from_slice(&[0, 0, 0x55, 0xAA]);
    let (a, b) = k.split_at_mut(6 * s);
    b[..2 * s].copy_from_slice(&a[..2 * s]);
    Ok((k, fz, res, cl))
}
fn fat32(p: &Platte, nr: u32, name: &str) -> Erg<()> {
    // Partition frisch suchen und über ihren Volumenpfad ansprechen, nie über einen Buchstaben, der gewandert sein könnte
    let r = powershell_bis(&format!("{}$q=Get-Partition -DiskNumber {} -PartitionNumber {nr} -EA Stop;$v=@($q.AccessPaths|?{{$_ -like '\\\\?\\Volume*'}})[0];if(-not $v){{throw 'Windows findet das Volumen nicht.'}};\"$v|$($q.Size)|$($q.Offset)|$($d.LogicalSectorSize)\"", wache(p), p.nr), || false)?.unwrap_or_default();
    let v: Vec<&str> = r.trim().split('|').collect();
    let [pfad, g, ab, s] = v[..] else { return Err("Die Partition ist nicht lesbar.".into()) };
    let (g, ab, s): (u64, u64, u32) = (g.parse().map_err(txt)?, ab.parse().map_err(txt)?, s.parse().map_err(txt)?);
    if !(512..=4096).contains(&s) { return Err("Unbekannte Sektorgröße".into()); }
    let num = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() as u32;
    let (k, fz, res, cl) = fat32_kopf(g / s as u64, s, ab, name, num)?;
    let d = std::fs::OpenOptions::new().read(true).write(true).share_mode(3).open(pfad.trim_end_matches('\\')).map_err(|e| format!("Die Partition lässt sich nicht öffnen: {e}"))?;
    let mut ok = false;
    for _ in 0..20 { if ioctl_datei(&d, 0x90018, &mut []).is_some() { ok = true; break; } std::thread::sleep(std::time::Duration::from_millis(300)); } // FSCTL_LOCK_VOLUME
    if !ok { return Err("Die Partition wird gerade benutzt. Bitte Programme und Explorer-Fenster schließen.".into()); }
    let _ = ioctl_datei(&d, 0x90083, &mut []); // FSCTL_ALLOW_EXTENDED_DASD_IO
    let sb = s as u64;
    let null = vec![0u8; 1 << 20];
    let ende = (res as u64 + 2 * fz as u64 + cl as u64) * sb;
    let mut o = 0;
    while o < ende { let n = (ende - o).min(null.len() as u64) as usize; d.seek_write(&null[..n], o).map_err(|e| format!("Schreibfehler: {e}"))?; o += n as u64; }
    let mut kopf = k;
    kopf.resize(kopf.len().max(s as usize * 8), 0);
    let mut erste = vec![0u8; s as usize];
    for (i, w) in [0x0FFF_FFF8u32, 0x0FFF_FFFF, 0x0FFF_FFFF].iter().enumerate() { erste[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes()); }
    for i in 0..2u64 { d.seek_write(&erste, (res as u64 + i * fz as u64) * sb).map_err(txt)?; }
    let mut wurzel = vec![0u8; s as usize];
    if &kopf[71..82] != b"NO NAME    " { let l: [u8; 11] = kopf[71..82].try_into().unwrap(); wurzel[..11].copy_from_slice(&l); wurzel[11] = 8; }
    d.seek_write(&wurzel, (res as u64 + 2 * fz as u64) * sb).map_err(txt)?;
    d.seek_write(&kopf, 0).map_err(txt)?;
    d.sync_all().map_err(txt)?;
    let _ = ioctl_datei(&d, 0x90020, &mut []); // FSCTL_DISMOUNT_VOLUME
    let _ = ioctl_datei(&d, 0x9001C, &mut []); // FSCTL_UNLOCK_VOLUME
    Ok(())
}

// ------------------------------------------------------------------ Überprüfen (verändert nichts, außer bei „echte Größe“ freien Platz)
#[derive(Clone, Default)]
pub struct Befund { pub z: Vec<(u8, String, String)> }
pub fn ueberpruefen(p: &Platte, ganz: bool, f: &Fortschritt) -> Erg<Befund> {
    let mut b = Befund::default();
    f.sag("Zustand wird gelesen …");
    let s = crate::hw::ssds().into_iter().find(|s| s.nr == p.nr);
    let gut = t(&p.zustand).is_empty() || t(&p.zustand) == "Healthy";
    b.z.push((if gut && !s.as_ref().is_some_and(|s| s.warnung) { 0 } else { 2 }, "Zustand".into(), if gut { "Windows meldet das Laufwerk als gesund".into() } else { format!("Windows meldet: {}", t(&p.zustand)) }));
    if let Some(s) = &s {
        if let Some(g) = s.gesund { b.z.push((if g < 10.0 { 2 } else if g < 30.0 { 1 } else { 0 }, "Restlebensdauer".into(), format!("{g:.0} %"))); }
        if let Some(x) = s.temp { b.z.push((if x > 70.0 { 1 } else { 0 }, "Temperatur".into(), format!("{x:.0} °C"))); }
        if let Some(h) = s.stunden { b.z.push((0, "Betriebsstunden".into(), h.to_string())); }
        if let Some(n) = s.fehler.filter(|n| *n > 0) { b.z.push((1, "Defekte Stellen laut Laufwerk".into(), n.to_string())); }
    }
    for x in p.teile.iter().filter(|x| !t(&x.buchstabe).is_empty() && !t(&x.fs).is_empty() && t(&x.fs) != "Unknown") {
        if f.ab() { return Err("Abgebrochen.".into()); }
        let l = t(&x.buchstabe);
        f.sag(format!("Dateisystem {l}: wird geprüft …"));
        let mut c = still(sys32("chkdsk.exe"));
        c.arg(format!("{l}:"));
        if t(&x.fs) == "NTFS" { c.arg("/scan"); }
        let mut k = c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map_err(txt)?;
        let st = loop { if let Some(s) = k.try_wait().map_err(txt)? { break s.code().unwrap_or(-1); } if f.ab() { let _ = k.kill(); return Err("Abgebrochen.".into()); } std::thread::sleep(std::time::Duration::from_millis(200)); };
        b.z.push(match st { 0 => (0, format!("Dateisystem {l}:"), "keine Fehler".into()), 1..=3 => (2, format!("Dateisystem {l}:"), format!("Fehler gefunden. Reparieren in einer Eingabeaufforderung mit „chkdsk {l}: /f“")), c => (1, format!("Dateisystem {l}:"), format!("nicht prüfbar (Code {c})")) });
    }
    let d = roh(p, false)?;
    let mut puf = crate::tests_hw::Puffer::neu(BLOCK, 1);
    let bl = BLOCK as u64;
    let zahl_ = if ganz { p.groesse / bl } else { (p.groesse / bl).min(300) };
    let (mut schlecht, start, mut gelesen, mut langsam) = (0usize, Instant::now(), 0u64, 0f64);
    for i in 0..zahl_ {
        if f.ab() { return Err("Abgebrochen.".into()); }
        let o = if ganz { i * bl } else { (p.groesse / zahl_.max(1) * i) / bl * bl };
        let t0 = Instant::now();
        match d.seek_read(puf.alles(), o) { Ok(n) => gelesen += n as u64, Err(_) => { if groesse_von(&d) != Some(p.groesse) { return Err("Das Laufwerk wurde getrennt.".into()); } schlecht += 1; } }
        langsam = langsam.max(t0.elapsed().as_secs_f64());
        f.anteil((i + 1) as f32 / zahl_ as f32);
        let s = start.elapsed().as_secs_f64();
        if i % 4 == 0 { f.sag(format!("Oberfläche wird gelesen: {} · {:.0} MB/s{}", gr_dez(gelesen), gelesen as f64 / s.max(0.05) / 1e6, if schlecht > 0 { format!(" · {schlecht} unlesbare Stellen") } else if ganz { format!(" · noch etwa {}", dauer(s / (i + 1) as f64 * (zahl_ - i - 1) as f64)) } else { String::new() })); }
    }
    b.z.push(if schlecht > 0 { (2, "Lesbarkeit".into(), format!("{schlecht} unlesbare Stellen. Daten bitte sofort sichern!")) } else { (0, "Lesbarkeit".into(), if ganz { "jede Stelle gelesen, alles in Ordnung".into() } else { format!("{zahl_} Stichproben gelesen, alles in Ordnung") }) });
    b.z.push((0, "Tempo beim Lesen".into(), format!("{:.0} MB/s", gelesen as f64 / start.elapsed().as_secs_f64().max(0.01) / 1e6)));
    log(&format!("Datenträger {} geprüft: {:?}", p.nr, b.z));
    Ok(b)
}
struct Weg(Vec<PathBuf>);
impl Drop for Weg { fn drop(&mut self) { for p in &self.0 { let _ = std::fs::remove_file(p); } } }
/// Füllt den freien Platz mit nummerierten Daten und liest sie zurück. Gefälschte Sticks vergessen dabei, was über ihrer echten Größe liegt.
fn echte_groesse(o: &Path, frei: u64, f: &Fortschritt) -> Erg<(u64, u64)> {
    let ges = frei.saturating_sub(4 << 20) / (1 << 20) * (1 << 20);
    if ges < 8 << 20 { return Err("Dafür ist zu wenig Platz frei.".into()); }
    let je = 1u64 << 30;
    let mut weg = Weg(vec![]);
    let fuell = |b: &mut [u8], ab: u64| for (i, c) in b.chunks_exact_mut(8).enumerate() { let x = (ab + i as u64 * 8).wrapping_mul(0x9E37_79B9_7F4A_7C15); c.copy_from_slice(&(x ^ (x >> 29)).to_le_bytes()); };
    let (mut puf, mut soll) = (crate::tests_hw::Puffer::neu(1 << 20, 1), vec![0u8; 1 << 20]);
    let start = Instant::now();
    let datei = |i: u64| o.join(format!("Rigly-Pruefung-{i}.tmp"));
    let mut geschrieben = 0u64;
    'x: for i in 0..ges.div_ceil(je) {
        weg.0.push(datei(i));
        let d = std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(0x2000_0000 | 0x8000_0000).open(datei(i)).map_err(|e| format!("Prüfdatei lässt sich nicht anlegen: {e}"))?;
        for k in (0..je.min(ges - i * je)).step_by(1 << 20) {
            if f.ab() { return Err("Abgebrochen.".into()); }
            fuell(puf.alles(), i * je + k);
            if d.seek_write(puf.alles(), k).is_err() { break 'x; }
            geschrieben += 1 << 20;
            f.anteil(geschrieben as f32 / ges as f32 * 0.5);
            if k % (16 << 20) == 0 { f.sag(format!("Schreiben: {} von {} · {:.0} MB/s", gr_dez(geschrieben), gr_dez(ges), geschrieben as f64 / start.elapsed().as_secs_f64().max(0.1) / 1e6)); }
        }
        let _ = d.sync_all();
    }
    let (mut gut, start) = (0u64, Instant::now());
    for i in 0..geschrieben.div_ceil(je) {
        let Ok(d) = std::fs::OpenOptions::new().read(true).custom_flags(0x2000_0000).open(datei(i)) else { continue };
        for k in (0..je.min(geschrieben - i * je)).step_by(1 << 20) {
            if f.ab() { return Err("Abgebrochen.".into()); }
            fuell(&mut soll, i * je + k);
            if d.seek_read(puf.alles(), k).is_ok_and(|n| n == 1 << 20) && puf.alles() == &soll[..] { gut += 1 << 20; }
            let a = i * je + k + (1 << 20);
            f.anteil(0.5 + a as f32 / geschrieben as f32 * 0.5);
            if k % (16 << 20) == 0 { f.sag(format!("Zurücklesen: {} von {} · {:.0} MB/s", gr_dez(a), gr_dez(geschrieben), a as f64 / start.elapsed().as_secs_f64().max(0.1) / 1e6)); }
        }
    }
    Ok((gut, geschrieben))
}
fn groesse_pruefen(p: &Platte, f: &Fortschritt) -> Erg<Befund> {
    let x = p.teile.iter().filter(|x| !t(&x.buchstabe).is_empty()).max_by_key(|x| x.frei.unwrap_or(0)).ok_or("Dafür braucht das Laufwerk eine Partition mit Buchstaben.")?;
    let (gut, ges) = echte_groesse(Path::new(&format!(r"{}:\", t(&x.buchstabe))), x.frei.unwrap_or(0), f)?;
    let teil = ges as f64 / p.groesse as f64;
    Ok(Befund { z: vec![if gut == ges { (0, "Echte Größe".into(), format!("{} geschrieben und fehlerfrei zurückgelesen, das sind {:.0} % des Laufwerks", gr_dez(ges), teil * 100.0)) } else { (2, "Echte Größe".into(), format!("Von {} kamen nur {} richtig zurück. Das Laufwerk ist defekt oder eine Fälschung mit weniger Speicher.", gr_dez(ges), gr_dez(gut))) }] })
}

// ------------------------------------------------------------------ Seite
#[derive(Clone, Copy, PartialEq)]
enum Maske { Pruefen, Einteilen, Formatieren, Neu, Leeren, Nullen, Anlegen, Weg, Groesse, Buchstabe }
struct Dialog { m: Maske, p: Platte, teil: Option<Teil>, fs: Fs, name: String, gpt: bool, pruefen: bool, tippen: String, extra: bool, gb: f64, grenzen: Laden<(u64, u64)>, buchstabe: char, inhalt: Laden<Vec<(String, u64, Vec<String>)>> }
#[derive(Default)]
pub struct SeitePlatten {
    pub v: Laden<Vec<Platte>>,
    pub wahl: Option<u32>,
    pub teil: usize,
    dialog: Option<Dialog>,
    lauf: Option<(u32, Job<String>)>,
    pruef: Option<(u32, Job<Befund>)>,
    pub befund: Option<(u32, Befund)>,
    fehler: Option<String>,
    wache: Option<Job<String>>,
    stand: String,
    zuletzt: f64,
}
/// Was liegt drauf? Belegung und ein paar Namen je Partition
fn inhalt(p: &Platte) -> Vec<(String, u64, Vec<String>)> {
    p.teile.iter().filter(|x| !t(&x.buchstabe).is_empty()).map(|x| {
        let l = t(&x.buchstabe);
        let n: Vec<String> = std::fs::read_dir(format!(r"{l}:\")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| !n.starts_with('$') && !n.eq_ignore_ascii_case("System Volume Information")).take(400).collect();
        (format!("{} ({l}:)", if t(&x.name).is_empty() { "ohne Namen" } else { t(&x.name) }), x.groesse.saturating_sub(x.frei.unwrap_or(x.groesse)), n)
    }).collect()
}
impl SeitePlatten {
    #[cfg(feature = "demo")]
    pub fn demo_dialog(&mut self) { if self.dialog.is_none() { if let Some(p) = self.v.da.as_ref().and_then(|v| v.last()).cloned() { let mut d = Self::neu(Maske::Nullen, &p, None); d.inhalt.da = Some(vec![("STICK (G:)".into(), 12_400_000_000, ["Urlaub 2025", "Rechnungen", "Setup.exe"].iter().map(|x| x.to_string()).collect())]); self.dialog = Some(d); } } }
    #[cfg(feature = "demo")]
    pub fn demo_zu(&mut self) { self.dialog = None; }
    fn neu(m: Maske, p: &Platte, teil: Option<Teil>) -> Dialog {
        let mut d = Dialog { m, p: p.clone(), fs: if p.extern_() && p.wechsel { Fs::Exfat } else { Fs::Ntfs }, name: teil.as_ref().map(|x| t(&x.name).to_string()).unwrap_or_default(), gpt: p.groesse > 2_000_000_000_000 || !p.wechsel, pruefen: false, tippen: String::new(), extra: false, gb: 0.0, grenzen: Default::default(), buchstabe: ' ', inhalt: Default::default(), teil };
        let q = match &d.teil { Some(x) if matches!(m, Maske::Formatieren | Maske::Weg) => Platte { teile: vec![x.clone()], ..p.clone() }, _ => p.clone() };
        if !cfg!(feature = "demo") { d.inhalt.start(move |_| Ok(inhalt(&q))); }
        if m == Maske::Groesse { let (nr, x) = (p.nr, d.teil.clone().unwrap()); d.gb = x.groesse as f64 / 1e9; d.grenzen.start(move |_| { let r = powershell(&format!("$s=Get-PartitionSupportedSize -DiskNumber {nr} -PartitionNumber {};\"$($s.SizeMin)|$($s.SizeMax)\"", x.nr))?; let (a, b) = r.trim().split_once('|').ok_or("Windows nennt für diese Partition keine möglichen Größen.")?; Ok((a.parse().map_err(txt)?, b.parse().map_err(txt)?)) }); }
        if m == Maske::Anlegen { d.gb = p.bereiche().iter().filter(|b| b.0.is_none()).map(|b| b.2).max().unwrap_or(0) as f64 / 1e9; }
        d
    }
    pub fn stopp(&mut self) { for p in [self.lauf.as_ref().map(|j| &j.1.p), self.pruef.as_ref().map(|j| &j.1.p)].into_iter().flatten() { p.stopp.store(true, std::sync::atomic::Ordering::Relaxed); } if self.pruef.is_some() { for _ in 0..30 { if self.pruef.as_ref().is_none_or(|p| p.1.fertig().is_some()) { break; } std::thread::sleep(std::time::Duration::from_millis(100)); } } }
    fn takt(&mut self, ui: &Ui, g: &mut Gemeinsam) {
        self.v.pruef();
        if self.v.nie() { self.v.start(|_| laden()); }
        // neu Angestecktes taucht von selbst auf
        let jetzt = ui.input(|i| i.time);
        if let Some(r) = self.wache.as_ref().and_then(|j| j.fertig()) { self.wache = None; if let Ok(s) = r { if !self.stand.is_empty() && s != self.stand && self.lauf.is_none() { self.v.start(|_| laden()); } self.stand = s; } }
        if self.wache.is_none() && jetzt - self.zuletzt > 2.0 && !cfg!(feature = "demo") { self.zuletzt = jetzt; self.wache = Some(Job::start(|_| Ok(stand()))); }
        if let Some(r) = self.lauf.as_ref().and_then(|j| j.1.fertig()) { self.lauf = None; self.v.start(|_| laden()); match r { Ok(x) => { self.fehler = None; g.sag(x, true); } Err(e) => self.fehler = Some(e) } }
        if let Some((nr, r)) = self.pruef.as_ref().and_then(|j| j.1.fertig().map(|r| (j.0, r))) { self.pruef = None; match r { Ok(x) => { self.fehler = None; self.befund = Some((nr, x)); } Err(e) => self.fehler = Some(e) } }
    }
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        self.takt(ui, g);
        kopf(ui, "Datenträgerverwaltung", "Laufwerk antippen, dann prüfen, einteilen, formatieren oder löschen.");
        if let Some(f) = &self.v.fehler { fehler(ui, f); }
        let v = self.v.da.clone().unwrap_or_default();
        if v.is_empty() { if self.v.laeuft() { ui.horizontal(|ui| { ui.spinner(); ui.label("Laufwerke werden gelesen …"); }); } return; }
        if !v.iter().any(|p| Some(p.nr) == self.wahl) { self.wahl = v.iter().find(|p| !p.gesperrt()).or(v.first()).map(|p| p.nr); self.teil = 0; }
        let je = v.len().clamp(1, 4);
        let b = spaltenbreite(ui, je.max(3));
        for z in v.chunks(je) {
            ui.horizontal(|ui| for p in z {
                let a = wahlkarte(ui, self.wahl == Some(p.nr), None, vec2(b, 158.0), |ui| ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    bild_ui(ui, p.bild(), vec2(ui.available_width().min(130.0), 66.0));
                    ui.add(Label::new(fett(p.name(), 14.5)).truncate());
                    leise(ui, p.beschreibung());
                    let (m, c) = if self.lauf.as_ref().is_some_and(|l| l.0 == p.nr) || self.pruef.as_ref().is_some_and(|l| l.0 == p.nr) { ("wird bearbeitet", akzent(ui)) } else if p.gesperrt() { ("gesperrt, hier läuft Windows", schwach(ui)) } else if p.offline { ("offline", MITTEL) } else if p.schreibschutz { ("schreibgeschützt", MITTEL) } else if !matches!(t(&p.zustand), "Healthy" | "") { ("meldet ein Problem", SCHLECHT) } else { ("gesund", GUT) };
                    marke_mitte(ui, m, c);
                }).inner);
                if a.clicked() { self.wahl = Some(p.nr); self.teil = 0; self.fehler = None; }
            });
        }
        let Some(p) = v.iter().find(|p| Some(p.nr) == self.wahl).cloned() else { return };
        ui.add_space(4.0);
        self.einteilung(ui, &p);
        if let Some((_, j)) = &self.lauf { karte(ui, |ui| { ui.set_width(ui.available_width()); warten(ui, &j.p); leise(ui, "Bitte das Laufwerk nicht abstecken."); }); ui.ctx().request_repaint_after(std::time::Duration::from_millis(250)); }
        if let Some((_, j)) = &self.pruef { karte(ui, |ui| { ui.set_width(ui.available_width()); warten(ui, &j.p); }); ui.ctx().request_repaint_after(std::time::Duration::from_millis(250)); }
        if let Some(f) = &self.fehler { fehler(ui, f); }
        if let Some((_, x)) = self.befund.as_ref().filter(|x| x.0 == p.nr) { karte(ui, |ui| { ui.set_width(ui.available_width()); ui.label(fett("Ergebnis der Überprüfung", 15.0)); for (s, n, w) in &x.z { ui.horizontal(|ui| { let (y, c) = match s { 0 => (Sym::Haken, GUT), 1 => (Sym::Warnung, MITTEL), _ => (Sym::Warnung, SCHLECHT) }; sym_ui(ui, y, 16.0, c); ui.allocate_ui_with_layout(vec2(210.0, 20.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(210.0); ui.label(fett(n, 14.0)); }); ui.add(Label::new(w).wrap()); }); } }); }
        self.aktionen(ui, &p);
        self.maske(ui);
    }
    fn einteilung(&mut self, ui: &mut Ui, p: &Platte) {
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(fett(format!("{}, {}", p.name(), gr_dez(p.groesse)), 15.5)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| leise(ui, format!("Datenträger {} · {} · {}", p.nr, match t(&p.stil) { "RAW" | "" => "nicht eingerichtet", x => x }, if p.wechsel { "wechselbar" } else if p.extern_() { "extern" } else { "fest eingebaut" }))); });
            let b = p.bereiche();
            let ganz = ui.available_width() - 4.0 * b.len().saturating_sub(1) as f32;
            // Kleine Partitionen bekommen eine Mindestbreite, damit man sie noch sieht
            let min = (ganz / b.len().max(1) as f32).min(78.0);
            let gross: f64 = b.iter().map(|x| x.2 as f64).sum();
            let mut w: Vec<f32> = b.iter().map(|x| (x.2 as f64 / gross.max(1.0)) as f32 * ganz).collect();
            let zu: f32 = w.iter().map(|x| (min - x).max(0.0)).sum();
            let ueber: f32 = w.iter().map(|x| (x - min).max(0.0)).sum();
            for x in &mut w { *x = if *x < min { min } else { *x - (*x - min) / ueber.max(0.001) * zu }; }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for ((i, _, g), w) in b.iter().zip(w) {
                    let (r, a) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
                    let pa = ui.painter_at(r);
                    let text = ui.visuals().override_text_color.unwrap();
                    let zwei = |x: String, y: String, c: Color32| { let q = ui.painter_at(r.shrink(5.0)); q.text(r.left_center() + vec2(12.0, -9.0), Align2::LEFT_CENTER, x, FontId::new(13.5, FontFamily::Name("fett".into())), c); q.text(r.left_center() + vec2(12.0, 9.0), Align2::LEFT_CENTER, y, FontId::proportional(12.5), c); };
                    match i {
                        Some(i) => {
                            let x = &p.teile[*i];
                            let l = t(&x.buchstabe);
                            let haupt_ = !l.is_empty();
                            let c = if haupt_ { Color32::from_rgb(76, 46, 166) } else { Color32::from_rgb(104, 107, 126) };
                            pa.rect_filled(r, 7.0, c);
                            if self.teil == *i { pa.rect_stroke(r.shrink(1.0), 7.0, Stroke::new(2.5, akzent(ui).lerp_to_gamma(Color32::WHITE, 0.45)), StrokeKind::Inside); }
                            let fs = match t(&x.fs) { "" | "Unknown" => String::new(), f => format!("{f} · ") };
                            zwei(if haupt_ { format!("{} ({l}:)", if t(&x.name).is_empty() { "Ohne Namen" } else { t(&x.name) }) } else { match t(&x.art) { "System" => "Start (EFI)".into(), "Recovery" => "Wiederherstellung".into(), "Reserved" => "Reserviert".into(), "" => "Partition".into(), x => x.into() } }, match x.frei { Some(f) if haupt_ => format!("{fs}{}, davon {} belegt", gr(x.groesse), gr(x.groesse.saturating_sub(f))), _ => format!("{fs}{}", gr(x.groesse)) }, Color32::WHITE);
                            if a.on_hover_text(gr(*g)).clicked() { self.teil = *i; }
                        }
                        None => {
                            pa.rect_filled(r, 7.0, ui.visuals().widgets.inactive.weak_bg_fill);
                            let k = r.shrink(1.0);
                            for l in [[k.left_top(), k.right_top()], [k.right_top(), k.right_bottom()], [k.right_bottom(), k.left_bottom()], [k.left_bottom(), k.left_top()]] { pa.extend(Shape::dashed_line(&l, Stroke::new(1.0, schwach(ui)), 4.0, 3.0)); }
                            zwei("Frei".into(), format!("{} ohne Partition", gr(*g)), text);
                        }
                    }
                }
            });
        });
    }
    fn aktionen(&mut self, ui: &mut Ui, p: &Platte) {
        let zu = p.gesperrt();
        let frei = self.lauf.is_none() && self.pruef.is_none();
        if zu { leise(ui, "Auf diesem Laufwerk läuft Windows. Damit nichts passieren kann, lässt es sich hier nur überprüfen."); }
        let b = spaltenbreite(ui, 3);
        let mut m = None;
        for z in [(Maske::Pruefen, Sym::Schild, "Überprüfen", "Zustand, Dateisystem, defekte Stellen, Tempo und echte Größe. Löscht nichts."), (Maske::Einteilen, Sym::Spalten, "Partitionen", "Anlegen, löschen, Größe ändern, Buchstabe vergeben"), (Maske::Formatieren, Sym::Stift, "Formatieren", "NTFS, exFAT oder FAT32, auch über 32 GB"), (Maske::Neu, Sym::Drehen, "Wie neu machen", "Leeren, eine Partition anlegen und formatieren"), (Maske::Leeren, Sym::Muell, "Leeren (clean)", "Entfernt alle Partitionen, wie in Diskpart"), (Maske::Nullen, Sym::Raster, "Low-Level-Format (sicher löschen)", "Überschreibt alles, Daten sind nicht mehr zu retten")].chunks(3) {
            ui.horizontal(|ui| for (x, s, n, u) in z {
                let rot_ = matches!(x, Maske::Leeren | Maske::Nullen);
                let an = frei && (!zu || *x == Maske::Pruefen) && !(p.schreibschutz && *x != Maske::Pruefen);
                let r = ui.add_enabled_ui(an, |ui| wahlkarte(ui, false, rot_.then(|| SCHLECHT.gamma_multiply(0.5)), vec2(b, 84.0), |ui| ui.horizontal_top(|ui| {
                    let c = if rot_ { SCHLECHT } else { ui.visuals().override_text_color.unwrap() };
                    sym_ui(ui, *s, 20.0, c);
                    ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 2.0; ui.add(Label::new(fett(*n, 14.5).color(c)).truncate()); let c = schwach(ui); ui.add(Label::new(RichText::new(*u).size(12.5).color(c)).wrap()); });
                }).inner)).inner;
                if an && r.clicked() { m = Some(*x); }
            });
        }
        if let Some(m) = m {
            let teil = p.teile.get(self.teil).filter(|x| !matches!(t(&x.art), "Reserved" | "System")).or(p.teile.iter().find(|x| !t(&x.buchstabe).is_empty())).cloned();
            if m == Maske::Formatieren && teil.is_none() { self.dialog = Some(Self::neu(Maske::Neu, p, None)); } else { self.dialog = Some(Self::neu(m, p, teil)); }
        }
    }
    fn maske(&mut self, ui: &mut Ui) {
        let Some(mut d) = self.dialog.take() else { return };
        d.inhalt.pruef();
        d.grenzen.pruef();
        let (mut zu, mut los, mut wechsel, mut pruef) = (false, None::<Tun>, None::<Maske>, None::<u8>);
        let p = d.p.clone();
        fenster("platte").frame(rahmen(ui.ctx())).show(ui.ctx(), |ui| {
            ui.set_width(560.0);
            let n = p.name();
            let tn = d.teil.as_ref().map(|x| if t(&x.buchstabe).is_empty() { format!("Partition {}", x.nr) } else { format!("{}:", t(&x.buchstabe)) }).unwrap_or_default();
            ui.label(fett(match d.m { Maske::Pruefen => format!("{n} überprüfen"), Maske::Einteilen => format!("Partitionen auf {n}"), Maske::Formatieren => format!("{tn} formatieren?"), Maske::Neu => format!("{n} wie neu machen?"), Maske::Leeren => format!("{n} leeren?"), Maske::Nullen => format!("{n} sicher löschen?"), Maske::Anlegen => "Neue Partition".into(), Maske::Weg => format!("{tn} löschen?"), Maske::Groesse => format!("Größe von {tn} ändern"), Maske::Buchstabe => format!("Buchstabe von {tn} ändern") }, 18.0));
            ui.add_space(6.0);
            let loescht = matches!(d.m, Maske::Formatieren | Maske::Neu | Maske::Leeren | Maske::Nullen | Maske::Weg);
            ui.horizontal(|ui| {
                bild_ui(ui, p.bild(), vec2(110.0, 60.0));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(fett(format!("{n}, {}, Datenträger {}", gr_dez(p.groesse), p.nr), 14.0));
                    if !loescht { return; }
                    match &d.inhalt.da {
                        None => { leise(ui, "Inhalt wird gelesen …"); }
                        Some(v) if v.is_empty() => { leise(ui, if p.teile.is_empty() { "Darauf ist keine Partition." } else { "Windows kann den Inhalt nicht lesen. Es können trotzdem Daten darauf sein." }); }
                        Some(v) => for (n, g, namen) in v {
                            ui.add(Label::new(format!("Enthält: {n} mit {}", gr(*g))).truncate());
                            if namen.is_empty() { leise(ui, "Keine Dateien im Hauptordner"); } else { let c = schwach(ui); ui.add(Label::new(RichText::new(format!("Zum Beispiel {}{}", namen.iter().take(3).map(|n| format!("„{n}“")).collect::<Vec<_>>().join(", "), if namen.len() > 3 { format!(" und {} weitere", namen.len() - 3) } else { String::new() })).color(c)).truncate()); }
                        }
                    }
                });
            });
            ui.add_space(6.0);
            let mut tun = None;
            let format_ = |ui: &mut Ui, d: &mut Dialog| {
                ui.label(fett("Dateisystem", 14.0));
                for (f, t) in [(Fs::Exfat, "exFAT: für Sticks und SD-Karten, läuft an Windows, Mac, Kamera und Fernseher"), (Fs::Ntfs, "NTFS: für Festplatten und SSDs unter Windows"), (Fs::Fat32, "FAT32: für ältere Geräte, einzelne Dateien höchstens 4 GB")] { ui.radio_value(&mut d.fs, f, t); }
                ui.horizontal(|ui| { ui.label("Name"); ui.add(TextEdit::singleline(&mut d.name).desired_width(200.0).char_limit(if d.fs == Fs::Ntfs { 32 } else { 11 })); });
            };
            match d.m {
                Maske::Pruefen => {
                    leise(ui, "Die ersten beiden Prüfungen lesen nur und verändern nichts.");
                    if haupt(ui, "Schnell, etwa eine Minute").on_hover_text("Zustand, Dateisystem, 300 Stichproben, Tempo").clicked() { pruef = Some(0); }
                    if ui.button(format!("Jede Stelle lesen, etwa {}", dauer(p.groesse as f64 / match (p.bild(), t(&p.medium)) { (Bild::Nvme, _) => 2.5e9, (_, "SSD") => 4e8, (Bild::Hdd, _) => 1.4e8, _ => 8e7 }))).clicked() { pruef = Some(1); }
                    if !p.gesperrt() && p.extern_() {
                        ui.separator();
                        if ui.button("Echte Größe testen").clicked() { pruef = Some(2); }
                        leise(ui, "Füllt den freien Platz mit Prüfdateien, liest sie zurück und löscht sie wieder. So fliegen gefälschte Sticks auf. Am besten auf einem leeren Stick: Bei einer Fälschung können vorhandene Dateien dabei kaputtgehen.");
                    }
                }
                Maske::Einteilen => {
                    let x = d.teil.clone();
                    let platz = p.bereiche().iter().any(|b| b.0.is_none() && b.2 > 50_000_000);
                    if let Some(x) = &x { leise(ui, format!("Gewählt ist {tn} mit {}. Eine andere wählst du vorher im Balken an.", gr(x.groesse))); }
                    let k = |ui: &mut Ui, an: bool, t: &str, u: &str| { let c = ui.add_enabled(an, Button::new(t).min_size(vec2(210.0, 32.0))).clicked(); leise(ui, u); c };
                    ui.horizontal(|ui| if k(ui, platz || p.teile.is_empty(), "Neue Partition anlegen", if platz || p.teile.is_empty() { "im freien Bereich" } else { "dafür ist kein Platz frei" }) { wechsel = Some(Maske::Anlegen); });
                    ui.horizontal(|ui| if k(ui, x.is_some(), "Größe ändern", "Daten bleiben erhalten, nur bei NTFS") { wechsel = Some(Maske::Groesse); });
                    ui.horizontal(|ui| if k(ui, x.is_some(), "Buchstabe ändern", "Verknüpfungen auf den alten Buchstaben gehen dann nicht mehr") { wechsel = Some(Maske::Buchstabe); });
                    ui.horizontal(|ui| if k(ui, x.is_some(), "Partition löschen", "löscht alle Daten darauf") { wechsel = Some(Maske::Weg); });
                }
                Maske::Formatieren => { format_(ui, &mut d); tun = d.teil.clone().map(|teil| Tun::Formatieren { teil, fs: d.fs, name: d.name.clone() }); }
                Maske::Neu => { format_(ui, &mut d); ui.horizontal(|ui| { ui.label("Einteilung"); ui.radio_value(&mut d.gpt, true, "GPT, modern"); ui.add_enabled_ui(p.groesse < 2_199_000_000_000, |ui| ui.radio_value(&mut d.gpt, false, "MBR, für alte Geräte")); }); tun = Some(Tun::Neu { fs: d.fs, name: d.name.clone(), gpt: d.gpt }); }
                Maske::Leeren => { leise(ui, "Danach ist das Laufwerk uneingerichtet und taucht im Explorer nicht mehr auf, bis du eine Partition anlegst. Mit Rettungsprogrammen wären Daten vielleicht noch zu finden."); tun = Some(Tun::Leeren); }
                Maske::Nullen => {
                    let s = p.groesse as f64 / match (p.bild(), t(&p.medium)) { (Bild::Nvme, _) => 1.5e9, (_, "SSD") => 3.5e8, (Bild::Hdd, _) => 1.2e8, _ => 2.5e7 };
                    ui.label(fett("Wie gründlich?", 14.0));
                    ui.radio_value(&mut d.pruefen, false, format!("Einmal mit Nullen überschreiben, grob {}", dauer(s)));
                    ui.radio_value(&mut d.pruefen, true, format!("Überschreiben und danach auf defekte Stellen prüfen, grob {}", dauer(s * 1.6)));
                    if p.bild() == Bild::Nvme { leise(ui, "Rigly versucht zuerst den eingebauten Löschbefehl der SSD. Lässt sie ihn nicht zu, wird überschrieben."); }
                    tun = Some(Tun::Nullen { pruefen: d.pruefen });
                }
                Maske::Anlegen => { let max = p.bereiche().iter().filter(|b| b.0.is_none()).map(|b| b.2).max().unwrap_or(p.groesse) as f64 / 1e9; ui.horizontal(|ui| { ui.label("Größe"); ui.add(Slider::new(&mut d.gb, 0.1..=max.max(0.2)).suffix(" GB").fixed_decimals(1)); }); format_(ui, &mut d); tun = Some(Tun::Anlegen { groesse: if d.gb >= max - 0.15 { 0 } else { (d.gb * 1e9) as u64 }, fs: d.fs, name: d.name.clone() }); }
                Maske::Weg => tun = d.teil.clone().map(|teil| Tun::Weg { teil }),
                Maske::Groesse => match (&d.grenzen.da, &d.grenzen.fehler) {
                    (Some((a, b)), _) => { let (a, b) = (*a as f64 / 1e9, *b as f64 / 1e9); if b - a < 0.05 { hinweis(ui, MITTEL, "Diese Partition lässt sich nicht ändern. Zum Vergrößern muss direkt dahinter Platz frei sein."); } else { ui.horizontal(|ui| { ui.label("Neue Größe"); ui.add(Slider::new(&mut d.gb, a..=b).suffix(" GB").fixed_decimals(1)); }); leise(ui, "Die Daten bleiben erhalten. Eine Sicherung ist trotzdem eine gute Idee."); if (d.gb * 1e9 - d.teil.as_ref().unwrap().groesse as f64).abs() > 2e6 { tun = d.teil.clone().map(|teil| Tun::Groesse { teil, neu: (d.gb * 1e9) as u64 }); } } }
                    (_, Some(f)) => fehler(ui, f),
                    _ => { ui.horizontal(|ui| { ui.spinner(); ui.label("Mögliche Größen werden berechnet …"); }); }
                },
                Maske::Buchstabe => {
                    let belegt = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
                    let v: Vec<char> = ('D'..='Z').filter(|c| belegt >> (*c as u32 - 'A' as u32) & 1 == 0).collect();
                    if !v.contains(&d.buchstabe) { d.buchstabe = v.first().copied().unwrap_or('Z'); }
                    ui.horizontal(|ui| { ui.label("Neuer Buchstabe"); ComboBox::from_id_salt("lb").selected_text(format!("{}:", d.buchstabe)).show_ui(ui, |ui| for c in v { ui.selectable_value(&mut d.buchstabe, c, format!("{c}:")); }); });
                    tun = d.teil.clone().map(|teil| Tun::Buchstabe { teil, neu: d.buchstabe });
                }
            }
            let mut darf = tun.is_some();
            if loescht {
                ui.add_space(4.0);
                Frame::new().fill(SCHLECHT.gamma_multiply(0.16)).corner_radius(8).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| { ui.set_width(ui.available_width()); ui.add(Label::new("Das lässt sich nicht rückgängig machen. Es gibt keinen Papierkorb und keine Sicherung.").wrap()); });
                if !p.extern_() { ui.checkbox(&mut d.extra, "Ich weiß, dass dieses Laufwerk fest eingebaut ist"); darf &= d.extra; }
                ui.horizontal(|ui| { ui.label("Tippe zur Sicherheit"); ui.label(fett(&n, 14.0)); ui.label("ein:"); });
                ui.add(TextEdit::singleline(&mut d.tippen).desired_width(ui.available_width()).margin(Margin::symmetric(10, 6)));
                darf &= d.tippen.trim().to_lowercase() == n.trim().to_lowercase();
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let k = match d.m { Maske::Formatieren => "Formatieren", Maske::Neu => "Wie neu machen", Maske::Leeren => "Leeren", Maske::Nullen => "Sicher löschen", Maske::Weg => "Löschen", Maske::Anlegen => "Anlegen", _ => "Ändern" };
                if !matches!(d.m, Maske::Pruefen | Maske::Einteilen) && (if loescht { rot(ui, darf, k) } else { haupt_an(ui, darf, k) }).clicked() { los = tun.take(); }
                if ui.button("Abbrechen").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) { zu = true; }
            });
        });
        if let Some(x) = pruef { let q = p.clone(); self.befund = None; self.fehler = None; self.pruef = Some((p.nr, Job::start(move |f| if x == 2 { groesse_pruefen(&q, f) } else { ueberpruefen(&q, x == 1, f) }))); }
        else if let Some(x) = los { debug_assert!(!x.loescht() || !p.gesperrt()); self.befund = None; self.fehler = None; self.lauf = Some((p.nr, Job::start(move |f| ausfuehren(&p, &x, f)))); }
        else if let Some(m) = wechsel { self.dialog = Some(Self::neu(m, &d.p, d.teil)); }
        else if !zu { self.dialog = Some(d); }
    }
}
#[cfg(test)]
pub fn skripte() {
    let p = Platte { nr: 9, name: Some("O'Stick".into()), ..Default::default() };
    let x = Teil { nr: 1, ab: 1048576, groesse: 5, ..Default::default() };
    for s in [format!("{}{}", wache(&p), leeren_ps(&p)), format!("{}{}{}", wache(&p), teilwache(&x), formatieren_ps(Fs::Exfat, "A'b", 5))] { ps_schritt("t", &s); }
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let f = Fortschritt::neu();
    let v = match laden() { Ok(v) => v, Err(e) => return vec![("Datenträger", Err(e))] };
    let mut aus = vec![("Datenträger", Ok(format!("System liegt auf {:?}; {:?}", system_nummern(), v.iter().map(|p| (p.nr, p.name(), gr_dez(p.groesse), p.bus.clone(), p.bild(), p.gesperrt(), p.teile.len())).collect::<Vec<_>>())))];
    // Das Windows-Laufwerk muss alles ablehnen
    for p in v.iter().filter(|p| p.gesperrt()) {
        for x in [Tun::Leeren, Tun::Nullen { pruefen: false }, Tun::Neu { fs: Fs::Ntfs, name: "x".into(), gpt: true }] { match ausfuehren(p, &x, &f) { Err(e) if e.contains("liegt Windows") => {}, r => return vec![("Schutz des Windows-Laufwerks", Err(format!("{x:?}: {r:?}")))] } }
        if let Ok(x) = lauf(&format!("{}'durch'", wache(p)), &f) { return vec![("Schutz im Skript", Err(x))]; }
        if roh(p, true).is_ok() { return vec![("Schutz beim Rohzugriff", Err("offen".into()))]; }
    }
    aus.push(("Schutz des Windows-Laufwerks", if v.iter().any(|p| p.gesperrt()) { Ok("alles abgelehnt, auch im Skript und beim Rohzugriff".into()) } else { Err("kein gesperrtes Laufwerk gefunden".into()) }));
    // Zwei virtuelle Laufwerke anlegen und alles durchspielen
    let vhd = |groesse_mb: u64, was: &mut dyn FnMut(&Platte) -> Erg<String>| -> Erg<String> {
        let datei = env("TEMP").join(format!("rigly{groesse_mb}.vhdx"));
        let sk = env("TEMP").join("rigly-vhd.txt");
        let dp = |s: String| -> Erg<()> { std::fs::write(&sk, s).map_err(txt)?; let o = still(sys32("diskpart.exe")).arg("/s").arg(&sk).output().map_err(txt)?; if o.status.success() { Ok(()) } else { Err(entziffern(&o.stdout)) } };
        let vor: Vec<u32> = laden()?.iter().map(|p| p.nr).collect();
        dp(format!("create vdisk file=\"{}\" maximum={groesse_mb} type=expandable\r\nattach vdisk\r\n", datei.display()))?;
        std::thread::sleep(std::time::Duration::from_secs(3));
        let r = laden().and_then(|v| v.into_iter().find(|p| !vor.contains(&p.nr)).ok_or("VHD taucht nicht auf".into())).and_then(|p| was(&p));
        let _ = dp(format!("select vdisk file=\"{}\"\r\ndetach vdisk\r\n", datei.display()));
        let _ = std::fs::remove_file(&datei);
        r
    };
    let jetzt = |p: &Platte| laden().and_then(|v| v.into_iter().find(|x| x.nr == p.nr).ok_or("weg".into()));
    let klein = vhd(600, &mut |p| {
        let mut z = vec![];
        if p.gesperrt() { return Err("VHD gilt als gesperrt".into()); }
        // falsche Seriennummer oder Größe → nichts passiert
        for q in [Platte { groesse: p.groesse + 512, ..p.clone() }, Platte { kennung: Some("andere".into()), ..p.clone() }] { if !ausfuehren(&q, &Tun::Leeren, &f).is_err_and(|e| e.contains("anderes Laufwerk")) { return Err("Verwechslung nicht erkannt".into()); } if lauf(&format!("{}'durch'", wache(&q)), &f).is_ok() { return Err("Verwechslung im Skript nicht erkannt".into()); } }
        for (fs, gpt) in [(Fs::Ntfs, true), (Fs::Exfat, false), (Fs::Fat32, true)] {
            ausfuehren(p, &Tun::Neu { fs, name: "Rigly Test".into(), gpt }, &f).map_err(|e| format!("Wie neu {fs:?}: {e}"))?;
            let n = jetzt(p)?;
            let x = n.teile.iter().find(|x| x.buchstabe.is_some()).ok_or(format!("kein Buchstabe: {n:?}"))?;
            if !t(&x.fs).eq_ignore_ascii_case(fs.name()) || t(&n.stil) != if gpt { "GPT" } else { "MBR" } { return Err(format!("{fs:?}: {n:?}")); }
            let o = PathBuf::from(format!(r"{}:\", t(&x.buchstabe)));
            std::fs::write(o.join("GEHEIMNIS.txt"), "RIGLY-GEHEIMNIS-12345".repeat(5000)).map_err(txt)?;
            z.push(format!("{} {}", fs.name(), t(&x.name)));
        }
        let (gut, ges) = { let n = jetzt(p)?; let x = n.teile.iter().find(|x| x.buchstabe.is_some()).unwrap().clone(); echte_groesse(Path::new(&format!(r"{}:\", t(&x.buchstabe))), 64 << 20, &f)? };
        if gut != ges || gut == 0 { return Err(format!("Echte Größe: {gut} von {ges}")); }
        z.push(format!("echte Größe {}", gr_dez(gut)));
        let b = ueberpruefen(&jetzt(p)?, true, &f)?;
        if b.z.iter().any(|x| x.0 == 2) { return Err(format!("Überprüfen: {:?}", b.z)); }
        z.push(format!("geprüft: {:?}", b.z));
        // Partitionen
        ausfuehren(p, &Tun::Neu { fs: Fs::Ntfs, name: "A".into(), gpt: true }, &f)?;
        let x = jetzt(p)?.teile.into_iter().find(|x| x.buchstabe.is_some()).unwrap();
        ausfuehren(p, &Tun::Groesse { teil: x, neu: 250 << 20 }, &f).map_err(|e| format!("Größe: {e}"))?;
        ausfuehren(p, &Tun::Anlegen { groesse: 100 << 20, fs: Fs::Ntfs, name: "B".into() }, &f).map_err(|e| format!("Anlegen: {e}"))?;
        let n = jetzt(p)?;
        let v: Vec<Teil> = n.teile.iter().filter(|x| x.buchstabe.is_some()).cloned().collect();
        if v.len() != 2 || v[0].groesse != 250 << 20 { return Err(format!("Partitionen: {n:?}")); }
        ausfuehren(p, &Tun::Buchstabe { teil: v[1].clone(), neu: 'W' }, &f).map_err(|e| format!("Buchstabe: {e}"))?;
        if !Path::new(r"W:\").exists() { return Err("Buchstabe W fehlt".into()); }
        ausfuehren(p, &Tun::Formatieren { teil: v[1].clone(), fs: Fs::Exfat, name: "C".into() }, &f).map_err(|e| format!("Formatieren: {e}"))?;
        if !ausfuehren(p, &Tun::Weg { teil: Teil { groesse: 1, ..v[1].clone() } }, &f).is_err() { return Err("geänderte Einteilung nicht erkannt".into()); }
        ausfuehren(p, &Tun::Weg { teil: v[1].clone() }, &f).map_err(|e| format!("Weg: {e}"))?;
        std::fs::write(format!(r"{}:\g.txt", t(&v[0].buchstabe)), "RIGLY-GEHEIMNIS-12345".repeat(50000)).map_err(txt)?;
        z.push("Partitionen ok".into());
        // Sicher löschen, danach darf nirgends mehr etwas stehen
        z.push(ausfuehren(p, &Tun::Nullen { pruefen: true }, &f).map_err(|e| format!("Low-Level: {e}"))?);
        let d = roh(p, false)?;
        let mut puf = crate::tests_hw::Puffer::neu(BLOCK, 1);
        let mut o = 0;
        while o < p.groesse { let n = (BLOCK as u64).min(p.groesse - o) as usize; d.seek_read(&mut puf.alles()[..n], o).map_err(txt)?; if puf.alles()[..n].iter().any(|x| *x != 0) { return Err(format!("nach dem Löschen steht bei {o} noch etwas")); } o += n as u64; }
        if !jetzt(p)?.teile.is_empty() { return Err("noch Partitionen da".into()); }
        Ok(z.join("; "))
    });
    aus.push(("Datenträger: alles an einem virtuellen Laufwerk", klein));
    let gross = vhd(80_000, &mut |p| {
        ausfuehren(p, &Tun::Neu { fs: Fs::Fat32, name: "GROSS".into(), gpt: false }, &f)?;
        std::thread::sleep(std::time::Duration::from_secs(2));
        let n = jetzt(p)?;
        let x = n.teile.iter().find(|x| x.buchstabe.is_some()).ok_or(format!("{n:?}"))?;
        if t(&x.fs) != "FAT32" || t(&x.name) != "GROSS" { return Err(format!("{x:?}")); }
        let o = PathBuf::from(format!(r"{}:\", t(&x.buchstabe)));
        std::fs::create_dir(o.join("Ein langer Ordnername mit Umlaut ä")).map_err(txt)?;
        std::fs::write(o.join(r"Ein langer Ordnername mit Umlaut ä\x.bin"), vec![7u8; 90_000_000]).map_err(txt)?;
        let c = still(sys32("chkdsk.exe")).arg(format!("{}:", t(&x.buchstabe))).output().map_err(txt)?;
        let a = entziffern(&c.stdout);
        if c.status.code() != Some(0) { return Err(format!("chkdsk {:?}: {a}", c.status.code())); }
        Ok(format!("FAT32 mit {} frei {}, chkdsk ohne Fehler", gr(x.groesse), gr(x.frei.unwrap_or(0))))
    });
    aus.push(("Datenträger: FAT32 über 32 GB", gross));
    aus
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schutz() {
        let p = |b: &str, boot: bool| Platte { nr: 77, boot, teile: vec![Teil { buchstabe: Some(b.into()), ..Default::default() }], ..Default::default() };
        assert!(p("C", false).gesperrt() && p("c", false).gesperrt() && p("G", true).gesperrt());
        assert!(Platte { teile: vec![Teil { system: true, ..Default::default() }], ..p("G", false) }.gesperrt());
        assert!(!p("G", false).gleich(&Platte { serie: Some("x".into()), ..p("G", false) }));
        assert!(Tun::Leeren.loescht() && Tun::Nullen { pruefen: false }.loescht() && !Tun::Buchstabe { teil: Teil::default(), neu: 'X' }.loescht());
    }
    #[test]
    fn luecken() {
        let g = 1u64 << 30;
        let p = Platte { groesse: 10 * g, teile: vec![Teil { nr: 2, ab: 5 * g, groesse: 2 * g, ..Default::default() }, Teil { nr: 1, ab: 1 << 20, groesse: 3 * g, ..Default::default() }], ..Default::default() };
        assert_eq!(p.bereiche().iter().map(|b| (b.0, b.2 / g)).collect::<Vec<_>>(), [(Some(1), 3), (None, 1), (Some(0), 2), (None, 3)]);
    }
    #[test]
    fn fat32_rechnen() {
        for (gb, s) in [(33u64, 512u32), (64, 512), (128, 512), (256, 512), (1000, 512), (2000, 512), (500, 4096)] {
            let n = gb * 1_000_000_000 / s as u64;
            let (k, fz, res, cl) = fat32_kopf(n, s, 1 << 20, "Müller/1", 5).unwrap();
            let cluster = (n - res as u64 - 2 * fz as u64) / cl as u64;
            assert!((cluster + 2) * 4 <= fz as u64 * s as u64 && cluster >= 65525, "{gb}");
            assert_eq!((res + 2 * fz) * s % (1 << 20), 0, "Ausrichtung {gb}");
            assert_eq!((&k[82..87], k[510], k[511], &k[71..79]), (&b"FAT32"[..], 0x55, 0xAA, &b"M_LLER1 "[..]));
            assert_eq!(&k[..512], &k[6 * s as usize..6 * s as usize + 512], "Sicherungskopie");
        }
        assert!(fat32_kopf(5_000_000_000, 512, 0, "", 1).is_err());
    }
}
