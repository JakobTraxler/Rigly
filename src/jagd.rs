//! Jagdmodus: Fadenkreuz auf ein Fenster oder Desktop-Symbol ziehen, Rigly findet das Programm dazu.
use crate::programme::*;
use crate::ui::*;
use crate::updates::Auto;
use crate::util::*;
use eframe::egui::*;
use std::path::{Path, PathBuf};
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Art { Programm(String), App(String), Windows, Tragbar, Unklar }
#[derive(Clone, Debug)]
pub struct Beute { pub titel: String, pub exe: PathBuf, pub art: Art, pub rahmen: (i32, i32, i32, i32) }

fn exe_von(pid: u32) -> PathBuf {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return PathBuf::new() };
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_FORMAT(0), PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        if ok { String::from_utf16_lossy(&b[..n as usize]).into() } else { PathBuf::new() }
    }
}
pub fn klasse(h: HWND) -> String { let mut b = [0u16; 128]; let n = unsafe { GetClassNameW(h, &mut b) }; String::from_utf16_lossy(&b[..n.max(0) as usize]) }
pub fn titel(h: HWND) -> String { let mut b = [0u16; 256]; let n = unsafe { GetWindowTextW(h, &mut b) }; String::from_utf16_lossy(&b[..n.max(0) as usize]) }
pub fn pid_von(h: HWND) -> u32 { let mut p = 0; unsafe { GetWindowThreadProcessId(h, Some(&mut p)); } p }
pub fn rahmen_von(h: HWND) -> (i32, i32, i32, i32) {
    let mut r = RECT::default();
    unsafe { if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() { let _ = GetWindowRect(h, &mut r); } }
    (r.left, r.top, r.right, r.bottom)
}
/// Neue Windows-Apps stecken in einem Rahmenfenster von Windows; der eigentliche Prozess hängt darunter
fn kind_prozess(h: HWND, eigener: u32) -> Option<u32> {
    unsafe extern "system" fn ruf(h: HWND, l: LPARAM) -> BOOL {
        let x = unsafe { &mut *(l.0 as *mut (u32, Option<u32>)) };
        let p = pid_von(h);
        if p != x.0 && klasse(h) == "Windows.UI.Core.CoreWindow" { x.1 = Some(p); return false.into(); }
        true.into()
    }
    let mut x = (eigener, None);
    unsafe { let _ = EnumChildWindows(Some(h), Some(ruf), LPARAM(&mut x as *mut _ as isize)); }
    x.1
}
/// Name und Rahmen des Desktop-Symbols unter dem Punkt
fn desktop_symbol(p: POINT) -> Option<(String, (i32, i32, i32, i32))> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        let a: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let e = a.ElementFromPoint(p).ok()?;
        if e.CurrentControlType().ok()? != UIA_ListItemControlTypeId && e.CurrentControlType().ok()? != UIA_TextControlTypeId { return None; }
        let r = e.CurrentBoundingRectangle().ok()?;
        Some((String::from_utf16_lossy(&e.CurrentName().ok()?), (r.left, r.top, r.right, r.bottom)))
    }
}
/// Wohin zeigt eine Verknüpfung? Leer bei MSI-Verknüpfungen ohne festen Pfad.
pub fn lnk_ziel(p: &Path) -> Option<PathBuf> {
    use windows::core::Interface;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let w = weit(p);
        l.cast::<IPersistFile>().ok()?.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        l.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        let s = String::from_utf16_lossy(b.split(|c| *c == 0).next().unwrap());
        (!s.is_empty()).then(|| s.into())
    }
}
/// Zu welchem installierten Programm gehört diese EXE? Nur bei einem eindeutigen Treffer.
pub fn zuordnen(exe: &Path, prg: &[Prg], apps: &[Apx]) -> Art {
    let Some(e) = norm(exe) else { return Art::Unklar };
    let win = norm(&windir()).unwrap_or_default();
    if let Some(i) = e.find(r"\windowsapps\") {
        let voll = e[i + 13..].split('\\').next().unwrap_or("");
        let name = voll.split('_').next().unwrap_or("");
        return apps.iter().find(|a| a.voll.to_lowercase() == voll || a.name.to_lowercase() == name).map(|a| Art::App(a.name.clone())).unwrap_or(Art::Windows);
    }
    if e.starts_with(&format!(r"{win}\")) { return Art::Windows; }
    let s = Schutz::system();
    // der tiefste passende Ordner gewinnt; teilen sich zwei Programme denselben, ist es nicht eindeutig
    let mut v: Vec<(usize, &Prg)> = prg.iter().filter_map(|p| {
        let bef = zerlegen(&p.befehl, |x| x.is_file()).map(|x| x.0).filter(|x| !x.starts_with(windir()));
        let icon = PathBuf::from(crate::icons::trennen(&p.icon).0);
        if norm(&icon).is_some_and(|i| i == e) && icon.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) { return Some((usize::MAX, p)); }
        let sonst = [bef, Some(icon)].into_iter().flatten().filter_map(|x| x.parent().map(|o| o.to_path_buf())).filter(|o| passt(&o.file_name().unwrap_or_default().to_string_lossy(), &p.name).is_some());
        std::iter::once(PathBuf::from(&p.ort)).chain(sonst).filter(|o| s.erlaubt(o)).filter_map(|o| norm(&o)).filter(|o| e.starts_with(&format!(r"{o}\"))).map(|o| o.len()).max().map(|l| (l, p))
    }).collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    match v.as_slice() {
        [] => Art::Tragbar,
        [a] => Art::Programm(a.1.schluessel.clone()),
        [a, b, ..] if a.0 > b.0 => Art::Programm(a.1.schluessel.clone()),
        [a, ..] => {
            let gleich: Vec<&&Prg> = v.iter().filter(|x| x.0 == a.0).map(|x| &x.1).collect();
            let gut: Vec<&&&Prg> = gleich.iter().filter(|p| passt(&exe.file_stem().unwrap_or_default().to_string_lossy(), &p.name).is_some()).collect();
            if gut.len() == 1 { Art::Programm(gut[0].schluessel.clone()) } else { Art::Unklar }
        }
    }
}
/// Was liegt unter diesem Bildschirmpunkt? None über Rigly selbst oder dem leeren Desktop.
pub fn unter(p: POINT, prg: &[Prg], apps: &[Apx]) -> Option<Beute> {
    unsafe {
        let h = GetAncestor(WindowFromPoint(p), GA_ROOT);
        if h.is_invalid() { return None; }
        let pid = pid_von(h);
        if pid == std::process::id() { return None; }
        let k = klasse(h);
        if k == "Progman" || k == "WorkerW" {
            let (n, r) = desktop_symbol(p)?;
            return Some(symbol_beute(n, r, prg, apps));
        }
        let exe = exe_von_fenster(h);
        let art = if exe.as_os_str().is_empty() { Art::Unklar } else { zuordnen(&exe, prg, apps) };
        Some(Beute { titel: titel(h), exe, art, rahmen: rahmen_von(h) })
    }
}
pub fn exe_von_fenster(h: HWND) -> PathBuf {
    let pid = pid_von(h);
    let exe = exe_von(pid);
    if exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("ApplicationFrameHost.exe")) { if let Some(k) = kind_prozess(h, pid) { return exe_von(k); } }
    exe
}
/// Welches Programm steckt hinter einem Desktop-Symbol?
pub fn symbol_beute(n: String, r: (i32, i32, i32, i32), prg: &[Prg], apps: &[Apx]) -> Beute {
            let orte = [env("USERPROFILE").join("Desktop"), env("PUBLIC").join("Desktop"), env("OneDrive").join("Desktop")];
            let l = orte.iter().flat_map(|o| [o.join(format!("{n}.lnk")), o.join(&n)]).find(|x| x.is_file());
            let exe = l.as_deref().and_then(|l| if l.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) { lnk_ziel(l) } else { Some(l.to_path_buf()) }).unwrap_or_default();
            let mut art = if exe.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) { zuordnen(&exe, prg, apps) } else { Art::Unklar };
            // Verknüpfungen ohne Pfad: über den Namen, aber nur wenn er genau stimmt
            if art == Art::Unklar || exe.as_os_str().is_empty() {
                let v: Vec<&Prg> = prg.iter().filter(|p| passt(&n, &p.name) == Some(true)).collect();
                if v.len() == 1 && exe.as_os_str().is_empty() { art = Art::Programm(v[0].schluessel.clone()); }
            }
            Beute { titel: n, exe, art, rahmen: r }
}

/// Farbiger Rahmen aus vier schmalen Fenstern, durch die man hindurchklickt
#[derive(Default)]
struct Rahmen { f: Vec<HWND>, jetzt: Option<(i32, i32, i32, i32)> }
impl Rahmen {
    fn zeigen(&mut self, r: Option<(i32, i32, i32, i32)>) {
        if self.jetzt == r { return; }
        self.jetzt = r;
        unsafe {
            if self.f.is_empty() {
                unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }
                let c = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("RiglyRahmen"), hbrBackground: CreateSolidBrush(COLORREF(0x00F0_859D)), ..Default::default() };
                RegisterClassW(&c);
                for _ in 0..4 {
                    if let Ok(h) = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED, w!("RiglyRahmen"), PCWSTR::null(), WS_POPUP, 0, 0, 1, 1, None, None, None, None) {
                        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 235, LWA_ALPHA);
                        self.f.push(h);
                    }
                }
            }
            let Some((l, t, re, u)) = r else { for h in &self.f { let _ = ShowWindow(*h, SW_HIDE); } return };
            const D: i32 = 4;
            for (h, (x, y, b, ho)) in self.f.iter().zip([(l, t, re - l, D), (l, u - D, re - l, D), (l, t, D, u - t), (re - D, t, D, u - t)]) {
                let _ = SetWindowPos(*h, Some(HWND_TOPMOST), x, y, b.max(1), ho.max(1), SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    }
}
impl Drop for Rahmen { fn drop(&mut self) { for h in &self.f { unsafe { let _ = DestroyWindow(*h); } } } }

