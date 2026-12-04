//! A small read-only reader for osu!lazer's `client.realm`.
//!
//! lazer keeps its beatmap sets in a Realm database and the files themselves in a content-addressed `files` folder
//! (`files/a/ab/abcdef...` named by SHA-256). The database is what says which hashes belong to which set and what each
//! is called. This reads just enough of the Realm file format (core 13, file format 24) to list those: the arrays, the
//! cluster trees of tables, string, link and link-list columns of `BeatmapSet`, `RealmNamedFileUsage` and `File`.
use std::collections::HashMap;
use std::path::{Path, PathBuf};

struct Hdr {
    inner: bool,
    has_refs: bool,
    ctx: bool,
    wtype: u8,
    width: usize,
    size: usize,
}

struct Realm {
    d: Vec<u8>,
}

type R<T> = Result<T, String>;

impl Realm {
    fn hdr(&self, r: usize) -> R<Hdr> {
        let h = self.d.get(r..r + 8).ok_or("bad ref")?;
        if &h[..4] != b"AAAA" {
            return Err(format!("not an array at {r}"));
        }
        let b = h[4];
        let wndx = (b & 7) as usize;
        Ok(Hdr { inner: b >> 7 & 1 == 1, has_refs: b >> 6 & 1 == 1, ctx: b >> 5 & 1 == 1, wtype: b >> 3 & 3, width: if wndx == 0 { 0 } else { 1 << (wndx - 1) }, size: (h[5] as usize) << 16 | (h[6] as usize) << 8 | h[7] as usize })
    }

    fn at(&self, r: usize, h: &Hdr, i: usize, signed: bool) -> R<i64> {
        let base = r + 8;
        let w = h.width;
        if w == 0 {
            return Ok(0);
        }
        if w < 8 {
            let per = 8 / w;
            let byte = *self.d.get(base + i / per).ok_or("short array")?;
            return Ok(((byte >> ((i % per) * w)) & ((1u16 << w) - 1) as u8) as i64);
        }
        let n = w / 8;
        let s = self.d.get(base + i * n..base + (i + 1) * n).ok_or("short array")?;
        let mut v = 0u64;
        for (k, b) in s.iter().enumerate() {
            v |= (*b as u64) << (8 * k);
        }
        Ok(if signed && n < 8 && v >> (n * 8 - 1) & 1 == 1 { (v | (u64::MAX << (n * 8))) as i64 } else { v as i64 })
    }

    fn arr(&self, r: usize) -> R<Vec<i64>> {
        let h = self.hdr(r)?;
        if h.wtype != 0 {
            return Err("unexpected array type".into());
        }
        (0..h.size).map(|i| self.at(r, &h, i, true)).collect()
    }

    fn uarr(&self, r: usize) -> R<Vec<i64>> {
        let h = self.hdr(r)?;
        (0..h.size).map(|i| self.at(r, &h, i, false)).collect()
    }

