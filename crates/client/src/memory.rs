//! What the game remembers on the player's own machine: the name they last came aboard under (the
//! server knows a player by their name, so this is what brings them back where they were), and what
//! they want to hear.

use std::sync::atomic::{AtomicBool, Ordering};

use mmo_protocol::is_valid_name;

/// Off in captures: a test run neither reads the player's name nor changes it.
static ON: AtomicBool = AtomicBool::new(true);

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn turn_off() {
    ON.store(false, Ordering::Relaxed);
}

/// The name last used, if there is one.
pub fn name() -> Option<String> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    let name = read("name")?.trim().to_string();
    is_valid_name(&name).then_some(name)
}

/// Keeps a name for the next time (or not, where nothing can be kept: the game goes on).
pub fn keep_name(name: &str) {
    if ON.load(Ordering::Relaxed) {
        write("name", name);
    }
}

/// What the player chose to hear (see `sound.rs`), if they ever did.
pub fn sound() -> Option<String> {
    ON.load(Ordering::Relaxed).then(|| read("sound")).flatten()
}

pub fn keep_sound(choice: &str) {
    if ON.load(Ordering::Relaxed) {
        write("sound", choice);
    }
}

/// The graphics settings changed from their defaults (see `graphics.rs`).
pub fn graphics() -> Option<String> {
    let on = ON.load(Ordering::Relaxed);
    on.then(|| read("graphics")).flatten()
}

pub fn keep_graphics(choices: &str) {
    if ON.load(Ordering::Relaxed) {
        write("graphics", choices);
    }
}

/// The Compas's belt: its nine materials (see `inventory.rs`).
pub fn belt() -> Option<String> {
    ON.load(Ordering::Relaxed).then(|| read("belt")).flatten()
}

pub fn keep_belt(slots: &str) {
    if ON.load(Ordering::Relaxed) {
        write("belt", slots);
    }
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(target_arch = "wasm32")]
fn read(what: &str) -> Option<String> {
    storage()?.get_item(&format!("project-mmo.{what}")).ok()?
}

#[cfg(target_arch = "wasm32")]
fn write(what: &str, value: &str) {
    if let Some(storage) = storage() {
        storage.set_item(&format!("project-mmo.{what}"), value).ok();
    }
}

/// `name.txt` and the like, among the user's settings.
#[cfg(not(target_arch = "wasm32"))]
fn file(what: &str) -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let home = || var("HOME").map(PathBuf::from);
    #[cfg(target_os = "android")]
    let own = crate::phone::files();
    #[cfg(not(target_os = "android"))]
    let own: Option<PathBuf> = None;
    let settings = if own.is_some() {
        own
    } else if cfg!(windows) {
        var("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Application Support"))
    } else {
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".config")))
    };
    Some(settings?.join("project-mmo").join(format!("{what}.txt")))
}

#[cfg(not(target_arch = "wasm32"))]
fn read(what: &str) -> Option<String> {
    std::fs::read_to_string(file(what)?).ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn write(what: &str, value: &str) {
    let Some(file) = file(what) else {
        return;
    };
    let kept = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, value));
    if let Err(error) = kept {
        bevy::log::warn!("could not keep the {what} in {}: {error}", file.display());
    }
}
