//! Standbild für den Jagdmodus: friert den Bildschirm ein und merkt sich, welches Fenster wo lag.
//! Läuft in einem eigenen Faden mit eigenem Fenster, damit das Tastenkürzel auch bei minimiertem Rigly sofort greift.
//! Das Bild bleibt nur im Arbeitsspeicher und verschwindet mit dem Standbild.
use crate::jagd::*;
use crate::programme::{Apx, Prg};
use crate::util::*;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const JETZT: u32 = WM_APP + 1;
const TASTE: u32 = WM_APP + 2;
const NAMEN: u32 = WM_APP + 3;

/// Was angeklickt wurde und ob Rigly davor minimiert war
pub struct Fund { pub beute: Beute, pub war_klein: bool }
#[derive(Default)]
pub struct Frost {
    faden: AtomicU32,
    pub listen: Mutex<(Vec<Prg>, Vec<Apx>)>,
    pub fund: Mutex<Option<Fund>>,
    /// Das Kürzel gehört einem anderen Programm
    pub belegt: AtomicBool,
    /// Die Leiste des Jagdmodus ist offen und soll nicht mit aufs Bild
    pub leiste: AtomicBool,
    pub offen: AtomicBool,
}
impl Frost {
    pub fn start(ctx: eframe::egui::Context, kuerzel: bool) -> Arc<Self> {
        let s = Arc::new(Self::default());
        let t = s.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut m = MSG::default();
            // legt die Nachrichtenschlange an
            let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
            t.faden.store(GetCurrentThreadId(), Relaxed);
            let _ = tx.send(());
            if kuerzel { t.taste(true); }
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                match m.message {
                    WM_HOTKEY | JETZT => {
                        t.offen.store(true, Relaxed);
                        let r = einfrieren(&t);
                        t.offen.store(false, Relaxed);
                        match r {
                            Ok(Some(b)) => { let war_klein = nach_vorn(); *sperre(&t.fund) = Some(Fund { beute: b, war_klein }); }
                            Ok(None) => {}
                            Err(e) => log(&format!("Standbild: {e}")),
                        }
                        ctx.request_repaint();
                    }
                    TASTE => { t.taste(m.wParam.0 == 1); ctx.request_repaint(); }
                    _ => { DispatchMessageW(&m); }
                }
            }
        });
        let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
        s
    }
    fn taste(&self, an: bool) {
        unsafe {
            let _ = UnregisterHotKey(None, 1);
            let ok = !an || RegisterHotKey(None, 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 'J' as u32).is_ok();
            self.belegt.store(!ok, Relaxed);
        }
    }
    fn sag(&self, m: u32, w: usize) { unsafe { let _ = PostThreadMessageW(self.faden.load(Relaxed), m, WPARAM(w), LPARAM(0)); } }
    pub fn jetzt(&self) { self.sag(JETZT, 0); }
    pub fn kuerzel(&self, an: bool) { self.sag(TASTE, an as usize); }
}
pub fn eigenes_fenster() -> Option<HWND> {
    unsafe extern "system" fn ruf(h: HWND, l: LPARAM) -> BOOL {
        let x = unsafe { &mut *(l.0 as *mut Option<HWND>) };
        if pid_von(h) == std::process::id() && titel(h) == "Rigly" && unsafe { IsWindowVisible(h) }.as_bool() { *x = Some(h); return false.into(); }
        true.into()
    }
    let mut x = None;
    unsafe { let _ = EnumWindows(Some(ruf), LPARAM(&mut x as *mut _ as isize)); }
    x
}
/// Holt Rigly nach vorn; true, wenn es minimiert war
fn nach_vorn() -> bool {
    let Some(h) = eigenes_fenster() else { return false };
    unsafe {
        let k = IsIconic(h).as_bool();
        if k { let _ = ShowWindow(h, SW_RESTORE); }
        let _ = SetForegroundWindow(h);
        k
    }
}
struct Offen { h: HWND, exe: std::path::PathBuf, titel: String, r: (i32, i32, i32, i32), tisch: bool, ich: bool }
/// Alle sichtbaren Fenster, das oberste zuerst
fn fenster() -> Vec<Offen> {
    unsafe extern "system" fn ruf(h: HWND, l: LPARAM) -> BOOL { unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) }; true.into() }
    let mut v: Vec<HWND> = vec![];
    unsafe { let _ = EnumWindows(Some(ruf), LPARAM(&mut v as *mut _ as isize)); }
    v.into_iter().filter_map(|h| unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() { return None; }
        // unsichtbar gestellte Fenster von Windows-Apps und Überlagerungen, durch die man hindurchklickt
        let mut c = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as *mut _, 4).is_ok() && c != 0 { return None; }
        let st = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if st & WS_EX_TRANSPARENT.0 != 0 { return None; }
        if st & WS_EX_LAYERED.0 != 0 { let (mut a, mut f) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0)); if GetLayeredWindowAttributes(h, None, Some(&mut a), Some(&mut f)).is_ok() && f.0 & LWA_ALPHA.0 != 0 && a < 8 { return None; } }
        let r = rahmen_von(h);
        if r.2 - r.0 < 4 || r.3 - r.1 < 4 { return None; }
        let k = klasse(h);
        let tisch = k == "Progman" || k == "WorkerW";
        Some(Offen { h, exe: exe_von_fenster(h), titel: titel(h), r, tisch, ich: pid_von(h) == std::process::id() })
    }).collect()
}
fn in_(r: &(i32, i32, i32, i32), x: i32, y: i32) -> bool { x >= r.0 && x < r.2 && y >= r.1 && y < r.3 }
/// Das oberste Ding unter dem Punkt: Fenster, auf dem Desktop das Symbol
fn treffer(v: &[Offen], sy: &[Beute], x: i32, y: i32) -> Option<(bool, usize)> {
    let i = v.iter().position(|f| in_(&f.r, x, y))?;
    if v[i].ich { return None; }
    if v[i].tisch { sy.iter().position(|s| in_(&s.rahmen, x, y)).map(|i| (true, i)) } else { Some((false, i)) }
}
struct Bild {
    x: i32, y: i32, b: i32, h: i32,
    hell: HDC, dunkel: HDC, puffer: HDC,
    schrift: HFONT, klein: HFONT, mass: f32,
    v: Vec<Offen>,
    namen: Arc<Mutex<(Vec<(Art, String)>, Vec<Beute>)>>,
    ziel: Option<(bool, usize)>,
    wahl: Option<(bool, usize)>,
    zu: bool,
}
impl Bild {
    fn rahmen(&self, z: (bool, usize)) -> (i32, i32, i32, i32) { if z.0 { sperre(&self.namen).1[z.1].rahmen } else { self.v[z.1].r } }
    unsafe fn malen(&self, dc: HDC) {
        unsafe {
            let p = self.puffer;
            let _ = BitBlt(p, 0, 0, self.b, self.h, Some(self.dunkel), 0, 0, SRCCOPY);
            SetBkMode(p, TRANSPARENT);
            if let Some(z) = self.ziel {
                let r = self.rahmen(z);
                let r = RECT { left: (r.0 - self.x).max(0), top: (r.1 - self.y).max(0), right: (r.2 - self.x).min(self.b), bottom: (r.3 - self.y).min(self.h) };
                let s = SaveDC(p);
                // Fenster, die davor liegen, bleiben dunkel
                let davor = if z.0 { self.v.iter().position(|f| f.tisch).unwrap_or(0) } else { z.1 };
                for f in &self.v[..davor] { ExcludeClipRect(p, f.r.0 - self.x, f.r.1 - self.y, f.r.2 - self.x, f.r.3 - self.y); }
                let _ = BitBlt(p, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(self.hell), r.left, r.top, SRCCOPY);
                let _ = RestoreDC(p, s);
                let br = CreateSolidBrush(COLORREF(0x00F0_859D));
                let mut k = r;
                for _ in 0..(3.0 * self.mass).round() as i32 { FrameRect(p, &k, br); k = RECT { left: k.left + 1, top: k.top + 1, right: k.right - 1, bottom: k.bottom - 1 }; }
                let _ = DeleteObject(br.into());
                let (n, a) = { let n = sperre(&self.namen); if z.0 { (n.1[z.1].titel.clone(), art_text(&n.1[z.1].art).to_string()) } else { n.0.get(z.1).map(|x| (x.1.clone(), art_text(&x.0).to_string())).unwrap_or_else(|| (self.v[z.1].titel.clone(), String::new())) } };
                self.schild(r.left + (10.0 * self.mass) as i32, r.top + (10.0 * self.mass) as i32, &n, &a);
            }
            // Hinweis oben in der Mitte des Hauptbildschirms
            let m = (GetSystemMetrics(SM_CXSCREEN) / 2 - self.x, -self.y + (14.0 * self.mass) as i32);
            self.schild_mitte(m.0, m.1, "Standbild", "Klick das Programm an. Esc oder Rechtsklick bricht ab.");
            let _ = BitBlt(dc, 0, 0, self.b, self.h, Some(p), 0, 0, SRCCOPY);
        }
    }
    unsafe fn breite(&self, f: HFONT, t: &str) -> i32 { unsafe { SelectObject(self.puffer, f.into()); let mut s = SIZE::default(); let w: Vec<u16> = t.encode_utf16().collect(); let _ = GetTextExtentPoint32W(self.puffer, &w, &mut s); s.cx } }
    unsafe fn schild_mitte(&self, x: i32, y: i32, a: &str, b: &str) { unsafe { let w = self.breite(self.schrift, a).max(self.breite(self.klein, b)) + (28.0 * self.mass) as i32; self.schild(x - w / 2, y, a, b) } }
    unsafe fn schild(&self, x: i32, y: i32, a: &str, b: &str) {
        unsafe {
            let p = self.puffer;
            let m = |v: f32| (v * self.mass) as i32;
            let a: String = if a.is_empty() { "Fenster ohne Namen".into() } else if a.chars().count() > 60 { a.chars().take(59).chain(['…']).collect() } else { a.into() };
            let w = self.breite(self.schrift, &a).max(self.breite(self.klein, b)) + m(28.0);
            let ho = if b.is_empty() { m(36.0) } else { m(56.0) };
            let (x, y) = (x.clamp(m(4.0), (self.b - w - m(4.0)).max(m(4.0))), y.clamp(m(4.0), (self.h - ho - m(4.0)).max(m(4.0))));
            let br = CreateSolidBrush(COLORREF(0x0029_201F));
            let alt = (SelectObject(p, br.into()), SelectObject(p, GetStockObject(NULL_PEN)));
            let _ = RoundRect(p, x, y, x + w, y + ho, m(16.0), m(16.0));
            SelectObject(p, alt.0); SelectObject(p, alt.1);
            let _ = DeleteObject(br.into());
            for (f, t, c, dy) in [(self.schrift, a.as_str(), 0x00FF_FFFFu32, 7.0), (self.klein, b, 0x00D0_C4BE, 31.0)] {
                SelectObject(p, f.into());
                SetTextColor(p, COLORREF(c));
                let t: Vec<u16> = t.encode_utf16().collect();
                let _ = TextOutW(p, x + m(14.0), y + m(dy), &t);
            }
        }
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let z = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Bild;
        if z.is_null() { return DefWindowProcW(h, m, w, l); }
        let b = &mut *z;
        let ort = || ((l.0 & 0xFFFF) as i16 as i32 + b.x, ((l.0 >> 16) & 0xFFFF) as i16 as i32 + b.y);
        match m {
            WM_PAINT => { let mut p = PAINTSTRUCT::default(); let dc = BeginPaint(h, &mut p); b.malen(dc); let _ = EndPaint(h, &p); return LRESULT(0); }
            WM_ERASEBKGND => return LRESULT(1),
            WM_MOUSEMOVE => { let o = ort(); let t = treffer(&b.v, &sperre(&b.namen).1, o.0, o.1); if t != b.ziel { b.ziel = t; let _ = InvalidateRect(Some(h), None, false); } return LRESULT(0); }
            // erst beim Loslassen, sonst landet das Loslassen im Fenster darunter
            WM_LBUTTONUP => { let o = ort(); let t = treffer(&b.v, &sperre(&b.namen).1, o.0, o.1); if t.is_some() { b.wahl = t; b.zu = true; } return LRESULT(0); }
            WM_RBUTTONUP | WM_CLOSE => { b.zu = true; return LRESULT(0); }
            WM_KEYDOWN if w.0 == VK_ESCAPE.0 as usize => { b.zu = true; return LRESULT(0); }
            // falls Windows dem Standbild die Tastatur nicht gibt
            WM_TIMER => { if GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000 != 0 { b.zu = true; } return LRESULT(0); }
            NAMEN => { let _ = InvalidateRect(Some(h), None, false); return LRESULT(0); }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}
/// Zeichenfläche im Speicher
unsafe fn flaeche(s: HDC, b: i32, h: i32) -> (HDC, HBITMAP) { unsafe { let d = CreateCompatibleDC(Some(s)); let m = CreateCompatibleBitmap(s, b, h); SelectObject(d, m.into()); (d, m) } }
/// Nimmt den Bildschirm auf, zeigt ihn eingefroren und wartet auf einen Klick
fn einfrieren(s: &Arc<Frost>) -> Erg<Option<Beute>> {
    unsafe {
        let leiste = if s.leiste.load(Relaxed) { eigenes_fenster() } else { None };
        if let Some(l) = leiste { let _ = ShowWindow(l, SW_HIDE); let _ = DwmFlush(); std::thread::sleep(std::time::Duration::from_millis(60)); }
        let (x, y, b, h) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let schirm = GetDC(None);
        let (hell, m1) = flaeche(schirm, b, h);
        let ok = BitBlt(hell, 0, 0, b, h, Some(schirm), x, y, SRCCOPY | CAPTUREBLT).is_ok();
        let v = fenster();
        let (dunkel, m2) = flaeche(schirm, b, h);
        let (puffer, m3) = flaeche(schirm, b, h);
        let _ = BitBlt(dunkel, 0, 0, b, h, Some(hell), 0, 0, SRCCOPY);
        // schwarze Fläche halb durchsichtig darüber
        let _ = PatBlt(puffer, 0, 0, b, h, BLACKNESS);
        let _ = AlphaBlend(dunkel, 0, 0, b, h, puffer, 0, 0, b, h, BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 105, AlphaFormat: 0 });
        ReleaseDC(None, schirm);
        let mass = GetDpiForSystem() as f32 / 96.0;
        let font = |px: f32, w: i32| CreateFontW(-(px * mass) as i32, 0, 0, 0, w, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let namen = Arc::new(Mutex::new((vec![], vec![])));
        let mut bild = Box::new(Bild { x, y, b, h, hell, dunkel, puffer, schrift: font(16.0, 600), klein: font(13.0, 400), mass, v, namen: namen.clone(), ziel: None, wahl: None, zu: false });
        let c = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("RiglyStandbild"), hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&c);
        let f = if ok { CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("RiglyStandbild"), w!("Rigly Standbild"), WS_POPUP, x, y, b, h, None, None, None, None).map_err(|e| e.to_string()) } else { Err("Der Bildschirm ließ sich nicht aufnehmen.".into()) };
        let r = f.map(|f| {
            SetWindowLongPtrW(f, GWLP_USERDATA, &mut *bild as *mut _ as _);
            // Programmnamen und Desktop-Symbole kommen nach, das Bild steht schon
            let (exen, tisch): (Vec<_>, Option<isize>) = (bild.v.iter().map(|o| (o.exe.clone(), o.titel.clone())).collect(), bild.v.iter().find(|o| o.tisch).map(|o| o.h.0 as isize));
            let (s2, n2, f2) = (s.clone(), namen.clone(), f.0 as isize);
            let helfer = std::thread::spawn(move || {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                let (prg, apps) = sperre(&s2.listen).clone();
                let mut kennt: std::collections::HashMap<std::path::PathBuf, Art> = Default::default();
                let v: Vec<(Art, String)> = exen.into_iter().map(|(e, t)| { let a = kennt.entry(e.clone()).or_insert_with(|| if e.as_os_str().is_empty() { Art::Unklar } else { zuordnen(&e, &prg, &apps) }).clone(); let n = name(&Beute { titel: t, exe: e, art: a.clone(), rahmen: (0, 0, 0, 0) }, &prg, &apps); (a, n) }).collect();
                sperre(&n2).0 = v;
                let _ = PostMessageW(Some(HWND(f2 as _)), NAMEN, WPARAM(0), LPARAM(0));
                if tisch.is_some() { let sy: Vec<Beute> = desktop_symbole().into_iter().map(|(n, r)| symbol_beute(n, r, &prg, &apps)).collect(); sperre(&n2).1 = sy; }
            });
            let _ = ShowWindow(f, SW_SHOWNA);
            let _ = SetForegroundWindow(f);
            let _ = SetFocus(Some(f));
            SetTimer(Some(f), 1, 40, None);
            let mut m = MSG::default();
            while !bild.zu && GetMessageW(&mut m, None, 0, 0).0 > 0 { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
            SetWindowLongPtrW(f, GWLP_USERDATA, 0);
            // Fund zusammenstellen, solange die Liste noch da ist
            let _ = ShowWindow(f, SW_HIDE);
            let r = bild.wahl.map(|(sy, i)| if sy { sperre(&namen).1[i].clone() } else {
                if sperre(&namen).0.is_empty() { let t0 = std::time::Instant::now(); while !helfer.is_finished() && sperre(&namen).0.is_empty() && t0.elapsed().as_secs() < 5 { std::thread::sleep(std::time::Duration::from_millis(20)); } }
                let o = &bild.v[i];
                Beute { titel: o.titel.clone(), exe: o.exe.clone(), art: sperre(&namen).0.get(i).map(|x| x.0.clone()).unwrap_or(Art::Unklar), rahmen: o.r }
            });
            let _ = DestroyWindow(f);
            r
        });
        for (d, m) in [(hell, m1), (dunkel, m2), (puffer, m3)] { let _ = DeleteDC(d); let _ = DeleteObject(m.into()); }
        for f in [bild.schrift, bild.klein] { let _ = DeleteObject(f.into()); }
        if let Some(l) = leiste { let _ = ShowWindow(l, SW_SHOW); }
        r
    }
}
/// Name und Lage aller Symbole auf dem Desktop
fn desktop_symbole() -> Vec<(String, (i32, i32, i32, i32))> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Accessibility::*;
    unsafe extern "system" fn ruf(h: HWND, l: LPARAM) -> BOOL {
        if let Ok(k) = unsafe { FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), PCWSTR::null()).and_then(|d| FindWindowExW(Some(d), None, w!("SysListView32"), PCWSTR::null())) } { unsafe { *(l.0 as *mut Option<HWND>) = Some(k); } return false.into(); }
        true.into()
    }
    let mut l: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(ruf), LPARAM(&mut l as *mut _ as isize));
        (|| -> windows::core::Result<Vec<_>> {
            let Some(l) = l else { return Ok(vec![]) };
            let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let k = a.ElementFromHandle(l)?.FindAll(TreeScope_Children, &a.CreateTrueCondition()?)?;
            let mut v = vec![];
            for i in 0..k.Length()? { let e = k.GetElement(i)?; if e.CurrentControlType()? == UIA_ListItemControlTypeId { let r = e.CurrentBoundingRectangle()?; v.push((String::from_utf16_lossy(&e.CurrentName()?), (r.left, r.top, r.right, r.bottom))); } }
            Ok(v)
        })().unwrap_or_default()
    }
}
#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    // Zeichentabelle öffnen, Standbild auslösen, Programm schließen und erst dann im Standbild anklicken
    let r = (|| -> Erg<String> {
        let mut k = std::process::Command::new(sys32("charmap.exe")).spawn().map_err(txt)?;
        let da = |id: u32| fenster().into_iter().find(|o| pid_von(o.h) == id).map(|o| (o.h.0 as isize, o.r));
        let mut f = None;
        for _ in 0..60 { std::thread::sleep(std::time::Duration::from_millis(200)); f = da(k.id()); if f.is_some() { break; } }
        let Some((h, _)) = f else { let _ = k.kill(); return Err("Fenster nicht gefunden".into()) };
        unsafe { let _ = SetWindowPos(HWND(h as _), Some(HWND_TOPMOST), 120, 160, 0, 0, SWP_NOSIZE); }
        std::thread::sleep(std::time::Duration::from_millis(500));
        let r = da(k.id()).ok_or("Fenster verschwunden")?.1;
        let s = Frost::start(Default::default(), true);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let belegt = s.belegt.load(Relaxed);
        s.jetzt();
        let mut st = None;
        for _ in 0..50 { std::thread::sleep(std::time::Duration::from_millis(100)); st = unsafe { FindWindowW(w!("RiglyStandbild"), PCWSTR::null()) }.ok(); if st.is_some() { break; } }
        let _ = k.kill();
        let _ = k.wait();
        let st = st.ok_or("Standbild erschien nicht")?;
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let (x, y) = unsafe { ((r.0 + r.2) / 2 - GetSystemMetrics(SM_XVIRTUALSCREEN), r.1 + 12 - GetSystemMetrics(SM_YVIRTUALSCREEN)) };
        let l = LPARAM(((y as isize) << 16) | x as isize);
        unsafe { let _ = PostMessageW(Some(st), WM_MOUSEMOVE, WPARAM(0), l); let _ = PostMessageW(Some(st), WM_LBUTTONUP, WPARAM(0), l); }
        for _ in 0..50 { std::thread::sleep(std::time::Duration::from_millis(100)); if sperre(&s.fund).is_some() { break; } }
        let b = sperre(&s.fund).take().ok_or("Klick fand nichts")?.beute;
        if !b.exe.ends_with("charmap.exe") || b.art != Art::Windows { return Err(format!("{b:?}")); }
        Ok(format!("{b:?}, Kürzel frei: {}, Desktop-Symbole: {}", !belegt, desktop_symbole().len()))
    })();
    vec![("Standbild", r)]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oberstes_zaehlt() {
        let f = |r, tisch| Offen { h: HWND::default(), exe: Default::default(), titel: String::new(), r, tisch, ich: false };
        let v = [f((0, 0, 10, 10), false), f((5, 5, 100, 100), false), f((-50, 0, 500, 500), true)];
        let s = [Beute { titel: "x".into(), exe: Default::default(), art: Art::Unklar, rahmen: (200, 200, 260, 260) }];
        assert_eq!(treffer(&v, &s, 7, 7), Some((false, 0)));
        assert_eq!(treffer(&v, &s, 50, 50), Some((false, 1)));
        assert_eq!(treffer(&v, &s, 210, 210), Some((true, 0)));
        assert_eq!(treffer(&v, &s, -20, 210), None);
        assert_eq!(treffer(&v, &s, 900, 210), None);
    }
}
