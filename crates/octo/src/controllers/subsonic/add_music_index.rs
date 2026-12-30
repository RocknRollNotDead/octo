//! Which songs the music folder already has, by their tags, for uploads. Tags are read once and
//! remembered until the file's size or time changes.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use lofty::file::TaggedFileExt;
use lofty::tag::Accessor;
use octo_core::common::layout::is_audio_name;

/// Artist, album, title, disc and track. The numbers keep two "Intro"s of one album apart.
pub type Key = (String, String, String, u32, u32);

type Seen = HashMap<PathBuf, (Option<SystemTime>, u64, Option<Key>)>;

/// The song a file's tags name; `None` without an artist and a title.
pub fn key_of(path: &Path) -> Option<Key> {
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let clean = |value: &str| value.trim().to_lowercase();
    let artist = clean(&tag.artist()?);
    let title = clean(&tag.title()?);
    let album = tag.album().map(|album| clean(&album)).unwrap_or_default();
    (!artist.is_empty() && !title.is_empty()).then(|| {
        let disc = tag.disk().unwrap_or(1);
        (artist, album, title, disc, tag.track().unwrap_or(0))
    })
}

/// Every file under `dir`, links left alone; hidden names too when `hidden` is set.
pub fn files(dir: &Path, hidden: bool) -> Vec<(PathBuf, fs::Metadata)> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            if !hidden && entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            // Of the link itself, not of what it points to.
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                folders.push(entry.path());
            } else if meta.is_file() {
                found.push((entry.path(), meta));
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// The songs under `root` by what their tags name.
pub fn songs(root: &Path) -> HashMap<Key, Vec<PathBuf>> {
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let mut guard = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let seen = guard.get_or_insert_with(Seen::new);
    let mut songs: HashMap<Key, Vec<PathBuf>> = HashMap::new();
    for (path, meta) in files(root, false) {
        if !is_audio_name(&path.to_string_lossy()) {
            continue;
        }
        let stamp = (meta.modified().ok(), meta.len());
        let known = seen
            .get(&path)
            .filter(|known| (known.0, known.1) == stamp)
            .map(|known| known.2.clone());
        let key = known.unwrap_or_else(|| {
            let key = key_of(&path);
            seen.insert(path.clone(), (stamp.0, stamp.1, key.clone()));
            key
        });
        if let Some(key) = key {
            songs.entry(key).or_default().push(path);
        }
    }
    songs
}