pub enum Tat { Nichts, Ende, Weg(Prg), AppWeg(String), Beenden(PathBuf), Autostart(Auto) }
#[derive(Default)]
pub struct Jagd {
    zieht: bool,
    beute: Option<Beute>,
    fest: Option<Beute>,
    rahmen: Rahmen,
    klein: bool,
    vorher: Option<(Pos2, Vec2, bool)>,
    sicher: bool,
    infos: bool,
    zuletzt: f64,
    /// Zeitpunkt, zu dem eingefroren wird
    pub friert: Option<f64>,
    war_klein: bool,
}
const LEISTE: Vec2 = vec2(760.0, 92.0);
impl Jagd {
    #[cfg(feature = "demo")]
    pub fn demo(b: Beute) -> Self { Self { fest: Some(b), klein: true, infos: true, ..Default::default() } }
    /// Im Standbild wurde etwas angeklickt: gleich das Menü zeigen
    pub fn fund(&mut self, ctx: &Context, f: crate::frost::Fund) {
        self.war_klein |= f.war_klein;
        if self.klein { self.menue_an(ctx, &f.beute); }
        self.fest = Some(f.beute);
    }
    fn menue_an(&mut self, ctx: &Context, b: &Beute) {
        let ppp = ctx.pixels_per_point();
        let m = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1600.0, 900.0));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(350.0, 372.0)));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2((b.rahmen.2 as f32 / ppp + 12.0).min(m.x - 380.0).max(24.0), (b.rahmen.1 as f32 / ppp).min(m.y - 570.0).max(24.0))));
        self.sicher = false;
        self.infos = false;
    }
    /// War Rigly vor dem Standbild minimiert, verschwindet es danach wieder
    pub fn wieder_klein(&self) -> bool { self.war_klein }
    /// Fenster wieder auf alte Größe bringen
    pub fn zurueck(&mut self, ctx: &Context) {
        self.rahmen.zeigen(None);
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(980.0, 620.0)));
        if let Some((p, g, max)) = self.vorher.take() {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(g));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(p));
            if max { ctx.send_viewport_cmd(ViewportCommand::Maximized(true)); }
        }
    }
    pub fn zeigen(&mut self, ui: &mut Ui, g: &crate::Gemeinsam, prg: &[Prg], apps: &[Apx], auto: &[Auto]) -> Tat {
        let ctx = ui.ctx().clone();
        // aus der Taskleiste geholt: erst wenn das Fenster wirklich da ist, stimmen Lage und Größe
        if !self.klein && ctx.input(|i| i.viewport().minimized == Some(true)) { ctx.request_repaint_after(std::time::Duration::from_millis(30)); return Tat::Nichts; }
        if !self.klein {
            self.klein = true;
            ctx.input(|i| { let v = i.viewport(); self.vorher = Some((v.outer_rect.map(|r| r.min).unwrap_or(pos2(80.0, 60.0)), v.inner_rect.map(|r| r.size()).unwrap_or(vec2(1240.0, 800.0)), v.maximized.unwrap_or(false))); });
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(vec2(300.0, 80.0)));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(LEISTE));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(24.0, 24.0)));
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
            if let Some(b) = self.fest.clone() { self.menue_an(&ctx, &b); }
        }
        if self.fest.is_some() { return self.menue(ui, g, prg, auto); }
        let ak = akzent(ui);
        let mut t = Tat::Nichts;
        ui.horizontal_centered(|ui| {
            let (r, a) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::drag());
            ui.painter().rect_filled(r, 10.0, ui.visuals().selection.bg_fill);
            if !self.zieht { symbol(ui.painter(), r.shrink(10.0), Sym::Ziel, ak); }
            a.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Fadenkreuz"));
            if a.drag_started() || a.is_pointer_button_down_on() && !self.zieht { self.zieht = true; }
            a.on_hover_cursor(CursorIcon::Crosshair);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.set_width(ui.available_width() - 326.0);
                ui.add_space(10.0);
                match (&self.beute, self.zieht) {
                    (Some(b), true) => { ui.add(Label::new(fett(name(b, prg, apps), 15.0)).truncate()); leise(ui, art_text(&b.art)); }
                    (_, true) => { ui.label(fett("Jagdmodus", 15.0)); leise(ui, "Hier ist nichts, was Rigly kennt."); }
                    _ => {
                        ui.label(fett("Jagdmodus", 15.0));
                        let n = self.friert.map(|t| (t - ctx.input(|i| i.time)).ceil().max(1.0));
                        leise(ui, match n { Some(n) => format!("Einfrieren in {n:.0} … Öffne jetzt das Menü oder Fenster."), None => "Zieh das Fadenkreuz auf ein Fenster oder Symbol, oder friere den Bildschirm ein.".into() });
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Schließen").clicked() { t = Tat::Ende; }
                if ui.add_enabled(self.friert.is_none(), Button::new("In 3 Sekunden")).on_hover_text("Zeit genug, um vorher ein Menü oder Fenster zu öffnen, das beim Klicken wieder verschwindet").clicked() { self.friert = Some(ctx.input(|i| i.time) + 3.0); }
                if haupt(ui, "Einfrieren").on_hover_text("Geht auch jederzeit mit Strg + Umschalt + J").clicked() { self.friert = Some(0.0); }
            });
        });
        if let Some(z) = self.friert { if ctx.input(|i| i.time) >= z { self.friert = None; g.frost.jetzt(); } else { ctx.request_repaint_after(std::time::Duration::from_millis(100)); } }
        let taste = |k: i32| unsafe { GetAsyncKeyState(k) } as u16 & 0x8000 != 0;
        if self.zieht {
            ctx.set_cursor_icon(CursorIcon::Crosshair);
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
            if taste(VK_ESCAPE.0 as i32) { self.zieht = false; self.beute = None; self.rahmen.zeigen(None); return Tat::Ende; }
            let jetzt = ctx.input(|i| i.time);
            let los = !taste(VK_LBUTTON.0 as i32);
            if los || jetzt - self.zuletzt > 0.06 {
                self.zuletzt = jetzt;
                let mut p = POINT::default();
                unsafe { let _ = GetCursorPos(&mut p); }
                self.beute = unter(p, prg, apps);
                self.rahmen.zeigen(self.beute.as_ref().map(|b| b.rahmen));
            }
            if los {
                self.zieht = false;
                if let Some(b) = self.beute.take() {
                    self.menue_an(&ctx, &b);
                    self.fest = Some(b);
                } else { self.rahmen.zeigen(None); }
            }
        } else if ctx.input(|i| i.key_pressed(Key::Escape)) { t = Tat::Ende; }
        t
    }
    fn menue(&mut self, ui: &mut Ui, g: &crate::Gemeinsam, prg: &[Prg], auto: &[Auto]) -> Tat {
        let b = self.fest.clone().unwrap();
        let p = match &b.art { Art::Programm(s) => prg.iter().find(|p| &p.schluessel == s), _ => None };
        let d = sperre(&g.live.d);
        let laufen: Vec<&crate::live::Proz> = d.prozesse.iter().filter(|x| !b.exe.as_os_str().is_empty() && x.exe.as_deref().is_some_and(|e| Path::new(e) == b.exe)).collect();
        let strom: f32 = laufen.iter().filter_map(|x| x.watt).sum();
        let ram: u64 = laufen.iter().map(|x| x.ram).sum();
        let gross = p.map(|p| p.groesse).unwrap_or(0);
        let titel = p.map(|p| p.name.clone()).unwrap_or_else(|| if b.titel.is_empty() { b.exe.file_stem().unwrap_or_default().to_string_lossy().to_string() } else { b.titel.clone() });
        ui.horizontal(|ui| {
            g.sym.zeigen(ui, &p.map(|p| p.icon.clone()).filter(|x| !x.is_empty()).unwrap_or(b.exe.display().to_string()), &titel, 34.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add(Label::new(fett(&titel, 15.0)).truncate());
                let u = p.map(|p| [p.firma.clone(), if gross > 0 { gr(gross) } else { String::new() }].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")).filter(|x| !x.is_empty()).unwrap_or_else(|| art_text(&b.art).into());
                ui.add(Label::new(RichText::new(u).color(schwach(ui))).truncate());
            });
        });
        ui.separator();
        let mut t = Tat::Nichts;
        let ich = b.exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Rigly.exe"));
        let win = b.art == Art::Windows || ich;
        let au = auto.iter().find(|a| a.an && (enthaelt(&a.befehl, &b.exe) || p.is_some_and(|p| Schutz::system().erlaubt(Path::new(&p.ort)) && norm(Path::new(&p.ort)).is_some_and(|o| a.befehl.to_lowercase().contains(&format!(r"{o}\"))))));
        let zeile = |ui: &mut Ui, an: bool, s: Sym, t: &str, c: Option<Color32>, warum: &str| -> bool {
            let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), if an { Sense::click() } else { Sense::hover() });
            if an && a.hovered() { ui.painter().rect_filled(r, 7.0, ui.visuals().widgets.hovered.weak_bg_fill); }
            let text = c.unwrap_or(ui.visuals().override_text_color.unwrap());
            let text = if an { text } else { schwach(ui).gamma_multiply(0.6) };
            symbol(ui.painter(), Rect::from_center_size(r.left_center() + vec2(18.0, 0.0), Vec2::splat(17.0)), s, text);
            ui.painter().text(r.left_center() + vec2(40.0, 0.0), Align2::LEFT_CENTER, t, FontId::proportional(14.0), text);
            a.widget_info(|| WidgetInfo::labeled(Role::Button, an, t));
            let k = an && a.clicked();
            if !an { a.on_hover_text(warum); }
            k
        };
        ui.spacing_mut().item_spacing.y = 1.0;
        let rot_ = Some(SCHLECHT);
        match (&b.art, p) {
            (Art::Programm(_), Some(p)) if !ich => if zeile(ui, true, Sym::Muell, "Deinstallieren …", rot_, "") { t = Tat::Weg(p.clone()); },
            (Art::App(n), _) => if zeile(ui, true, Sym::Muell, "Windows-App entfernen …", rot_, "") { t = Tat::AppWeg(n.clone()); },
            _ => { zeile(ui, false, Sym::Muell, "Deinstallieren", None, match b.art { Art::Windows => "Gehört zu Windows", Art::Tragbar => "Dieses Programm ist nicht installiert, es läuft direkt aus seinem Ordner", _ => "Rigly kann es keinem Programm sicher zuordnen" }); }
        }
        if zeile(ui, !win && !laufen.is_empty(), Sym::Kreuz, if self.sicher { "Wirklich? Ungespeichertes geht verloren" } else { "Beenden" }, self.sicher.then_some(SCHLECHT), if win { "Gehört zu Windows" } else { "Läuft gerade nicht" }) { if self.sicher { t = Tat::Beenden(b.exe.clone()); } else { self.sicher = true; } }
        if zeile(ui, au.is_some() && !win, Sym::Start, "Nicht mehr mit Windows starten", None, "Startet nicht mit Windows") { t = Tat::Autostart(au.unwrap().clone()); }
        if zeile(ui, b.exe.is_file(), Sym::Ordner, "Ordner öffnen", None, "Der Ordner ist nicht bekannt") { zeigen(&b.exe); }
        if zeile(ui, true, Sym::Info, if self.infos { "Infos ausblenden" } else { "Infos anzeigen" }, None, "") { self.infos = !self.infos; ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(vec2(350.0, if self.infos { 500.0 } else { 372.0 }))); }
        if self.infos {
            ui.add_space(4.0);
            let kurz = |ui: &mut Ui, n: &str, w: String| if !w.is_empty() { ui.horizontal(|ui| { let c = schwach(ui); ui.allocate_ui_with_layout(vec2(84.0, 18.0), Layout::left_to_right(Align::Center), |ui| { ui.set_min_width(84.0); ui.label(RichText::new(n).color(c).size(12.5)); }); ui.add(Label::new(RichText::new(&w).size(12.5)).truncate()).on_hover_text(&w); }); };
            kurz(ui, "Hersteller", p.map(|p| p.firma.clone()).unwrap_or_default());
            kurz(ui, "Version", p.map(|p| p.version.clone()).unwrap_or_default());
            kurz(ui, "Größe", if gross > 0 { gr(gross) } else { String::new() });
            kurz(ui, "Speicher", if ram > 0 { gib(ram) } else { String::new() });
            kurz(ui, "Strom", if strom > 0.05 { format!("etwa {} W", zahl(strom as f64, 1)) } else { String::new() });
            kurz(ui, "Datei", b.exe.display().to_string());
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if haupt(ui, "Weiter jagen").clicked() { self.fest = None; self.war_klein = false; self.rahmen.zeigen(None); ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(LEISTE)); ui.ctx().send_viewport_cmd(ViewportCommand::OuterPosition(pos2(24.0, 24.0))); }
            if ui.button("Schließen").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) { t = Tat::Ende; }
        });
        t
    }
}
fn enthaelt(befehl: &str, exe: &Path) -> bool { norm(exe).is_some_and(|e| ausschreiben(befehl).to_lowercase().contains(&e)) }
pub fn name(b: &Beute, prg: &[Prg], apps: &[Apx]) -> String {
    match &b.art {
        Art::Programm(s) => prg.iter().find(|p| &p.schluessel == s).map(|p| p.name.clone()),
        Art::App(n) => apps.iter().find(|a| &a.name == n).map(app_name),
        _ => None,
    }.unwrap_or_else(|| if b.titel.is_empty() { b.exe.file_stem().unwrap_or_default().to_string_lossy().to_string() } else { b.titel.clone() })
}
pub fn art_text(a: &Art) -> &'static str {
    match a { Art::Programm(_) => "Installiertes Programm", Art::App(_) => "Windows-App", Art::Windows => "Gehört zu Windows", Art::Tragbar => "Tragbares Programm, nicht installiert", Art::Unklar => "Nicht sicher zuzuordnen" }
}

