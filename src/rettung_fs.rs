//! Datenrettung, Teil 1: liest Dateisysteme (NTFS, FAT, exFAT) und Dateiköpfe direkt vom Laufwerk oder aus einem Abbild.
//! Alles hier liest nur. Jede Zahl vom Laufwerk kann Unsinn sein und wird deshalb vor dem Benutzen geprüft.
use std::collections::{HashMap, HashSet};

/// Woraus gelesen wird. Unlesbare Stellen werden zu Nullen, dann ist die Antwort false.
pub trait Quelle: Sync {
    fn groesse(&self) -> u64;
    fn lies(&self, ab: u64, b: &mut [u8]) -> bool;
}
/// Meldet den Stand und fragt, ob abgebrochen werden soll
pub trait Melder {
    fn ab(&self) -> bool;
    fn stand(&self, text: &str, anteil: f32);
}
#[derive(Clone, Debug, PartialEq)]
pub enum Inhalt {
    /// Stellen auf dem Laufwerk: (Anfang, Länge); Anfang u64::MAX = Lücke aus Nullen
    Stuecke(Vec<(u64, u64)>),
    Drin(Vec<u8>),
}
#[derive(Clone, Debug)]
pub struct Fund {
    pub pfad: String,
    pub groesse: u64,
    pub geloescht: bool,
    /// Die Stellen gehören inzwischen einer anderen Datei, oder der Zusammenhang ist nur vermutet
    pub fraglich: bool,
    pub inhalt: Inhalt,
    /// Sekunden seit 1970
    pub zeit: Option<u64>,
}
pub const LUECKE: u64 = u64::MAX;
const MAX_DATEIEN: usize = 3_000_000;

fn u16_(b: &[u8], o: usize) -> u64 { b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as u64).unwrap_or(0) }
fn u32_(b: &[u8], o: usize) -> u64 { b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as u64).unwrap_or(0) }
fn u64_(b: &[u8], o: usize) -> u64 { b.get(o..o + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap())).unwrap_or(0) }
fn be32(b: &[u8], o: usize) -> u64 { b.get(o..o + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap()) as u64).unwrap_or(0) }
fn utf16(b: &[u8]) -> String { String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) }
fn lesen(q: &dyn Quelle, ab: u64, n: usize) -> Vec<u8> { let mut b = vec![0u8; n]; if ab.saturating_add(n as u64) <= q.groesse() { q.lies(ab, &mut b); } b }

// ------------------------------------------------------------------ Wo liegen Dateisysteme?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art { Ntfs, Fat, Exfat, Bitlocker }
/// Erkennt den ersten Sektor eines Dateisystems
pub fn erkennen(b: &[u8]) -> Option<Art> {
    if b.len() < 512 { return None; }
    if &b[3..11] == b"-FVE-FS-" { return Some(Art::Bitlocker); }
    if b[510] != 0x55 || b[511] != 0xAA { return None; }
    let sektor_ok = matches!(u16_(b, 11), 512 | 1024 | 2048 | 4096);
    if &b[3..11] == b"NTFS    " { return sektor_ok.then_some(Art::Ntfs); }
    if &b[3..11] == b"EXFAT   " { return Some(Art::Exfat); }
    let cl = b[13];
    (sektor_ok && cl.is_power_of_two() && (1..=2).contains(&b[16]) && u16_(b, 14) > 0 && b[21] >= 0xF0 && (&b[82..87] == b"FAT32" || &b[54..57] == b"FAT")).then_some(Art::Fat)
}
/// Partitionen aus MBR oder GPT, dazu übliche Anfänge, falls die Tabelle fehlt
pub fn finden(q: &dyn Quelle) -> Vec<(u64, Art)> {
    let mut kand: Vec<u64> = vec![0];
    for s in [512u64, 4096] {
        let b = lesen(q, 0, 512);
        if b[510] == 0x55 && b[511] == 0xAA { for i in 0..4 { let p = &b[446 + i * 16..462 + i * 16]; if p[4] != 0 && p[4] != 0xEE { let a = u32_(p, 8) * s; kand.push(a); if matches!(p[4], 5 | 15) { erweitert(q, a, s, &mut kand); } } } }
        let g = lesen(q, s, 512);
        if &g[..8] == b"EFI PART" {
            let (ab, n, gr) = (u64_(&g, 72), u32_(&g, 80).min(256), u32_(&g, 84));
            if (128..=1024).contains(&gr) { let t = lesen(q, ab.saturating_mul(s), (n * gr) as usize); for e in t.chunks_exact(gr as usize) { if e[..16].iter().any(|x| *x != 0) { kand.push(u64_(e, 32).saturating_mul(s)); } } }
        }
    }
    kand.extend([63 * 512, 1 << 20]);
    let mut v: Vec<(u64, Art)> = vec![];
    let mut da = HashSet::new();
    for k in kand { if da.insert(k) { if let Some(a) = erkennen(&lesen(q, k, 512)) { v.push((k, a)); } } }
    if v.is_empty() {
        // Tabelle weg: in den ersten 4 GB nach ausgerichteten Anfängen suchen
        for i in 0..4096u64 { let o = i << 20; if o >= q.groesse() { break; } if let Some(a) = erkennen(&lesen(q, o, 512)) { v.push((o, a)); break; } }
    }
    v
}
fn erweitert(q: &dyn Quelle, basis: u64, s: u64, kand: &mut Vec<u64>) {
    let mut a = basis;
    for _ in 0..32 { let b = lesen(q, a, 512); if b[510] != 0x55 || b[511] != 0xAA { return; } if b[450] != 0 { kand.push(a + u32_(&b, 454) * s); } if b[466] == 0 { return; } a = basis + u32_(&b, 470) * s; }
}

