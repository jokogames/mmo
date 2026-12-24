//! French or English, picked once at start: the choice made with the FR/EN switch of jokogames.com
//! (its `locale` cookie, shared by every page of the site) or `--lang fr|en`, then the browser's or
//! the system's language. Anything other than French gets English.

use std::sync::OnceLock;

static FRENCH: OnceLock<bool> = OnceLock::new();

pub fn french() -> bool {
    *FRENCH.get_or_init(detect)
}

/// The text in the player's language.
pub fn t(en: &'static str, fr: &'static str) -> &'static str {
    if french() { fr } else { en }
}

/// `Some(true)` for French, `Some(false)` for English, `None` for anything else.
fn pick(tag: &str) -> Option<bool> {
    let tag = tag.trim().to_ascii_lowercase();
    if tag.starts_with("fr") {
        Some(true)
    } else if tag.starts_with("en") {
        Some(false)
    } else {
        None
    }
}

#[cfg(target_arch = "wasm32")]
fn detect() -> bool {
    use web_sys::wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else {
        return false;
    };
    let cookies = window
        .document()
        .and_then(|d| d.dyn_into::<web_sys::HtmlDocument>().ok())
        .and_then(|d| d.cookie().ok())
        .unwrap_or_default();
    let chosen = cookies
        .split(';')
        .find_map(|part| part.trim().strip_prefix("locale="))
        .and_then(pick);
    chosen
        .or_else(|| window.navigator().language().as_deref().and_then(pick))
        .unwrap_or(false)
}

#[cfg(target_os = "android")]
fn detect() -> bool {
    crate::phone::language()
        .as_deref()
        .and_then(pick)
        .unwrap_or(false)
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn detect() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let chosen = args
        .iter()
        .position(|a| a == "--lang")
        .and_then(|i| args.get(i + 1))
        .and_then(|lang| pick(lang));
    chosen
        .or_else(|| sys_locale::get_locale().as_deref().and_then(pick))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn tags() {
        assert_eq!(pick("fr-FR"), Some(true));
        assert_eq!(pick("FR"), Some(true));
        assert_eq!(pick("en-US"), Some(false));
        assert_eq!(pick("de-DE"), None);
    }
}
