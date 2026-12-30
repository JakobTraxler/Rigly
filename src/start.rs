//! „Ohne Nachfrage starten“: eine Windows-Aufgabe mit Administratorrechten, die von den Verknüpfungen aufgerufen wird.
use crate::util::*;
pub const AUFGABE: &str = "Rigly ohne Nachfrage";
pub fn an() -> bool { sys32("Tasks").join(AUFGABE).is_file() }
fn verknuepfungen(ziel: &str, arg: &str, exe: &str, stil: u8) -> String {
    format!("$w=New-Object -ComObject WScript.Shell;foreach($o in 'CommonPrograms','CommonDesktopDirectory'){{$l=Join-Path ([Environment]::GetFolderPath($o)) 'Rigly.lnk';if(Test-Path $l){{$x=$w.CreateShortcut($l);$x.TargetPath={};$x.Arguments={};$x.IconLocation={}+',0';$x.WindowStyle={stil};$x.Save()}}}}", ps_text(ziel), ps_text(arg), ps_text(exe))
}
fn skript(an: bool, exe: &str) -> String {
    let n = ps_text(AUFGABE);
    if !an { return format!("{};Unregister-ScheduledTask -TaskName {n} -Confirm:$false;'ok'", verknuepfungen(exe, "", exe, 1)); }
    format!("$u=[Security.Principal.WindowsIdentity]::GetCurrent().Name;$l=(Get-CimInstance Win32_ComputerSystem).UserName;if($l -and $l -ne $u){{throw 'Das geht nur, wenn dein eigenes Windows-Konto Administrator ist.'}};\
        $a=New-ScheduledTaskAction -Execute {e};$p=New-ScheduledTaskPrincipal -UserId $u -LogonType Interactive -RunLevel Highest;\
        $s=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances Parallel -Priority 4;\
        [void](Register-ScheduledTask -TaskName {n} -Action $a -Principal $p -Settings $s -Description 'Startet Rigly ohne die Nachfrage der Benutzerkontensteuerung' -Force);{v};'ok'",
        e = ps_text(exe), v = verknuepfungen(&sys32("schtasks.exe").display().to_string(), &format!("/run /tn \"{AUFGABE}\""), exe, 7))
}
pub fn setzen(an: bool) -> Erg<()> {
    let exe = std::env::current_exe().map_err(txt)?;
    // Nur für die installierte Version: In „Programme“ kann kein anderes Programm die EXE austauschen
    if an && !exe.starts_with(env("ProgramFiles")) { return Err("Das geht nur mit dem installierten Rigly, nicht mit einer kopierten Datei.".into()); }
    match powershell_bis(&skript(an, &exe.display().to_string()), || false)? { Some(_) => { log(&format!("Start ohne Nachfrage: {}", if an { "an" } else { "aus" })); Ok(()) } None => Ok(()) }
}
#[cfg(test)]
pub fn skripte() { for a in [true, false] { let _ = ps_schritt("t", &skript(a, r"C:\Program Files\Rigly\Rigly.exe")); } }
