//! Which songs the music folder already has, for uploads: the same album and the same name. Tags
//! are read once and remembered until the file's size or time changes.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use lofty::file::TaggedFileExt;
use lofty::tag::Accessor;
use octo_core::common::layout::is_audio_name;

type Seen = HashMap<PathBuf, (Option<SystemTime>, u64, Song)>;

/// What a song is compared by.
#[derive(Clone, Debug, Default)]
pub struct Song {
    /// From the tag and from the folder; either one may agree.
    albums: Vec<String>,
    /// The tag's title, or else the file's name.
    name: String,
    /// The file's name after `Artist - `.
    short: Option<String>,
    tagged: bool,
}

impl Song {
    pub fn same(&self, other: &Self) -> bool {
        let name = self.name == other.name
            || self.short.as_ref() == Some(&other.name)
            || other.short.as_ref() == Some(&self.name);
        name && self.albums.iter().any(|a| other.albums.contains(a))
    }

    /// Whether the tags of both name two different songs.
    pub fn differs(&self, other: &Self) -> bool {
        self.tagged && other.tagged && self.name != other.name
    }
}

/// Lower case, `ё` as `е`, and only letters and digits, one space apart.
fn plain(text: &str) -> String {
    let text = text.to_lowercase().replace('ё', "е");
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

/// An album's name without the year before or after it.
fn album_name(text: &str) -> String {
    let plain = plain(text);
    let mut words: Vec<&str> = plain.split(' ').collect();
    let year = |word: &&str| {
        word.len() == 4
            && (word.starts_with("19") || word.starts_with("20"))
            && word.chars().all(|c| c.is_ascii_digit())
    };
    if words.len() > 1 && words.first().is_some_and(year) {
        words.remove(0);
    }
    if words.len() > 1 && words.last().is_some_and(year) {
        words.pop();
    }
    words.join(" ")
}

/// A title without `(feat. …)`.
fn title_name(text: &str) -> String {
    let text = text.to_lowercase();
    let cut = ["(feat", "(ft.", "[feat"]
        .iter()
        .filter_map(|mark| text.find(mark))
        .min();
    plain(&text[..cut.unwrap_or(text.len())])
}

/// A file's name without its extension and a leading track number.
fn stem_of(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let stem = stem.replace('_', " ");
    let digits = stem.chars().take_while(char::is_ascii_digit).count();
    let rest = &stem[digits..];
    // "01 Song", "1. Song" and "1 - Song", but not "32 мая" or "1000 детей".
    let numbered = (1..=3).contains(&digits)
        && (rest.starts_with('.')
            || rest.starts_with(" - ")
            || (stem.starts_with('0') && rest.starts_with(' ')));
    if !numbered {
        return stem;
    }
    let rest = rest.trim_start_matches([' ', '.', '-']);
    if rest.is_empty() { stem } else { rest.to_owned() }
}

/// A folder that only sorts the files of an album, such as `mp3` or `CD2`.
fn sorts(folder: &str) -> bool {
    let name = plain(folder);
    let last = name.rsplit(' ').next().unwrap_or_default();
    let disc = ["cd", "disc", "disk", "диск"].iter().any(|word| {
        name.strip_prefix(word)
            .is_some_and(|n| n.trim().parse::<u8>().is_ok())
    });
    disc || ["mp3", "flac", "wav", "m4a", "ogg"].contains(&last)
}

/// What `path`, a file under the music folder or in an upload, is compared by; its tags are
/// read from `file`.
pub fn song_of(path: &Path, file: &Path) -> Song {
    let tagged = lofty::read_from_path(file).ok();
    let tag = tagged
        .as_ref()
        .and_then(|t| t.primary_tag().or_else(|| t.first_tag()));
    let title = tag.and_then(|tag| tag.title()).map(|t| title_name(&t));
    let title = title.filter(|title| !title.is_empty());
    let album = tag.and_then(|tag| tag.album()).map(|a| album_name(&a));
    let folder = path
        .ancestors()
        .skip(1)
        .filter_map(|p| p.file_name())
        .map(|name| name.to_string_lossy())
        .find(|name| !sorts(name))
        .map(|name| album_name(&name));
    let albums = [album, folder]
        .into_iter()
        .flatten()
        .filter(|a| !a.is_empty())
        .collect();
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let stem = stem_of(&file);
    let short = stem.split_once(" - ").map(|(_, rest)| title_name(rest));
    Song {
        albums,
        tagged: title.is_some(),
        short: short.filter(|_| title.is_none()),
        name: title.unwrap_or_else(|| title_name(&stem)),
    }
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

/// The songs under `root`.
pub fn songs(root: &Path) -> Vec<(Song, PathBuf)> {
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let mut guard = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let seen = guard.get_or_insert_with(Seen::new);
    let mut songs = Vec::new();
    for (path, meta) in files(root, false) {
        if !is_audio_name(&path.to_string_lossy()) {
            continue;
        }
        let stamp = (meta.modified().ok(), meta.len());
        let known = seen
            .get(&path)
            .filter(|known| (known.0, known.1) == stamp)
            .map(|known| known.2.clone());
        let song = known.unwrap_or_else(|| {
            let song = song_of(path.strip_prefix(root).unwrap_or(&path), &path);
            seen.insert(path.clone(), (stamp.0, stamp.1, song.clone()));
            song
        });
        songs.push((song, path));
    }
    songs
}