    /// The values of a double column leaf (eight bytes each, little-endian).
    fn doubles(&self, r: usize) -> R<Vec<f64>> {
        let h = self.hdr(r)?;
        let b = self.d.get(r + 8..r + 8 + h.size * 8).ok_or("short doubles")?;
        Ok(b.chunks_exact(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect())
    }

    /// The values of a timestamp column leaf, as Unix seconds: an array of the seconds (whose first entry is the value that
    /// stands for null) and one of the nanoseconds.
    fn timestamps(&self, r: usize) -> R<Vec<Option<i64>>> {
        let a = self.arr(r)?;
        let secs = self.arr(*a.first().ok_or("short timestamps")? as usize)?;
        let null = *secs.first().ok_or("short timestamps")?;
        Ok(secs[1..].iter().map(|&v| (v != null).then_some(v)).collect())
    }

    fn blob(&self, r: usize) -> R<&[u8]> {
        let h = self.hdr(r)?;
        self.d.get(r + 8..r + 8 + h.size).ok_or_else(|| "short blob".to_string())
    }

    fn utf8(b: &[u8]) -> String {
        String::from_utf8_lossy(b).into_owned()
    }

    /// The strings of one column leaf: short strings, medium (offsets + blob) or big (one blob each).
    fn strings(&self, r: usize) -> R<Vec<String>> {
        let h = self.hdr(r)?;
        if !h.has_refs {
            if h.width == 0 {
                return Ok(vec![String::new(); h.size]);
            }
            return (0..h.size)
                .map(|i| {
                    let raw = self.d.get(r + 8 + i * h.width..r + 8 + (i + 1) * h.width).ok_or("short strings")?;
                    let pad = *raw.last().unwrap() as usize;
                    Ok(Self::utf8(&raw[..h.width.saturating_sub(1 + pad)]))
                })
                .collect();
        }
        if h.ctx {
            return self.arr(r)?.into_iter().map(|b| if b == 0 { Ok(String::new()) } else { Ok(Self::utf8(self.blob(b as usize)?).trim_end_matches('\0').to_string()) }).collect();
        }
        let a = self.arr(r)?;
        let offs = self.arr(a[0] as usize)?;
        let bl = self.blob(a[1] as usize)?;
        let mut prev = 0usize;
        let mut out = Vec::new();
        for o in offs {
            let o = (o as usize).min(bl.len());
            // each string of a medium leaf is stored with a zero byte after it
            out.push(Self::utf8(&bl[prev.min(o)..o]).trim_end_matches('\0').to_string());
            prev = o;
        }
        Ok(out)
    }

    fn table(&self, name: &str) -> R<Table> {
        let flags = *self.d.get(23).ok_or("short file")?;
        let top = u64::from_le_bytes(self.d[(flags & 1) as usize * 8..(flags & 1) as usize * 8 + 8].try_into().unwrap()) as usize;
        let t = self.arr(top)?;
        let names = self.strings(t[0] as usize)?;
        let tabs = self.arr(t[1] as usize)?;
        let want = format!("class_{name}");
        let i = names.iter().position(|n| *n == want).ok_or_else(|| format!("no table {name}"))?;
        let tt = self.arr(tabs[i] as usize)?;
        let spec = self.arr(tt[0] as usize)?;
        let cols = self.strings(spec[1] as usize)?;
        let idx = self.arr(spec[5] as usize)?.into_iter().map(|k| (k & 0xFFFF) as usize).collect();
        Ok(Table { root: tt[2] as usize, cols, idx })
    }

    /// The values of a list column: one array, or, for a long list, the leaves of a B+tree of arrays (an inner node holds a
    /// tagged size or an offsets array first, the children, and a tagged total last).
    fn flat_list(&self, r: usize) -> R<Vec<i64>> {
        let h = self.hdr(r)?;
        let a = self.arr(r)?;
        if !h.inner {
            return Ok(a);
        }
        let mut out = Vec::new();
        for c in a.iter().skip(1).take(a.len().saturating_sub(2)) {
            out.extend(self.flat_list(*c as usize)?);
        }
        Ok(out)
    }

    /// Every leaf of a cluster tree with the first object key it holds.
    fn leaves(&self, r: usize, base: i64, out: &mut Vec<(usize, i64)>) -> R<()> {
        let h = self.hdr(r)?;
        if h.inner {
            let a = self.arr(r)?;
            let children = &a[3..];
            // without an array of keys, child i starts at i << (8 * depth): 256 keys a leaf, 256 children an inner node, and the
            // second entry is the (tagged) depth of the tree under this node
            let depth = (a[1] >> 1).max(1);
            let keys = if a[0] != 0 { self.uarr(a[0] as usize)? } else { (0..children.len() as i64).map(|i| i << (8 * depth)).collect() };
            for (k, c) in keys.iter().zip(children) {
                self.leaves(*c as usize, base + k, out)?;
            }
        } else {
            out.push((r, base));
        }
        Ok(())
    }

    /// The object keys of a leaf.
    fn keys(&self, leaf: &[i64], base: i64) -> R<Vec<i64>> {
        let k = leaf[0];
        if k & 1 == 1 {
            Ok((0..k >> 1).map(|i| base + i).collect())
        } else {
            Ok(self.uarr(k as usize)?.into_iter().map(|x| base + x).collect())
        }
    }
}

struct Table {
    root: usize,
    cols: Vec<String>,
    idx: Vec<usize>,
}

impl Table {
    fn col(&self, leaf: &[i64], name: &str) -> R<usize> {
        let i = self.cols.iter().position(|c| c == name).ok_or_else(|| format!("no column {name}"))?;
        leaf.get(1 + self.idx[i]).map(|v| *v as usize).ok_or_else(|| "short cluster".to_string())
    }
}

/// One beatmap set of the lazer database: its files as (name, SHA-256).
pub struct LazerSet {
    pub files: Vec<(String, String)>,
}

/// Where lazer keeps its data (the folder holding `client.realm` and `files`).
pub fn lazer_dir() -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("OSU_LAZER_DIR") {
        c.push(PathBuf::from(p));
    }
    if let Some(a) = std::env::var_os("APPDATA") {
        c.push(PathBuf::from(a).join("osu"));
    }
    if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let h = PathBuf::from(h);
        c.push(h.join(".local/share/osu"));
        c.push(h.join("Library/Application Support/osu"));
        c.push(h.join(".var/app/sh.ppy.osu/data/osu"));
    }
    c.into_iter().find(|p| p.join("client.realm").is_file() && p.join("files").is_dir())
}

