//! Repairs Windows-1251 tags that were read as Latin-1 (`Ïåñíÿ` for `Песня`). Only the read is
//! changed; the user's files are never written.

use super::Tags;

/// Windows-1251 0x80..=0xBF. 0x98 is unassigned and stays as it is.
const CP1251: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{98}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕї";

/// What Windows-1252 puts at 0x80..=0x9F (RIFF INFO text is read that way).
const CP1252: [(char, u8); 27] = [
    ('€', 0x80),
    ('‚', 0x82),
    ('ƒ', 0x83),
    ('„', 0x84),
    ('…', 0x85),
    ('†', 0x86),
    ('‡', 0x87),
    ('ˆ', 0x88),
    ('‰', 0x89),
    ('Š', 0x8a),
    ('‹', 0x8b),
    ('Œ', 0x8c),
    ('Ž', 0x8e),
    ('‘', 0x91),
    ('’', 0x92),
    ('“', 0x93),
    ('”', 0x94),
    ('•', 0x95),
    ('–', 0x96),
    ('—', 0x97),
    ('˜', 0x98),
    ('™', 0x99),
    ('š', 0x9a),
    ('›', 0x9b),
    ('œ', 0x9c),
    ('ž', 0x9e),
    ('Ÿ', 0x9f),
];

fn byte_of(c: char) -> Option<u8> {
    u8::try_from(c)
        .ok()
        .or_else(|| CP1252.iter().find(|(x, _)| *x == c).map(|(_, b)| *b))
}

fn high_letter(c: char) -> bool {
    matches!(c, '\u{c0}'..='\u{ff}') && !matches!(c, '×' | '÷')
}

fn fits(value: &str) -> bool {
    value.chars().all(|c| byte_of(c).is_some())
}

/// A Cyrillic word turns into accented letters only, while Western words mix them with ASCII
/// (`Motörhead`, `Sigur Rós`).
fn mixes(value: &str) -> bool {
    value
        .split(|c: char| !(c.is_ascii_alphabetic() || high_letter(c)))
        .any(|word| word.chars().any(high_letter) && word.chars().any(|c| c.is_ascii_alphabetic()))
}

/// Sure on its own: three such letters in a row and no mixed word.
fn is_certain(value: &str) -> bool {
    let mut run = 0;
    let has_run = value.chars().any(|c| {
        run = if high_letter(c) { run + 1 } else { 0 };
        run >= 3
    });
    has_run && fits(value) && !mixes(value)
}

fn decode(value: &str) -> String {
    value
        .chars()
        .map(|c| match byte_of(c) {
            Some(b @ 0xc0..) => char::from_u32(0x410 + u32::from(b - 0xc0)).unwrap_or(c),
            Some(b @ 0x80..) => CP1251.chars().nth(usize::from(b - 0x80)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// Repairs one file's tags. Once any value is certainly broken, the file's short ones (`Ìû`) are
/// repaired too.
pub(super) fn repair(tags: &mut Tags, raw: &mut Tags) {
    let broken = tags.values().chain(raw.values()).flatten().any(|v| is_certain(v));
    if !broken {
        return;
    }
    for value in tags.values_mut().chain(raw.values_mut()).flatten() {
        if value.chars().any(high_letter) && fits(value) && !mixes(value) {
            *value = decode(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repaired(values: &[&str]) -> Vec<String> {
        let mut tags = Tags::new();
        tags.insert("T".into(), values.iter().map(|v| (*v).to_owned()).collect());
        repair(&mut tags, &mut Tags::new());
        tags.remove("T").unwrap_or_default()
    }

    #[test]
    fn repairs_cp1251_read_as_latin1() {
        assert_eq!(
            repaired(&["Ïðåäâàðèòåëüíûå Ëàñêè", "Ìû", "Ïåñíÿ (Remix)", "¨ëêà"]),
            ["Предварительные Ласки", "Мы", "Песня (Remix)", "Ёлка"]
        );
    }

    #[test]
    fn leaves_western_and_cyrillic_text_alone() {
        let values = [
            "Beyoncé",
            "Motörhead",
            "Sigur Rós",
            "Été",
            "Mylène",
            "Кино",
            "2 × 2",
        ];
        for value in values {
            assert_eq!(repaired(&[value]), [value]);
        }
        assert_eq!(repaired(&["Ëàñêè", "Beyoncé"]), ["Ласки", "Beyoncé"]);
    }
}