// ------------------------------------------------------------------ NTFS
struct Ntfs<'a> { q: &'a dyn Quelle, ab: u64, cl: u64, satz: usize, cluster: u64 }
/// Die letzten zwei Byte jedes Sektors stehen gesondert am Anfang des Satzes
fn richten(b: &mut [u8]) -> bool {
    if &b[..4] != b"FILE" { return false; }
    let (o, n) = (u16_(b, 4) as usize, u16_(b, 6) as usize);
    if n < 2 || o + n * 2 > b.len() || (n - 1) * 512 > b.len() { return false; }
    let marke = [b[o], b[o + 1]];
    for i in 1..n { let e = i * 512 - 2; if b[e..e + 2] != marke { return false; } let w = [b[o + i * 2], b[o + i * 2 + 1]]; b[e..e + 2].copy_from_slice(&w); }
    true
}
/// Zuordnung virtuelle → echte Cluster: (Anzahl, Cluster oder None für Lücke)
fn laeufe(b: &[u8]) -> Option<Vec<(u64, Option<u64>)>> {
    let (mut v, mut i, mut lcn) = (vec![], 0, 0i64);
    while i < b.len() && b[i] != 0 {
        let (n, o) = ((b[i] & 15) as usize, (b[i] >> 4) as usize);
        if n == 0 || n > 8 || o > 8 || i + 1 + n + o > b.len() { return None; }
        let mut l = 0u64;
        for k in (0..n).rev() { l = l << 8 | b[i + 1 + k] as u64; }
        if o == 0 { v.push((l, None)); } else {
            let mut d = if b[i + n + o] & 0x80 != 0 { -1i64 } else { 0 };
            for k in (0..o).rev() { d = d << 8 | b[i + 1 + n + k] as i64; }
            lcn = lcn.checked_add(d)?;
            if lcn < 0 { return None; }
            v.push((l, Some(lcn as u64)));
        }
        i += 1 + n + o;
    }
    Some(v)
}
#[derive(Default)]
struct Satz { name: String, rang: u8, eltern: u64, eltern_folge: u16, folge: u16, ordner: bool, benutzt: bool, zeit: Option<u64>, groesse: u64, drin: Option<Vec<u8>>, teile: Vec<(u64, Vec<(u64, Option<u64>)>)>, geht_nicht: bool, daten: bool }
fn zeit_ntfs(x: u64) -> Option<u64> { (x / 10_000_000).checked_sub(11_644_473_600).filter(|t| *t < 4_500_000_000) }
impl Ntfs<'_> {
    fn stuecke(&self, l: &[(u64, Option<u64>)], groesse: u64) -> Option<Vec<(u64, u64)>> {
        let (mut v, mut rest): (Vec<(u64, u64)>, u64) = (vec![], groesse);
        for (n, c) in l {
            if rest == 0 { break; }
            let b = n.checked_mul(self.cl)?.min(rest);
            match c { Some(c) => { if c.checked_add(*n)? > self.cluster + 1 { return None; } let o = self.ab + c * self.cl; match v.last_mut() { Some(x) if x.0 != LUECKE && x.0 + x.1 == o => x.1 += b, _ => v.push((o, b)) } } None => v.push((LUECKE, b)) }
            rest -= b;
        }
        (rest == 0).then_some(v)
    }
    fn attribute(&self, b: &[u8], s: &mut Satz) {
        let mut o = u16_(b, 20) as usize;
        for _ in 0..200 {
            let (art, l) = (u32_(b, o), u32_(b, o + 4) as usize);
            if art == 0xFFFF_FFFF || l < 24 || o + l > b.len() { return; }
            let a = &b[o..o + l];
            o += l;
            let (fern, namlen, flags) = (a[8] != 0, a[9], u16_(a, 12));
            if !fern {
                let (n, p) = (u32_(a, 16) as usize, u16_(a, 20) as usize);
                let Some(d) = a.get(p..p.saturating_add(n)) else { continue };
                match art {
                    0x10 if n >= 16 => s.zeit = zeit_ntfs(u64_(d, 8)),
                    0x30 if n >= 66 => {
                        let k = d[64] as usize * 2;
                        // lieber den langen Namen als den kurzen aus DOS-Zeiten
                        let rang = match d[65] { 2 => 1, 0 => 2, _ => 3 };
                        if 66 + k <= d.len() && rang > s.rang { s.rang = rang; s.name = utf16(&d[66..66 + k]); s.eltern = u64_(d, 0) & 0xFFFF_FFFF_FFFF; s.eltern_folge = u16_(d, 6) as u16; }
                    }
                    0x80 if namlen == 0 => { s.daten = true; s.groesse = n as u64; s.drin = Some(d.to_vec()); }
                    _ => {}
                }
            } else if art == 0x80 && namlen == 0 && a.len() >= 64 {
                s.daten = true;
                if flags & 0x4001 != 0 { s.geht_nicht = true; }
                let vcn = u64_(a, 16);
                if vcn == 0 { s.groesse = u64_(a, 48); }
                match a.get(u16_(a, 32) as usize..).and_then(laeufe) { Some(l) => s.teile.push((vcn, l)), None => s.geht_nicht = true }
            }
        }
    }
    /// Cluster-Karte: welche Cluster sind gerade vergeben?
    fn belegt(&self, mft: &[(u64, u64)]) -> Vec<u8> {
        let mut b = vec![0u8; self.satz];
        if !aus_stuecken(self.q, mft, 6 * self.satz as u64, &mut b) || !richten(&mut b) { return vec![]; }
        let mut s = Satz::default();
        self.attribute(&b, &mut s);
        let l: Vec<_> = s.teile.into_iter().flat_map(|t| t.1).collect();
        if s.groesse == 0 || s.groesse > 1 << 30 || s.groesse > self.cluster / 8 + 4096 { return vec![]; }
        let Some(st) = self.stuecke(&l, s.groesse) else { return vec![] };
        let mut k = vec![0u8; s.groesse as usize];
        if aus_stuecken(self.q, &st, 0, &mut k) { k } else { vec![] }
    }
}
/// Liest ab einer Stelle der (gestückelten) Datei
pub fn aus_stuecken(q: &dyn Quelle, st: &[(u64, u64)], mut ab: u64, b: &mut [u8]) -> bool {
    let (mut fertig, mut gut) = (0usize, true);
    for (o, l) in st {
        if fertig == b.len() { break; }
        if ab >= *l { ab -= l; continue; }
        let n = ((l - ab) as usize).min(b.len() - fertig);
        let z = &mut b[fertig..fertig + n];
        if *o == LUECKE { z.fill(0); } else if o + ab + n as u64 > q.groesse() { z.fill(0); gut = false; } else { gut &= q.lies(o + ab, z); }
        fertig += n;
        ab = 0;
    }
    gut && fertig == b.len()
}
pub fn ntfs(q: &dyn Quelle, ab: u64, m: &dyn Melder) -> Result<Vec<Fund>, String> {
    let b = lesen(q, ab, 512);
    if erkennen(&b) != Some(Art::Ntfs) { return Err("Kein NTFS-Dateisystem an dieser Stelle.".into()); }
    let s = u16_(&b, 11);
    let cl = s * if b[13] <= 128 { b[13] as u64 } else { 1u64 << (256 - b[13] as u32).min(24) };
    let sektoren = u64_(&b, 40);
    let r = b[64] as i8;
    let satz = if r > 0 { r as u64 * cl } else { 1u64 << (-(r as i32)).clamp(0, 20) };
    if cl == 0 || cl > 1 << 21 || !(512..=65536).contains(&satz) || sektoren == 0 { return Err("Der Kopf des Dateisystems ist beschädigt.".into()); }
    let n = Ntfs { q, ab, cl, satz: satz as usize, cluster: sektoren * s / cl };
    // Satz 0 beschreibt die Liste aller Dateien selbst; eine Kopie davon liegt in der Mitte oder am Anfang
    let mut mft = None;
    for lcn in [u64_(&b, 48), u64_(&b, 56)] {
        let Some(o) = lcn.checked_mul(cl).and_then(|x| x.checked_add(ab)) else { continue };
        let mut x = lesen(q, o, satz as usize);
        if !richten(&mut x) { continue; }
        let mut s = Satz::default();
        n.attribute(&x, &mut s);
        let l: Vec<_> = s.teile.iter().flat_map(|t| t.1.clone()).collect();
        let g = s.groesse.min(l.iter().map(|x| x.0).sum::<u64>().saturating_mul(cl));
        if let Some(st) = n.stuecke(&l, g) { if g >= satz { mft = Some((st, g)); break; } }
    }
    let (mft, g) = mft.ok_or("Die Dateiliste (MFT) ist nicht lesbar.")?;
    let zahl = (g / satz).min(MAX_DATEIEN as u64 * 4);
    let frei = n.belegt(&mft);
    let mut alle: HashMap<u64, Satz> = HashMap::new();
    let mut weitere: HashMap<u64, Vec<Satz>> = HashMap::new();
    let pro = (1 << 20) / satz as usize;
    let mut puf = vec![0u8; pro * satz as usize];
    let mut i = 0u64;
    while i < zahl {
        if m.ab() { return Err("Abgebrochen.".into()); }
        m.stand(&format!("NTFS: {i} von {zahl} Einträgen"), i as f32 / zahl as f32);
        let k = ((zahl - i) as usize).min(pro);
        aus_stuecken(q, &mft, i * satz, &mut puf[..k * satz as usize]);
        for (j, x) in puf[..k * satz as usize].chunks_exact_mut(satz as usize).enumerate() {
            if !richten(x) { continue; }
            let f = u16_(x, 22);
            let mut s = Satz { folge: u16_(x, 16) as u16, benutzt: f & 1 != 0, ordner: f & 2 != 0, ..Default::default() };
            n.attribute(x, &mut s);
            let basis = u64_(x, 32) & 0xFFFF_FFFF_FFFF;
            if basis != 0 { weitere.entry(basis).or_default().push(s); } else if !s.name.is_empty() && alle.len() < MAX_DATEIEN { alle.insert(i + j as u64, s); }
        }
        i += k as u64;
    }
    for (b, v) in weitere { if let Some(s) = alle.get_mut(&b) { for w in v { if w.daten { s.daten = true; s.geht_nicht |= w.geht_nicht; if w.teile.iter().any(|t| t.0 == 0) { s.groesse = w.groesse; } s.teile.extend(w.teile); } } } }
    let pfad = |nr: u64| -> String {
        let (mut t, mut k) = (vec![alle[&nr].name.clone()], nr);
        for _ in 0..64 {
            let s = &alle[&k];
            if s.eltern == 5 { t.reverse(); return t.join("\\"); }
            match alle.get(&s.eltern) { Some(e) if e.ordner && (e.folge == s.eltern_folge || !e.benutzt && e.folge == s.eltern_folge.wrapping_add(1)) && s.eltern != k => { t.push(e.name.clone()); k = s.eltern; } _ => break }
        }
        t.push("Ohne Ordner".into());
        t.reverse();
        t.join("\\")
    };
    let mut aus = vec![];
    for (nr, s) in &alle {
        if s.ordner || !s.daten || *nr < 24 || s.geht_nicht || s.groesse == 0 { continue; }
        let inhalt = match &s.drin {
            Some(d) if s.teile.is_empty() => Inhalt::Drin(d.clone()),
            _ => {
                let mut t: Vec<_> = s.teile.iter().collect();
                t.sort_by_key(|x| x.0);
                let mut soll = 0;
                if t.iter().any(|x| { let passt = x.0 == soll; soll = x.0 + x.1.iter().map(|y| y.0).sum::<u64>(); !passt }) { continue; }
                let l: Vec<_> = t.iter().flat_map(|x| x.1.clone()).collect();
                let Some(st) = n.stuecke(&l, s.groesse) else { continue };
                Inhalt::Stuecke(st)
            }
        };
        // Bei gelöschten Dateien: gehört der Platz schon jemand anderem?
        let fraglich = !s.benutzt && matches!(&inhalt, Inhalt::Stuecke(v) if v.iter().filter(|x| x.0 != LUECKE).any(|x| { let (a, e) = ((x.0 - ab) / cl, (x.0 - ab + x.1).div_ceil(cl)); (a..e).step_by(((e - a) / 64).max(1) as usize).any(|c| frei.get(c as usize / 8).is_some_and(|y| y >> (c % 8) & 1 == 1)) }));
        aus.push(Fund { pfad: pfad(*nr), groesse: s.groesse, geloescht: !s.benutzt, fraglich, inhalt, zeit: s.zeit });
    }
    Ok(aus)
}

