//! Game logic for the live map preview: beatmaps, slider geometry, skins and the gameplay scene.
pub mod argon;
pub mod beatmap;
pub mod hitsound;
pub mod lazer_legacy;
pub mod library;
pub mod path;
pub mod realm;
pub mod scene;
mod scene_argon;
mod scene_argon2;
mod scene_spinner;
pub mod spinner;
pub mod skin;

/// Where Skin Studio keeps its working copies (skins copied out of osu!lazer, unpacked .osk and .osz, maps): `%LOCALAPPDATA%\skin-studio`
/// on Windows, `$XDG_CACHE_HOME/skin-studio` (`~/.cache/skin-studio`) elsewhere. Not the temporary folder: Windows' cleanup empties
/// that of files with old dates, and a copy keeps the dates of the files it was copied from (it once emptied a skin's copy and left
/// its "copied" stamp, so the preview played an empty skin). Edits made to a copy live there too.
pub fn work_dir() -> std::path::PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)
    } else {
        std::env::var_os("XDG_CACHE_HOME").map(std::path::PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))
    };
    base.map(|b| b.join("skin-studio")).unwrap_or_else(|| std::env::temp_dir().join("skinstudio"))
}

/// Moves the working copies from where older versions kept them (`%TEMP%\skinstudio`) to `work_dir`, once: a folder already in the
/// new place stays, and what cannot be moved is left where it was.
pub fn move_old_work_dir() {
    let (old, new) = (std::env::temp_dir().join("skinstudio"), work_dir());
    if old == new || !old.is_dir() {
        return;
    }
    let _ = std::fs::create_dir_all(&new);
    for e in std::fs::read_dir(&old).into_iter().flatten().flatten() {
        let to = new.join(e.file_name());
        if !to.exists() {
            let _ = std::fs::rename(e.path(), &to);
        }
    }
    let _ = std::fs::remove_dir(&old);
}