fn open(dir: &Path) -> R<Realm> {
    let path = dir.join("client.realm");
    let d = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if d.get(16..20) != Some(b"T-DB") {
        return Err("client.realm is not a Realm file".into());
    }
    Ok(Realm { d })
}

impl Realm {
    /// The leaves of a table, each with its object keys.
    fn rows(&self, t: &Table) -> R<Vec<(Vec<i64>, Vec<i64>)>> {
        let mut ls = Vec::new();
        self.leaves(t.root, 0, &mut ls)?;
        ls.into_iter()
            .map(|(l, base)| {
                let a = self.arr(l)?;
                let keys = self.keys(&a, base)?;
                Ok((a, keys))
            })
            .collect()
    }
}

/// Every set in the database that is not waiting to be deleted.
pub fn read_sets(dir: &Path) -> R<Vec<LazerSet>> {
    Ok(sets_keyed(&open(dir)?)?.0)
}

/// The sets, and where each object key of the set table is among them.
fn sets_keyed(rl: &Realm) -> R<(Vec<LazerSet>, HashMap<i64, usize>)> {
    let leaf_rows = |t: &Table| rl.rows(t);
    let file_t = rl.table("File")?;
    let mut hashes: HashMap<i64, String> = HashMap::new();
    for (a, keys) in leaf_rows(&file_t)? {
        let h = rl.strings(file_t.col(&a, "Hash")?)?;
        for (k, s) in keys.into_iter().zip(h) {
            hashes.insert(k, s);
        }
    }
    let nfu_t = rl.table("RealmNamedFileUsage")?;
    let mut usage: HashMap<i64, (String, i64)> = HashMap::new();
    for (a, keys) in leaf_rows(&nfu_t)? {
        let names = rl.strings(nfu_t.col(&a, "Filename")?)?;
        let links = rl.arr(nfu_t.col(&a, "File")?)?;
        for ((k, n), l) in keys.into_iter().zip(names).zip(links) {
            usage.insert(k, (n, l - 1));
        }
    }
    let set_t = rl.table("BeatmapSet")?;
    let mut sets = Vec::new();
    let mut by_key = HashMap::new();
    for (a, keys) in leaf_rows(&set_t)? {
        let lists = rl.arr(set_t.col(&a, "Files")?)?;
        let pending = rl.arr(set_t.col(&a, "DeletePending")?)?;
        for i in 0..keys.len() {
            if pending.get(i).copied().unwrap_or(0) != 0 || lists[i] == 0 {
                continue;
            }
            let files = rl.flat_list(lists[i] as usize)?.into_iter().filter_map(|k| {
                let (name, f) = usage.get(&k)?;
                Some((name.clone(), hashes.get(f)?.clone()))
            }).collect();
            by_key.insert(keys[i], sets.len());
            sets.push(LazerSet { files });
        }
    }
    Ok((sets, by_key))
}

/// One difficulty of the lazer library, as lazer itself lists it.
pub struct LazerMap {
    /// Its set, as an index into the sets `read_library` returns.
    pub set: usize,
    /// The .osu file's name in the set.
    pub file: String,
    pub artist: String,
    pub title: String,
    pub creator: String,
    pub version: String,
    pub stars: f32,
    /// The hash of the set's background picture, when it has one.
    pub background: Option<String>,
    pub bpm: f64,
    /// From the first to the last object, in milliseconds.
    pub length: f64,
    pub source: String,
    /// Unix seconds.
    pub last_played: Option<i64>,
    /// The set's dates, in Unix seconds.
    pub date_added: i64,
    pub date_ranked: Option<i64>,
    pub date_submitted: Option<i64>,
}

