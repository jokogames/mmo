//! The journal: the player's quests. The first one, on arrival, is to reach their ship, waiting
//! on its pad in the hangar; it is done when they stand beside it. The second is to mine the
//! great asteroid and bring the ore back: done at the first hold unloaded in the hangar. Done
//! quests are told to the server, which remembers them.
//!
//! One thing at a time is followed, a quest or simply the player's own ship: while it is, the way
//! is drawn on the ground (`trail.rs`) and its marker is on the screen. A click on it in the
//! journal follows it, another stops.

use crate::lang::t;
use bevy::prelude::*;
use mmo_protocol::ClientMessage;

use crate::net::Connection;
use crate::player::Player;
use crate::{Screen, Session};
use mmo_protocol::rules;
use mmo_protocol::sights::{self, SIGHTS};

/// The quests' ids, as the server keeps them.
pub const REACH_SHIP: &str = "reach-ship";
pub const FIRST_ORE: &str = "first-ore";
/// Every sight round the station seen ([`crate::sights`]).
pub const WONDERS: &str = "wonders";
/// The three peoples who are not of the Earth met ([`crate::contact`]).
pub const CONTACT: &str = "contact";
/// A night out in the party city ([`crate::town`]).
pub const NIGHT: &str = "merry-night";
/// Not a quest, followed the same way: the way back to one's ship.
pub const OWN_SHIP: &str = "own-ship";

/// Within this many metres of a quest's place, it is reached.
const REACH: f32 = 3.0;

pub struct JournalPlugin;

impl Plugin for JournalPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Playing), open_journal)
            .add_systems(Update, check_quests.run_if(in_state(Screen::Playing)));
    }
}

pub struct Quest {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// Where to go, in the station's frame.
    pub target: Option<Vec3>,
    /// Done when that place is reached (else when ore is first brought back).
    pub reached_there: bool,
    pub done: bool,
}

#[derive(Resource)]
pub struct Journal {
    pub quests: Vec<Quest>,
    /// When (game clock) a quest was last added, and when one was last done.
    pub added_at: Option<f64>,
    pub done_at: Option<(f64, &'static str)>,
    pub open: bool,
    /// What is followed: a quest's id, or [`OWN_SHIP`].
    pub followed: Option<&'static str>,
}

impl Journal {
    /// A click on it: followed, or no longer. (What is done is not followed.)
    pub fn toggle(&mut self, id: &'static str) {
        if self.quests.iter().any(|q| q.id == id && q.done) {
            return;
        }
        self.followed = if self.followed == Some(id) {
            None
        } else {
            Some(id)
        };
    }

    /// What is followed until something else is asked: the quest to do, else one's ship.
    fn next(&self) -> &'static str {
        self.active().map_or(OWN_SHIP, |q| q.id)
    }

    /// The quest to do: the first one not done.
    pub fn active(&self) -> Option<&Quest> {
        self.quests.iter().find(|q| !q.done)
    }
}

/// Where the player's own ship waits: beside it, on its pad's lane.
pub fn own_boarding_spot(session: &Session) -> Vec3 {
    session
        .welcome
        .ships
        .iter()
        .find(|s| s.starter && s.owner == session.name)
        .and_then(|s| s.home)
        .map_or(Vec3::from_array(rules::ENTRANCE), |pad| {
            Vec3::from_array(rules::boarding_spot(pad))
        })
}