#[cfg(test)]
pub fn echt() -> Vec<(&'static str, Erg<String>)> {
    // Fenster eines Windows-Programms öffnen, Mitte anpeilen und schauen, was gefunden wird
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
    let r = (|| -> Erg<String> {
        let mut k = std::process::Command::new(sys32("charmap.exe")).spawn().map_err(txt)?;
        let mut h = HWND::default();
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            unsafe extern "system" fn ruf(h: HWND, l: LPARAM) -> BOOL { let x = unsafe { &mut *(l.0 as *mut (u32, HWND)) }; if pid_von(h) == x.0 && unsafe { IsWindowVisible(h) }.as_bool() { x.1 = h; return false.into(); } true.into() }
            let mut x = (k.id(), HWND::default());
            unsafe { let _ = EnumWindows(Some(ruf), LPARAM(&mut x as *mut _ as isize)); }
            if !x.1.is_invalid() { h = x.1; break; }
        }
        if h.is_invalid() { let _ = k.kill(); return Err("Fenster nicht gefunden".into()); }
        unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 100, 100, 0, 0, SWP_NOSIZE); }
        std::thread::sleep(std::time::Duration::from_millis(500));
        let r = rahmen_von(h);
        let p = POINT { x: (r.0 + r.2) / 2, y: r.1 + 12 };
        let mut ra = Rahmen::default();
        ra.zeigen(Some(r));
        let b = unter(p, &liste(), &[]);
        let _ = k.kill();
        let b = b.ok_or("nichts gefunden")?;
        if b.art != Art::Windows || !b.exe.ends_with("charmap.exe") { return Err(format!("{b:?}")); }
        Ok(format!("{b:?}, Rahmenfenster {}", ra.f.len()))
    })();
    // Zuordnung der echten Programmliste: jede EXE aus einem Symbol muss zu ihrem eigenen Programm führen oder ungeklärt bleiben
    let l = liste();
    let (mut gut, mut offen, mut falsch) = (0, 0, vec![]);
    for p in &l {
        let e = PathBuf::from(crate::icons::trennen(&p.icon).0);
        if !e.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) || e.starts_with(windir()) { continue; }
        match zuordnen(&e, &l, &[]) { Art::Programm(s) if s == p.schluessel => gut += 1, Art::Programm(s) => falsch.push((p.name.clone(), s)), _ => offen += 1 }
    }
    vec![("Jagd: Fenster", r), ("Jagd: Zuordnung", if falsch.is_empty() { Ok(format!("{gut} richtig, {offen} offen")) } else { Err(format!("{falsch:?}")) })]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eindeutig_oder_gar_nicht() {
        let p = |n: &str, o: &str| Prg { name: n.into(), schluessel: n.into(), ort: o.into(), ..Default::default() };
        let l = [p("Foo", r"C:\Program Files\Foo"), p("Foo Zusatz", r"C:\Program Files\Foo\Zusatz"), p("A", r"D:\Teil"), p("B", r"D:\Teil"), p("Kaputt", r"C:\"), p("Kaputt2", r"C:\Program Files")];
        let z = |e: &str| zuordnen(Path::new(e), &l, &[]);
        assert_eq!(z(r"C:\Program Files\Foo\foo.exe"), Art::Programm("Foo".into()));
        assert_eq!(z(r"C:\Program Files\Foo\Zusatz\x\y.exe"), Art::Programm("Foo Zusatz".into()));
        assert_eq!(z(r"D:\Teil\x.exe"), Art::Unklar);
        assert_eq!(z(r"C:\Program Files\Anderes\x.exe"), Art::Tragbar);
        assert_eq!(z(r"C:\Program Files\Foobar\x.exe"), Art::Tragbar);
        assert_eq!(z(r"C:\windows\explorer.exe"), Art::Windows);
        let a = [Apx { name: "Spotify.Spotify".into(), voll: "Spotify.Spotify_1.2_x64__abc".into(), ..Default::default() }];
        assert_eq!(zuordnen(Path::new(r"C:\Program Files\WindowsApps\Spotify.Spotify_1.3_x64__abc\Spotify.exe"), &[], &a), Art::App("Spotify.Spotify".into()));
        assert_eq!(zuordnen(Path::new(r"C:\Program Files\WindowsApps\Microsoft.WindowsStore_1\x.exe"), &[], &a), Art::Windows);
    }
}
