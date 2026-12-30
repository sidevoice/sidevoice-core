//! What a device may be called, the same when it pairs and when it is renamed.

const MAX_NAME: usize = 60;

/// `text` as a device's name: trimmed with its inner whitespace collapsed, then 1 to 60 characters, none of them a
/// control or a bidirectional embedding, override or isolate, and at least one visible. `None` if it is not one.
pub fn device_name(text: &str) -> Option<String> {
    let name = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let allowed = (1..=MAX_NAME).contains(&name.chars().count())
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        && name.chars().any(|c| !c.is_whitespace() && !invisible(c));
    allowed.then_some(name)
}

/// Whether `c` draws nothing: a zero-width, joiner, filler or other format character. Allowed
/// inside a name, as joiners are in many scripts and emoji, but not as all of it.
fn invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{2800}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
        | '\u{FFA0}' | '\u{FFF9}'..='\u{FFFB}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}')
}

/// The name a pairing device gave itself, cut to the length allowed; none when it is not one a rename would take.
pub(super) fn given_name(text: &str) -> Option<String> {
    let name = text.split_whitespace().collect::<Vec<_>>().join(" ");
    device_name(&name.chars().take(MAX_NAME).collect::<String>())
}