// ------------------------------------------------------------------ FAT16, FAT32 und exFAT
struct Fat<'a> { q: &'a dyn Quelle, cl: u64, daten: u64, zahl: u64, tab: Vec<u8>, bit: u8 }
impl Fat<'_> {
    fn ort(&self, c: u64) -> Option<u64> { (c >= 2 && c < self.zahl + 2).then(|| self.daten + (c - 2) * self.cl) }
    fn naechster(&self, c: u64) -> Option<u64> { match self.bit { 16 => { let x = u16_(&self.tab, c as usize * 2); (x >= 2 && x < 0xFFF0).then_some(x) } b => { let x = u32_(&self.tab, c as usize * 4) & if b == 28 { 0x0FFF_FFFF } else { 0xFFFF_FFFF }; (x >= 2 && x < self.zahl + 2).then_some(x) } } }
    fn vergeben(&self, c: u64) -> bool { if self.bit == 16 { u16_(&self.tab, c as usize * 2) != 0 } else { u32_(&self.tab, c as usize * 4) & 0x0FFF_FFFF != 0 } }
    /// Alle Cluster einer Datei. am_stueck: ohne Tabelle, einfach hintereinander
    fn kette(&self, c: u64, groesse: u64, am_stueck: bool) -> Option<Vec<(u64, u64)>> {
        let (mut v, mut rest, mut c, mut n): (Vec<(u64, u64)>, u64, u64, u64) = (vec![], groesse, c, 0);
        if am_stueck { let a = self.ort(c)?; return (a + groesse <= self.daten + self.zahl * self.cl).then(|| vec![(a, groesse)]); }
        while rest > 0 {
            let o = self.ort(c)?;
            let b = rest.min(self.cl);
            match v.last_mut() { Some(x) if x.0 + x.1 == o => x.1 += b, _ => v.push((o, b)) }
            rest -= b;
            n += 1;
            if rest > 0 { if n > self.zahl { return None; } c = self.naechster(c)?; }
        }
        Some(v)
    }
    /// Inhalt eines Ordners; höchstens 64 MB
    fn ordner(&self, c: u64, groesse: Option<u64>, am_stueck: bool) -> Vec<u8> {
        let mut b = vec![];
        let (mut c, mut da) = (c, HashSet::new());
        while let Some(o) = self.ort(c) {
            if !da.insert(c) || b.len() > 64 << 20 { break; }
            b.extend(lesen(self.q, o, self.cl as usize));
            if groesse.is_some_and(|g| b.len() as u64 >= g) { break; }
            c = if am_stueck { c + 1 } else { match self.naechster(c) { Some(x) => x, None => break } };
        }
        b
    }
}
fn zeit_dos(d: u64, t: u64) -> Option<u64> {
    let (j, m, tag) = (1980 + (d >> 9) as i64, (d >> 5 & 15) as i64, (d & 31) as i64);
    if !(1..=12).contains(&m) || !(1..=31).contains(&tag) { return None; }
    // Tage seit 1970 (Kalenderformel mit März als erstem Monat)
    let (y, mm) = if m <= 2 { (j - 1, m + 9) } else { (j, m - 3) };
    let tage = 365 * y + y / 4 - y / 100 + y / 400 + (mm * 306 + 5) / 10 + tag - 1 - 719_468;
    Some(tage as u64 * 86400 + (t >> 11) * 3600 + (t >> 5 & 63) * 60 + (t & 31) * 2)
}
pub fn fat(q: &dyn Quelle, ab: u64, m: &dyn Melder) -> Result<Vec<Fund>, String> {
    let b = lesen(q, ab, 512);
    if erkennen(&b) != Some(Art::Fat) { return Err("Kein FAT-Dateisystem an dieser Stelle.".into()); }
    let s = u16_(&b, 11);
    let (cl, res, nf, wurzel) = (b[13] as u64 * s, u16_(&b, 14), b[16] as u64, u16_(&b, 17));
    let fz = if u16_(&b, 22) != 0 { u16_(&b, 22) } else { u32_(&b, 36) };
    let ges = if u16_(&b, 19) != 0 { u16_(&b, 19) } else { u32_(&b, 32) };
    let wurzel_ab = ab + (res + nf * fz) * s;
    let daten = wurzel_ab + (wurzel * 32).div_ceil(s) * s;
    let zahl = (ab + ges * s).saturating_sub(daten) / cl;
    if fz == 0 || fz * s > 1 << 31 || zahl == 0 { return Err("Der Kopf des Dateisystems ist beschädigt.".into()); }
    let alt = &b[82..87] != b"FAT32";
    if alt && zahl < 4085 { return Err("FAT12 wird nicht gelesen.".into()); }
    let mut f = Fat { q, cl, daten, zahl, tab: vec![], bit: if alt { 16 } else { 28 } };
    f.tab = lesen(q, ab + res * s, (fz * s) as usize);
    // erste Tabelle kaputt? Dann die Kopie nehmen
    if nf == 2 && f.tab.iter().take(4096).all(|x| *x == 0) { f.tab = lesen(q, ab + (res + fz) * s, (fz * s) as usize); }
    let start = if alt { lesen(q, wurzel_ab, (wurzel * 32) as usize) } else { f.ordner(u32_(&b, 44), None, false) };
    let mut aus = vec![];
    let mut offen = vec![(start, String::new(), false)];
    let mut da = HashSet::new();
    while let Some((o, pfad, tot)) = offen.pop() {
        if m.ab() { return Err("Abgebrochen.".into()); }
        m.stand(&format!("FAT: {} Dateien", aus.len()), 0.5);
        if aus.len() > MAX_DATEIEN { break; }
        let mut lang: Vec<(u8, Vec<u8>)> = vec![];
        for e in o.chunks_exact(32) {
            if e[0] == 0 { break; }
            if e[11] == 0x0F { let mut t = e[1..11].to_vec(); t.extend(&e[14..26]); t.extend(&e[28..32]); if e[0] & 0x40 != 0 && e[0] != 0xE5 { lang.clear(); } lang.push((e[0], t)); if lang.len() > 20 { lang.clear(); } continue; }
            let weg = e[0] == 0xE5;
            let l = std::mem::take(&mut lang);
            if e[11] & 8 != 0 { continue; }
            // Die Teile des langen Namens stehen rückwärts davor
            let mut n: String = utf16(&l.iter().rev().flat_map(|x| x.1.clone()).collect::<Vec<_>>()).split('\0').next().unwrap_or("").trim_end_matches('\u{ffff}').to_string();
            if n.is_empty() {
                let t = |x: &[u8]| x.iter().map(|c| if c.is_ascii_graphic() || *c == b' ' { *c as char } else { '_' }).collect::<String>().trim_end().to_string();
                let mut k = e[..8].to_vec();
                if weg { k[0] = b'_'; }
                n = t(&k);
                let mut x = t(&e[8..11]);
                // Kurze Namen merken sich nur, ob alles klein geschrieben war
                if e[12] & 8 != 0 { n = n.to_lowercase(); }
                if e[12] & 16 != 0 { x = x.to_lowercase(); }
                if !x.is_empty() { n = format!("{n}.{x}"); }
            }
            if n == "." || n == ".." || n.is_empty() { continue; }
            let (c, g) = (if alt { 0 } else { u16_(e, 20) << 16 } | u16_(e, 26), u32_(e, 28));
            let p = if pfad.is_empty() { n } else { format!("{pfad}\\{n}") };
            let tot = tot || weg;
            if e[11] & 16 != 0 {
                if f.ort(c).is_some() && da.insert(c) {
                    let x = if tot { let x = lesen(q, f.ort(c).unwrap(), cl as usize); if x[0] != b'.' { continue; } x } else { f.ordner(c, None, false) };
                    offen.push((x, p, tot));
                }
            } else if g > 0 {
                let Some(st) = f.kette(c, g, tot) else { continue };
                let fraglich = tot && (0..g.div_ceil(cl)).step_by((g / cl / 64).max(1) as usize).any(|i| f.vergeben(c + i));
                aus.push(Fund { pfad: p, groesse: g, geloescht: tot, fraglich, inhalt: Inhalt::Stuecke(st), zeit: zeit_dos(u16_(e, 24), u16_(e, 22)) });
            }
        }
    }
    Ok(aus)
}
pub fn exfat(q: &dyn Quelle, ab: u64, m: &dyn Melder) -> Result<Vec<Fund>, String> {
    let b = lesen(q, ab, 512);
    if erkennen(&b) != Some(Art::Exfat) { return Err("Kein exFAT-Dateisystem an dieser Stelle.".into()); }
    if !(9..=12).contains(&b[108]) || b[109] > 25 - b[108] { return Err("Der Kopf des Dateisystems ist beschädigt.".into()); }
    let s = 1u64 << b[108];
    let (cl, zahl, fl) = (s << b[109], u32_(&b, 92), u32_(&b, 84) * s);
    if zahl == 0 || fl == 0 || fl > 1 << 31 { return Err("Der Kopf des Dateisystems ist beschädigt.".into()); }
    let f = Fat { q, cl, daten: ab + u32_(&b, 88) * s, zahl, tab: lesen(q, ab + u32_(&b, 80) * s, fl as usize), bit: 32 };
    let mut karte = vec![];
    let mut aus = vec![];
    let mut da = HashSet::new();
    let mut offen = vec![(f.ordner(u32_(&b, 96), None, false), String::new(), false)];
    while let Some((o, pfad, tot)) = offen.pop() {
        if m.ab() { return Err("Abgebrochen.".into()); }
        m.stand(&format!("exFAT: {} Dateien", aus.len()), 0.5);
        if aus.len() > MAX_DATEIEN { break; }
        let e: Vec<&[u8]> = o.chunks_exact(32).collect();
        let mut i = 0;
        while i < e.len() {
            let x = e[i];
            i += 1;
            if x[0] == 0 { break; }
            if x[0] == 0x81 && karte.is_empty() { if let Some(st) = f.kette(u32_(x, 20), u64_(x, 24).min(1 << 29), false) { karte = vec![0u8; st.iter().map(|s| s.1).sum::<u64>() as usize]; aus_stuecken(q, &st, 0, &mut karte); } continue; }
            if x[0] & 0x7F != 5 { continue; }
            let weg = x[0] & 0x80 == 0;
            let n = x[1] as usize;
            if !(2..=18).contains(&n) || i + n > e.len() { continue; }
            let st = e[i];
            if st[0] & 0x7F != 0x40 { continue; }
            let roh: Vec<u8> = e[i + 1..i + n].iter().filter(|y| y[0] & 0x7F == 0x41).flat_map(|y| y[2..32].to_vec()).collect();
            let name = utf16(&roh[..roh.len().min(st[3] as usize * 2)]);
            i += n;
            if name.is_empty() { continue; }
            let (c, g, am) = (u32_(st, 20), u64_(st, 24), st[1] & 2 != 0);
            let p = if pfad.is_empty() { name } else { format!("{pfad}\\{name}") };
            let tot = tot || weg;
            if u16_(x, 4) & 16 != 0 { if f.ort(c).is_some() && da.insert(c) { offen.push((f.ordner(c, Some(g), am || tot), p, tot)); } }
            else if g > 0 {
                let Some(k) = f.kette(c, g, am || tot) else { continue };
                let fraglich = tot && !karte.is_empty() && (0..g.div_ceil(cl)).step_by((g / cl / 64).max(1) as usize).any(|j| { let y = (c - 2 + j) as usize; karte.get(y / 8).is_some_and(|z| z >> (y % 8) & 1 == 1) });
                let t = u32_(x, 12);
                aus.push(Fund { pfad: p, groesse: g, geloescht: tot, fraglich, inhalt: Inhalt::Stuecke(k), zeit: zeit_dos(t >> 16, t & 0xFFFF) });
            }
        }
    }
    Ok(aus)
}

