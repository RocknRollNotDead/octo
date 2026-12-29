//! Names for a song with no artist tag, from its title or file name (`Artist - Title`), else its
//! `Artist/Album` folders.

use super::clean::Tags;
use crate::ids::TagLookup;
use crate::path::LibPath;

/// `Artist - Title`, after any track number (`03 - `, `03. `).
fn split(name: &str) -> (Option<&str>, &str) {
    let rest = name.trim_start_matches(|c: char| c.is_ascii_digit());
    let numbered = [" - ", ". ", ") "]
        .iter()
        .find_map(|mark| rest.strip_prefix(mark));
    let name = match numbered {
        Some(after) if rest.len() < name.len() => after,
        _ => name,
    };
    for dash in [" - ", " – ", " — "] {
        if let Some((artist, title)) = name.split_once(dash) {
            let (artist, title) = (artist.trim(), title.trim());
            if !artist.is_empty() && !title.is_empty() {
                return (Some(artist), title);
            }
        }
    }
    (None, name)
}

fn set(tags: &mut Tags, key: &str, value: &str) {
    tags.insert(key.to_owned(), vec![value.to_owned()]);
}

/// Leaves a song that names an artist as it is.
pub(super) fn fill(tags: &mut Tags, path: &LibPath) {
    let named = ["artist", "artists", "albumartist", "albumartists"]
        .iter()
        .any(|key| !tags.first(key).is_empty());
    if named {
        return;
    }
    let folders: Vec<String> = path
        .components()
        .map(|part| String::from_utf8_lossy(part).into_owned())
        .collect();
    let folders = &folders[..folders.len().saturating_sub(1)];

    let title = tags.first("title").to_owned();
    let name = if title.is_empty() {
        String::from_utf8_lossy(path.go_base_name()).into_owned()
    } else {
        title
    };
    // `Some_Artist_-_Title` from a download site: underscores stand for the spaces.
    let spaced = !name.contains(' ') && name.contains('_');
    let name = if spaced { name.replace('_', " ") } else { name };
    let (artist, rest) = split(&name);
    // Artist/Album/file, or Artist/file.
    let folder_artist = match folders {
        [.., artist, _] => Some(artist.as_str()),
        [artist] => Some(artist.as_str()),
        [] => None,
    };
    if let Some(artist) = artist {
        set(tags, "artist", artist);
        set(tags, "title", rest);
    } else {
        if let Some(artist) = folder_artist {
            set(tags, "artist", artist);
        }
        if spaced {
            set(tags, "title", rest);
        }
    }
    if tags.first("album").is_empty()
        && let [.., _, album] = folders
    {
        set(tags, "album", album);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn filled(path: &str, title: &str) -> [String; 3] {
        let mut tags = Tags::new();
        if !title.is_empty() {
            set(&mut tags, "title", title);
        }
        fill(&mut tags, &LibPath::from_os(OsStr::new(path)));
        ["artist", "title", "album"].map(|key| tags.first(key).to_owned())
    }

    #[test]
    fn title_then_file_then_folders() {
        assert_eq!(
            filled("x.mp3", "Кино - Пачка сигарет"),
            ["Кино", "Пачка сигарет", ""]
        );
        assert_eq!(filled("03. Кино - Кукушка.mp3", ""), ["Кино", "Кукушка", ""]);
        assert_eq!(
            filled("Кино/Чёрный альбом/Кукушка.mp3", ""),
            ["Кино", "", "Чёрный альбом"]
        );
        assert_eq!(filled("Кино/Кукушка.mp3", ""), ["Кино", "", ""]);
        assert_eq!(filled("Кукушка.mp3", ""), ["", "", ""]);
    }

    #[test]
    fn underscores_read_as_spaces() {
        assert_eq!(
            filled("Vladimir_Kotlyarov_-_Myortvyj_sezon.mp3", ""),
            ["Vladimir Kotlyarov", "Myortvyj sezon", ""]
        );
        assert_eq!(filled("Some_song.mp3", ""), ["", "Some song", ""]);
    }

    #[test]
    fn a_named_artist_is_left_alone() {
        let mut tags = Tags::new();
        set(&mut tags, "artist", "A");
        set(&mut tags, "title", "B - C");
        let before = tags.clone();
        fill(&mut tags, &LibPath::from_os(OsStr::new("D/E/f.mp3")));
        assert_eq!(tags, before);
    }
}
