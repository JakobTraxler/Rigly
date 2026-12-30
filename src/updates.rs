//! Programm-Updates (winget), Treiber (Windows Update), Autostart.
use crate::reg::{self, Wurzel};
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use egui_extras::Column;
use std::collections::HashSet;

pub fn winget_exe() -> std::path::PathBuf {
    env("LOCALAPPDATA").join(r"Microsoft\WindowsApps\winget.exe")
}
pub fn winget(titel: &str, a: &[&str]) -> Schritt {
    let mut v = a.to_vec();
    v.extend(["--accept-source-agreements", "--accept-package-agreements", "--disable-interactivity"]);
    schritt(titel, winget_exe(), &v)
}
#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Upd { pub name: String, pub id: String, pub alt: String, pub neu: String, pub quelle: String }
/// Tabelle von „winget upgrade“ lesen. Die Spalten beginnen dort, wo die Wörter der Kopfzeile beginnen (sprachunabhängig).
pub fn winget_tabelle(t: &str) -> Vec<Upd> {
    let z: Vec<Vec<char>> = t.lines().map(|l| l.rsplit('\r').find(|x| !x.trim().is_empty()).unwrap_or("").chars().collect()).collect();
    let mut v = vec![];
    let mut sp: Option<Vec<usize>> = None;
    for i in 0..z.len() {
        let strich = z[i].len() > 20 && z[i].iter().all(|c| *c == '-');
        if strich && i > 0 {
            let k = &z[i - 1];
            let s: Vec<usize> = (0..k.len()).filter(|j| k[*j] != ' ' && (*j == 0 || k[*j - 1] == ' ')).collect();
            sp = (s.len() == 5 || s.len() == 4).then_some(s);
            continue;
        }
        let Some(s) = &sp else { continue };
        if z.get(i + 1).is_some_and(|n| n.len() > 20 && n.iter().all(|c| *c == '-')) { sp = None; continue; }
        let feld = |n: usize| -> String {
            let a = s.get(n).copied().unwrap_or(usize::MAX).min(z[i].len());
            let e = s.get(n + 1).copied().unwrap_or(usize::MAX).min(z[i].len());
            z[i][a..e].iter().collect::<String>().trim().to_string()
        };
        // Datenzeilen haben an jeder Spaltengrenze ein Leerzeichen; die Schlusszeile („5 Upgrades verfügbar“) nicht
        let grenze = s[1..4].iter().all(|b| *b < z[i].len() && z[i][*b - 1] == ' ' && z[i][*b] != ' ');
        let u = Upd { name: feld(0), id: feld(1), alt: feld(2), neu: feld(3), quelle: feld(4) };
        if grenze && !u.id.is_empty() && !u.id.contains(' ') && !u.neu.contains(' ') { v.push(u); }
    }
    v.dedup();
    v
}
/// Vom Nutzer ausgeblendet? winget kürzt lange Kennungen mit „…“, dann zählt der Name.
pub fn versteckt(u: &Upd, aus: &[(String, String)]) -> bool { aus.iter().any(|(id, n)| if u.id.contains('…') || id.contains('…') { *n == u.name } else { *id == u.id }) }
pub fn updates_laden() -> Erg<Vec<Upd>> {
    let o = still(winget_exe()).args(["upgrade", "--accept-source-agreements", "--disable-interactivity"]).output()
        .map_err(|_| "winget fehlt. Es gehört zum „App-Installer“ aus dem Microsoft Store.".to_string())?;
    Ok(winget_tabelle(&entziffern(&o.stdout)))
}
#[derive(Clone, serde::Deserialize, Default)]
#[serde(default)]
pub struct Treiber { pub id: String, pub titel: String, pub firma: Option<String>, pub datum: Option<String>, pub mb: f64 }
#[derive(Clone, serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub struct Geraet { pub name: Option<String>, pub firma: Option<String>, pub version: Option<String>, pub datum: Option<String>, pub code: u32 }
fn treiber_laden() -> Erg<Vec<Treiber>> {
    ps_json("$ErrorActionPreference='Stop';$r=(New-Object -ComObject Microsoft.Update.Session).CreateUpdateSearcher().Search(\"IsInstalled=0 and Type='Driver' and IsHidden=0\");\
        @($r.Updates|%{[pscustomobject]@{id=$_.Identity.UpdateID;titel=$_.Title;firma=$_.DriverProvider;datum=$(if($_.DriverVerDate){$_.DriverVerDate.ToString('yyyy-MM-dd')});mb=[math]::Round($_.MaxDownloadSize/1MB,1)}})|ConvertTo-Json -Compress")
}
pub fn geraete_laden() -> Erg<Vec<Geraet>> {
    let mut v: Vec<Geraet> = ps_json("@(Get-CimInstance Win32_PnPEntity|?{$_.ConfigManagerErrorCode -notin 0,45}|%{[pscustomobject]@{name=$(if($_.Name){$_.Name}else{$_.DeviceID});firma=$_.Manufacturer;code=[int]$_.ConfigManagerErrorCode}})+\
        @(Get-CimInstance Win32_PnPSignedDriver|?{$_.DriverProviderName -and $_.DriverProviderName -notmatch '^Microsoft' -and $_.DeviceName}|Sort-Object DeviceName -Unique|%{[pscustomobject]@{name=$_.DeviceName;firma=$_.DriverProviderName;version=$_.DriverVersion;datum=$(if($_.DriverDate){$_.DriverDate.ToString('yyyy-MM-dd')});code=0}})|ConvertTo-Json -Compress")?;
    v.sort_by(|a, b| b.code.cmp(&a.code).then(a.name.cmp(&b.name)));
    Ok(v)
}

