//! Laufwerke optimieren: Festplatten defragmentieren, SSDs nur TRIM. Das erledigt defrag.exe von Windows.
use crate::ui::*;
use crate::util::*;
use crate::Gemeinsam;
use eframe::egui::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Lw { pub pfad: String, pub name: String, pub ges: u64, pub frei: u64, /// true = Festplatte mit drehenden Scheiben
    pub dreht: Option<bool>, pub fs: String }
/// Hat das Laufwerk eine Suchzeit, also drehende Scheiben?
pub fn dreht(nr: u32) -> Option<bool> {
    let h = crate::hw::geraet(&format!(r"\\.\PhysicalDrive{nr}"), 0)?;
    let mut e = [0u8; 12];
    e[0] = 7; // StorageDeviceSeekPenaltyProperty
    let mut a = [0u8; 12];
    (crate::hw::ioctl(&h, 0x2D1400, &e, &mut a)? >= 9).then(|| a[8] != 0)
}
pub fn dateisystem(pfad: &str) -> String {
    use windows::core::PCWSTR;
    let (w, mut b) = (weit(pfad), [0u16; 32]);
    unsafe { if windows::Win32::Storage::FileSystem::GetVolumeInformationW(PCWSTR(w.as_ptr()), None, None, None, None, Some(&mut b)).is_err() { return String::new(); } }
    String::from_utf16_lossy(b.split(|x| *x == 0).next().unwrap_or(&[]))
}
pub fn laden() -> Vec<Lw> {
    crate::live::volumen().into_iter().map(|v| {
        let n = crate::platten::nummer_von(&v.pfad);
        // Liegt es auf mehreren Platten, zählt nur eine gemeinsame Antwort
        let d: Vec<_> = n.iter().map(|n| dreht(*n)).collect();
        Lw { dreht: d.first().copied().flatten().filter(|x| d.iter().all(|y| *y == Some(*x))), fs: dateisystem(&v.pfad), pfad: v.pfad, name: v.name, ges: v.ges, frei: v.frei }
    }).collect()
}
#[derive(Default)]
pub struct Optimieren { pub v: Laden<Vec<Lw>> }
impl Optimieren {
    pub fn zeigen(&mut self, ui: &mut Ui, g: &mut Gemeinsam) {
        self.v.pruef();
        if self.v.nie() { self.v.start(|_| Ok(laden())); }
        let laeuft = g.kon.laeuft();
        karte(ui, |ui| { ui.set_width(ui.available_width()); ui.label(fett("Laufwerke optimieren", 16.0)); leise(ui, "Alte Festplatten werden schneller, wenn zusammengehörige Teile wieder hintereinander liegen (Defragmentieren). Eine SSD braucht das nicht, es würde sie nur abnutzen. Dort meldet Rigly stattdessen die freien Stellen (TRIM). Windows macht beides meist schon jede Woche von selbst."); });
        for l in self.v.da.iter().flatten() {
            karte(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    bild_ui(ui, match l.dreht { Some(true) => Bild::Hdd, _ => Bild::Ssd }, vec2(74.0, 44.0));
                    let b = ui.available_width() - 330.0;
                    ui.vertical(|ui| { ui.set_width(b); ui.spacing_mut().item_spacing.y = 2.0; ui.add(Label::new(fett(format!("{} {}", l.pfad.trim_end_matches('\\'), l.name), 15.5)).truncate()); leise(ui, format!("{}, {}, {} frei von {}", match l.dreht { Some(true) => "Festplatte (HDD)", Some(false) => "SSD", None => "Art unbekannt" }, if l.fs.is_empty() { "?" } else { &l.fs }, gr(l.frei), gr(l.ges))); });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let b = l.pfad[..2].to_string();
                        let geht = l.fs.eq_ignore_ascii_case("NTFS") || l.fs.eq_ignore_ascii_case("ReFS");
                        if !geht { leise(ui, "nicht nötig bei diesem Dateisystem"); return; }
                        let defrag = |a: &[&str]| { let mut v = vec![b.as_str()]; v.extend(a); schritt(&b, sys32("defrag.exe"), &v) };
                        match l.dreht {
                            Some(true) => {
                                if haupt_an(ui, !laeuft, "Defragmentieren").clicked() {
                                    let s = defrag(&["/D", "/U", "/V"]);
                                    let knapp = l.ges > 0 && l.frei * 100 / l.ges < 15;
                                    g.frag(&format!("{b} defragmentieren?"), format!("Das kann bei großen Platten mehrere Stunden dauern. Du kannst weiterarbeiten, der PC ist aber langsamer. Abbrechen geht jederzeit.{}\n\nMacht die Platte seltsame Geräusche oder zeigt Rigly Datenfehler an, sichere zuerst deine Daten.", if knapp { "\n\nEs sind weniger als 15 % frei. Dann geht es nur teilweise, räum am besten vorher auf." } else { "" }), "Starten", false, move |g| { g.befehl("Defragmentieren", vec![s]); });
                                }
                                if ui.add_enabled(!laeuft, Button::new("Prüfen")).on_hover_text("Zeigt, wie stark die Platte zerstückelt ist, ohne etwas zu ändern").clicked() { g.befehl("Zerstückelung prüfen", vec![defrag(&["/A", "/V"])]); }
                            }
                            Some(false) => if haupt_an(ui, !laeuft, "TRIM ausführen").clicked() { g.befehl("SSD optimieren", vec![defrag(&["/L", "/U", "/V"])]); },
                            // /O wählt selbst, was zum Laufwerk passt
                            None => if haupt_an(ui, !laeuft, "Optimieren").clicked() { g.befehl("Laufwerk optimieren", vec![defrag(&["/O", "/U", "/V"])]); },
                        }
                    });
                });
            });
        }
        if self.v.laeuft() { ui.spinner(); }
        ui.horizontal(|ui| { if ui.button("Neu laden").clicked() { self.v.start(|_| Ok(laden())); } if ui.button("Zeitplan von Windows").clicked() { let _ = still(sys32("dfrgui.exe")).spawn(); } });
    }
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    let v = laden();
    let o = still(sys32("defrag.exe")).args(["C:", "/A"]).output().map(|o| (o.status.code(), entziffern(&o.stdout).lines().filter(|z| !z.trim().is_empty()).count()));
    vec![("Laufwerksart", if v.iter().any(|l| l.pfad.starts_with('C') && l.fs == "NTFS") { Ok(format!("{v:?}")) } else { Err(format!("{v:?}")) }), ("defrag", Ok(format!("{o:?}")))]
}
