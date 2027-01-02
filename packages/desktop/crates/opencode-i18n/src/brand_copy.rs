use std::borrow::Cow;

/// Brands catalog templates before interpolation, so user-supplied values and URLs stay intact.
pub fn arc_copy<'a>(key: &str, text: &'a str) -> Cow<'a, str> {
    let brand = if key.starts_with("provider.connect.opencode") {
        "Anomaly"
    } else {
        "ARC"
    };
    if !["OpenCode", "Opencode", "OPENCODE", "ОпенКод"].iter().any(|name| text.contains(name)) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text
        .replace("OpenCode Zen", "Anomaly Zen")
        .replace("OpenCode Go", "Anomaly Go")
        .replace("OpenCode Console", "Anomaly Console")
        .replace("OpenCode (Rune)", brand)
        .replace("OpenCode Desktop", brand)
        .replace("OpenCode", brand)
        .replace("Opencode", brand)
        .replace("OPENCODE ", &format!("{brand} "))
        .replace("ОпенКод", brand))
}
