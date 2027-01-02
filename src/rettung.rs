//! Datenrettung, Teil 2: Laufwerke nur lesend öffnen, Abbild anlegen, Funde anzeigen und auf ein anderes Laufwerk speichern.
use crate::rettung_fs::*;
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;
use std::fs::File;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Ort { Platte(u32), Buchstabe(String), Abbild(PathBuf) }
#[derive(Clone, Debug)]
pub struct Wahl { pub ort: Ort, pub name: String, pub info: String, pub groesse: u64, pub kennung: String, pub bild: Bild }
/// Nur lesend geöffnet. Windows verlangt bei Laufwerken ganze Sektoren.
pub struct Roh { f: File, g: u64, echt: bool, pub schlecht: AtomicU64 }
const S: u64 = 4096;
impl Roh {
    pub fn oeffnen(o: &Ort) -> Erg<Self> {
        let p = match o { Ort::Platte(n) => PathBuf::from(format!(r"\\.\PhysicalDrive{n}")), Ort::Buchstabe(b) => PathBuf::from(format!(r"\\.\{}", b.trim_end_matches('\\'))), Ort::Abbild(p) => p.clone() };
        let f = std::fs::OpenOptions::new().read(true).share_mode(7).open(&p).map_err(|e| format!("Das Laufwerk lässt sich nicht öffnen: {e}"))?;
        let echt = !matches!(o, Ort::Abbild(_));
        let g = if echt { let _ = crate::platten::ioctl_datei(&f, 0x90083, &mut []); crate::platten::groesse_von(&f).ok_or("Das Laufwerk nennt seine Größe nicht. Es ist vermutlich defekt oder nicht richtig angesteckt.")? } else { f.metadata().map_err(txt)?.len() };
        if g < 512 { return Err("Das Laufwerk ist leer.".into()); }
        Ok(Self { f, g, echt, schlecht: AtomicU64::new(0) })
    }
    fn genau(&self, mut ab: u64, b: &mut [u8]) -> bool {
        let mut i = 0;
        while i < b.len() { match self.f.seek_read(&mut b[i..], ab) { Ok(0) | Err(_) => return false, Ok(n) => { i += n; ab += n as u64; } } }
        true
    }
    /// Ganze Blöcke ohne Nachhaken; für das Abbild
    pub fn block(&self, ab: u64, b: &mut [u8]) -> bool {
        if b.len() as u64 % 512 == 0 && ab % S == 0 { return self.genau(ab, b); }
        self.lies(ab, b)
    }
}
impl Quelle for Roh {
    fn groesse(&self) -> u64 { self.g }
    fn lies(&self, ab: u64, b: &mut [u8]) -> bool {
        if b.is_empty() { return true; }
        if !self.echt { if self.genau(ab, b) { return true; } b.fill(0); return false; }
        let (a, e) = (ab / S * S, ((ab + b.len() as u64).div_ceil(S) * S).min(self.g));
        if ab + b.len() as u64 > self.g { b.fill(0); return false; }
        let mut p = vec![0u8; (e - a) as usize];
        let mut gut = self.genau(a, &mut p);
        if !gut {
            // Stück für Stück, damit eine kaputte Stelle nicht den ganzen Block mitnimmt; nach drei Fehlern am Stück ist Schluss
            let mut pech = 0;
            for (i, x) in p.chunks_mut(S as usize).enumerate() { if pech >= 3 || !self.genau(a + i as u64 * S, x) { x.fill(0); pech += 1; self.schlecht.fetch_add(x.len() as u64, Relaxed); } else { pech = 0; } }
            gut = false;
        }
        let o = (ab - a) as usize;
        b.copy_from_slice(&p[o..o + b.len()]);
        gut
    }
}
struct M<'a>(&'a Fortschritt);
impl Melder for M<'_> {
    fn ab(&self) -> bool { self.0.ab() }
    fn stand(&self, t: &str, a: f32) { self.0.sag(format!("{t} · {:.0} %", a * 100.0)); self.0.anteil(a); }
}
/// Laufwerke, auf denen etwas liegt: für das Verbot, auf die kaputte Platte zu schreiben. None = nicht feststellbar
fn nummern(o: &Ort) -> Option<Vec<u32>> { let b = |p: &str| { let v = crate::platten::nummer_von(p); (!v.is_empty()).then_some(v) }; match o { Ort::Platte(n) => Some(vec![*n]), Ort::Buchstabe(x) => b(x), Ort::Abbild(_) => Some(vec![]) } }
pub fn ziel_ok(quelle: &Ort, ziel: &Path) -> Erg<()> {
    let z = ziel.to_string_lossy();
    if z.len() < 2 || z.as_bytes()[1] != b':' { return Err("Bitte einen Ordner auf einem Laufwerk mit Buchstaben wählen.".into()); }
    let (Some(q), Some(n)) = (nummern(quelle), nummern(&Ort::Buchstabe(format!(r"{}\", &z[..2])))) else { return Err("Rigly kann nicht sicher feststellen, auf welcher Festplatte dieser Ordner liegt. Bitte ein anderes Laufwerk wählen.".into()) };
    if n.iter().any(|x| q.contains(x)) { return Err("Dieser Ordner liegt auf derselben Festplatte, von der gerettet wird. Das könnte genau die gesuchten Dateien überschreiben. Bitte ein anderes Laufwerk wählen.".into()); }
    Ok(())
}
fn frei(p: &Path) -> u64 { let b = format!(r"{}\", &p.to_string_lossy().chars().take(2).collect::<String>()); crate::live::volumen().into_iter().find(|v| v.pfad.eq_ignore_ascii_case(&b)).map(|v| v.frei).unwrap_or(0) }
pub fn auswahl() -> Erg<Vec<Wahl>> {
    let mut v: Vec<Wahl> = crate::hw::ssds().into_iter().map(|s| Wahl { ort: Ort::Platte(s.nr), info: format!("Ganze Festplatte, {} {}", gr_dez(s.groesse), s.art), kennung: format!("{} {} {}", s.name, s.groesse, s.stunden.unwrap_or(0) / 100_000), bild: match s.art.as_str() { "NVMe" => Bild::Nvme, "USB" if s.groesse < 300_000_000_000 => Bild::Stick, "SD-Karte" => Bild::Sd, _ => if crate::optimieren::dreht(s.nr) == Some(true) { Bild::Hdd } else { Bild::Ssd } }, name: s.name, groesse: s.groesse }).collect();
    for l in crate::live::volumen() { v.push(Wahl { ort: Ort::Buchstabe(l.pfad.clone()), name: format!("Laufwerk {} {}", l.pfad.trim_end_matches('\\'), l.name), info: format!("{}, {}", crate::optimieren::dateisystem(&l.pfad), gr(l.ges)), groesse: l.ges, kennung: format!("{} {}", l.pfad, l.ges), bild: Bild::Ssd }); }
    Ok(v)
}
fn karte_datei(p: &Path) -> PathBuf { PathBuf::from(format!("{}.rigly.json", p.display())) }
/// Abbild anlegen oder fortsetzen
pub fn abbild(w: &Wahl, ziel: &Path, f: &Fortschritt) -> Erg<String> {
    ziel_ok(&w.ort, ziel)?;
    let q = Roh::oeffnen(&w.ort)?;
    let kd = karte_datei(ziel);
    let mut k = match std::fs::read(&kd).ok().and_then(|b| serde_json::from_slice::<Landkarte>(&b).ok()) {
        Some(k) if ziel.exists() => { if !k.heil() || k.groesse != q.g || k.kennung != w.kennung { return Err("Diese Datei gehört zu einem anderen Laufwerk. Bitte einen neuen Namen wählen.".into()); } k }
        _ => { if ziel.exists() { return Err("Diese Datei gibt es schon. Bitte einen neuen Namen wählen.".into()); } let n = frei(ziel); if n < q.g + (1 << 30) { return Err(format!("Dort ist zu wenig Platz: Das Abbild braucht {}, frei sind {}.", gr(q.g), gr(n))); } Landkarte::neu(q.g, &w.kennung) }
    };
    log(&format!("Abbild von {} nach {}", w.name, ziel.display()));
    let z = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(ziel).map_err(|e| format!("Die Datei lässt sich nicht anlegen: {e}"))?;
    z.set_len(q.g).map_err(|e| format!("Die Datei lässt sich nicht so groß anlegen: {e}. FAT32 kann höchstens 4 GB, nimm ein Laufwerk mit NTFS oder exFAT."))?;
    struct Mit<'a>(&'a Fortschritt, std::time::Instant, u64);
    impl Melder for Mit<'_> { fn ab(&self) -> bool { self.0.ab() } fn stand(&self, t: &str, a: f32) { self.0.anteil(a); let g = (a as f64 * self.2 as f64) as u64; self.0.sag(format!("{t}: {} von {} gesichert, läuft seit {} Min.", gr(g), gr(self.2), self.1.elapsed().as_secs() / 60)); } }
    let r = abbilden(&mut |a, b| q.block(a, b), &mut |a, b| { let mut i = 0; while i < b.len() { i += z.seek_write(&b[i..], a + i as u64).map_err(|e| format!("Schreiben auf das Ziel geht nicht mehr: {e}"))?; } Ok(()) }, &mut k, &mut |k| { if let Ok(b) = serde_json::to_vec(k) { let _ = std::fs::write(&kd, b); } }, &Mit(f, std::time::Instant::now(), q.g));
    let _ = z.sync_all();
    let tot = k.summe(TOT);
    match r { Ok(_) => Ok(if tot == 0 { "Das Abbild ist vollständig. Jetzt kannst du darin suchen und die Platte weglegen.".into() } else { format!("Das Abbild ist fertig. {} ließen sich nicht lesen, das sind {} % der Platte.", gr(tot), zahl(tot as f64 / q.g as f64 * 100.0, 3)) }), Err(e) => Err(if e.starts_with("Abgebrochen") { format!("Abgebrochen. {} sind gesichert. Wählst du später dieselbe Datei, macht Rigly dort weiter.", gr(k.summe(GUT_))) } else { e }) }
}
/// Gefundene Dateien speichern. Rückgabe: gespeichert, unvollständig, Fehler
pub fn speichern(q: &Ort, v: &[Fund], ziel: &Path, f: &Fortschritt) -> Erg<(usize, usize, Vec<String>)> {
    ziel_ok(q, ziel)?;
    let ges: u64 = v.iter().map(|x| x.groesse).sum();
    if frei(ziel) < ges + (100 << 20) { return Err(format!("Dort ist zu wenig Platz: nötig sind {}, frei sind {}.", gr(ges), gr(frei(ziel)))); }
    let roh = Roh::oeffnen(q)?;
    let (mut ok, mut halb, mut schlecht, mut fertig) = (0, 0, vec![], 0u64);
    let mut puf = vec![0u8; 1 << 20];
    for x in v {
        if f.ab() { schlecht.push("Abgebrochen, der Rest fehlt.".into()); break; }
        let mut teile: Vec<String> = x.pfad.split('\\').map(sauber).collect();
        let name = teile.pop().unwrap_or("_".into());
        let o = teile.iter().fold(ziel.to_path_buf(), |a, t| a.join(t));
        // lange Pfade gehen mit diesem Vorsatz
        let lang = |p: &Path| PathBuf::from(format!(r"\\?\{}", p.display()));
        if let Err(e) = std::fs::create_dir_all(lang(&o)) { schlecht.push(format!("{}: {e}", o.display())); continue; }
        let mut p = o.join(&name);
        let mut n = 1;
        while lang(&p).exists() { n += 1; let (a, b) = name.rsplit_once('.').map(|(a, b)| (a, format!(".{b}"))).unwrap_or((&name, String::new())); p = o.join(format!("{a} ({n}){b}")); }
        f.sag(format!("{} von {} · {name}", ok + halb + schlecht.len() + 1, v.len()));
        let r = (|| -> Erg<bool> {
            use std::io::Write;
            let mut z = File::create(lang(&p)).map_err(txt)?;
            let mut gut = true;
            match &x.inhalt {
                Inhalt::Drin(d) => z.write_all(d).map_err(txt)?,
                Inhalt::Stuecke(s) => { let mut a = 0u64; while a < x.groesse { if f.ab() { return Err("abgebrochen".into()); } let k = (x.groesse - a).min(1 << 20) as usize; gut &= aus_stuecken(&roh, s, a, &mut puf[..k]); z.write_all(&puf[..k]).map_err(txt)?; a += k as u64; f.anteil(((fertig + a) as f64 / ges.max(1) as f64) as f32); } }
            }
            if let Some(t) = x.zeit { let _ = z.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(t)); }
            Ok(gut)
        })();
        fertig += x.groesse;
        match r { Ok(true) => ok += 1, Ok(false) => { halb += 1; } Err(e) => { let _ = std::fs::remove_file(lang(&p)); schlecht.push(format!("{}: {e}", x.pfad)); } }
    }
    log(&format!("Datenrettung: {ok} gespeichert, {halb} unvollständig, {} Fehler", schlecht.len()));
    Ok((ok, halb, schlecht))
}
/// 0 Bilder, 1 Videos, 2 Dokumente, 3 Musik, 4 Archive, 5 Andere
fn sorte(p: &str) -> usize {
    let e = p.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
    let hat = |l: &str| l.split(' ').any(|x| x == e);
    if hat("jpg jpeg png gif webp heic tif tiff bmp arw nef cr2 cr3 dng raf orf rw2 psd svg") { 0 } else if hat("mp4 mov avi mkv wmv m4v mts webm 3gp") { 1 } else if hat("pdf doc docx xls xlsx ppt pptx odt ods txt rtf csv md step stp stl 3mf dxf dwg f3d") { 2 } else if hat("mp3 wav flac m4a ogg wma aac") { 3 } else if hat("zip rar 7z tar gz iso") { 4 } else { 5 }
}
const SORTEN: [&str; 7] = ["Alle", "Bilder", "Videos", "Dokumente", "Musik", "Archive", "Andere"];
type Ergebnis = (Arc<Vec<Fund>>, Vec<String>, u64);
#[derive(Default)]
pub struct Rettung {
    pub liste: Laden<Vec<Wahl>>,
    pub wahl: Option<Wahl>,
    tief: bool,
    bild: Option<Job<String>>,
    such: Option<Job<Ergebnis>>,
    sich: Option<Job<(usize, usize, Vec<String>)>>,
    pub erg: Option<Ergebnis>,
    an: Vec<bool>,
    sicht: Vec<usize>,
    gefiltert: Option<(String, usize, bool)>,
    suche: String,
    sorte: usize,
    nur_weg: bool,
    fehler: Option<String>,
    gut: Option<String>,
    ziel: Option<PathBuf>,
}
impl Rettung {
    pub fn stopp(&self) { for p in [self.bild.as_ref().map(|j| &j.p), self.such.as_ref().map(|j| &j.p), self.sich.as_ref().map(|j| &j.p)].into_iter().flatten() { p.stopp.store(true, Relaxed); } if self.bild.is_some() { std::thread::sleep(std::time::Duration::from_millis(1200)); } }
    fn suchen(&mut self) {
        let Some(w) = self.wahl.clone() else { return };
        let t = self.tief;
        self.fehler = None; self.gut = None;
        self.such = Some(Job::start(move |f| { let q = Roh::oeffnen(&w.ort)?; let (mut v, n) = suchen(&q, t, &M(f))?; v.sort_by_key(|x| x.pfad.to_lowercase()); Ok((Arc::new(v), n, q.schlecht.load(Relaxed))) }));
    }
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        self.liste.pruef();
        if self.liste.nie() { self.liste.start(|_| auswahl()); }
        if let Some(r) = self.bild.as_ref().and_then(|j| j.fertig()) { self.bild = None; match r { Ok(t) => { self.gut = Some(t); if let Some(p) = self.ziel.take() { self.abbild_waehlen(p); } } Err(e) => self.fehler = Some(e) } }
        if let Some(r) = self.such.as_ref().and_then(|j| j.fertig()) { self.such = None; match r { Ok(e) => { self.an = vec![false; e.0.len()]; self.gefiltert = None; self.erg = Some(e); } Err(e) => self.fehler = Some(e) } }
        if let Some(r) = self.sich.as_ref().and_then(|j| j.fertig()) { self.sich = None; match r { Ok((a, b, f)) => { self.gut = Some(format!("{a} Dateien gespeichert.{}", if b > 0 { format!(" {b} weitere enthalten unlesbare Stellen und können beschädigt sein.") } else { String::new() })); if !f.is_empty() { self.fehler = Some(format!("{} Dateien gingen nicht:\n{}", f.len(), f.iter().take(8).cloned().collect::<Vec<_>>().join("\n"))); } if let Some(p) = &self.ziel { oeffnen(p); } } Err(e) => self.fehler = Some(e) } }
        if let Some(f) = &self.fehler { fehler(ui, f); }
        if let Some(t) = &self.gut { hinweis(ui, GUT, t); }
        for p in [self.bild.as_ref().map(|j| &j.p), self.such.as_ref().map(|j| &j.p), self.sich.as_ref().map(|j| &j.p)].into_iter().flatten() { karte(ui, |ui| { ui.set_width(ui.available_width()); warten(ui, p); }); ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)); }
        let frei_ = self.bild.is_none() && self.such.is_none() && self.sich.is_none();
        if self.erg.is_some() { return self.funde(ui, g, frei_); }
        rollen_(ui, |ui| self.auswaehlen(ui, g, frei_));
    }
    fn abbild_waehlen(&mut self, p: PathBuf) { let gr_ = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0); self.wahl = Some(Wahl { name: p.file_name().unwrap_or_default().to_string_lossy().into(), info: format!("Abbild, {}", gr(gr_)), groesse: gr_, kennung: String::new(), bild: Bild::Hdd, ort: Ort::Abbild(p) }); }
    fn auswaehlen(&mut self, ui: &mut Ui, g: &mut Gemeinsam, frei_: bool) {
        karte(ui, |ui| { ui.set_width(ui.available_width()); ui.label(fett("Dateien von kaputten oder formatierten Laufwerken retten", 16.0)); leise(ui, "Rigly liest das Laufwerk nur und schreibt nie etwas darauf. Gerettet wird immer auf eine andere Festplatte. Klackert die Platte oder dreht sie sich nicht, steck sie bitte ab: Dann hilft nur ein Datenrettungslabor."); });
        ui.horizontal(|ui| { ui.label(fett("Was soll gerettet werden?", 15.0)); if self.liste.laeuft() { ui.spinner(); } ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add_enabled(frei_, Button::new("Abbild öffnen …")).clicked() { if let Some(p) = rfd::FileDialog::new().add_filter("Abbild", &["img", "dd", "bin", "raw"]).pick_file() { self.abbild_waehlen(p); } }
            if ui.add_enabled(!self.liste.laeuft(), Button::new("Neu laden")).clicked() { self.liste.start(|_| auswahl()); }
        }); });
        let v = self.liste.da.clone().unwrap_or_default();
        let b = spaltenbreite(ui, 3);
        let mut alle = v;
        if let Some(w) = self.wahl.clone().filter(|w| matches!(w.ort, Ort::Abbild(_))) { alle.insert(0, w); }
        for z in alle.chunks(3) { ui.horizontal(|ui| for w in z { let an = self.wahl.as_ref().is_some_and(|x| x.ort == w.ort); if wahlkarte(ui, an, None, vec2(b, 84.0), |ui| { ui.horizontal(|ui| { bild_ui(ui, w.bild, vec2(64.0, 44.0)); ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 2.0; ui.add(Label::new(fett(&w.name, 14.5)).truncate()); leise(ui, &w.info); }); }); }).clicked() && frei_ { self.wahl = Some(w.clone()); self.fehler = None; self.gut = None; } }); }
        let Some(w) = self.wahl.clone() else { return };
        ui.add_space(4.0);
        ui.columns(2, |c| {
            karte(&mut c[0], |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett("Die Platte ist kaputt: zuerst ein Abbild", 15.5));
                leise(ui, "Kopiert alles Lesbare in eine Datei und lässt schwierige Stellen bis zuletzt. Danach suchst du in der Datei, und die Platte wird geschont. Abbrechen und später fortsetzen geht.");
                leise(ui, format!("Dafür braucht es {} Platz auf einem anderen Laufwerk.", gr(w.groesse)));
                if ui.horizontal(|ui| haupt_an(ui, frei_ && !matches!(w.ort, Ort::Abbild(_)), "Abbild anlegen oder fortsetzen …").clicked()).inner {
                    if let Some(mut p) = rfd::FileDialog::new().set_file_name(format!("{}.img", sauber(&w.name))).add_filter("Abbild", &["img"]).save_file() {
                        if p.extension().is_none() { p.set_extension("img"); }
                        self.fehler = None; self.gut = None; self.ziel = Some(p.clone());
                        self.bild = Some(Job::start(move |f| abbild(&w, &p, f)));
                    }
                }
            });
            karte(&mut c[1], |ui| {
                ui.set_width(ui.available_width());
                ui.label(fett("Nur gelöscht oder formatiert: gleich suchen", 15.5));
                ui.radio_value(&mut self.tief, false, "Schnell: Dateien mit Namen und Ordnern, auch gelöschte");
                ui.radio_value(&mut self.tief, true, "Gründlich: zusätzlich alles nach Dateitypen absuchen, dauert Stunden");
                leise(ui, "Auf SSDs sind gelöschte Dateien meistens endgültig weg, weil die SSD den Platz selbst leert.");
                if ui.horizontal(|ui| haupt_an(ui, frei_, "Suchen").clicked()).inner { self.suchen(); }
            });
        });
        let _ = g;
    }
    fn funde(&mut self, ui: &mut Ui, g: &mut Gemeinsam, frei_: bool) {
        let (v, notiz, schlecht) = self.erg.clone().unwrap();
        let mut zu = false;
        ui.horizontal(|ui| {
            if ui.add_enabled(frei_, Button::new("Zurück")).clicked() { zu = true; }
            ui.label(fett(format!("{} Dateien gefunden", v.len()), 16.0));
            leise(ui, self.wahl.as_ref().map(|w| w.name.clone()).unwrap_or_default());
        });
        if zu { self.erg = None; self.gut = None; self.fehler = None; return; }
        if v.is_empty() { hinweis(ui, MITTEL, &format!("{} {}", notiz.join(" "), if self.tief { "Auch die gründliche Suche hat nichts gefunden." } else { "Probier die gründliche Suche." })); return; }
        if schlecht > 0 { hinweis(ui, MITTEL, &format!("{} ließen sich nicht lesen. Die Platte ist vermutlich kaputt: Leg besser zuerst ein Abbild an.", gr(schlecht))); }
        for n in notiz.iter().filter(|n| n.contains("BitLocker")) { hinweis(ui, MITTEL, n); }
        ui.horizontal(|ui| {
            suchfeld(ui, &mut self.suche, "Name oder Ordner");
            ComboBox::from_id_salt("sorte").selected_text(SORTEN[self.sorte]).width(110.0).show_ui(ui, |ui| for (i, t) in SORTEN.iter().enumerate() { ui.selectable_value(&mut self.sorte, i, *t); });
            ui.checkbox(&mut self.nur_weg, "nur gelöschte");
        });
        let fi = (self.suche.to_lowercase(), self.sorte, self.nur_weg);
        if self.gefiltert.as_ref() != Some(&fi) { self.sicht = v.iter().enumerate().filter(|(_, x)| (fi.0.is_empty() || x.pfad.to_lowercase().contains(&fi.0)) && (fi.1 == 0 || sorte(&x.pfad) == fi.1 - 1) && (!fi.2 || x.geloescht)).map(|x| x.0).collect(); self.gefiltert = Some(fi); }
        let (n, ges) = self.an.iter().zip(v.iter()).filter(|x| *x.0).fold((0, 0u64), |a, x| (a.0 + 1, a.1 + x.1.groesse));
        ui.horizontal(|ui| {
            if ui.button(format!("Alle {} auswählen", self.sicht.len())).clicked() { for i in &self.sicht { self.an[*i] = true; } }
            if ui.button("Keine").clicked() { self.an.fill(false); }
            leise(ui, format!("{n} ausgewählt, {}", gr(ges)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if haupt_an(ui, frei_ && n > 0, "Speichern unter …").clicked() {
                if let (Some(p), Some(w)) = (rfd::FileDialog::new().set_title("Ordner auf einem anderen Laufwerk").pick_folder(), &self.wahl) {
                    match ziel_ok(&w.ort, &p) { Err(e) => g.sag(e, false), Ok(_) => {
                        let (o, l): (Ort, Vec<Fund>) = (w.ort.clone(), v.iter().zip(&self.an).filter(|x| *x.1).map(|x| x.0.clone()).collect());
                        let p = p.join(format!("Gerettet {}", jetzt()));
                        self.ziel = Some(p.clone()); self.fehler = None; self.gut = None;
                        self.sich = Some(Job::start(move |f| speichern(&o, &l, &p, f)));
                    } }
                }
            });
        });
        ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 26.0, self.sicht.len(), |ui, r| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in r { let i = self.sicht[i]; let x = &v[i]; ui.horizontal(|ui| {
                ui.set_height(26.0);
                ui.checkbox(&mut self.an[i], "");
                let c = akzent(ui);
                sym_ui(ui, match sorte(&x.pfad) { 0 => Sym::Foto, 1 => Sym::Video, 3 => Sym::Ton, 4 => Sym::Paket, _ => Sym::Dokument }, 16.0, c);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.allocate_ui_with_layout(vec2(80.0, 20.0), Layout::right_to_left(Align::Center), |ui| { ui.set_min_width(80.0); ui.label(gr(x.groesse)); });
                    if x.fraglich { marke(ui, "wohl überschrieben", SCHLECHT); } else if x.geloescht && x.zeit.is_some() { marke(ui, "gelöscht", MITTEL); }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(&x.pfad).truncate()));
                });
            }); }
        });
    }
    #[cfg(feature = "demo")]
    pub fn demo(&mut self, funde: bool) {
        let w = |n: &str, i: &str, b| Wahl { ort: Ort::Platte(n.len() as u32), name: n.into(), info: i.into(), groesse: 500_000_000_000, kennung: String::new(), bild: b };
        self.liste.da = Some(vec![w("Beispiel NVMe 1 TB", "Ganze Festplatte, 1,0 TB NVMe", Bild::Nvme), w("Alte Festplatte", "Ganze Festplatte, 500 GB USB", Bild::Hdd), w("USB-Stick", "Ganze Festplatte, 64 GB USB", Bild::Stick)]);
        self.wahl = self.liste.da.as_ref().map(|v| v[1].clone());
        let f = |p: &str, g, w, x| Fund { pfad: p.into(), groesse: g, geloescht: w, fraglich: x, inhalt: Inhalt::Drin(vec![]), zeit: Some(1) };
        self.erg = funde.then(|| (Arc::new(vec![f(r"Bilder\Urlaub\DSC01234.ARW", 24_800_000, false, false), f(r"Bilder\Urlaub\DSC01235.ARW", 25_100_000, true, false), f(r"Dokumente\Rechnung 2019.pdf", 210_000, true, true), f(r"Videos\Werkstatt.mp4", 812_000_000, false, false), f(r"Dokumente\Notizen.docx", 48_000, true, false)]), vec![], 0));
        self.an = vec![true, true, false, false, false];
        self.gefiltert = None;
    }
}
fn rollen_(ui: &mut Ui, f: impl FnOnce(&mut Ui)) { crate::rollen(ui, f) }
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    // Laufwerk C: direkt lesen: bekannte Windows-Dateien müssen mit richtigem Inhalt auftauchen
    let r = (|| -> Erg<String> {
        let o = Ort::Buchstabe(format!(r"{}\", env("SystemDrive").display()));
        let q = Roh::oeffnen(&o)?;
        let (v, n) = suchen(&q, false, &M(&Fortschritt::neu()))?;
        let mut gut = vec![];
        for p in [r"Windows\System32\drivers\etc\hosts", r"Windows\win.ini", r"Windows\System32\notepad.exe", r"Windows\regedit.exe"] {
            let Some(x) = v.iter().find(|x| !x.geloescht && x.pfad.eq_ignore_ascii_case(p)) else { continue };
            let mut b = vec![0; x.groesse as usize];
            match &x.inhalt { Inhalt::Drin(d) => b.copy_from_slice(d), Inhalt::Stuecke(s) => { aus_stuecken(&q, s, 0, &mut b); } }
            if std::fs::read(format!(r"{}\{p}", env("SystemDrive").display())).map_err(txt)? != b { return Err(format!("{p} hat falschen Inhalt")); }
            gut.push(p);
        }
        if gut.is_empty() { return Err(format!("nichts Bekanntes gefunden: {} Dateien, {n:?}", v.len())); }
        Ok(format!("{} Dateien, geprüft {gut:?}, {n:?}", v.len()))
    })();
    let schutz = ziel_ok(&Ort::Platte(crate::platten::system_nummern().unwrap_or_default().first().copied().unwrap_or(0)), Path::new(&format!(r"{}\x", env("SystemDrive").display())));
    vec![("Datenrettung liest C:", r), ("Rettung nicht auf dieselbe Platte", if schutz.is_err() { Ok("abgelehnt".into()) } else { Err("hätte ablehnen müssen".into()) }), ("Rettung Auswahl", auswahl().map(|v| format!("{:?}", v.iter().map(|w| (&w.name, &w.info)).collect::<Vec<_>>())))]
}
