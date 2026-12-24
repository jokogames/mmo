//! The Android app's native library: the game, started by the activity.

#[cfg(target_os = "android")]
#[bevy::prelude::bevy_main]
fn main() {
    mmo_client::main();
}