fn open_journal(mut commands: Commands, session: Res<Session>, time: Res<Time>) {
    let done = |id: &str| session.welcome.quests_done.iter().any(|q| q == id);
    let reached = done(REACH_SHIP);
    let mined = done(FIRST_ORE) || session.welcome.ore > 0;
    let mut journal = Journal {
        quests: vec![
            Quest {
                id: REACH_SHIP,
                title: t("Reach your ship", "Rejoindre votre vaisseau"),
                description: t(
                    "Your ship, drawn just for you, is waiting on its pad, in the hangar of the \
                     Eternal Encounter: follow the green lane on the ground. Until you first take \
                     off, you may have another drawn. Behind you is the whole station to visit.",
                    "Votre vaisseau, dessiné rien que pour vous, vous attend sur son pad, dans le \
                     hangar de l'Éternelle Rencontre : suivez la voie verte au sol. Jusqu'à votre \
                     premier décollage, vous pouvez en tirer un autre. Derrière vous, toute la \
                     station se visite.",
                ),
                target: Some(own_boarding_spot(&session)),
                reached_there: true,
                done: reached,
            },
            Quest {
                id: FIRST_ORE,
                title: t("Mine the great asteroid", "Miner le gros astéroïde"),
                description: if crate::touch::on() {
                    t(
                        "Take your ship's controls: it leaves the hangar by itself. Fly to the \
                         great asteroid, keep a thumb on Laser within its range to fill your \
                         hold, then fly back into the hangar: the ore is unloaded there.",
                        "Prenez les commandes de votre navette : elle sort seule du hangar. Volez \
                         jusqu'au gros astéroïde, gardez le pouce sur Laser à sa portée pour \
                         remplir la soute, puis revenez dans le hangar : le minerai y est déchargé.",
                    )
                } else {
                    t(
                        "Take your ship's controls: it leaves the hangar by itself. Fly to the great \
                     asteroid, hold the left button within the laser's range to fill your hold, \
                     then fly back into the hangar: the ore is unloaded there.",
                        "Prenez les commandes de votre navette : elle sort seule du hangar. Volez \
                     jusqu'au gros astéroïde, maintenez le clic gauche à portée du laser pour \
                     remplir la soute, puis revenez dans le hangar : le minerai y est déchargé.",
                    )
                },
                target: Some(Vec3::from_array(rules::ASTEROID_CENTER)),
                reached_there: false,
                done: mined,
            },
            Quest {
                id: WONDERS,
                title: t(
                    "The wonders of the Encounter",
                    "Les merveilles de la Rencontre",
                ),
                description: if crate::touch::on() {
                    t(
                        "Eight wonders stand round the station, a few seconds of ultra-boost \
                         away. At the controls, Wonder takes you to the next one; the autopilot \
                         then goes round it, for the view.",
                        "Huit merveilles entourent la station, à quelques secondes d'ultra-boost. \
                         Aux commandes, Merveille vous mène à la suivante ; le pilote automatique \
                         en fait ensuite le tour, pour la vue.",
                    )
                } else {
                    t(
                        "Eight wonders stand round the station, a few seconds of ultra-boost away. At \
                     the controls, G takes you to the next one; the autopilot then goes round it, \
                     for the view.",
                        "Huit merveilles entourent la station, à quelques secondes d'ultra-boost. Aux \
                     commandes, G vous mène à la suivante ; le pilote automatique en fait ensuite \
                     le tour, pour la vue.",
                    )
                },
                target: None,
                reached_there: false,
                done: done(WONDERS) || SIGHTS[..sights::WONDERS].iter().all(|s| done(s.id)),
            },
            Quest {
                id: NIGHT,
                title: t("A night in Merrynight", "Une nuit à Nuit-Blanche"),
                description: t(
                    "On TRAPPIST-1 d stands a city where it is always night, and always a feast. \
                     Pick it in the list of places, land beside it, then: have a pint, go up in \
                     the great wheel, ask your fortune.",
                    "Sur TRAPPIST-1 d se dresse une ville où il fait toujours nuit, et toujours \
                     fête. Choisissez-la dans la liste des lieux, posez-vous à côté, puis : buvez \
                     une pinte, montez dans la grande roue, tirez la bonne aventure.",
                ),
                target: None,
                reached_there: false,
                done: done(NIGHT),
            },
            Quest {
                id: CONTACT,
                title: t("We are not alone", "Nous ne sommes pas seuls"),
                description: t(
                    "Three signals no human sent: from the double pulsar PSR J0737−3039, from the \
                     black hole Gaia BH1, from the Helix Nebula. Go there, listen, and answer.",
                    "Trois signaux qu'aucun humain n'a émis : du pulsar double PSR J0737−3039, du \
                     trou noir Gaia BH1, de la nébuleuse de l'Hélice. Allez-y, écoutez, répondez.",
                ),
                target: None,
                reached_there: false,
                done: done(CONTACT),
            },
        ],
        added_at: (!reached).then(|| time.elapsed_secs_f64()),
        done_at: None,
        open: false,
        followed: None,
    };
    journal.followed = Some(journal.next());
    commands.insert_resource(journal);
}

/// A quest is done when its place is reached, or its ore brought back.
fn check_quests(
    time: Res<Time>,
    ore: Option<Res<crate::ship::Ore>>,
    (sights, night, contact): (
        Res<crate::sights::Seen>,
        Res<crate::town::Night>,
        Res<crate::contact::Contact>,
    ),
    journal: Option<ResMut<Journal>>,
    connection: Option<Res<Connection>>,
    players: Query<&Transform, With<Player>>,
) {
    let (Some(mut journal), Ok(player)) = (journal, players.single()) else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let mut finished = None;
    let brought = ore.is_some_and(|o| o.0 > 0);
    // In order: the second only once the first is done.
    let mut first = true;
    for quest in journal.quests.iter_mut().filter(|q| !q.done) {
        // (Those far away, in any order.)
        let any = matches!(quest.id, WONDERS | NIGHT | CONTACT);
        if !std::mem::take(&mut first) && !any {
            continue;
        }
        let reached = quest.reached_there
            && quest
                .target
                .is_some_and(|target| player.translation.with_y(0.0).distance(target) < REACH);
        let done = match quest.id {
            WONDERS => sights.wonders() == sights::WONDERS,
            NIGHT => night.done.iter().all(|d| *d),
            CONTACT => contact.everyone(),
            _ => reached || (!quest.reached_there && brought),
        };
        if done {
            quest.done = true;
            finished = Some((quest.id, quest.title));
            if let Some(connection) = &connection {
                connection.send(ClientMessage::QuestDone {
                    quest: quest.id.to_string(),
                });
            }
        }
    }
    if let Some((id, title)) = finished {
        if journal.followed == Some(id) {
            journal.followed = Some(journal.next());
        }
        journal.done_at = Some((now, title));
        // The next one, if any, is new in the journal.
        if journal.active().is_some() {
            journal.added_at = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_follows_and_another_stops() {
        let quest = |id, done| Quest {
            id,
            title: "",
            description: "",
            target: None,
            reached_there: false,
            done,
        };
        let mut journal = Journal {
            quests: vec![quest(REACH_SHIP, true), quest(FIRST_ORE, false)],
            added_at: None,
            done_at: None,
            open: false,
            followed: None,
        };
        assert_eq!(journal.next(), FIRST_ORE);
        journal.toggle(FIRST_ORE);
        assert_eq!(journal.followed, Some(FIRST_ORE));
        journal.toggle(OWN_SHIP);
        assert_eq!(journal.followed, Some(OWN_SHIP));
        // What is done is not followed again.
        journal.toggle(REACH_SHIP);
        assert_eq!(journal.followed, Some(OWN_SHIP));
        journal.toggle(OWN_SHIP);
        assert_eq!(journal.followed, None);
    }
}
