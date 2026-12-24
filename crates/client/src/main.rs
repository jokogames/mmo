// A release build opens no console window beside the game on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! The desktop program and the browser's module. The game is in the library beside it, which the
//! Android app (`android/`) starts too.

fn main() {
    mmo_client::main();
}
