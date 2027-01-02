//! Grafiktreiber direkt vom Hersteller: NVIDIA lädt und prüft Rigly selbst, AMD und Intel kommen über Windows Update oder das Programm des Herstellers.
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;

#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct Karte { pub name: String, pub version: Option<String>, pub datum: Option<String>, pub id: String }
impl Karte {
    fn firma(&self) -> u8 { let i = self.id.to_uppercase(); if i.contains("VEN_10DE") { 1 } else if i.contains("VEN_1002") { 2 } else if i.contains("VEN_8086") { 3 } else { 0 } }
    /// Windows nutzt nur seinen Notbehelf
    fn ohne(&self) -> bool { let n = self.name.to_lowercase(); n.contains("basic display") || n.contains("basic-anzeige") || n.contains("standard-vga") || n.is_empty() }
    /// 32.0.15.8278 → 582.78
    pub fn nv_version(&self) -> Option<String> { let z: String = self.version.as_deref()?.chars().filter(|c| c.is_ascii_digit()).collect(); let e = z.get(z.len().checked_sub(5)?..)?; Some(format!("{}.{}", &e[..3], &e[3..])) }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Angebot { pub version: String, pub datum: String, pub groesse: String, pub url: String, pub art: String }
/// Modell → Kennung bei NVIDIA. d = Stand-PC, n = Notebook
fn liste() -> &'static std::collections::HashMap<String, std::collections::BTreeMap<String, String>> { static L: std::sync::OnceLock<std::collections::HashMap<String, std::collections::BTreeMap<String, String>>> = std::sync::OnceLock::new(); L.get_or_init(|| serde_json::from_str(include_str!("../assets/nvidia.json")).unwrap_or_default()) }
pub fn kennung(name: &str) -> Option<String> {
    let notebook = ["laptop", "notebook", "max-q", "mobile"].iter().any(|x| name.to_lowercase().contains(x)) || name.contains(" MX");
    let k = |t: &str| t.to_lowercase().replace("nvidia ", "").replace("laptop gpu", "").replace("notebook", "").split_whitespace().collect::<Vec<_>>().join(" ");
    let n = k(name);
    [if notebook { "n" } else { "d" }, if notebook { "d" } else { "n" }].iter().find_map(|a| liste().get(*a)?.iter().find(|x| k(x.0) == n).map(|x| x.1.clone()))
}
pub fn antwort(t: &str) -> Option<Angebot> {
    let j: serde_json::Value = serde_json::from_str(t).ok()?;
    let d = j.get("IDS")?.get(0)?.get("downloadInfo")?;
    let s = |n: &str| d.get(n).and_then(|x| x.as_str()).map(|x| x.replace("%20", " ").replace("%3A", ":").replace("%2F", "/").replace("%2C", ",")).unwrap_or_default();
    let a = Angebot { version: s("Version"), datum: s("ReleaseDateTime"), groesse: s("DownloadURLFileSize"), url: s("DownloadURL"), art: s("Name") };
    (url_ok(&a.url) && !a.version.is_empty() && a.version.chars().all(|c| c.is_ascii_digit() || c == '.')).then_some(a)
}
/// Nur verschlüsselt und nur von NVIDIA selbst
fn url_ok(u: &str) -> bool { u.strip_prefix("https://").and_then(|r| r.split('/').next()).is_some_and(|h| h == "nvidia.com" || h.ends_with(".nvidia.com")) && u.to_lowercase().ends_with(".exe") && !u.contains(['\'', '"', ' ', '?', '@']) }
pub fn karten() -> Erg<Vec<Karte>> { ps_json("@(Get-CimInstance Win32_VideoController|?{$_.PNPDeviceID -like 'PCI*'}|%{[pscustomobject]@{name=\"$($_.Name)\";version=\"$($_.DriverVersion)\";datum=$(if($_.DriverDate){$_.DriverDate.ToString('dd.MM.yyyy')});id=\"$($_.PNPDeviceID)\"}})|ConvertTo-Json -Compress") }
pub fn suchen(name: &str) -> Erg<Angebot> {
    let k = match kennung(name) { Some(k) => k, None => {
        // Neuere Karten stehen nur in NVIDIAs eigener Liste
        let n = name.replace("NVIDIA ", "");
        powershell_bis(&format!("$x=[xml](Invoke-WebRequest -UseBasicParsing -TimeoutSec 25 'https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID=3').Content;$m=@($x.LookupValueSearch.LookupValues.LookupValue|?{{($_.Name -replace '^NVIDIA ','') -eq {}}});if($m.Count){{\"$($m[0].Value)\"}}", ps_text(&n)), || false)?.filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())).ok_or(format!("NVIDIA kennt „{name}“ nicht. Bitte das Modell unten auswählen."))?
    } };
    let b = crate::reg::auf(crate::reg::Wurzel::Hklm, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").map(|k| crate::reg::text(&k, "CurrentBuild")).and_then(|b| b.parse::<u32>().ok()).unwrap_or(0);
    let t = powershell_bis(&format!("$ProgressPreference='SilentlyContinue';[Net.ServicePointManager]::SecurityProtocol=3072;(Invoke-WebRequest -UseBasicParsing -TimeoutSec 25 'https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?func=DriverManualLookup&pfid={k}&osID={}&dch=1').Content", if b >= 22000 { 135 } else { 57 }), || false).map_err(|e| format!("NVIDIA antwortet nicht: {}", e.trim_start_matches("Fehler: ")))?.unwrap_or_default();
    antwort(&t).ok_or("NVIDIA bietet für diese Karte und dieses Windows keinen Treiber an.".into())
}
/// Laden, Unterschrift prüfen, installieren
fn skript(a: &Angebot) -> (String, String) {
    let z = format!("$z=Join-Path $env:ProgramData 'Rigly-Treiber';$d=Join-Path $z 'nvidia-{}.exe';", a.version);
    // In ProgramData dürfen auch andere Konten Ordner anlegen: eigener Ordner nur für Administratoren
    (format!("{z}if(Test-Path $z){{Remove-Item $z -Recurse -Force}};$null=New-Item -ItemType Directory $z;$null=icacls.exe $z /inheritance:r /grant '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-18:(OI)(CI)F';Add-Type -AssemblyName System.Net.Http;[Net.ServicePointManager]::SecurityProtocol=3072;$c=New-Object Net.Http.HttpClient;$c.Timeout=[TimeSpan]::FromHours(3);$r=$c.GetAsync({},[Net.Http.HttpCompletionOption]::ResponseHeadersRead).Result;if(-not $r.IsSuccessStatusCode){{throw ('NVIDIA antwortet mit '+[int]$r.StatusCode)}};$g=$r.Content.Headers.ContentLength;$e=$r.Content.ReadAsStreamAsync().Result;$f=[IO.File]::Create($d);$b=New-Object 'byte[]' 1048576;$s=0;$p=-1;\
        while(($n=$e.Read($b,0,$b.Length)) -gt 0){{$f.Write($b,0,$n);$s+=$n;$q=[int](100*$s/$g);if($q -ne $p){{$p=$q;\"Geladen: $q %\"}}}};$f.Close();if($s -ne $g){{throw 'Der Download ist unvollständig.'}};$u=Get-AuthenticodeSignature $d;if($u.Status -ne 'Valid' -or $u.SignerCertificate.Subject -notmatch 'O=\"?NVIDIA Corporation'){{Remove-Item $d;throw 'Die Unterschrift von NVIDIA fehlt oder stimmt nicht. Die Datei wurde gelöscht.'}};'Unterschrift von NVIDIA geprüft.'", ps_text(&a.url)),
     format!("{z}$u=Get-AuthenticodeSignature $d;if($u.Status -ne 'Valid' -or $u.SignerCertificate.Subject -notmatch 'O=\"?NVIDIA Corporation'){{throw 'Die Datei hat sich verändert.'}};'Der Treiber wird installiert, der Bildschirm flackert dabei …';$p=Start-Process $d -ArgumentList '-s','-noreboot' -Wait -PassThru;Remove-Item $z -Recurse -Force -EA SilentlyContinue;if($p.ExitCode -eq 1){{'Fertig. Bitte Windows neu starten.'}}elseif($p.ExitCode -ne 0){{throw \"Der NVIDIA-Installer meldet Code $($p.ExitCode).\"}}else{{'Der Treiber ist installiert.'}}"))
}
#[derive(Default)]
pub struct Grafik { pub v: Laden<Vec<Karte>>, pub an: Laden<Angebot>, modell: String, pub treiber_suchen: bool, lief: bool }
impl Grafik {
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        let laeuft = g.kon.laeuft();
        self.v.pruef(); self.an.pruef();
        if self.v.nie() || self.lief && !laeuft { self.lief = false; self.v.start(|_| karten()); }
        if let Some(f) = &self.v.fehler { fehler(ui, f); }
        if self.v.laeuft() && self.v.da.is_none() { ui.spinner(); }
        for k in self.v.da.clone().unwrap_or_default() { karte(ui, |ui| {
            ui.set_width(ui.available_width());
            let f = k.firma();
            ui.horizontal(|ui| {
                bild_ui(ui, Bild::Gpu, vec2(84.0, 50.0));
                ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 2.0; ui.label(fett(if k.ohne() { match f { 1 => "NVIDIA-Karte ohne Treiber", 2 => "AMD-Karte ohne Treiber", 3 => "Intel-Grafik ohne Treiber", _ => "Grafikkarte ohne Treiber" } } else { &k.name }, 16.0)); leise(ui, if k.ohne() { "Windows benutzt nur einen Notbehelf. Mit dem richtigen Treiber wird alles flüssiger.".to_string() } else { format!("Installiert: {}{}", if f == 1 { k.nv_version().unwrap_or_default() } else { k.version.clone().unwrap_or_default() }, k.datum.as_deref().map(|d| format!(" vom {d}")).unwrap_or_default()) }); });
            });
            if f == 1 {
                let name = if k.ohne() || !self.modell.is_empty() { self.modell.clone() } else { k.name.clone() };
                if k.ohne() || self.an.fehler.is_some() { ui.horizontal(|ui| { ui.label("Modell"); ComboBox::from_id_salt(("nv", &k.id)).selected_text(if self.modell.is_empty() { "bitte wählen" } else { &self.modell }).width(260.0).height(360.0).show_ui(ui, |ui| for (a, t) in [("d", "Stand-PC"), ("n", "Laptop")] { leise(ui, t); for n in liste().get(a).into_iter().flatten().map(|x| x.0).rev() { let w = if a == "n" && !n.contains("Laptop") { format!("{n} Laptop GPU") } else { n.clone() }; ui.selectable_value(&mut self.modell, w, n); } }); leise(ui, "Steht auf der Karte oder der Verpackung"); }); }
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.an.laeuft() && !name.is_empty(), Button::new("Bei NVIDIA nachsehen")).clicked() { let n = name.clone(); self.an.da = None; self.an.start(move |_| suchen(&n)); }
                    if self.an.laeuft() { ui.spinner(); }
                });
                if let Some(e) = &self.an.fehler { fehler(ui, e); }
                if let Some(a) = self.an.da.clone() {
                    let gleich = k.nv_version().as_deref() == Some(a.version.as_str()) && !k.ohne();
                    ui.horizontal(|ui| {
                        sym_ui(ui, if gleich { Sym::Haken } else { Sym::Update }, 18.0, if gleich { GUT } else { BLAU });
                        ui.label(fett(if gleich { format!("Version {} ist die neueste für diese Karte", a.version) } else { format!("Version {} passt zu deiner Karte ({})", a.version, a.groesse) }, 14.5));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (ak, t) = (g.live.d.clone(), if gleich { "Neu installieren" } else { "Laden und installieren" });
                            if haupt_an(ui, !laeuft, t).clicked() {
                                let (l, i) = skript(&a);
                                self.lief = true;
                                let akku = sperre(&ak).akku.as_ref().is_some_and(|a| !a.netz);
                                g.frag("NVIDIA-Treiber installieren?", format!("{} {}\n{} direkt von NVIDIA\n\nRigly lädt den Treiber, prüft die Unterschrift, legt einen Wiederherstellungspunkt an und installiert. Dabei gelten die Lizenzbedingungen von NVIDIA. Der Bildschirm flackert und wird kurz schwarz. Schließe Spiele und speichere deine Arbeit.{}", a.art, a.version, a.groesse, if akku { "\n\nBitte zuerst das Netzteil anstecken." } else { "" }), "Installieren", false, move |g| { g.befehl("NVIDIA-Treiber", vec![ps_schritt("Treiber laden und prüfen", &l), ps_schritt("Wiederherstellungspunkt", &crate::windows_seite::punkt_skript("Rigly: vor Grafiktreiber")), ps_schritt("Installieren", &i)]); });
                            }
                        });
                    });
                    leise(ui, "Für ältere Karten wie die GTX 700 bis 1000 gibt es nur noch Sicherheitstreiber. Rigly nimmt automatisch den letzten, der passt.");
                }
            } else {
                ui.horizontal(|ui| {
                    if haupt_an(ui, !laeuft, "In Windows Update suchen").clicked() { self.treiber_suchen = true; }
                    if f == 2 && ui.button("Treiberseite von AMD").clicked() { oeffnen("https://www.amd.com/en/support/download/drivers.html"); }
                    if f == 3 && ui.add_enabled(!laeuft, Button::new("Intel-Treiberprogramm installieren")).clicked() { g.frag("Intel Treiber- und Support-Assistent installieren?", "Das Programm von Intel kommt über winget, findet den passenden Treiber selbst und hält ihn aktuell. Dabei werden die Lizenzbedingungen von Intel angenommen.", "Installieren", false, |g| { g.befehl("Intel-Treiberprogramm", vec![crate::updates::winget("Intel Driver & Support Assistant", &["install", "--id", "Intel.IntelDriverAndSupportAssistant", "-e", "--source", "winget"])]); }); }
                });
                leise(ui, match f { 2 => "Direkt von AMD laden kann Rigly nicht. Der Treiber aus Windows Update passt zur Karte, ist aber meist etwas älter. Auf der AMD-Seite gibt es „Auto-Detect“, das den neuesten findet.", 3 => "Der Treiber aus Windows Update kommt oft vom Laptop-Hersteller und ist bei Laptops meist die sicherste Wahl.", _ => "Für diese Karte hat Rigly keine eigene Quelle." });
            }
        }); }
    }
}
#[cfg(test)]
pub fn skripte() { let _ = karten(); let (a, b) = skript(&Angebot { version: "582.78".into(), url: "https://de.download.nvidia.com/a.exe".into(), ..Default::default() }); ps_schritt("a", &a); ps_schritt("b", &b); }
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> { vec![("Grafikkarten", karten().map(|k| format!("{k:?}"))), ("NVIDIA 750 Ti", suchen("NVIDIA GeForce GTX 750 Ti").map(|a| format!("{a:?}"))), ("NVIDIA RTX 5060", suchen("NVIDIA GeForce RTX 5060 Laptop GPU").map(|a| format!("{a:?}")))] }
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modelle() {
        assert_eq!(kennung("NVIDIA GeForce GTX 750 Ti").as_deref(), Some("727"));
        assert_ne!(kennung("NVIDIA GeForce GTX 1060"), kennung("NVIDIA GeForce GTX 1060 Laptop GPU"));
        assert!(kennung("NVIDIA GeForce RTX 4060 Laptop GPU").is_some());
        assert_eq!((kennung("NVIDIA GeForce RTX 5060 Laptop GPU").as_deref(), kennung("NVIDIA GeForce RTX 5060").as_deref()), (Some("1079"), Some("1078")));
        assert_eq!(kennung("Irgendwas"), None);
        assert_eq!(Karte { version: Some("32.0.15.8278".into()), ..Default::default() }.nv_version().as_deref(), Some("582.78"));
    }
    #[test]
    fn nur_von_nvidia() {
        let t = |u: &str| antwort(&format!(r#"{{"Success":"1","IDS":[{{"downloadInfo":{{"Version":"582.78","Name":"GeForce%20Security","DownloadURL":"{u}","DownloadURLFileSize":"700 MB"}}}}]}}"#));
        assert_eq!(t("https://us.download.nvidia.com/Windows/582.78/x.exe").unwrap().art, "GeForce Security");
        for u in ["http://us.download.nvidia.com/x.exe", "https://nvidia.com.boese.de/x.exe", "https://boesenvidia.com/x.exe", "https://us.download.nvidia.com/x.zip", "https://a@b.nvidia.com/x.exe", ""] { assert!(t(u).is_none(), "{u}"); }
        assert!(antwort(r#"{"Success":"0","IDS":[]}"#).is_none());
    }
}
