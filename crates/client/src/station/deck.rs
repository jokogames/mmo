//! The station's deck, as the game uses it: the plan everyone shares ([`mmo_protocol::deck`]),
//! kept as a resource.

use std::ops::Deref;

use bevy::prelude::*;
pub use mmo_protocol::deck::{CELL, Cell, HANGAR, Kind, Prop, Roof, Room, Style, TOWER, rooms};

/// Where a new arrival appears, and which way they face (radians about the station's up; 0 looks
/// along -z, toward the hangar's mouth): the rules' (`mmo_protocol::rules`), as the server's.
pub const ARRIVAL: Vec3 = Vec3::from_array(mmo_protocol::rules::ARRIVAL);
pub const ARRIVAL_HEADING: f32 = mmo_protocol::rules::ARRIVAL_HEADING;

#[derive(Resource)]
pub struct Deck(&'static mmo_protocol::deck::Deck);

impl Default for Deck {
    fn default() -> Self {
        Self(mmo_protocol::deck::deck())
    }
}

impl Deref for Deck {
    type Target = mmo_protocol::deck::Deck;

    fn deref(&self) -> &Self::Target {
        self.0
    }
}

/// A room's bounds on the deck, in metres.
pub fn bounds(room: &Room) -> (Vec2, Vec2) {
    let (min, max) = room.bounds();
    (Vec2::from(min), Vec2::from(max))
}

/// A room's name, in the player's language.
pub fn name(room: &'static Room) -> &'static str {
    crate::lang::t(&room.en, &room.fr)
}
