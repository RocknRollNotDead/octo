//! Reading a pasted YouTube link and a video's title. Std only.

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
}