// ------------------------------------------------------------------ Suche nach Dateiköpfen, wenn das Dateisystem weg ist
/// Endung und Länge einer Datei, die an dieser Stelle beginnt
pub fn kopf(q: &dyn Quelle, o: u64, b: &[u8]) -> Option<(&'static str, u64)> {
    if b.len() < 64 { return None; }
    let bis = q.groesse() - o;
    let (e, l) = match b {
        [0xFF, 0xD8, 0xFF, 0xC0..=0xFE, ..] => ("jpg", jpeg(q, o)?),
        [0x89, b'P', b'N', b'G', 13, 10, 26, 10, ..] => ("png", png(q, o)?),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => ("gif", gif(q, o)?),
        [b'%', b'P', b'D', b'F', b'-', ..] => ("pdf", pdf(q, o)?),
        [b'P', b'K', 3, 4, ..] => zip(q, o, b)?,
        [b'R', b'I', b'F', b'F', ..] => (match &b[8..12] { b"WAVE" => "wav", b"AVI " => "avi", b"WEBP" => "webp", _ => return None }, u32_(b, 4) + 8),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => tiff(q, o)?,
        [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, ..] => ("7z", 32u64.checked_add(u64_(b, 12))?.checked_add(u64_(b, 20))?),
        [b'S', b'Q', b'L', b'i', b't', b'e', b' ', b'f', ..] => ("sqlite", { let s = (b[16] as u64) << 8 | b[17] as u64; (if s == 1 { 65536 } else { s }) * be32(b, 28) }),
        [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, ..] => ("doc", { let s = 1u64 << b[30].min(12); let n = u32_(b, 44); if n == 0 || n > 4096 { return None; } (n * (s / 4) + 1) * s }),
        _ if &b[4..8] == b"ftyp" => mp4(q, o, b)?,
        _ => return None,
    };
    let l = if e == "doc" { l.min(bis) } else { l };
    (l >= 64 && l <= bis).then_some((e, l))
}
/// Liest fortlaufend Blöcke ab o
struct Strom<'a> { q: &'a dyn Quelle, o: u64, p: u64, b: Vec<u8>, ab: u64 }
impl<'a> Strom<'a> {
    fn neu(q: &'a dyn Quelle, o: u64) -> Self { Self { q, o, p: 0, b: vec![], ab: 0 } }
    fn byte(&mut self) -> Option<u8> {
        if self.p < self.ab || self.p >= self.ab + self.b.len() as u64 {
            let r = self.q.groesse().checked_sub(self.o + self.p)?;
            if r == 0 { return None; }
            self.ab = self.p;
            self.b = lesen(self.q, self.o + self.p, r.min(1 << 18) as usize);
        }
        let x = self.b[(self.p - self.ab) as usize];
        self.p += 1;
        Some(x)
    }
    fn be16(&mut self) -> Option<u64> { Some((self.byte()? as u64) << 8 | self.byte()? as u64) }
}
fn jpeg(q: &dyn Quelle, o: u64) -> Option<u64> {
    let mut s = Strom::neu(q, o);
    s.p = 2;
    let mut bild = false;
    loop {
        if s.p > 120 << 20 || s.byte()? != 0xFF { return None; }
        let mut m = s.byte()?;
        while m == 0xFF { m = s.byte()?; }
        match m {
            0xD9 => return bild.then_some(s.p),
            0x01 | 0xD0..=0xD7 => {}
            0xC0..=0xFE => {
                let l = s.be16()?;
                if l < 2 { return None; }
                s.p += l - 2;
                if m == 0xDA { bild = true; loop { if s.p > 120 << 20 { return None; } if s.byte()? == 0xFF { let x = s.byte()?; if x != 0 && !(0xD0..=0xD7).contains(&x) { s.p -= 2; break; } } } }
            }
            _ => return None,
        }
    }
}
fn png(q: &dyn Quelle, o: u64) -> Option<u64> {
    let mut p = 8u64;
    for _ in 0..100_000 { let b = lesen(q, o + p, 8); if !b[4..8].iter().all(|c| c.is_ascii_alphabetic()) { return None; } p += 12 + be32(&b, 0); if &b[4..8] == b"IEND" { return Some(p); } if p > 1 << 30 { return None; } }
    None
}
fn gif(q: &dyn Quelle, o: u64) -> Option<u64> {
    let mut s = Strom::neu(q, o);
    s.p = 10;
    let f = s.byte()?;
    s.p = 13 + if f & 0x80 != 0 { 3 << ((f & 7) + 1) } else { 0 };
    loop {
        if s.p > 200 << 20 { return None; }
        match s.byte()? { 0x3B => return Some(s.p), 0x21 => { s.p += 1; } 0x2C => { s.p += 8; let f = s.byte()?; if f & 0x80 != 0 { s.p += 3 << ((f & 7) + 1); } s.p += 1; } _ => return None }
        loop { let n = s.byte()?; if n == 0 { break; } s.p += n as u64; }
    }
}
/// Letztes %%EOF, bevor die nächste Datei beginnt
fn pdf(q: &dyn Quelle, o: u64) -> Option<u64> {
    let (mut p, mut ende) = (0u64, None);
    while p < 200 << 20 {
        let n = (q.groesse() - o - p).min(1 << 20) as usize;
        if n < 6 { break; }
        let b = lesen(q, o + p, n);
        for (i, w) in b.windows(5).enumerate() {
            let a = p + i as u64;
            if w == b"%%EOF" { ende = Some(a + 5); }
            if a > 0 && (o + a) % 512 == 0 && (w == b"%PDF-" || w.starts_with(&[0xFF, 0xD8, 0xFF]) || w.starts_with(b"PK\x03\x04") || w == b"\x89PNG\r") && ende.is_some() { return ende; }
        }
        // ein Megabyte lang nichts mehr: das war das Ende
        if ende.is_some_and(|e| p + n as u64 > e + (4 << 20)) { break; }
        p += n as u64 - 4;
        if n < 1 << 20 { break; }
    }
    ende
}
fn zip(q: &dyn Quelle, o: u64, kopf: &[u8]) -> Option<(&'static str, u64)> {
    let name = { let n = u16_(kopf, 26) as usize; String::from_utf8_lossy(kopf.get(30..(30 + n).min(kopf.len()))?).to_string() };
    let mut p = 0u64;
    while p < 1 << 30 {
        let n = (q.groesse() - o - p).min(1 << 20) as usize;
        if n < 22 { return None; }
        let b = lesen(q, o + p, n);
        for (i, w) in b.windows(22).enumerate() {
            if w.starts_with(b"PK\x05\x06") {
                let a = p + i as u64;
                // Das Verzeichnis muss genau davor liegen
                if u32_(w, 12) + u32_(w, 16) == a {
                    let v = lesen(q, o + u32_(w, 16), (u32_(w, 12) as usize).min(1 << 20));
                    let hat = |t: &[u8]| v.windows(t.len()).any(|x| x == t);
                    let e = if hat(b"word/") { "docx" } else if hat(b"xl/") { "xlsx" } else if hat(b"ppt/") { "pptx" } else if hat(b"3D/3dmodel") { "3mf" } else if name == "mimetype" { "odt" } else if hat(b"AndroidManifest.xml") { "apk" } else { "zip" };
                    return Some((e, a + 22 + u16_(w, 20)));
                }
            }
        }
        if n < 1 << 20 { return None; }
        p += n as u64 - 21;
    }
    None
}
fn mp4(q: &dyn Quelle, o: u64, kopf: &[u8]) -> Option<(&'static str, u64)> {
    let e = match &kopf[8..12] { b"qt  " => "mov", b"M4A " => "m4a", b"heic" | b"heix" | b"mif1" => "heic", b"crx " => "cr3", x if x.iter().all(|c| c.is_ascii_graphic() || *c == b' ') => "mp4", _ => return None };
    const KENNT: &[&[u8; 4]] = &[b"ftyp", b"moov", b"mdat", b"free", b"skip", b"wide", b"uuid", b"meta", b"moof", b"mfra", b"sidx", b"styp", b"pnot", b"udta"];
    let (mut p, mut inhalt) = (0u64, false);
    for _ in 0..200_000 {
        if o + p + 16 > q.groesse() { break; }
        let b = lesen(q, o + p, 16);
        if !KENNT.iter().any(|k| b[4..8] == k[..]) { break; }
        let l = match be32(&b, 0) { 1 => be32(&b, 8) << 32 | be32(&b, 12), 0 => return None, x => x };
        if l < 8 || l > q.groesse() - o - p { return None; }
        inhalt |= &b[4..8] == b"mdat" || &b[4..8] == b"moof";
        p += l;
    }
    (inhalt && p > 0).then_some((e, p))
}
/// TIFF und die Rohformate der Kameras (ARW, NEF, CR2, DNG): Länge aus den Verzeichnissen im Kopf
fn tiff(q: &dyn Quelle, o: u64) -> Option<(&'static str, u64)> {
    let k = lesen(q, o, 16);
    let gross = k[0] == b'M';
    let z = |b: &[u8], i: usize, n: usize| -> u64 { let Some(x) = b.get(i..i + n) else { return 0 }; if gross { x.iter().fold(0, |a, c| a << 8 | *c as u64) } else { x.iter().rev().fold(0, |a, c| a << 8 | *c as u64) } };
    let (mut offen, mut da, mut ende) = (vec![z(&k, 4, 4)], HashSet::new(), 8u64);
    let (mut firma, mut dng) = (String::new(), false);
    while let Some(i) = offen.pop() {
        if i < 8 || o + i + 2 > q.groesse() || da.len() > 60 || !da.insert(i) { continue; }
        let n = z(&lesen(q, o + i, 2), 0, 2) as usize;
        if n == 0 || n > 1000 { if da.len() == 1 { return None; } continue; }
        let b = lesen(q, o + i + 2, n * 12 + 4);
        ende = ende.max(i + 6 + n as u64 * 12);
        let (mut ort, mut lang): (Vec<u64>, Vec<u64>) = (vec![], vec![]);
        for e in b[..n * 12].chunks_exact(12) {
            let (t, art, zahl) = (z(e, 0, 2), z(e, 2, 2), z(e, 4, 4));
            let g = match art { 1 | 2 | 6 | 7 => 1, 3 | 8 => 2, 4 | 9 | 11 | 13 => 4, 5 | 10 | 12 => 8, _ => continue };
            let Some(l) = zahl.checked_mul(g).filter(|l| *l < 1 << 30) else { continue };
            let werte: Vec<u8> = if l <= 4 { e[8..12].to_vec() } else { let a = z(e, 8, 4); if o + a + l > q.groesse() { continue; } ende = ende.max(a + l); if matches!(t, 271 | 273 | 279 | 324 | 325 | 330 | 513 | 514) && l < 1 << 22 { lesen(q, o + a, l as usize) } else { vec![] } };
            let liste = || (0..zahl as usize).map(|j| z(&werte, j * g as usize, g as usize)).collect::<Vec<_>>();
            match t { 273 | 324 | 513 => ort.extend(liste()), 279 | 325 | 514 => lang.extend(liste()), 330 => offen.extend(liste()), 34665 => offen.push(z(e, 8, 4)), 271 => firma = String::from_utf8_lossy(&werte).to_uppercase(), 50706 => dng = true, _ => {} }
        }
        for (a, l) in ort.iter().zip(&lang) { ende = ende.max(a.saturating_add(*l)); }
        offen.push(z(&b, n * 12, 4));
    }
    let e = if dng { "dng" } else if &k[8..10] == b"CR" { "cr2" } else if firma.starts_with("SONY") { "arw" } else if firma.starts_with("NIKON") { "nef" } else { "tif" };
    (ende > 512 && ende < 1 << 31).then_some((e, ende))
}
/// Geht das ganze Laufwerk durch. schon: Anfänge von Dateien, die bereits mit Namen gefunden wurden. Dateisysteme, deren Anfang dabei auftaucht, kommen nach `dazu`.
pub fn koepfe(q: &dyn Quelle, schon: &HashSet<u64>, m: &dyn Melder, dazu: &mut Vec<(u64, Art)>) -> Result<Vec<Fund>, String> {
    const B: u64 = 4 << 20;
    let mut aus: Vec<Fund> = vec![];
    let (mut o, g, mut weiter) = (0u64, q.groesse(), 0u64);
    let mut puf = vec![0u8; B as usize];
    while o < g {
        if m.ab() { break; }
        let n = B.min(g - o) as usize;
        q.lies(o, &mut puf[..n]);
        for (i, s) in puf[..n].chunks_exact(512).enumerate() {
            let a = o + i as u64 * 512;
            if s[3] == b'N' || s[3] == b'E' || s[3] == b'-' { if let Some(x) = erkennen(s) { dazu.push((a, x)); } }
            if a < weiter || aus.len() > MAX_DATEIEN { continue; }
            let Some((e, l)) = kopf(q, a, s) else { continue };
            weiter = a + l;
            if schon.contains(&a) { continue; }
            aus.push(Fund { pfad: format!("{}\\{:06}.{e}", e.to_uppercase(), aus.len() + 1), groesse: l, geloescht: true, fraglich: false, inhalt: Inhalt::Stuecke(vec![(a, l)]), zeit: None });
        }
        o += n as u64;
        m.stand(&format!("Dateiköpfe: {} gefunden", aus.len()), o as f32 / g as f32);
    }
    Ok(aus)
}
/// Alles, was sich finden lässt. tief: zusätzlich das ganze Laufwerk nach Dateiköpfen absuchen
pub fn suchen(q: &dyn Quelle, tief: bool, m: &dyn Melder) -> Result<(Vec<Fund>, Vec<String>), String> {
    let (mut aus, mut notiz, mut fertig) = (vec![], vec![], HashSet::new());
    let mut lauf = |v: &[(u64, Art)], aus: &mut Vec<Fund>, notiz: &mut Vec<String>| -> Result<(), String> {
        for (o, a) in v {
            if !fertig.insert(*o) { continue; }
            let mut r = match a { Art::Ntfs => ntfs(q, *o, m), Art::Fat => fat(q, *o, m), Art::Exfat => exfat(q, *o, m), Art::Bitlocker => { notiz.push("Ein Bereich ist mit BitLocker verschlüsselt. Wähle dafür den Laufwerksbuchstaben statt der ganzen Festplatte, nachdem Windows ihn entsperrt hat.".into()); continue } };
            // Der Fund kann auch die Sicherheitskopie am Ende der Partition sein
            if r.is_err() && *a == Art::Ntfs { let b = lesen(q, *o, 512); if let Some(x) = o.checked_sub(u64_(&b, 40).saturating_mul(u16_(&b, 11))) { if fertig.insert(x) { if let Ok(v) = ntfs_mit_kopf(q, x, *o, m) { r = Ok(v); } } } }
            if m.ab() { return Err("Abgebrochen.".into()); }
            match r { Ok(v) => { notiz.push(format!("{}: {} Dateien", match a { Art::Ntfs => "NTFS", Art::Fat => "FAT", _ => "exFAT" }, v.len())); aus.extend(v); } Err(e) => notiz.push(e) }
        }
        Ok(())
    };
    lauf(&finden(q), &mut aus, &mut notiz)?;
    if tief {
        let schon: HashSet<u64> = aus.iter().filter(|f| !f.fraglich).filter_map(|f| match &f.inhalt { Inhalt::Stuecke(v) => v.first().map(|x| x.0), _ => None }).collect();
        let mut dazu = vec![];
        let k = koepfe(q, &schon, m, &mut dazu)?;
        let vor = aus.len();
        if !m.ab() { lauf(&dazu, &mut aus, &mut notiz)?; }
        // was ein spät gefundenes Dateisystem mit Namen kennt, nicht doppelt zeigen
        let neu: HashSet<u64> = aus[vor..].iter().filter(|f| !f.fraglich).filter_map(|f| match &f.inhalt { Inhalt::Stuecke(v) => v.first().map(|x| x.0), _ => None }).collect();
        aus.extend(k.into_iter().filter(|f| !matches!(&f.inhalt, Inhalt::Stuecke(v) if neu.contains(&v[0].0))));
    }
    if aus.is_empty() && notiz.is_empty() { notiz.push("Kein lesbares Dateisystem gefunden.".into()); }
    Ok((aus, notiz))
}
/// NTFS, dessen erster Sektor kaputt ist: der Kopf kommt dann von der Kopie
fn ntfs_mit_kopf(q: &dyn Quelle, ab: u64, kopie: u64, m: &dyn Melder) -> Result<Vec<Fund>, String> {
    struct Geflickt<'a> { q: &'a dyn Quelle, ab: u64, k: Vec<u8> }
    impl Quelle for Geflickt<'_> {
        fn groesse(&self) -> u64 { self.q.groesse() }
        fn lies(&self, ab: u64, b: &mut [u8]) -> bool { if ab == self.ab && b.len() == 512 { b.copy_from_slice(&self.k); true } else { self.q.lies(ab, b) } }
    }
    ntfs(&Geflickt { q, ab, k: lesen(q, kopie, 512) }, ab, m)
}
// ------------------------------------------------------------------ Abbild einer kaputten Platte
pub const OFFEN: u8 = 0;
pub const GUT_: u8 = 1;
pub const TOT: u8 = 2;
const SCHWER: u8 = 3;
const UEBERSPRUNGEN: u8 = 4;
/// Welche Bereiche schon gelesen sind: lückenlos hintereinander (Anfang, Länge, Zustand)
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Landkarte { pub groesse: u64, pub kennung: String, pub v: Vec<(u64, u64, u8)> }
impl Landkarte {
    pub fn neu(groesse: u64, kennung: &str) -> Self { Self { groesse, kennung: kennung.into(), v: vec![(0, groesse, OFFEN)] } }
    pub fn heil(&self) -> bool { let mut e = 0; self.v.iter().all(|x| { let p = x.0 == e; e = x.0 + x.1; p }) && e == self.groesse }
    pub fn summe(&self, z: u8) -> u64 { self.v.iter().filter(|x| x.2 == z).map(|x| x.1).sum() }
    fn setze(&mut self, ab: u64, l: u64, z: u8) {
        let (ende, mut neu) = (ab + l, Vec::with_capacity(self.v.len() + 2));
        let mut rein = |x: (u64, u64, u8)| if x.1 > 0 { match neu.last_mut() { Some((a, n, y)) if *y == x.2 && *a + *n == x.0 => *n += x.1, _ => neu.push(x) } };
        for (a, n, y) in &self.v {
            let e = a + n;
            if e <= ab || *a >= ende { rein((*a, *n, *y)); continue; }
            if *a < ab { rein((*a, ab - a, *y)); }
            rein((ab.max(*a), e.min(ende) - ab.max(*a), z));
            if e > ende { rein((ende, e - ende, *y)); }
        }
        self.v = neu;
    }
}
/// Erst alles Leichte holen, dann die schweren Stellen in immer kleineren Stücken. So ist viel gerettet, falls die Platte dabei ganz ausfällt.
pub fn abbilden(lesen: &mut dyn FnMut(u64, &mut [u8]) -> bool, schreiben: &mut dyn FnMut(u64, &[u8]) -> Result<(), String>, k: &mut Landkarte, sichern: &mut dyn FnMut(&Landkarte), m: &dyn Melder) -> Result<(), String> {
    let mut puf = vec![0u8; 1 << 20];
    for (von, block, schlecht) in [(OFFEN, 1u64 << 20, SCHWER), (UEBERSPRUNGEN, 1 << 20, SCHWER), (SCHWER, 1 << 16, UEBERSPRUNGEN), (UEBERSPRUNGEN, 4096, TOT)] {
        let (mut ab, mut sprung, mut n) = (0u64, 1u64 << 20, 0u32);
        loop {
            if m.ab() { sichern(k); return Err("Abgebrochen.".into()); }
            let Some((a, l, _)) = k.v.iter().find(|x| x.2 == von && x.0 + x.1 > ab).copied() else { break };
            let o = a.max(ab);
            let l = (a + l - o).min(block);
            if lesen(o, &mut puf[..l as usize]) {
                schreiben(o, &puf[..l as usize])?;
                k.setze(o, l, GUT_);
                sprung = 1 << 20;
                ab = o + l;
            } else {
                k.setze(o, l, schlecht);
                ab = o + l;
                // Um eine kaputte Stelle liegen meist noch mehr: erst einmal weit weg
                if von == OFFEN { let s = sprung.min(k.groesse - ab); if s > 0 { let frei: Vec<_> = k.v.iter().filter(|x| x.2 == OFFEN && x.0 < ab + s && x.0 + x.1 > ab).copied().collect(); for (a, l, _) in frei { let (x, y) = (a.max(ab), (a + l).min(ab + s)); k.setze(x, y - x, UEBERSPRUNGEN); } } ab += s; sprung = (sprung * 2).min(64 << 20); }
            }
            n += 1;
            if n % 64 == 0 || von != OFFEN { let g = k.summe(GUT_); m.stand(if von == OFFEN { "Abbild" } else { "Schwierige Stellen" }, g as f32 / k.groesse.max(1) as f32); }
            if n % 512 == 0 { sichern(k); }
        }
    }
    sichern(k);
    Ok(())
}
/// Dateiname, den Windows überall annimmt
pub fn sauber(t: &str) -> String {
    let s: String = t.chars().map(|c| if c.is_control() || "<>:\"/|?*".contains(c) { '_' } else { c }).collect();
    let s = s.trim_end_matches(['.', ' ']).trim_start().to_string();
    let stamm = s.split('.').next().unwrap_or("").to_uppercase();
    let s = if matches!(stamm.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stamm.len() == 4 && (stamm.starts_with("COM") || stamm.starts_with("LPT"))) { format!("_{s}") } else { s };
    if s.is_empty() { "_".into() } else { s.chars().take(180).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub struct Roh(pub Vec<u8>);
    impl Quelle for Roh {
        fn groesse(&self) -> u64 { self.0.len() as u64 }
        fn lies(&self, ab: u64, b: &mut [u8]) -> bool { b.copy_from_slice(&self.0[ab as usize..ab as usize + b.len()]); true }
    }
    pub struct Still;
    impl Melder for Still { fn ab(&self) -> bool { false } fn stand(&self, _: &str, _: f32) {} }
    #[test]
    fn clusterlaeufe() {
        assert_eq!(laeufe(&[0x21, 0x18, 0x34, 0x56, 0]).unwrap(), [(0x18, Some(0x5634))]);
        // zweiter Lauf springt zurück, dritter ist eine Lücke
        assert_eq!(laeufe(&[0x11, 4, 0x20, 0x11, 2, 0xF0, 0x01, 8, 0]).unwrap(), [(4, Some(0x20)), (2, Some(0x10)), (8, None)]);
        assert!(laeufe(&[0x11, 4, 0x80, 0]).is_none(), "vor dem Anfang");
        assert!(laeufe(&[0x88, 1, 2]).is_none(), "abgeschnitten");
    }
    #[test]
    fn namen_und_zeiten() {
        assert_eq!(sauber("a:b?.txt"), "a_b_.txt");
        assert_eq!(sauber("CON.txt"), "_CON.txt");
        assert_eq!(sauber("..."), "_");
        assert_eq!(zeit_dos((2026 - 1980) << 9 | 1 << 5 | 2, 12 << 11), Some(1_767_355_200));
        assert_eq!(zeit_dos(0, 0), None);
    }
    #[test]
    fn koepfe_finden() {
        // ein winziges PNG und ein JPEG an Sektorgrenzen in zufälligem Umfeld
        let mut v = vec![0x5Au8; 1 << 16];
        let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
        for (n, d) in [(b"IHDR", vec![0u8; 13]), (b"IDAT", vec![7u8; 300]), (b"IEND", vec![])] { png.extend((d.len() as u32).to_be_bytes()); png.extend(n); png.extend(&d); png.extend([0; 4]); }
        v[1024..1024 + png.len()].copy_from_slice(&png);
        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 1, 0xFF, 0xDA, 0, 4, 1, 1];
        jpg.extend([0x11; 700]); jpg.extend([0xFF, 0, 0xFF, 0xD1, 5, 0xFF, 0xD9]);
        v[8192..8192 + jpg.len()].copy_from_slice(&jpg);
        let q = Roh(v);
        let f = koepfe(&q, &HashSet::new(), &Still, &mut vec![]).unwrap();
        assert_eq!(f.iter().map(|x| (x.pfad.as_str(), x.groesse)).collect::<Vec<_>>(), [("PNG\\000001.png", png.len() as u64), ("JPG\\000002.jpg", jpg.len() as u64)]);
    }
    #[test]
    fn abbild_kaputter_platte() {
        let g = 200usize << 20;
        let echt: Vec<u8> = (0..g).map(|i| (i / 4096 * 7 + i) as u8).collect();
        // zwei kaputte Stellen, eine davon nur ein einzelner Block
        let kaputt = |a: u64, l: usize| [(50u64 << 20, 300_000u64), (120 << 20, 4096)].iter().any(|(x, n)| a < x + n && a + l as u64 > *x);
        let (mut ziel, mut versuche) = (vec![0u8; g], 0);
        let mut k = Landkarte::neu(g as u64, "x");
        // nach einer Weile abbrechen und mit der gespeicherten Karte weitermachen
        struct Bald(std::cell::Cell<i32>);
        unsafe impl Sync for Bald {}
        impl Melder for Bald { fn ab(&self) -> bool { self.0.set(self.0.get() - 1); self.0.get() < 0 } fn stand(&self, _: &str, _: f32) {} }
        let mut merk = None;
        for halt in [70, 1 << 30] {
            if let Some(x) = merk.take() { k = x; assert!(k.heil()); }
            let r = abbilden(&mut |a, b| { versuche += 1; if kaputt(a, b.len()) { return false; } b.copy_from_slice(&echt[a as usize..a as usize + b.len()]); true }, &mut |a, b| { ziel[a as usize..a as usize + b.len()].copy_from_slice(b); Ok(()) }, &mut k, &mut |k| merk = Some(k.clone()), &Bald(std::cell::Cell::new(halt)));
            assert_eq!(r.is_ok(), halt > 70);
        }
        assert!(k.heil());
        assert_eq!(k.summe(GUT_) + k.summe(TOT), g as u64);
        // 300 000 Byte ab einer Blockgrenze berühren 74 Blöcke zu 4 KB, dazu der einzelne
        assert_eq!(k.summe(TOT), 75 * 4096);
        for (a, l, z) in &k.v { let (a, e) = (*a as usize, (*a + *l) as usize); if *z == GUT_ { assert!(ziel[a..e] == echt[a..e]); } }
        assert!(versuche < 700, "{versuche}");
    }
    #[test]
    fn unsinn_stuerzt_nicht_ab() {
        // zufällige Daten hinter gültigen Kennungen
        let mut x = 88172645463325252u64;
        let mut z = || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
        for art in 0..60 {
            let mut v: Vec<u8> = (0..1 << 18).map(|_| z() as u8).collect();
            match art % 3 { 0 => { v[3..11].copy_from_slice(b"NTFS    "); v[11..14].copy_from_slice(&[0, 2, 8]); v[48..56].copy_from_slice(&4u64.to_le_bytes()); v[40..48].copy_from_slice(&512u64.to_le_bytes()); v[64] = 0xF6; v[16384..16388].copy_from_slice(b"FILE"); } 1 => { v[3..11].copy_from_slice(b"EXFAT   "); v[108] = 9; v[109] = 3; } _ => { v[11..17].copy_from_slice(&[0, 2, 1, 32, 0, 2]); v[21] = 0xF8; v[82..87].copy_from_slice(b"FAT32"); } }
            v[510] = 0x55; v[511] = 0xAA;
            let _ = suchen(&Roh(v), true, &Still);
        }
    }
    /// Gegen echte Abbilder: RIGLY_ABBILDER=Ordner mit *.img, daneben *.soll mit Zeilen „Pfad|Prüfsumme“ (blake3)
    #[test]
    fn echte_abbilder() {
        let Ok(o) = std::env::var("RIGLY_ABBILDER") else { return };
        let mut n = 0;
        for e in std::fs::read_dir(o).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "img")) {
            let q = Roh(std::fs::read(&e).unwrap());
            let tief = e.file_stem().unwrap().to_string_lossy().contains("tief");
            let (f, notiz) = suchen(&q, tief, &Still).unwrap();
            for z in std::fs::read_to_string(e.with_extension("soll")).unwrap().lines() {
                let (p, h) = z.split_once('|').unwrap();
                let passt = f.iter().any(|x| { if !(p == "*" || x.pfad == p) { return false; } let mut b = vec![0; x.groesse as usize]; match &x.inhalt { Inhalt::Drin(d) => b.copy_from_slice(d), Inhalt::Stuecke(s) => { aus_stuecken(&q, s, 0, &mut b); } } blake3::hash(&b).to_hex().as_str() == h });
                assert!(passt, "{}: {p} fehlt oder ist falsch. {notiz:?} {:?}", e.display(), f.iter().take(20).map(|x| (&x.pfad, x.groesse, x.geloescht, x.fraglich)).collect::<Vec<_>>());
                n += 1;
            }
        }
        println!("{n} Dateien geprüft");
        assert!(n > 0);
    }
}