/// The osu!standard difficulties of the library (read-only, straight from lazer's database: no file is opened), with their sets.
pub fn read_library(dir: &Path) -> R<(Vec<LazerSet>, Vec<LazerMap>)> {
    let rl = open(dir)?;
    let (sets, set_of) = sets_keyed(&rl)?;
    // rulesets by key ("osu" is osu!standard), mappers by key, then the metadata (title, artist, mapper, background) by key
    let rs_t = rl.table("Ruleset")?;
    let mut ruleset: HashMap<i64, String> = HashMap::new();
    for (a, keys) in rl.rows(&rs_t)? {
        ruleset.extend(keys.into_iter().zip(rl.strings(rs_t.col(&a, "ShortName")?)?));
    }
    let user_t = rl.table("RealmUser")?;
    let mut users: HashMap<i64, String> = HashMap::new();
    for (a, keys) in rl.rows(&user_t)? {
        users.extend(keys.into_iter().zip(rl.strings(user_t.col(&a, "Username")?)?));
    }
    let meta_t = rl.table("BeatmapMetadata")?;
    let mut meta: HashMap<i64, (String, String, String, String, String)> = HashMap::new();
    for (a, keys) in rl.rows(&meta_t)? {
        let title = rl.strings(meta_t.col(&a, "Title")?)?;
        let artist = rl.strings(meta_t.col(&a, "Artist")?)?;
        let author = rl.arr(meta_t.col(&a, "Author")?)?;
        let bg = rl.strings(meta_t.col(&a, "BackgroundFile")?)?;
        let source = rl.strings(meta_t.col(&a, "Source")?)?;
        for (i, k) in keys.into_iter().enumerate() {
            let who = author.get(i).and_then(|l| users.get(&(l - 1))).cloned().unwrap_or_default();
            meta.insert(k, (artist[i].clone(), title[i].clone(), who, bg[i].clone(), source[i].clone()));
        }
    }
    // the dates of the sets (added, ranked, submitted) by set
    let set_t = rl.table("BeatmapSet")?;
    let mut dates: HashMap<usize, (i64, Option<i64>, Option<i64>)> = HashMap::new();
    for (a, keys) in rl.rows(&set_t)? {
        let added = rl.timestamps(set_t.col(&a, "DateAdded")?)?;
        let ranked = rl.timestamps(set_t.col(&a, "DateRanked")?)?;
        let submitted = rl.timestamps(set_t.col(&a, "DateSubmitted")?)?;
        for (i, k) in keys.into_iter().enumerate() {
            if let Some(&si) = set_of.get(&k) {
                dates.insert(si, (added.get(i).copied().flatten().unwrap_or(0), ranked.get(i).copied().flatten(), submitted.get(i).copied().flatten()));
            }
        }
    }
    let map_t = rl.table("Beatmap")?;
    let mut maps = Vec::new();
    for (a, keys) in rl.rows(&map_t)? {
        let version = rl.strings(map_t.col(&a, "DifficultyName")?)?;
        let rs = rl.arr(map_t.col(&a, "Ruleset")?)?;
        let md = rl.arr(map_t.col(&a, "Metadata")?)?;
        let set = rl.arr(map_t.col(&a, "BeatmapSet")?)?;
        let hash = rl.strings(map_t.col(&a, "Hash")?)?;
        let hidden = rl.arr(map_t.col(&a, "Hidden")?)?;
        let stars = rl.doubles(map_t.col(&a, "StarRating")?)?;
        let bpm = rl.doubles(map_t.col(&a, "BPM")?)?;
        let length = rl.doubles(map_t.col(&a, "Length")?)?;
        let played = rl.timestamps(map_t.col(&a, "LastPlayed")?)?;
        for i in 0..keys.len() {
            if hidden.get(i).copied().unwrap_or(0) != 0 || ruleset.get(&(rs[i] - 1)).map(|s| s.as_str()) != Some("osu") {
                continue;
            }
            let Some(&si) = set_of.get(&(set[i] - 1)) else { continue };
            let files = &sets[si].files;
            let Some((file, _)) = files.iter().find(|(n, h)| *h == hash[i] && n.to_lowercase().ends_with(".osu")) else { continue };
            let (artist, title, creator, bg, source) = meta.get(&(md[i] - 1)).cloned().unwrap_or_default();
            let background = (!bg.is_empty()).then(|| files.iter().find(|(n, _)| n.eq_ignore_ascii_case(&bg)).map(|(_, h)| h.clone())).flatten();
            let s = stars.get(i).copied().unwrap_or(0.0);
            let (date_added, date_ranked, date_submitted) = dates.get(&si).copied().unwrap_or_default();
            let finite = |v: Option<&f64>| v.copied().filter(|v| v.is_finite()).unwrap_or(0.0);
            maps.push(LazerMap {
                set: si,
                file: file.clone(),
                artist,
                title,
                creator,
                version: version[i].clone(),
                stars: if s.is_finite() { s as f32 } else { 0.0 },
                background,
                bpm: finite(bpm.get(i)),
                length: finite(length.get(i)),
                source,
                last_played: played.get(i).copied().flatten(),
                date_added,
                date_ranked,
                date_submitted,
            });
        }
    }
    Ok((sets, maps))
}

