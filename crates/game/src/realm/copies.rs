//! The names of lazer's maps and skins, where their files are read, and copies of its skins as folders of their own.
use super::*;

/// The stamp that marks a skin's copy in `dest` complete.
pub fn skin_copied_stamp(dest: &Path) -> PathBuf {
    dest.join(".skin-studio-copied")
}

/// Whether a skin's copy in `dest` is complete: it has its stamp, and, unless it was edited (it has a `.skin-studio-backup`: an edit
/// such as a mix may take files out on purpose), every file of the skin. (Something else may empty the folder and leave the stamp, as
/// Windows' cleanup did when the copies were in the temporary folder.)
pub fn skin_copied(dir: &Path, skin: &LazerSkin, dest: &Path) -> bool {
    skin_copied_stamp(dest).is_file() && (dest.join(".skin-studio-backup").is_dir() || skin_copy_jobs(dir, skin, dest).iter().all(|(_, to)| to.exists()))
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

/// Where lazer stores a file.
pub fn file_path(dir: &Path, hash: &str) -> PathBuf {
    dir.join("files").join(&hash[..1]).join(&hash[..2]).join(hash)
}

/// The prefixes of the names of a difficulty and of a skin of lazer's database (`map_path`, `skin_path`).
const MAP: &str = "lazer:";
const SKIN: &str = "lazer-skin:";

/// What the files of a map or a skin are read from: a folder, or lazer's file store.
#[derive(Clone, Debug)]
pub enum Files {
    Dir(PathBuf),
    /// A set or a skin of lazer's database: its name (`map_path`'s set, `skin_path`), and its files where lazer keeps them, by `file_key`.
    Lazer(PathBuf, std::sync::Arc<HashMap<String, PathBuf>>),
}

impl Default for Files {
    fn default() -> Files {
        Files::Dir(PathBuf::new())
    }
}

impl Files {
    /// The folder, or the name of the set or the skin.
    pub fn root(&self) -> &Path {
        match self {
            Files::Dir(d) | Files::Lazer(d, _) => d,
        }
    }

    /// Where the file `name` is. A file a set of lazer's does not have is given under the set's name, where it is never found.
    pub fn get(&self, name: &str) -> PathBuf {
        match self {
            Files::Dir(d) => d.join(name),
            Files::Lazer(set, files) => files.get(&file_key(name)).cloned().unwrap_or_else(|| set.join(name)),
        }
    }
}

/// The set of a difficulty of lazer's library, named for its smallest file hash, so a set always has the same name.
pub(super) fn set_key(set: &LazerSet) -> String {
    let key = set.files.iter().map(|(_, h)| h.as_str()).min().unwrap_or("none");
    key[..key.len().min(16)].to_string()
}

/// A skin of lazer's database: its name and a hash of its files, so a changed skin gets a name of its own.
pub(super) fn skin_key(skin: &LazerSkin) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut files = skin.files.clone();
    files.sort();
    files.hash(&mut h);
    let safe: String = skin.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).take(40).collect();
    format!("{}-{:08x}", safe.trim(), h.finish() as u32)
}

/// What a difficulty of lazer's library is called in the settings, the map list and a session: `lazer:<set>/<file>`. Its files are
/// read where lazer keeps them (`set_files`).
pub fn map_path(set: &LazerSet, file: &str) -> PathBuf {
    PathBuf::from(format!("{MAP}{}/{file}", set_key(set)))
}

/// The set and the file a `map_path` names.
pub(super) fn split_map(osu: &Path) -> Option<(&str, &str)> {
    osu.to_str()?.strip_prefix(MAP)?.split_once('/')
}

/// What a skin of lazer's database is called in the settings and the skin lists: `lazer-skin:<skin>` (`skin_files`).
pub fn skin_path(skin: &LazerSkin) -> PathBuf {
    PathBuf::from(format!("{SKIN}{}", skin_key(skin)))
}

/// Where the skin editor and the mixer copy a skin of lazer's database (`skin_path`) to work on it. `None` for any other path.
pub fn skin_copy_dir(path: &Path) -> Option<PathBuf> {
    let key = path.to_str()?.strip_prefix(SKIN)?;
    Some(crate::work_dir().join("lazer-skins").join(key))
}

/// The name a file is looked up by: lowercase, with forward slashes.
pub fn file_key(name: &str) -> String {
    name.replace('\\', "/").to_lowercase()
}

fn lazer_files(dir: &Path, files: &[(String, String)]) -> HashMap<String, PathBuf> {
    files.iter().filter(|(n, h)| !n.contains("..") && h.len() >= 2).map(|(n, h)| (file_key(n), file_path(dir, h))).collect()
}

