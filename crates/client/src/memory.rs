//! What the game remembers on the player's own machine: the name they last came aboard under. The
//! server knows a player by their name, so this is what brings them back where they were.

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
    let name = read()?.trim().to_string();
    is_valid_name(&name).then_some(name)
}

/// Keeps a name for the next time (or not, where nothing can be kept: the game goes on).
pub fn keep_name(name: &str) {
    if ON.load(Ordering::Relaxed) {
        write(name);
    }
}

#[cfg(target_arch = "wasm32")]
const KEY: &str = "project-mmo.name";

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(target_arch = "wasm32")]
fn read() -> Option<String> {
    storage()?.get_item(KEY).ok()?
}

#[cfg(target_arch = "wasm32")]
fn write(name: &str) {
    if let Some(storage) = storage() {
        storage.set_item(KEY, name).ok();
    }
}

/// `name.txt`, among the user's settings.
#[cfg(not(target_arch = "wasm32"))]
fn file() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let home = || var("HOME").map(PathBuf::from);
    let settings = if cfg!(windows) {
        var("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Application Support"))
    } else {
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".config")))
    };
    Some(settings?.join("project-mmo").join("name.txt"))
}

#[cfg(not(target_arch = "wasm32"))]
fn read() -> Option<String> {
    std::fs::read_to_string(file()?).ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn write(name: &str) {
    let Some(file) = file() else {
        return;
    };
    let kept = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&file, name));
    if let Err(error) = kept {
        bevy::log::warn!("could not keep the name in {}: {error}", file.display());
    }
}