/// One skin of the lazer database: its name and files as (name, SHA-256).
pub struct LazerSkin {
    pub name: String,
    pub files: Vec<(String, String)>,
}

/// Every skin of the lazer database that has files of its own (the skins that come with the game have none).
pub fn read_skins(dir: &Path) -> R<Vec<LazerSkin>> {
    let path = dir.join("client.realm");
    let d = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if d.get(16..20) != Some(b"T-DB") {
        return Err("client.realm is not a Realm file".into());
    }
    let rl = Realm { d };
    let leaf_rows = |t: &Table| -> R<Vec<(Vec<i64>, Vec<i64>)>> {
        let mut ls = Vec::new();
        rl.leaves(t.root, 0, &mut ls)?;
        ls.into_iter().map(|(l, base)| {
            let a = rl.arr(l)?;
            let keys = rl.keys(&a, base)?;
            Ok((a, keys))
        }).collect()
    };
    let file_t = rl.table("File")?;
    let mut hashes: HashMap<i64, String> = HashMap::new();
    for (a, keys) in leaf_rows(&file_t)? {
        let h = rl.strings(file_t.col(&a, "Hash")?)?;
        for (k, s) in keys.into_iter().zip(h) {
            hashes.insert(k, s);
        }
    }
    let nfu_t = rl.table("RealmNamedFileUsage")?;
    let mut usage: HashMap<i64, (String, i64)> = HashMap::new();
    for (a, keys) in leaf_rows(&nfu_t)? {
        let names = rl.strings(nfu_t.col(&a, "Filename")?)?;
        let links = rl.arr(nfu_t.col(&a, "File")?)?;
        for ((k, n), l) in keys.into_iter().zip(names).zip(links) {
            usage.insert(k, (n, l - 1));
        }
    }
    let skin_t = rl.table("Skin")?;
    let mut skins = Vec::new();
    for (a, keys) in leaf_rows(&skin_t)? {
        let names = rl.strings(skin_t.col(&a, "Name")?)?;
        let lists = rl.arr(skin_t.col(&a, "Files")?)?;
        let pending = rl.arr(skin_t.col(&a, "DeletePending")?)?;
        for i in 0..keys.len() {
            if pending.get(i).copied().unwrap_or(0) != 0 || lists[i] == 0 {
                continue;
            }
            let files: Vec<(String, String)> = rl.flat_list(lists[i] as usize)?.into_iter().filter_map(|k| {
                let (name, f) = usage.get(&k)?;
                Some((name.trim_end_matches('\0').to_string(), hashes.get(f)?.trim_end_matches('\0').to_string()))
            }).collect();
            if std::env::var_os("SKIN_STUDIO_REALM_DEBUG").is_some() {
                let raw = rl.flat_list(lists[i] as usize)?;
                eprintln!("{}: list {} resolved {} raw {:?}", names.get(i).cloned().unwrap_or_default(), raw.len(), files.len(), &raw[..raw.len().min(8)]);
            }
            if !files.is_empty() {
                skins.push(LazerSkin { name: names.get(i).cloned().unwrap_or_default(), files });
            }
        }
    }
    Ok(skins)
}

