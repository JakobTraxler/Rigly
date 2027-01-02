//! Sicherheit: Virensuche und Einstellungen des Windows Defender. Rigly bringt keinen eigenen Virenschutz mit.
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct Stand { pub dienst: bool, pub echtzeit: bool, pub gesperrt: bool, pub signatur: Option<String>, pub alter: Option<f64>, pub schnell: Option<String>, pub voll: Option<String>, pub pua: bool, pub cloud: bool, pub ordner: bool, pub ausnahmen: Option<Vec<String>>, pub andere: Option<Vec<String>>, pub brandmauer: Option<Vec<String>>, pub funde: Option<Vec<Fund>> }
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct Fund { pub name: Option<String>, pub zeit: Option<String>, pub ort: Option<String>, pub weg: bool }
const LESEN: &str = "$z={param($d)if($d -and $d.Year -gt 2000){$d.ToString('dd.MM.yyyy HH:mm')}};$s=$null;$p=$null;try{$s=Get-MpComputerStatus -EA Stop;$p=Get-MpPreference -EA Stop}catch{};\
    $a=@();try{$a=@(Get-CimInstance -Namespace root/SecurityCenter2 -ClassName AntiVirusProduct -EA Stop|?{$_.displayName -notlike '*Defender*'}|%{\"$($_.displayName)\"})}catch{};$f=@();try{$f=@(Get-NetFirewallProfile -EA Stop|?{\"$($_.Enabled)\" -ne 'True'}|%{\"$($_.Name)\"})}catch{};\
    $n=@{};try{Get-MpThreat -EA Stop|%{$n[\"$($_.ThreatID)\"]=$_.ThreatName}}catch{};$t=@();try{$t=@(Get-MpThreatDetection -EA Stop|Sort-Object InitialDetectionTime -Descending|Select-Object -First 20|%{[pscustomobject]@{name=\"$($n[\"$($_.ThreatID)\"])\";zeit=(&$z $_.InitialDetectionTime);ort=\"$(@($_.Resources)[0])\";weg=[bool]$_.ActionSuccess}})}catch{};\
    [pscustomobject]@{dienst=[bool]$s.AntivirusEnabled;echtzeit=[bool]$s.RealTimeProtectionEnabled;gesperrt=[bool]$s.IsTamperProtected;signatur=\"$($s.AntivirusSignatureVersion)\";alter=$(if($s){[double]$s.AntivirusSignatureAge});schnell=(&$z $s.QuickScanEndTime);voll=(&$z $s.FullScanEndTime);pua=($p.PUAProtection -eq 1);cloud=([int]$p.MAPSReporting -gt 0);ordner=($p.EnableControlledFolderAccess -eq 1);ausnahmen=@($p.ExclusionPath|?{$_ -and $_ -notlike 'N/A*'}|%{\"$_\"});andere=$a;brandmauer=$f;funde=$t}|ConvertTo-Json -Depth 4 -Compress";
