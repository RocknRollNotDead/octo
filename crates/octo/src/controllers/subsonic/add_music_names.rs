//! Reading a pasted YouTube link, a video's title and the paths of uploaded files. Std only.

/// The video id of a youtube.com, music.youtube.com or youtu.be link.
pub fn video_id(link: &str) -> Option<&str> {
    let link = link.trim();
    let link = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))
        .unwrap_or(link);
    let (host, rest) = link.split_once('/')?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let id = match host {
        "youtu.be" => rest,
        "youtube.com" | "m.youtube.com" | "music.youtube.com" => {
            if let Some(query) = rest.strip_prefix("watch?") {
                query.split('&').find_map(|pair| pair.strip_prefix("v="))?
            } else {
                rest.strip_prefix("shorts/")
                    .or_else(|| rest.strip_prefix("live/"))?
            }
        }
        _ => return None,
    };
    let id = id.split(['?', '&', '#', '/']).next()?;
    let valid = id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    valid.then_some(id)
}

/// Drops `(Official Video)`, `[клип]` and the like; other brackets stay.
fn without_labels(title: &str) -> String {
    const LABELS: [&str; 8] = [
        "official",
        "video",
        "audio",
        "lyric",
        "visualizer",
        "клип",
        "премьера",
        "mood",
    ];
    let mut kept = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') { ')' } else { ']' };
        let Some(end) = rest[open..].find(close).map(|i| open + i + 1) else {
            break;
        };
        let inside = rest[open..end].to_lowercase();
        kept.push_str(&rest[..open]);
        if !LABELS.iter().any(|label| inside.contains(label)) {
            kept.push_str(&rest[open..end]);
        }
        rest = &rest[end..];
    }
    kept.push_str(rest);
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Artist and song from a video's title, else from its channel.
pub fn guess(video_title: &str, channel: &str) -> (String, String) {
    let title = without_labels(video_title);
    for dash in [" - ", " – ", " — "] {
        if let Some((artist, song)) = title.split_once(dash) {
            return (artist.trim().to_owned(), song.trim().to_owned());
        }
    }
    let artist = channel.strip_suffix(" - Topic").unwrap_or(channel);
    (artist.trim().to_owned(), title)
}

/// The folders and file name of an uploaded path; `None` when it is absolute, climbs with `..`,
/// or has a hidden part (`.DS_Store`, `__MACOSX` and the like).
pub fn parts(path: &str) -> Option<Vec<&str>> {
    let drive = path.as_bytes().get(1) == Some(&b':');
    if path.starts_with(['/', '\\']) || drive {
        return None;
    }
    let mut kept = Vec::new();
    for part in path.split(['/', '\\']) {
        match part.trim() {
            "" | "." => {}
            "__MACOSX" => return None,
            part if part.starts_with('.') && !part.starts_with("...") => return None,
            part => kept.push(part),
        }
    }
    (!kept.is_empty()).then_some(kept)
}

/// Whether a file name is a cover picture.
pub fn is_cover(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| {
        ["jpg", "jpeg", "png", "webp", "gif"]
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
    })
}

/// A name inside a zip: UTF-8, else cp866 (what Windows writes with a Russian locale).
pub fn zip_name(raw: &[u8]) -> String {
    if let Ok(name) = std::str::from_utf8(raw) {
        return name.to_owned();
    }
    raw.iter()
        .map(|&byte| {
            let code = u32::from(byte);
            let letter = match byte {
                0x00..=0x7f => code,
                // А..Я, а..п
                0x80..=0xaf => 0x410 + code - 0x80,
                // р..я
                0xe0..=0xef => 0x440 + code - 0xe0,
                0xf0 => 0x401,
                0xf1 => 0x451,
                0xfc => 0x2116,
                _ => u32::from('_'),
            };
            char::from_u32(letter).unwrap_or('_')
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_links() {
        for link in [
            "https://www.youtube.com/watch?v=abcDEF12_-3&t=4",
            "https://youtu.be/abcDEF12_-3?si=x",
            "music.youtube.com/watch?list=a&v=abcDEF12_-3",
            "https://youtube.com/shorts/abcDEF12_-3",
        ] {
            assert_eq!(video_id(link), Some("abcDEF12_-3"), "{link}");
        }
        assert_eq!(video_id("https://example.com/watch?v=abcDEF12_-3"), None);
        assert_eq!(video_id("https://youtu.be/short"), None);
    }

    #[test]
    fn guesses_names() {
        let pair = |a: &str, s: &str| (a.to_owned(), s.to_owned());
        assert_eq!(
            guess("кис-кис — харакири (Official Video)", "x"),
            pair("кис-кис", "харакири")
        );
        assert_eq!(
            guess("Song (Live) [клип]", "Band - Topic"),
            pair("Band", "Song (Live)")
        );
    }

    #[test]
    fn keeps_folders_and_refuses_climbing() {
        assert_eq!(parts("A/B/c.mp3"), Some(vec!["A", "B", "c.mp3"]));
        assert_eq!(parts("A\\c.mp3"), Some(vec!["A", "c.mp3"]));
        for bad in [
            "../c.mp3",
            "A/../../c.mp3",
            "/etc/c.mp3",
            "C:\\c.mp3",
            "__MACOSX/c.mp3",
            "A/._c.mp3",
            "",
        ] {
            assert_eq!(parts(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_zip_names() {
        assert_eq!(zip_name("Кино/a.mp3".as_bytes()), "Кино/a.mp3");
        // "Кино Ёж" in cp866
        assert_eq!(zip_name(&[0x8a, 0xa8, 0xad, 0xae, b' ', 0xf0, 0xa6]), "Кино Ёж");
        assert!(is_cover("Folder.JPG"));
        assert!(!is_cover("notes.txt"));
    }
}
