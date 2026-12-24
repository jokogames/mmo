//! Coming into a system, one is told whose it is ([`mmo_protocol::powers`]).

use bevy::prelude::*;
use mmo_protocol::powers::power_of;

use crate::hud::{Toast, Toasts};
use crate::lang::{french, t};
use crate::space::Cosmos;
use crate::ui::{Icon, SOFT};
use crate::{Screen, Session};

pub struct PowersPlugin;

impl Plugin for PowersPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, welcome.run_if(in_state(Screen::Playing)));
    }
}

fn welcome(
    cosmos: Res<Cosmos>,
    session: Res<Session>,
    mut toasts: ResMut<Toasts>,
    mut last: Local<Option<usize>>,
) {
    if session.is_added() {
        *last = Some(cosmos.shown);
        return;
    }
    if *last == Some(cosmos.shown) {
        return;
    }
    let before = last.replace(cosmos.shown);
    let (kicker, title, color) = match power_of(cosmos.shown) {
        Some(p) => {
            let [r, g, b] = p.color;
            (
                t("YOU ARE ENTERING THE SPACE OF", "VOUS ENTREZ CHEZ"),
                format!("{}  ·  {}", p.name(french()), t(p.motto.0, p.motto.1)),
                Color::srgb(r, g, b),
            )
        }
        // (Told once, on leaving the last of them.)
        None if before.and_then(power_of).is_some() => (
            t("BEYOND EVERY BORDER", "AU-DELÀ DES FRONTIÈRES"),
            t("Nobody's space", "Espace libre").to_string(),
            SOFT,
        ),
        None => return,
    };
    toasts.say(Toast {
        icon: Icon::Star,
        kicker,
        title,
        color,
    });
}
