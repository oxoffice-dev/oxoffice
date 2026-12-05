//! Text that is there but for a look-alike character: a no-break space for a
//! space, a curly quote, a dash or minus sign, a soft hyphen or a zero-width
//! character. Read on a failed counted replacement, to say what differs.

/// One difference between the text searched for and a match in a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LookAlike {
    /// The look-alike character.
    pub character: char,
    /// Its offset in the text, in characters; the offset of the match when
    /// the look-alike is in the text searched for.
    pub offset: usize,
    /// Whether the look-alike is in the text searched for, not in the text.
    pub in_search_text: bool,
}

/// What a look-alike character is, in words.
pub fn character_name(character: char) -> &'static str {
    name_of(character)
}

fn name_of(character: char) -> &'static str {
    match character {
        '\u{00A0}' => "no-break space",
        '\u{202F}' => "narrow no-break space",
        '\u{2000}'..='\u{200A}' | '\u{205F}' | '\u{3000}' => "space of another width",
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => "curly single quote",
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => "curly double quote",
        '\u{2212}' => "minus sign",
        '\u{2010}'..='\u{2015}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}' => "dash",
        '\u{00AD}' => "soft hyphen",
        '\u{200B}' => "zero-width space",
        '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' => "zero-width character",
        _ => "another character",
    }
}

/// The plain character a look-alike stands for: `Some(plain)` for a
/// character folded to another, `None` for one that is dropped, and
/// `Some(character)` for one that stays.
fn fold(character: char) -> Option<char> {
    match character {
        '\u{00A0}' | '\u{202F}' | '\u{2000}'..='\u{200A}' | '\u{205F}' | '\u{3000}' => Some(' '),
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => Some('\''),
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' => Some('"'),
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}' => Some('-'),
        '\u{00AD}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' => None,
        other => Some(other),
    }
}

/// The folded characters of `text`, each with its index in `text`.
fn folded(text: &str) -> Vec<(char, usize)> {
    text.chars()
        .enumerate()
        .filter_map(|(index, character)| fold(character).map(|plain| (plain, index)))
        .collect()
}

/// The places of `text` that hold `placeholder` but for look-alike
/// characters: each match that does not read as `placeholder` itself.
pub fn look_alikes_in(text: &str, placeholder: &str) -> Vec<LookAlike> {
    let wanted = folded(placeholder);
    if wanted.is_empty() {
        return Vec::new();
    }
    let have = folded(text);
    let chars: Vec<char> = text.chars().collect();
    let wanted_plain: Vec<char> = wanted.iter().map(|(plain, _)| *plain).collect();
    let mut found = Vec::new();
    let mut start = 0;
    while start + wanted.len() <= have.len() {
        let window = &have[start..start + wanted.len()];
        if window
            .iter()
            .map(|(plain, _)| *plain)
            .eq(wanted_plain.iter().copied())
        {
            let (first, last) = (window[0].1, window[wanted.len() - 1].1);
            let original: String = chars[first..=last].iter().collect();
            if original != placeholder {
                // A look-alike in the document's match, else in the searched text.
                if let Some(index) =
                    (first..=last).find(|&index| fold(chars[index]) != Some(chars[index]))
                {
                    found.push(LookAlike {
                        character: chars[index],
                        offset: index,
                        in_search_text: false,
                    });
                } else if let Some(special) = placeholder
                    .chars()
                    .find(|character| fold(*character) != Some(*character))
                {
                    found.push(LookAlike {
                        character: special,
                        offset: first,
                        in_search_text: true,
                    });
                }
            }
            start += wanted.len();
        } else {
            start += 1;
        }
    }
    found
}