/// Copy the files of a skin into `dest` under their own names. The files are copied on every core (a first copy of a skin of a thousand
/// files took most of a second one by one), and a stamp marks a finished copy, so a skin copied before is not looked at again (the
/// folder's name already holds a hash of the skin's files, so a changed skin gets a folder of its own).
pub fn materialize_skin(dir: &Path, skin: &LazerSkin, dest: &Path) -> R<()> {
    if skin_copied(dest) {
        return Ok(());
    }
    use rayon::prelude::*;
    skin_copy_jobs(dir, skin, dest).par_iter().try_for_each(|(src, to)| copy_file(src, to))?;
    mark_skin_copied(dest)
}

/// The stamp that marks a skin's copy in `dest` complete.
pub fn skin_copied_stamp(dest: &Path) -> PathBuf {
    dest.join(".skin-studio-copied")
}

/// Whether a skin's copy in `dest` is complete.
pub fn skin_copied(dest: &Path) -> bool {
    skin_copied_stamp(dest).is_file()
}

pub fn mark_skin_copied(dest: &Path) -> R<()> {
    std::fs::write(skin_copied_stamp(dest), b"").map_err(|e| e.to_string())
}

/// What copying a skin into `dest` means: (file in lazer's store, where it goes), for every file of the skin.
pub fn skin_copy_jobs(dir: &Path, skin: &LazerSkin, dest: &Path) -> Vec<(PathBuf, PathBuf)> {
    skin.files
        .iter()
        .filter(|(name, hash)| !name.contains("..") && !Path::new(name).is_absolute() && hash.len() >= 2)
        .map(|(name, hash)| (file_path(dir, hash), dest.join(name)))
        .collect()
}

/// One file of a copy. A file already there is left as it is (it is a finished copy, or an edit of one: a copy is written under
/// another name and renamed, so a copy cut short never looks finished).
pub fn copy_file(src: &Path, to: &Path) -> R<()> {
    if to.exists() {
        return Ok(());
    }
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let part = partial_name(to);
    std::fs::copy(src, &part).map_err(|e| format!("{}: {e}", src.display()))?;
    std::fs::rename(&part, to).map_err(|e| format!("{}: {e}", to.display()))
}

/// Where a file is written before it is renamed to `to` (unique per thread, so two copies of one file never meet).
pub fn partial_name(to: &Path) -> PathBuf {
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{:?}.part", std::thread::current().id()).replace(['(', ')'], ""));
    to.with_file_name(name)
}

#[cfg(test)]
mod skin_tests {
    #[test]
    #[ignore]
    fn lists_lazer_skins() {
        let dir = super::lazer_dir().expect("lazer dir");
        for s in super::read_skins(&dir).expect("skins") {
            println!("{} ({} files) {}", s.name, s.files.len(), if s.name.to_lowercase().contains("cerkie") { s.files.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>().join(", ") } else { String::new() });
        }
    }
}

/// Where lazer stores a file.
pub fn file_path(dir: &Path, hash: &str) -> PathBuf {
    dir.join("files").join(&hash[..1]).join(&hash[..2]).join(hash)
}

/// The folder a set is copied to: named by the smallest of its file hashes, so the same set always lands in the same folder.
fn set_folder(set: &LazerSet) -> PathBuf {
    let key = set.files.iter().map(|(_, h)| h.as_str()).min().unwrap_or("none");
    std::env::temp_dir().join("skinstudio").join("lazer").join(&key[..key.len().min(16)])
}

/// The star rating lazer worked out for a difficulty that was copied out of its library (by `random_map` or `materialize_set`);
/// `None` for any other file.
pub fn stars_of(dir: &Path, osu: &Path) -> Option<f32> {
    let (folder, name) = (osu.parent()?, osu.file_name()?.to_str()?);
    if folder.parent()? != std::env::temp_dir().join("skinstudio").join("lazer") {
        return None;
    }
    let lib = library_cached(dir).ok()?;
    // (by the file and the folder: a set that is in the library twice has the same folder)
    lib.1.iter().find(|m| m.file == name && set_folder(&lib.0[m.set]) == folder).map(|m| m.stars).filter(|s| *s > 0.0)
}

