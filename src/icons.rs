//! Programmsymbole aus EXE-, ICO- und PNG-Dateien, im Hintergrund geladen und gemerkt.
use crate::util::*;
use eframe::egui::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

pub struct Bild { pub b: usize, pub h: usize, pub rgba: Vec<u8> }
enum Stand { Unterwegs, Da(Option<Bild>), Fertig(Option<TextureHandle>) }
#[derive(Clone)]
pub struct Symbole { m: Arc<Mutex<HashMap<String, Stand>>>, tx: Sender<String> }
impl Symbole {
    pub fn neu(ctx: Context) -> Self {
        let (tx, rx) = channel::<String>();
        let m: Arc<Mutex<HashMap<String, Stand>>> = Default::default();
        let m2 = m.clone();
        std::thread::spawn(move || {
            unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
            for k in rx {
                let b = std::panic::catch_unwind(|| laden(&k)).unwrap_or(None);
                sperre(&m2).insert(k, Stand::Da(b));
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        });
        Self { m, tx }
    }
    fn holen(&self, ctx: &Context, k: &str) -> Option<TextureId> {
        if k.is_empty() { return None; }
        let mut m = sperre(&self.m);
        match m.get_mut(k) {
            None => { m.insert(k.into(), Stand::Unterwegs); let _ = self.tx.send(k.into()); None }
            Some(Stand::Unterwegs) => None,
            Some(s @ Stand::Da(_)) => {
                let Stand::Da(b) = std::mem::replace(s, Stand::Unterwegs) else { unreachable!() };
                let t = b.map(|b| ctx.load_texture(k, ColorImage::from_rgba_unmultiplied([b.b, b.h], &b.rgba), TextureOptions::LINEAR));
                let id = t.as_ref().map(|t| t.id());
                *s = Stand::Fertig(t);
                id
            }
            Some(Stand::Fertig(t)) => t.as_ref().map(|t| t.id()),
        }
    }
    /// Symbol zeichnen; ohne Bild ein Platzhalter mit Anfangsbuchstaben
    pub fn zeigen(&self, ui: &mut Ui, k: &str, name: &str, g: f32) {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(g), Sense::hover());
        match self.holen(ui.ctx(), k) {
            Some(t) => { ui.painter().image(t, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
            None => crate::ui::buchstabe(ui.painter(), r, name),
        }
    }
    #[cfg(feature = "demo")]
    pub fn setzen(&self, k: &str, b: Bild) { sperre(&self.m).insert(k.into(), Stand::Da(Some(b))); }
}
/// „C:\x\y.exe,-3“ in Pfad und Nummer trennen
pub fn trennen(s: &str) -> (String, i32) {
    let s = crate::programme::ausschreiben(s.trim());
    if let Some((p, n)) = s.rsplit_once(',') {
        if let Ok(n) = n.trim().parse() { return (p.trim().trim_matches('"').into(), n); }
    }
    (s.trim_matches('"').into(), 0)
}
pub fn laden(k: &str) -> Option<Bild> {
    let (p, n) = trennen(k);
    if !Path::new(&p).is_file() { return None; }
    if p.to_lowercase().ends_with(".png") { return png(&std::fs::read(&p).ok()?); }
    aus_datei(&p, n)
}
fn png(b: &[u8]) -> Option<Bild> {
    let i = image::load_from_memory_with_format(b, image::ImageFormat::Png).ok()?;
    let i = if i.width().max(i.height()) > 64 { i.thumbnail(64, 64) } else { i }.to_rgba8();
    Some(Bild { b: i.width() as usize, h: i.height() as usize, rgba: i.into_raw() })
}
fn aus_datei(p: &str, n: i32) -> Option<Bild> {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let w = weit(p);
    if w.len() > 260 { return None; }
    let mut f = [0u16; 260];
    f[..w.len()].copy_from_slice(&w);
    unsafe {
        let mut h = [HICON::default(); 1];
        let mut z = PrivateExtractIconsW(&f, n, 48, 48, Some(&mut h), None, 0);
        if (z == 0 || z == u32::MAX || h[0].is_invalid()) && n != 0 { z = PrivateExtractIconsW(&f, 0, 48, 48, Some(&mut h), None, 0); }
        if z == 0 || z == u32::MAX || h[0].is_invalid() { return None; }
        let b = pixel(h[0]);
        let _ = DestroyIcon(h[0]);
        b
    }
}
unsafe fn pixel(h: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Bild> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut i = ICONINFO::default();
    GetIconInfo(h, &mut i).ok()?;
    let dc = CreateCompatibleDC(None);
    let lesen = |bmp: HBITMAP| -> Option<(usize, usize, Vec<u8>)> {
        let mut bm = BITMAP::default();
        if bmp.is_invalid() || GetObjectW(bmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _)) == 0 { return None; }
        let (b, hh) = (bm.bmWidth, bm.bmHeight);
        if !(1..=512).contains(&b) || !(1..=1024).contains(&hh) { return None; }
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: b, biHeight: -hh, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut v = vec![0u8; (b * hh * 4) as usize];
        (GetDIBits(dc, bmp, 0, hh as u32, Some(v.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS) != 0).then_some((b as usize, hh as usize, v))
    };
    let farbe = lesen(i.hbmColor);
    let maske = lesen(i.hbmMask);
    let _ = DeleteObject(i.hbmColor.into());
    let _ = DeleteObject(i.hbmMask.into());
    let _ = DeleteDC(dc);
    let (b, hh, mut v) = farbe?;
    // alte Symbole haben keinen Alphakanal, dort zählt die Maske
    if v.chunks_exact(4).all(|p| p[3] == 0) {
        let m = maske.map(|m| m.2).unwrap_or_default();
        for (k, p) in v.chunks_exact_mut(4).enumerate() { p[3] = if m.get(k * 4).copied().unwrap_or(0) == 0 { 255 } else { 0 }; }
    }
    for p in v.chunks_exact_mut(4) { p.swap(0, 2); }
    Some(Bild { b, h: hh, rgba: v })
}
/// Logo einer Windows-App aus ihrem Manifest suchen
pub fn app_logo(ordner: &str) -> Option<String> {
    let o = Path::new(ordner);
    let m = std::fs::read_to_string(o.join("AppxManifest.xml")).ok()?;
    let wert = |t: &str| -> Option<String> { let a = m.find(t)? + t.len(); Some(m[a..a + m[a..].find(['<', '"'])?].to_string()) };
    let l = wert("Square44x44Logo=\"").or_else(|| wert("<Logo>"))?;
    let p = o.join(&l);
    if p.is_file() { return Some(p.display().to_string()); }
    // Dateien heißen je nach Größe Name.scale-200.png oder Name.targetsize-48.png
    let stamm = p.file_stem()?.to_string_lossy().to_lowercase();
    let mut v: Vec<_> = std::fs::read_dir(p.parent()?).ok()?.flatten().map(|e| e.path()).filter(|x| { let n = x.file_name().unwrap_or_default().to_string_lossy().to_lowercase(); n.starts_with(&format!("{stamm}.")) && n.ends_with(".png") && !n.contains("contrast") }).collect();
    let rang = |x: &Path| { let n = x.to_string_lossy().to_lowercase(); ["targetsize-48_altform-unplated", "targetsize-48", "scale-200", "scale-100"].iter().position(|t| n.contains(t)).unwrap_or(9) };
    v.sort_by_key(|x| rang(x));
    v.first().map(|x| x.display().to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pfad_und_nummer() {
        assert_eq!(trennen(r#""C:\a b\x.exe",-12"#), (r"C:\a b\x.exe".into(), -12));
        assert_eq!(trennen(r"C:\a,b\x.exe"), (r"C:\a,b\x.exe".into(), 0));
        assert_eq!(trennen(r"C:\x.ico,0"), (r"C:\x.ico".into(), 0));
    }
    #[test]
    fn symbol_aus_exe() {
        let b = ["notepad.exe", "explorer.exe", "regedit.exe"].iter().find_map(|n| laden(&windir().join(n).display().to_string())).expect("kein Symbol gelesen");
        assert_eq!(b.rgba.len(), b.b * b.h * 4);
        assert!(b.rgba.chunks_exact(4).any(|p| p[3] > 200) && b.rgba.chunks_exact(4).any(|p| p[..3] != b.rgba[..3]));
        assert!(laden(r"C:\gibt\es\nicht.exe").is_none());
    }
}