fn treiber_skript(l: &str) -> String {
    format!("$ids=@({l});$s=New-Object -ComObject Microsoft.Update.Session;$r=$s.CreateUpdateSearcher().Search(\"IsInstalled=0 and Type='Driver' and IsHidden=0\");\
                                    $c=New-Object -ComObject Microsoft.Update.UpdateColl;foreach($u in $r.Updates){{if($ids -contains $u.Identity.UpdateID){{if(-not $u.EulaAccepted){{$u.AcceptEula()}};[void]$c.Add($u);'Lade: '+$u.Title}}}};if($c.Count -eq 0){{throw 'Treiber nicht mehr verfügbar'}};\
                                    $d=$s.CreateUpdateDownloader();$d.Updates=$c;[void]$d.Download();'Installiere …';$i=$s.CreateUpdateInstaller();$i.Updates=$c;$e=$i.Install();for($k=0;$k -lt $c.Count;$k++){{$rc=$e.GetUpdateResult($k).ResultCode;$(if($rc -eq 2){{'OK: '}}else{{\"Nicht installiert ($rc): \"}})+$c.Item($k).Title}};if($e.RebootRequired){{'Bitte Windows neu starten.'}};if($e.ResultCode -ne 2){{throw 'Nicht alle Treiber wurden installiert.'}}")
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    vec![("winget", updates_laden().map(|v| format!("{} {:?}", v.len(), v.iter().take(4).collect::<Vec<_>>()))), ("Geräte", geraete_laden().map(|v| format!("{} {:?}", v.len(), v.iter().take(3).map(|g| (g.name.clone(), g.code)).collect::<Vec<_>>()))),
        ("Autostart", autostart_laden().map(|v| format!("{} {:?}", v.len(), v.iter().take(4).map(|a| (&a.name, a.an, a.fehlt)).collect::<Vec<_>>()))), ("Treibersuche", treiber_laden().map(|v| v.len().to_string()))]
}
#[cfg(test)]
pub fn skripte() {
    let _ = (treiber_laden(), geraete_laden(), autostart_laden());
    ps_schritt("t", &treiber_skript("'a','b'"));
    let a = Auto { name: "A'b".into(), befehl: String::new(), an: true, ort: Ort::Aufgabe { pfad: r"\Foo\".into() }, fehlt: false };
    let _ = (schalten(&a, true), schalten(&a, false));
}
// ------------------------------------------------------------------ Autostart
#[derive(Clone, PartialEq, Debug)]
pub enum Ort { Reg { w: Wurzel, zustand: &'static str, pfad: &'static str }, Ordner { w: Wurzel, pfad: std::path::PathBuf }, Aufgabe { pfad: String } }
#[derive(Clone, Debug)]
pub struct Auto { pub name: String, pub befehl: String, pub an: bool, pub ort: Ort, pub fehlt: bool }
const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const FREIGABE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
fn ist_an(w: Wurzel, z: &str, n: &str) -> bool {
    // Gleiche Stelle wie der Windows-Taskmanager: ungerades erstes Byte = deaktiviert
    reg::auf(w, &format!(r"{FREIGABE}\{z}")).and_then(|k| k.get_value(n).ok()).and_then(|v| v.first().copied()).map(|b| b & 1 == 0).unwrap_or(true)
}
pub fn autostart_reg() -> Vec<Auto> {
    let mut v = vec![];
    for (w, p, z) in [(Wurzel::Hkcu, RUN, "Run"), (Wurzel::Hklm, RUN, "Run"), (Wurzel::Hklm, RUN32, "Run32")] {
        for n in reg::werte(w, p).into_iter().filter(|n| !n.is_empty()) {
            let b = reg::text(&reg::auf(w, p).unwrap(), &n);
            if b.is_empty() { continue; }
            v.push(Auto { an: ist_an(w, z, &n), fehlt: crate::aufraeumen::befehl_tot(&b), name: n, befehl: b, ort: Ort::Reg { w, zustand: z, pfad: p } });
        }
    }
    for (w, o) in [(Wurzel::Hkcu, env("APPDATA")), (Wurzel::Hklm, env("ProgramData"))] {
        for e in std::fs::read_dir(o.join(r"Microsoft\Windows\Start Menu\Programs\Startup")).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.eq_ignore_ascii_case("desktop.ini") { continue; }
            v.push(Auto { an: ist_an(w, "StartupFolder", &n), name: n.trim_end_matches(".lnk").into(), befehl: e.path().display().to_string(), ort: Ort::Ordner { w, pfad: e.path() }, fehlt: false });
        }
    }
    v
}
pub fn autostart_laden() -> Erg<Vec<Auto>> {
    #[derive(serde::Deserialize)]
    struct T { n: String, p: String, b: Option<String>, an: bool }
    let mut v = autostart_reg();
    let t: Vec<T> = ps_json("@(Get-ScheduledTask|?{$_.TaskPath -notlike '\\Microsoft\\*' -and ($_.Triggers|?{$_.CimClass.CimClassName -in 'MSFT_TaskLogonTrigger','MSFT_TaskBootTrigger'})}|%{[pscustomobject]@{n=$_.TaskName;p=$_.TaskPath;b=\"$(@($_.Actions)[0].Execute) $(@($_.Actions)[0].Arguments)\";an=($_.State -ne 'Disabled')}})|ConvertTo-Json -Compress")
        .unwrap_or_else(|e| { log(&format!("Aufgabenplanung: {e}")); vec![] });
    v.extend(t.into_iter().map(|t| Auto { name: t.n, befehl: t.b.unwrap_or_default(), an: t.an, ort: Ort::Aufgabe { pfad: t.p }, fehlt: false }));
    v.sort_by_key(|a| a.name.to_lowercase());
    Ok(v)
}
pub fn schalten(a: &Auto, an: bool) -> Erg<()> {
    let setz = |w: Wurzel, z: &str, n: &str| -> Erg<()> {
        let mut b = [0u8; 12];
        b[0] = if an { 2 } else { 3 };
        if !an {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            b[4..].copy_from_slice(&((t.as_secs() + 11_644_473_600) * 10_000_000).to_le_bytes());
        }
        w.key().create(format!(r"{FREIGABE}\{z}")).and_then(|k| k.set_bytes(n, windows_registry::Type::Bytes, &b)).map_err(|e| e.message().to_string())
    };
    log(&format!("Autostart {}: {}", if an { "an" } else { "aus" }, a.name));
    match &a.ort {
        Ort::Reg { w, zustand, .. } => setz(*w, zustand, &a.name),
        Ort::Ordner { w, pfad } => setz(*w, "StartupFolder", &pfad.file_name().unwrap_or_default().to_string_lossy()),
        Ort::Aufgabe { pfad } => powershell(&format!("$ErrorActionPreference='Stop';{}-ScheduledTask -TaskName {} -TaskPath {}|Out-Null;'ok'", if an { "Enable" } else { "Disable" }, ps_text(&a.name), ps_text(pfad))).map(|_| ()),
    }
}

// ------------------------------------------------------------------ Seite
#[derive(Default)]
pub struct SeiteUpdates {
    tab: usize,
    pub upd: Laden<Vec<Upd>>,
    wahl: HashSet<String>,
    alle_zeigen: bool,
    trb: Laden<Vec<Treiber>>,
    trb_wahl: HashSet<String>,
    pub ger: Laden<Vec<Geraet>>,
    pub auto: Laden<Vec<Auto>>,
    schalt: Option<Job<()>>,
    lief: bool,
}
impl SeiteUpdates {
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Updates & Treiber", "Neue Versionen für deine Programme und Treiber aus Windows Update.");
        reiter(ui, &mut self.tab, &[(0, "Programme"), (1, "Treiber-Updates"), (2, "Installierte Treiber")]);
        let laeuft = g.kon.laeuft();
        match self.tab {
            0 => {
                self.upd.pruef();
                if self.upd.nie() || (self.lief && !laeuft) { self.lief = false; self.wahl.clear(); self.upd.start(|_| updates_laden()); }
                let (weg, v): (Vec<Upd>, Vec<Upd>) = self.upd.da.clone().unwrap_or_default().into_iter().partition(|u| versteckt(u, &g.opt.ausgeblendet));
                self.wahl.retain(|w| v.iter().any(|u| &u.id == w));
                let mut neu = None;
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.upd.laeuft(), Button::new("Neu suchen")).clicked() { self.upd.start(|_| updates_laden()); }
                    if self.upd.laeuft() { ui.spinner(); ui.label(if v.is_empty() { "winget sucht …".to_string() } else { format!("{} vom letzten Mal, winget sucht neu …", v.len()) }); } else { leise(ui, if self.upd.fehler.is_some() { String::new() } else if v.is_empty() { "Keine Updates gefunden.".to_string() } else { format!("{} Updates verfügbar", v.len()) }); }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if haupt_an(ui, !self.wahl.is_empty() && !laeuft && !self.upd.laeuft(), &format!("{} aktualisieren", self.wahl.len())).clicked() {
                            let s: Vec<Upd> = v.iter().filter(|u| self.wahl.contains(&u.id)).cloned().collect();
                            self.lief = true;
                            let n = s.iter().map(|u| format!("• {} {} auf {}", u.name, u.alt, u.neu)).collect::<Vec<_>>().join("\n");
                            g.frag("Programme aktualisieren?", format!("{n}\n\nwinget lädt die Installer der Hersteller und nimmt dabei deren Lizenzbedingungen an. Schließe die Programme am besten vorher."), "Aktualisieren", false, move |g| {
                                g.befehl("Programme aktualisieren", s.iter().map(|u| winget(&u.name, &["upgrade", "--id", &u.id, "-e", "--silent"])).collect());
                            });
                        }
                        if ui.button("Alle auswählen").clicked() { self.wahl = v.iter().filter(|u| !u.id.contains('…')).map(|u| u.id.clone()).collect(); }
                    });
                });
                if let Some(f) = &self.upd.fehler { hinweis(ui, SCHLECHT, f); }
                if !g.opt.ausgeblendet.is_empty() {
                    if ui.horizontal(|ui| ui.add(Button::new(format!("{} ausgeblendet {}", g.opt.ausgeblendet.len(), if self.alle_zeigen { "(zuklappen)" } else { "(ansehen)" })).frame(false)).clicked()).inner { self.alle_zeigen = !self.alle_zeigen; }
                    if self.alle_zeigen {
                        karte(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::vertical().max_height(150.0).show(ui, |ui| for (id, n) in &g.opt.ausgeblendet {
                                ui.horizontal(|ui| {
                                    if ui.button("Wieder anzeigen").clicked() { neu = Some((id.clone(), n.clone(), false)); }
                                    ui.label(n);
                                    if let Some(u) = weg.iter().find(|u| &u.id == id) { leise(ui, format!("{} auf {}", u.alt, u.neu)); }
                                });
                            });
                        });
                    }
                }
                egui_tabelle(ui, "upd", &[Column::exact(34.0), Column::remainder().at_least(220.0).clip(true), Column::initial(250.0).clip(true), Column::initial(120.0).clip(true), Column::initial(120.0).clip(true), Column::exact(110.0)])
                    .header(26.0, |mut h| for t in ["", "Programm", "Kennung", "Installiert", "Neu", ""] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
                    .body(|b| b.rows(30.0, v.len(), |mut r| {
                        let u = &v[r.index()];
                        r.col(|ui| haken(ui, &mut self.wahl, &u.id, !u.id.contains('…')));
                        r.col(|ui| { ui.add(Label::new(&u.name).truncate()); });
                        r.col(|ui| { let c = schwach(ui); ui.add(Label::new(RichText::new(&u.id).color(c)).truncate()); });
                        r.col(|ui| { ui.label(&u.alt); });
                        r.col(|ui| { ui.label(fett(&u.neu, 14.0).color(GUT)); });
                        r.col(|ui| if ui.button("Ausblenden").on_hover_text("Dieses Programm bei der Update-Suche nicht mehr anzeigen").clicked() { neu = Some((u.id.clone(), u.name.clone(), true)); });
                    }));
                if let Some((id, n, aus)) = neu {
                    g.opt.ausgeblendet.retain(|x| x.0 != id);
                    if aus { g.opt.ausgeblendet.push((id, n)); g.opt.ausgeblendet.sort_by_key(|x| x.1.to_lowercase()); }
                    g.opt.speichern();
                }
            }
            1 => {
                self.trb.pruef();
                if self.lief && !laeuft { self.lief = false; self.trb_wahl.clear(); self.trb.start(|_| treiber_laden()); }
                let v = self.trb.da.clone().unwrap_or_default();
                ui.horizontal(|ui| {
                    if haupt_an(ui, !self.trb.laeuft(), "Treiber suchen").clicked() { self.trb.start(|_| treiber_laden()); }
                    if self.trb.laeuft() { ui.spinner(); ui.label("Windows Update sucht, das dauert bis zu zwei Minuten …"); } else if self.trb.da.is_some() { leise(ui, if v.is_empty() { "Windows Update bietet keine neuen Treiber an.".to_string() } else { format!("{} Treiber gefunden", v.len()) }); }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| if haupt_an(ui, !self.trb_wahl.is_empty() && !laeuft, &format!("{} installieren", self.trb_wahl.len())).clicked() {
                        let ids: Vec<String> = self.trb_wahl.iter().cloned().collect();
                        let n = v.iter().filter(|t| self.trb_wahl.contains(&t.id)).map(|t| format!("• {}", t.titel)).collect::<Vec<_>>().join("\n");
                        self.lief = true;
                        g.frag("Treiber installieren?", format!("{n}\n\nVorher wird ein Wiederherstellungspunkt angelegt. Lizenzbedingungen aus Windows Update werden angenommen. Der Bildschirm kann kurz flackern."), "Installieren", false, move |g| {
                            let l = ids.iter().map(|i| ps_text(i)).collect::<Vec<_>>().join(",");
                            g.befehl("Treiber installieren", vec![
                                ps_schritt("Wiederherstellungspunkt", &crate::windows_seite::punkt_skript("Rigly: vor Treiber-Update")),
                                ps_schritt("Treiber laden und installieren", &treiber_skript(&l))]);
                        });
                    });
                });
                leise(ui, "Quelle ist ausschließlich Windows Update. Grafiktreiber von NVIDIA kommen aktueller über die NVIDIA App.");
                if let Some(f) = &self.trb.fehler { hinweis(ui, SCHLECHT, f); }
                egui_tabelle(ui, "trb", &[Column::exact(34.0), Column::remainder().clip(true), Column::initial(180.0).clip(true), Column::initial(100.0), Column::initial(90.0)])
                    .header(26.0, |mut h| for t in ["", "Treiber", "Hersteller", "Datum", "Größe"] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
                    .body(|b| b.rows(30.0, v.len(), |mut r| {
                        let u = &v[r.index()];
                        r.col(|ui| haken(ui, &mut self.trb_wahl, &u.id, true));
                        r.col(|ui| { ui.add(Label::new(&u.titel).truncate()); });
                        r.col(|ui| { ui.label(u.firma.as_deref().unwrap_or("")); });
                        r.col(|ui| { ui.label(u.datum.as_deref().unwrap_or("")); });
                        r.col(|ui| { ui.label(format!("{} MB", zahl(u.mb, 0))); });
                    }));
            }
            _ => {
                self.ger.pruef();
                if self.ger.nie() { self.ger.start(|_| geraete_laden()); }
                let v = self.ger.da.clone().unwrap_or_default();
                let kaputt = v.iter().filter(|x| x.code != 0).count();
                if self.ger.laeuft() { ui.horizontal(|ui| { ui.spinner(); ui.label("Treiber werden gelesen …"); }); }
                else if let Some(f) = &self.ger.fehler { hinweis(ui, SCHLECHT, f); }
                else if kaputt == 0 { hinweis(ui, GUT, "Alle Geräte arbeiten laut Windows richtig."); }
                else { hinweis(ui, MITTEL, &format!("{kaputt} Geräte melden ein Problem. Sie stehen oben in der Liste.")); }
                egui_tabelle(ui, "ger", &[Column::remainder().clip(true), Column::initial(200.0).clip(true), Column::initial(130.0).clip(true), Column::initial(100.0), Column::initial(160.0)])
                    .header(26.0, |mut h| for t in ["Gerät", "Hersteller", "Version", "Datum", "Zustand"] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
                    .body(|b| b.rows(28.0, v.len(), |mut r| {
                        let u = &v[r.index()];
                        for t in [&u.name, &u.firma, &u.version, &u.datum] { r.col(|ui| { ui.add(Label::new(t.as_deref().unwrap_or("")).truncate()); }); }
                        r.col(|ui| match u.code { 0 => marke(ui, "in Ordnung", GUT), 22 => marke(ui, "deaktiviert", MITTEL), 28 => marke(ui, "Treiber fehlt", SCHLECHT), c => marke(ui, &format!("Fehlercode {c}"), SCHLECHT) });
                    }));
            }
        }
    }
    pub fn autostart(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        kopf(ui, "Autostart", "Was mit Windows startet. Ausschalten löscht nichts und lässt sich jederzeit zurücknehmen.");
        self.auto.pruef();
        if self.auto.nie() { self.auto.start(|_| autostart_laden()); }
        if let Some(r) = self.schalt.as_ref().and_then(|j| j.fertig()) {
            self.schalt = None;
            if let Err(e) = r { g.sag(e, false); }
            self.auto.start(|_| autostart_laden());
        }
        let mut v = self.auto.da.clone().unwrap_or_default();
        ui.horizontal(|ui| {
            if ui.button("Neu laden").clicked() { self.auto.start(|_| autostart_laden()); }
            if self.auto.laeuft() || self.schalt.is_some() { ui.spinner(); }
            leise(ui, format!("{} von {} aktiv", v.iter().filter(|a| a.an).count(), v.len()));
        });
        if let Some(f) = &self.auto.fehler { hinweis(ui, SCHLECHT, f); }
        let mut neu = None;
        egui_tabelle(ui, "auto", &[Column::exact(56.0), Column::initial(270.0).clip(true), Column::remainder().clip(true), Column::initial(140.0)])
            .header(26.0, |mut h| for t in ["Aktiv", "Name", "Befehl", "Woher"] { h.col(|ui| { ui.label(fett(t, 13.0)); }); })
            .body(|b| b.rows(32.0, v.len(), |mut r| {
                let a = &mut v[r.index()];
                r.col(|ui| ui.add_enabled_ui(self.schalt.is_none() && !self.auto.laeuft(), |ui| if schalter(ui, &mut a.an).changed() { neu = Some(a.clone()); }).inner);
                r.col(|ui| { ui.add(Label::new(&a.name).truncate()); if a.fehlt { marke(ui, "Datei fehlt", MITTEL); } });
                r.col(|ui| { let c = schwach(ui); ui.add(Label::new(RichText::new(&a.befehl).color(c)).truncate()); });
                r.col(|ui| { ui.label(match a.ort { Ort::Reg { w: Wurzel::Hkcu, .. } => "Benutzer", Ort::Reg { .. } => "Alle Benutzer", Ort::Ordner { .. } => "Autostart-Ordner", Ort::Aufgabe { .. } => "Aufgabenplanung" }); });
            }));
        if let Some(a) = neu {
            let an = a.an;
            if let Some(d) = &mut self.auto.da { if let Some(x) = d.iter_mut().find(|x| x.name == a.name && x.ort == a.ort) { x.an = an; } }
            self.schalt = Some(Job::start(move |_| schalten(&a, an)));
        }
    }
}
pub fn haken(ui: &mut Ui, w: &mut HashSet<String>, id: &str, erlaubt: bool) {
    let mut an = w.contains(id);
    if ui.add_enabled(erlaubt, Checkbox::without_text(&mut an)).changed() {
        if an { w.insert(id.into()); } else { w.remove(id); }
    }
}
pub fn schalter(ui: &mut Ui, an: &mut bool) -> Response {
    let (r, mut a) = ui.allocate_exact_size(vec2(38.0, 21.0), Sense::click());
    if a.clicked() { *an = !*an; a.mark_changed(); }
    let t = ui.ctx().animate_bool_responsive(a.id, *an);
    let c = ui.visuals().widgets.noninteractive.bg_stroke.color.lerp_to_gamma(GUT, t);
    ui.painter().rect_filled(r, 10.5, c);
    ui.painter().circle_filled(pos2(r.left() + 10.5 + t * 17.0, r.center().y), 7.5, Color32::WHITE);
    let w = *an;
    a.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, w, ""));
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn winget_lesen() {
        let t = "\r   - \r   \\ \rName                 ID                 Version  Verfügbar Quelle\n-----------------------------------------------------------------\nMozilla Firefox (de) Mozilla.Firefox    145.0    146.0.1   winget\nGrüße Tool           Foo.Gruesse        1.0      2.0       winget\nAbgeschnitten lang…  Foo.Abgeschnitten… < 1.0    1.1       winget\n3 Aktualisierungen verfügbar.\n\nDie folgenden Pakete haben ein Upgrade verfügbar, erfordern aber eine explizite Zielbestimmung:\nName    ID              Version Verfügbar Quelle\n------------------------------------------------\nDiscord Discord.Discord 1.0.9   1.0.10    winget\n";
        let v = winget_tabelle(t);
        assert_eq!(v.len(), 4, "{v:#?}");
        assert_eq!(v[0], Upd { name: "Mozilla Firefox (de)".into(), id: "Mozilla.Firefox".into(), alt: "145.0".into(), neu: "146.0.1".into(), quelle: "winget".into() });
        assert_eq!((v[1].name.as_str(), v[3].id.as_str()), ("Grüße Tool", "Discord.Discord"));
        assert!(winget_tabelle("Kein installiertes Paket gefunden.\n").is_empty());
    }
    #[test]
    fn autostart_schalten() {
        let k = windows_registry::CURRENT_USER.create(RUN).unwrap();
        k.set_string("RiglyTest", r#""C:\gibtsnicht\x.exe" /a"#).unwrap();
        let f = || autostart_reg().into_iter().find(|a| a.name == "RiglyTest").unwrap();
        assert!(f().an && f().fehlt);
        schalten(&f(), false).unwrap();
        assert!(!f().an);
        schalten(&f(), true).unwrap();
        assert!(f().an);
        k.remove_value("RiglyTest").unwrap();
    }
}
