//! The journal: the player's quests. The first one, on arrival, is to reach their ship, waiting
//! on its pad in the hangar; it is done when they stand beside it. The second is to mine the
//! great asteroid and bring the ore back: done at the first hold unloaded in the hangar. Done
//! quests are told to the server, which remembers them.

use crate::lang::t;
use bevy::prelude::*;
use mmo_protocol::ClientMessage;

use crate::net::Connection;
use crate::player::Player;
use crate::{Screen, Session};
use mmo_protocol::rules;

/// The quests' ids, as the server keeps them.
pub const REACH_SHIP: &str = "reach-ship";
pub const FIRST_ORE: &str = "first-ore";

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
}

impl Journal {
    /// The quest being followed: the first one not done.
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
    commands.insert_resource(Journal {
        quests: vec![
            Quest {
                id: REACH_SHIP,
                title: t("Reach your ship", "Rejoindre votre vaisseau"),
                description: t(
                    "Your shuttle is waiting for you on its pad, in the hangar of the Eternal \
                     Encounter: follow the marker on the screen. Behind you is the whole station to \
                     visit; from anywhere in it, the glowing chevrons on the ground lead back here.",
                    "Votre navette vous attend sur son pad, dans le hangar de l'Éternelle \
                     Rencontre : suivez le repère à l'écran. Derrière vous, toute la station se \
                     visite ; d'où que vous soyez, les chevrons lumineux au sol ramènent ici.",
                ),
                target: Some(own_boarding_spot(&session)),
                reached_there: true,
                done: reached,
            },
            Quest {
                id: FIRST_ORE,
                title: t("Mine the great asteroid", "Miner le gros astéroïde"),
                description: t(
                    "F at your ship takes the controls: it leaves the hangar by itself. Fly to the \
                     great asteroid above the causeway, hold the left button within the laser's \
                     range to fill your hold, then fly back into the hangar: the ore is unloaded \
                     there.",
                    "F près de votre navette pour prendre les commandes : elle sort seule du \
                     hangar. Volez jusqu'au gros astéroïde au-dessus de la chaussée, maintenez le \
                     clic gauche à portée du laser pour remplir la soute, puis revenez dans le \
                     hangar : le minerai y est déchargé.",
                ),
                target: Some(Vec3::from_array(rules::ASTEROID_CENTER)),
                reached_there: false,
                done: mined,
            },
        ],
        added_at: (!reached).then(|| time.elapsed_secs_f64()),
        done_at: None,
        open: false,
    });
}

/// A quest is done when its place is reached, or its ore brought back.
fn check_quests(
    time: Res<Time>,
    ore: Option<Res<crate::ship::Ore>>,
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
    if let Some(quest) = journal.quests.iter_mut().find(|q| !q.done) {
        let reached = quest.reached_there
            && quest
                .target
                .is_some_and(|target| player.translation.with_y(0.0).distance(target) < REACH);
        if reached || (!quest.reached_there && brought) {
            quest.done = true;
            finished = Some(quest.title);
            if let Some(connection) = &connection {
                connection.send(ClientMessage::QuestDone {
                    quest: quest.id.to_string(),
                });
            }
        }
    }
    if let Some(title) = finished {
        journal.done_at = Some((now, title));
        // The next one, if any, is new in the journal.
        if journal.active().is_some() {
            journal.added_at = Some(now);
        }
    }
}