/// Copy the parts of a set that the preview needs (difficulties, music, hit sounds) under their own names, and return the
/// folder.
fn materialize(dir: &Path, set: &LazerSet, all: bool) -> R<PathBuf> {
    let dest = set_folder(set);
    for (name, hash) in &set.files {
        let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !(ext == "osu" || (all && matches!(ext.as_str(), "mp3" | "ogg" | "wav"))) || name.contains("..") || hash.len() < 2 {
            continue;
        }
        let to = dest.join(name);
        let src = file_path(dir, hash);
        if to.is_file() && std::fs::metadata(&to).ok().map(|m| m.len()) == std::fs::metadata(&src).ok().map(|m| m.len()) {
            continue;
        }
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        std::fs::copy(&src, &to).map_err(|e| format!("{}: {e}", src.display()))?;
    }
    Ok(dest)
}

/// Copy a set out of the database (its difficulties, music and hit sounds under their own names) to play it; returns the folder.
pub fn materialize_set(dir: &Path, set: &LazerSet) -> R<PathBuf> {
    materialize(dir, set, true)
}

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// When the database file last changed (and its size): what the caches below are kept by.
fn db_stamp(dir: &Path) -> Option<(std::time::SystemTime, u64)> {
    std::fs::metadata(dir.join("client.realm")).ok().and_then(|m| Some((m.modified().ok()?, m.len())))
}

/// The sets with a difficulty in them, read once and kept until the database file changes (reading it is most of the time a
/// random map takes).
fn sets_with_maps(dir: &Path) -> R<std::sync::Arc<Vec<LazerSet>>> {
    use std::sync::{Arc, Mutex};
    type Cached = (PathBuf, Option<(std::time::SystemTime, u64)>, Arc<Vec<LazerSet>>);
    static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
    let stamp = db_stamp(dir);
    if let Some((d, s, sets)) = CACHE.lock().unwrap().as_ref() {
        if d == dir && *s == stamp && stamp.is_some() {
            return Ok(sets.clone());
        }
    }
    let sets: Arc<Vec<LazerSet>> = Arc::new(read_sets(dir)?.into_iter().filter(|s| s.files.iter().any(|(n, _)| n.to_lowercase().ends_with(".osu"))).collect());
    *CACHE.lock().unwrap() = Some((dir.to_path_buf(), stamp, sets.clone()));
    Ok(sets)
}

/// The library with its star ratings (`read_library`), kept the same way.
fn library_cached(dir: &Path) -> R<std::sync::Arc<(Vec<LazerSet>, Vec<LazerMap>)>> {
    use std::sync::{Arc, Mutex};
    type Cached = (PathBuf, Option<(std::time::SystemTime, u64)>, Arc<(Vec<LazerSet>, Vec<LazerMap>)>);
    static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
    let stamp = db_stamp(dir);
    if let Some((d, s, lib)) = CACHE.lock().unwrap().as_ref() {
        if d == dir && *s == stamp && stamp.is_some() {
            return Ok(lib.clone());
        }
    }
    let lib = Arc::new(read_library(dir)?);
    *CACHE.lock().unwrap() = Some((dir.to_path_buf(), stamp, lib.clone()));
    Ok(lib)
}

/// Whether a difficulty can be played in the preview: osu!standard, with sliders and a few hundred objects.
fn suitable(bm: &crate::beatmap::Beatmap) -> bool {
    bm.mode == 0 && bm.objects.len() >= 150 && bm.objects.iter().any(|o| matches!(o.kind, crate::beatmap::Kind::Slider(_)))
}