/// The files of the set of a difficulty of lazer's library (`map_path`). `None` for any other file.
pub fn set_files(osu: &Path) -> Option<Files> {
    let (key, _) = split_map(osu)?;
    let dir = lazer_dir()?;
    let lib = library(&dir).ok()?;
    let set = lib.set_in(key)?;
    Some(Files::Lazer(PathBuf::from(format!("{MAP}{key}")), std::sync::Arc::new(lazer_files(&dir, &set.files))))
}

/// The files of a skin of lazer's database (`skin_path`): its copy once the skin editor or the mixer copied it out (a copy with
/// `skin_copied_stamp` is a folder like any other), else where lazer keeps them. `None` for any other path.
pub fn skin_files(path: &Path) -> Option<Files> {
    let copy = skin_copy_dir(path)?;
    if skin_copied_stamp(&copy).is_file() {
        return Some(Files::Dir(copy));
    }
    let dir = lazer_dir()?;
    let lib = library(&dir).ok()?;
    let skin = lib.skin_in(&folder_name(&copy))?;
    Some(Files::Lazer(path.to_path_buf(), std::sync::Arc::new(lazer_files(&dir, &skin.files))))
}

/// The name earlier versions gave a difficulty or a skin of lazer's database, a folder that stood for its set or for it
/// (`<work>/lazer/<set>/<file>`, `<work>/lazer-skins/<skin>`), as it is called now (`map_path`, `skin_path`). `None` for any other path.
pub fn migrate_path(path: &str) -> Option<String> {
    let rest = Path::new(path).strip_prefix(crate::work_dir()).ok()?;
    let parts: Vec<String> = rest.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    match parts.as_slice() {
        [d, set, file] if d == "lazer" => Some(format!("{MAP}{set}/{file}")),
        [d, skin] if d == "lazer-skins" => Some(format!("{SKIN}{skin}")),
        _ => None,
    }
}

/// What lazer knows of a difficulty of its library (`map_path`): its star rating (when worked out), and the offset lazer adds to its
/// clock for it, in ms: minus the set's online offset, plus the player's own offset of the difficulty (`FramedBeatmapClock`). `None`
/// for any other file.
pub fn lazer_map_of(dir: &Path, osu: &Path) -> Option<(Option<f32>, f32)> {
    let (key, name) = split_map(osu)?;
    let lib = library(dir).ok()?;
    // (by the file and the set: a set that is in the library twice has the same name)
    let m = lib.maps.iter().find(|m| m.file == name && set_key(&lib.sets[m.set]) == key)?;
    Some(((m.stars > 0.0).then_some(m.stars), -m.online_offset + m.user_offset))
}

/// The copies of lazer's maps and skins that earlier versions made to play them, now that they are read where lazer keeps them: the
/// maps' all go (nothing is ever written to them); a skin's only when it is exactly as it came out of lazer (no file changed, added or
/// taken out, and no backup of an edit), as an edited copy is the player's work, and only one made `before` (not one the skin editor is
/// making now). Done once (a mark in the work folder says so).
pub fn drop_old_copies(before: std::time::SystemTime) {
    let work = crate::work_dir();
    let mark = work.join(".old-copies-dropped");
    if mark.exists() {
        return;
    }
    let maps = work.join("lazer");
    if maps.is_dir() {
        let _ = std::fs::remove_dir_all(&maps);
    }
    let Some(dir) = lazer_dir() else { return };
    let Ok(lib) = library(&dir) else { return };
    for e in std::fs::read_dir(work.join("lazer-skins")).into_iter().flatten().flatten() {
        let folder = e.path();
        let made = std::fs::metadata(skin_copied_stamp(&folder)).and_then(|m| m.modified()).ok();
        if folder.join(".skin-studio-backup").exists() || made.is_none_or(|t| t >= before) {
            continue;
        }
        let Some(skin) = lib.skin_in(&folder_name(&folder)) else { continue };
        let want: HashMap<String, u64> = skin.files.iter().map(|(name, hash)| (file_key(name), std::fs::metadata(file_path(&dir, hash)).map(|m| m.len()).unwrap_or(u64::MAX))).collect();
        let mut found: Vec<(String, u64)> = Vec::new();
        let mut stack = vec![folder.clone()];
        while let Some(d) = stack.pop() {
            for f in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = f.path();
                if f.file_type().is_ok_and(|t| t.is_dir()) {
                    stack.push(p);
                } else if let Ok(rel) = p.strip_prefix(&folder) {
                    found.push((file_key(&rel.to_string_lossy()), f.metadata().map(|m| m.len()).unwrap_or(0)));
                }
            }
        }
        let stamp = file_key(&folder_name(&skin_copied_stamp(&folder)));
        if found.iter().filter(|(n, _)| *n != stamp).all(|(n, len)| want.get(n) == Some(len)) {
            let _ = std::fs::remove_dir_all(&folder);
        }
    }
    let _ = std::fs::write(&mark, b"");
}