pub fn laden() -> Erg<Stand> { ps_json::<Stand>(LESEN)?.into_iter().next().ok_or("Der Windows-Virenschutz antwortet nicht.".into()) }
const AUFGABE: &str = "Rigly Virenschutz wieder an";
/// Schutz kurz aus; eine Windows-Aufgabe schaltet ihn sicher wieder ein, auch wenn Rigly dann nicht mehr läuft
fn pause(min: u32) -> String {
    format!("$n={0};$w='Set-MpPreference -DisableRealtimeMonitoring $false;Unregister-ScheduledTask -TaskName '''+$n+''' -Confirm:$false';$a=New-ScheduledTaskAction -Execute 'powershell.exe' -Argument ('-NoProfile -WindowStyle Hidden -EncodedCommand '+[Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($w)));\
        $t=@((New-ScheduledTaskTrigger -Once -At (Get-Date).AddMinutes({min})),(New-ScheduledTaskTrigger -AtStartup));$q=New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries;$null=Register-ScheduledTask -TaskName $n -Action $a -Trigger $t -Settings $q -User 'SYSTEM' -RunLevel Highest -Force;\
        Set-MpPreference -DisableRealtimeMonitoring $true;Start-Sleep 2;if((Get-MpComputerStatus).RealTimeProtectionEnabled){{Unregister-ScheduledTask -TaskName $n -Confirm:$false;throw 'Windows hat das nicht zugelassen. Meist verhindert es der Manipulationsschutz.'}};'Der Echtzeitschutz ist für {min} Minuten aus und geht dann von selbst wieder an.'", ps_text(AUFGABE))
}
fn wieder_an() -> String { format!("Set-MpPreference -DisableRealtimeMonitoring $false;Unregister-ScheduledTask -TaskName {} -Confirm:$false -EA SilentlyContinue;Start-Sleep 2;if(-not (Get-MpComputerStatus).RealTimeProtectionEnabled){{throw 'Der Schutz ist noch aus. Bitte in Windows-Sicherheit einschalten.'}};'Der Echtzeitschutz ist wieder an.'", ps_text(AUFGABE)) }
fn mpcmd() -> std::path::PathBuf {
    // Die neueste Fassung liegt in einem Ordner mit Versionsnummer
    let o = env("ProgramData").join(r"Microsoft\Windows Defender\Platform");
    let mut v: Vec<_> = std::fs::read_dir(o).into_iter().flatten().flatten().map(|e| e.path().join("MpCmdRun.exe")).filter(|p| p.is_file()).collect();
    v.sort();
    v.pop().unwrap_or_else(|| env("ProgramFiles").join(r"Windows Defender\MpCmdRun.exe"))
}
fn scan(t: &str, a: &[&str]) -> Schritt { let mut s = schritt(t, mpcmd(), &[&["-Scan"], a].concat()); s.titel = t.into(); s }
/// Als Ausnahme unzulässig: ganze Laufwerke, Windows, der Benutzerordner und Downloads
pub fn ausnahme_ok(p: &std::path::Path) -> Erg<()> {
    let Some(n) = norm(p).filter(|n| n.len() > 3) else { return Err("Ein ganzes Laufwerk sollte keine Ausnahme sein.".into()) };
    let up = env("USERPROFILE");
    for s in [windir(), env("ProgramFiles"), env("ProgramFiles(x86)"), env("ProgramData"), env("TEMP"), up.clone(), up.join("Downloads"), up.join("AppData"), up.join(r"AppData\Local"), up.join(r"AppData\Roaming")] { if let Some(s) = norm(&s) { if n == s || s.starts_with(&format!("{n}\\")) { return Err("Dieser Ordner ist zu wichtig oder zu allgemein. Nimm nur genau den Ordner, um den es geht.".into()); } } }
    if norm(&windir()).is_some_and(|w| n.starts_with(&format!("{w}\\"))) { return Err("Ordner von Windows sollten keine Ausnahme sein.".into()); }
    Ok(())
}
#[derive(Default)]
pub struct Sicherheit { pub v: Laden<Stand>, lief: bool, minuten: u32 }
impl Sicherheit {
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        let laeuft = g.kon.laeuft();
        self.v.pruef();
        if self.v.nie() || self.lief && !laeuft { self.lief = false; self.v.start(|_| laden()); }
        if self.minuten == 0 { self.minuten = 15; }
        kopf_mit(ui, "Sicherheit", "Virensuche und Schutz von Windows, alles an einem Ort.", |ui| { if ui.button("Windows-Sicherheit öffnen").clicked() { oeffnen("windowsdefender:"); } if ui.add_enabled(!self.v.laeuft(), Button::new("Neu laden")).clicked() { self.v.start(|_| laden()); } if self.v.laeuft() { ui.spinner(); } });
        if let Some(f) = &self.v.fehler { fehler(ui, f); }
        let Some(s) = self.v.da.clone() else { return };
        let mut los: Option<(&str, Vec<Schritt>)> = None;
        let andere = s.andere.clone().unwrap_or_default();
        if !s.dienst { hinweis(ui, if andere.is_empty() { SCHLECHT } else { BLAU }, &if andere.is_empty() { "Der Virenschutz von Windows ist aus, und Rigly sieht keinen anderen.".into() } else { format!("{} übernimmt den Schutz. Der Windows Defender pausiert deshalb, seine Suche geht hier nicht.", andere.join(" und ")) }); }
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                sym_ui(ui, Sym::Schild, 44.0, if s.echtzeit || !andere.is_empty() { GUT } else { SCHLECHT });
                ui.add_space(6.0);
                let b = ui.available_width() - 320.0;
                ui.vertical(|ui| { ui.set_width(b); ui.spacing_mut().item_spacing.y = 2.0; ui.label(fett(if s.echtzeit { "Du bist geschützt" } else if !andere.is_empty() { "Ein anderes Programm schützt dich" } else { "Der Echtzeitschutz ist aus" }, 18.0)); leise(ui, format!("Virenliste {}. Letzte schnelle Suche: {}, vollständige: {}.", match s.alter { Some(a) if a < 1.0 => "von heute".to_string(), Some(a) if a < 1000.0 => format!("{a:.0} Tage alt"), _ => "unbekannt".into() }, s.schnell.as_deref().unwrap_or("noch nie"), s.voll.as_deref().unwrap_or("noch nie"))); });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !s.echtzeit && s.dienst { if haupt_an(ui, !laeuft, "Wieder einschalten").clicked() { los = Some(("Schutz einschalten", vec![ps_schritt("Echtzeitschutz", &wieder_an())])); } }
                    if ui.add_enabled(!laeuft && s.dienst, Button::new("Virenliste aktualisieren")).clicked() { los = Some(("Virenliste aktualisieren", vec![schritt("Neue Virenliste laden", mpcmd(), &["-SignatureUpdate"])])); }
                });
            });
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Nach Viren suchen", 16.0));
            let an = !laeuft && s.dienst;
            ui.horizontal(|ui| {
                if haupt_an(ui, an, "Schnelle Suche").on_hover_text("Die üblichen Verstecke, ein paar Minuten").clicked() { los = Some(("Schnelle Virensuche", vec![scan("Schnelle Suche", &["-ScanType", "1"])])); }
                if ui.add_enabled(an, Button::new("Alles durchsuchen")).on_hover_text("Alle Dateien, kann Stunden dauern").clicked() { los = Some(("Vollständige Virensuche", vec![scan("Vollständige Suche", &["-ScanType", "2"])])); }
                if ui.add_enabled(an, Button::new("Ordner prüfen …")).clicked() { if let Some(p) = rfd::FileDialog::new().pick_folder() { let p = p.display().to_string(); los = Some(("Ordner prüfen", vec![scan(&p, &["-ScanType", "3", "-File", &p])])); } }
                if ui.add_enabled(an, Button::new("Beim Neustart suchen …")).on_hover_text("Findet auch, was sich im laufenden Windows versteckt").clicked() { self.lief = true; g.frag("Jetzt neu starten und suchen?", "Windows startet sofort neu und sucht etwa 15 Minuten lang, bevor es hochfährt. Speichere vorher alles.", "Neu starten", true, |g| { g.befehl("Suche beim Neustart", vec![ps_schritt("Offline-Suche", "Start-MpWDOScan")]); }); }
            });
            leise(ui, "Gesucht wird mit dem Windows Defender. Du kannst währenddessen weiterarbeiten.");
        });
        if s.dienst { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Kurz pausieren", 16.0));
            if s.gesperrt {
                leise(ui, "Der Manipulationsschutz von Windows ist an. Er verhindert, dass Programme den Virenschutz abschalten, und das gilt auch für Rigly. Ausschalten kannst du ihn nur selbst in Windows-Sicherheit. Schlägt der Schutz bei einem bestimmten Ordner an, ist eine Ausnahme unten meistens der bessere Weg.");
                if ui.button("Schutz in Windows-Sicherheit ändern").clicked() { oeffnen("windowsdefender://threatsettings"); }
            } else {
                ui.horizontal(|ui| {
                    ComboBox::from_id_salt("pause").selected_text(format!("{} Minuten", self.minuten)).width(110.0).show_ui(ui, |ui| for m in [5u32, 15, 30, 60] { ui.selectable_value(&mut self.minuten, m, format!("{m} Minuten")); });
                    let m = self.minuten;
                    if ui.add_enabled(!laeuft && s.echtzeit, Button::new("Echtzeitschutz pausieren")).clicked() { self.lief = true; g.frag("Virenschutz pausieren?", format!("Für {m} Minuten prüft Windows neue Dateien nicht. Öffne in dieser Zeit nur, was du sicher kennst. Danach und nach jedem Neustart schaltet sich der Schutz von selbst wieder ein, auch wenn Rigly nicht läuft."), "Pausieren", true, move |g| { g.befehl("Virenschutz pausieren", vec![ps_schritt("Echtzeitschutz aus", &pause(m))]); }); }
                });
                leise(ui, "Der Schutz geht nach der Zeit von selbst wieder an.");
            }
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fett("Einstellungen", 16.0));
            for (an, t, u, n, ja, nein) in [(s.pua, "Unerwünschte Programme blockieren", "Hält Werbe-Beigaben und fragwürdige Installer auf", "PUAProtection", "Enabled", "Disabled"), (s.cloud, "Schutz aus der Cloud", "Erkennt neue Viren schneller, schickt dafür Angaben über verdächtige Dateien an Microsoft", "MAPSReporting", "Advanced", "Disabled"), (s.ordner, "Dokumente vor Erpressern schützen", "Unbekannte Programme dürfen Dokumente und Bilder nicht ändern. Manche harmlosen Programme musst du dann erst erlauben", "EnableControlledFolderAccess", "Enabled", "Disabled")] {
                let mut x = an;
                ui.add_enabled_ui(!laeuft, |ui| if ui.checkbox(&mut x, t).changed() {
                    let w = if x { ja } else { nein };
                    let sk = format!("Set-MpPreference -{n} {w};Start-Sleep 1;'Übernommen.'");
                    if an && n != "EnableControlledFolderAccess" { self.lief = true; let sk = sk.clone(); g.frag(&format!("„{t}“ ausschalten?"), "Dein PC ist danach schlechter geschützt. Einschalten geht hier jederzeit wieder.", "Ausschalten", true, move |g| { g.befehl("Sicherheit", vec![ps_schritt(t, &sk)]); }); } else { los = Some(("Sicherheit", vec![ps_schritt(t, &sk)])); }
                });
                leise(ui, u);
            }
        });
        karte(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(fett("Ausnahmen", 16.0)); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.add_enabled(!laeuft, Button::new("Ordner ausnehmen …")).clicked() { if let Some(p) = rfd::FileDialog::new().pick_folder() { match ausnahme_ok(&p) { Err(e) => g.sag(e, false), Ok(_) => { self.lief = true; let p = p.display().to_string(); g.frag("Ordner vom Virenschutz ausnehmen?", format!("{p}\n\nWas hier liegt, prüft Windows nicht mehr. Ein Virus in diesem Ordner würde nicht auffallen. Nimm die Ausnahme wieder weg, wenn du sie nicht mehr brauchst."), "Ausnehmen", true, move |g| { g.befehl("Ausnahme", vec![ps_schritt("Ausnahme eintragen", &format!("Add-MpPreference -ExclusionPath {};'Eingetragen.'", ps_text(&p)))]); }); } } } }); });
            let v = s.ausnahmen.clone().unwrap_or_default();
            if v.is_empty() { leise(ui, "Keine. So ist es am sichersten."); }
            for p in v { ui.horizontal(|ui| { let c = schwach(ui); sym_ui(ui, Sym::Ordner, 16.0, c); ui.with_layout(Layout::right_to_left(Align::Center), |ui| { if ui.add_enabled(!laeuft, Button::new("Entfernen").small()).clicked() { los = Some(("Ausnahme", vec![ps_schritt("Ausnahme entfernen", &format!("Remove-MpPreference -ExclusionPath {};'Entfernt.'", ps_text(&p)))])); } ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(&p).truncate())); }); }); }
        }); }
        ui.columns(2, |c| {
            karte(&mut c[0], |ui| { ui.set_width(ui.available_width()); ui.label(fett("Firewall", 16.0)); let f = s.brandmauer.clone().unwrap_or_default(); if f.is_empty() { ui.horizontal(|ui| { sym_ui(ui, Sym::Haken, 16.0, GUT); ui.label("In allen Netzen an"); }); } else { hinweis(ui, MITTEL, &format!("Aus in: {}", f.iter().map(|x| match x.as_str() { "Domain" => "Firmennetz", "Private" => "privates Netz", "Public" => "öffentliches Netz", x => x }).collect::<Vec<_>>().join(", "))); } ui.horizontal(|ui| if ui.button("Firewall öffnen").clicked() { oeffnen("windowsdefender://network"); }); });
            karte(&mut c[1], |ui| { ui.set_width(ui.available_width()); ui.label(fett("Zuletzt gefunden", 16.0)); let f = s.funde.clone().unwrap_or_default(); if f.is_empty() { ui.horizontal(|ui| { sym_ui(ui, Sym::Haken, 16.0, GUT); ui.label("Keine Funde bekannt"); }); } for x in f.iter().take(6) { ui.horizontal(|ui| { sym_ui(ui, Sym::Warnung, 16.0, if x.weg { MITTEL } else { SCHLECHT }); ui.add(Label::new(format!("{} {}", x.name.as_deref().filter(|n| !n.is_empty()).unwrap_or("Unbekannt"), x.zeit.as_deref().unwrap_or(""))).truncate()).on_hover_text(x.ort.as_deref().unwrap_or("")); }); } ui.horizontal(|ui| if ui.button("Schutzverlauf").clicked() { oeffnen("windowsdefender://history"); }); });
        });
        if let Some((t, s)) = los { self.lief = true; g.befehl(t, s); }
    }
}
#[cfg(test)]
pub fn skripte() { let _ = laden(); ps_schritt("a", &pause(5)); ps_schritt("b", &wieder_an()); }
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> { vec![("Virenschutz", laden().map(|s| format!("{s:?}"))), ("MpCmdRun", Ok(format!("{} {}", mpcmd().display(), mpcmd().is_file())))] }
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keine_zu_grossen_ausnahmen() {
        for p in [r"C:\".into(), windir(), windir().join("System32"), env("USERPROFILE"), env("ProgramFiles"), env("USERPROFILE").join("Downloads")] { assert!(ausnahme_ok(&p).is_err(), "{}", p.display()); }
        assert!(ausnahme_ok(std::path::Path::new(r"D:\Projekte\Arduino")).is_ok());
    }
}