/// A random osu!standard difficulty from the lazer library, copied to a temporary folder; with `stars`, one whose star rating (as
/// lazer worked it out) is in that range.
pub fn random_map(dir: &Path, seed: u64, stars: Option<(f32, f32)>) -> R<PathBuf> {
    let mut s = seed | 1;
    if let Some((lo, hi)) = stars {
        let lib = library_cached(dir)?;
        let (sets, maps) = (&lib.0, &lib.1);
        let fit: Vec<&LazerMap> = maps.iter().filter(|m| m.stars > 0.0 && m.stars >= lo && m.stars <= hi).collect();
        if fit.is_empty() {
            return Err(format!("The osu!lazer library has no map {}.", crate::library::star_range_text(lo, hi)));
        }
        for _ in 0..300 {
            let m = fit[(xorshift(&mut s) % fit.len() as u64) as usize];
            let set = &sets[m.set];
            // the difficulty alone first, so rejected sets cost almost nothing
            let Ok(folder) = materialize(dir, set, false) else { continue };
            let f = folder.join(&m.file);
            let Ok(bm) = crate::beatmap::Beatmap::parse_file(&f) else { continue };
            if suitable(&bm) && materialize(dir, set, true).is_ok() && bm.audio_path().is_file() {
                return Ok(f);
            }
        }
        return Err(format!("No playable map {} was found in the osu!lazer library.", crate::library::star_range_text(lo, hi)));
    }
    let sets = sets_with_maps(dir)?;
    if sets.is_empty() {
        return Err("The lazer library has no beatmaps.".into());
    }
    for _ in 0..300 {
        let set = &sets[(xorshift(&mut s) % sets.len() as u64) as usize];
        let osus: Vec<&(String, String)> = set.files.iter().filter(|(n, _)| n.to_lowercase().ends_with(".osu")).collect();
        let (name, _) = osus[(xorshift(&mut s) % osus.len() as u64) as usize];
        // the difficulty alone first, so rejected sets cost almost nothing
        let Ok(folder) = materialize(dir, set, false) else { continue };
        let f = folder.join(name);
        let Ok(bm) = crate::beatmap::Beatmap::parse_file(&f) else { continue };
        if suitable(&bm) && materialize(dir, set, true).is_ok() && bm.audio_path().is_file() {
            return Ok(f);
        }
    }
    Err("No suitable map found in the lazer library.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the real database when lazer is installed on the machine running the tests.
    #[test]
    fn reads_the_local_library() {
        let Some(dir) = lazer_dir() else { return };
        let t = std::time::Instant::now();
        let sets = read_sets(&dir).unwrap();
        eprintln!("{} sets in {:?}", sets.len(), t.elapsed());
        assert!(!sets.is_empty());
        let (_, h) = &sets[sets.len() - 1].files[0];
        assert!(file_path(&dir, h).is_file());
        let t = std::time::Instant::now();
        let (_, maps) = read_library(&dir).unwrap();
        eprintln!("{} osu!standard difficulties in {:?}", maps.len(), t.elapsed());
        // nearly every map has a title, a mapper and a background (a wrong key in a big table leaves many without)
        let n = maps.len();
        eprintln!("no title {}, no creator {}, no bg {}", maps.iter().filter(|m| m.title.is_empty()).count(), maps.iter().filter(|m| m.creator.is_empty()).count(), maps.iter().filter(|m| m.background.is_none()).count());
        assert!(maps.iter().filter(|m| m.title.is_empty()).count() * 100 < n);
        assert!(maps.iter().filter(|m| m.background.is_none()).count() * 10 < n);
        assert!(!maps.is_empty());
        assert!(maps.iter().all(|m| m.file.to_lowercase().ends_with(".osu")));
        assert!(maps.iter().any(|m| !m.title.is_empty() && !m.creator.is_empty() && m.stars > 0.5 && m.stars < 20.0 && m.background.is_some()));
        // the numbers and dates song select sorts by (dates after 2007, when osu! started)
        assert!(maps.iter().filter(|m| m.date_added > 1_167_609_600).count() * 100 > n * 99);
        assert!(maps.iter().any(|m| m.date_ranked.is_some_and(|d| d > 1_167_609_600)));
        assert!(maps.iter().filter(|m| m.bpm > 20.0 && m.bpm < 1000.0 && m.length > 1000.0).count() * 10 > n * 9);
        eprintln!("played {}, ranked {}, submitted {}, with source {}", maps.iter().filter(|m| m.last_played.is_some()).count(), maps.iter().filter(|m| m.date_ranked.is_some()).count(), maps.iter().filter(|m| m.date_submitted.is_some()).count(), maps.iter().filter(|m| !m.source.is_empty()).count());
        let m = random_map(&dir, 7, None).unwrap();
        eprintln!("random map {}", m.display());
        assert!(m.is_file());
        // and one in a star range, which has that rating
        let m = random_map(&dir, 7, Some((5.0, 6.0))).unwrap();
        let name = m.file_name().unwrap().to_string_lossy().to_string();
        assert!(maps.iter().any(|d| d.file == name && (5.0..=6.0).contains(&d.stars)), "{}", m.display());
        // and its rating can be found again from the copied file
        let s = stars_of(&dir, &m);
        assert!(s.is_some_and(|s| (5.0..=6.0).contains(&s)), "{s:?} for {}", m.display());
    }
}



