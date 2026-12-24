//! The three peoples who are not of the Earth, and how one comes to talk with them. Each lives in a
//! place of its own ([`mmo_protocol::sights`]); coming near, one hears them. First they must be
//! understood: three signals, each a series to be carried on. Then they speak, of themselves, of
//! what is coming, of us; and one leaves with what they give.
//!
//! What they say is all here. Having understood a people, and having heard all it has to say, are
//! told to the server as quests done.

use bevy::prelude::*;
use mmo_protocol::ClientMessage;
use mmo_protocol::sights::{CONTACTS, SIGHTS};

use crate::hud::{Toast, Toasts};
use crate::lang::t;
use crate::net::Connection;
use crate::ship::{Helmed, Ship};
use crate::ui::{self, ACCENT, BRIGHT, GO, Lights, SOFT};
use crate::{InGame, Screen, Session};

pub struct ContactPlugin;

impl Plugin for ContactPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Contact>()
            .add_systems(OnEnter(Screen::Playing), (remember, spawn_card))
            .add_systems(
                Update,
                (hear, answer, show)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

type Said = (&'static str, &'static str);
/// Some of their signs, drawn together.
type Signs = &'static [u8];

/// A series they send, and what it could go on with; the first is right.
struct Signal {
    given: &'static [Signs],
    answers: [Signs; 3],
    /// What it was about, once understood.
    then: Said,
}

struct People {
    /// Known by the server under this when understood; with "-all", when all was heard.
    id: &'static str,
    name: Said,
    /// What one sees and hears of them, coming.
    first: Said,
    signals: [Signal; 3],
    wrong: Said,
    /// Once understood.
    greeting: Said,
    /// What one may ask, and what they say.
    talk: [(Said, Said); 4],
    /// What they give in the end.
    gift: Said,
    farewell: Said,
    color: Color,
}

const PEOPLES: [People; 3] = [
    People {
        id: "met-beat",
        name: ("THE TWOFOLD", "LES DOUBLES"),
        first: (
            "Your hull is humming. The crystals ring at every turn of the two pulsars, and between \
             the beats there is something else: a rhythm that waits, then starts again. It is a \
             question.",
            "Votre coque bourdonne. Les cristaux sonnent à chaque tour des deux pulsars, et entre \
             les battements il y a autre chose : un rythme qui attend, puis recommence. C'est une \
             question.",
        ),
        signals: [
            Signal {
                given: &[&[0], &[3], &[0], &[3], &[0]],
                answers: [&[3], &[0], &[0, 0]],
                then: (
                    "The crystals all ring at once, low. They heard you hear them.",
                    "Tous les cristaux sonnent ensemble, dans le grave. Ils vous ont entendu les \
                     entendre.",
                ),
            },
            Signal {
                given: &[&[0], &[0, 0], &[0, 0, 0]],
                answers: [&[0, 0, 0, 0], &[0], &[3, 3]],
                then: (
                    "They count, then. So do you. The humming climbs, almost merry.",
                    "Ils comptent, donc. Vous aussi. Le bourdonnement monte, presque gai.",
                ),
            },
            Signal {
                given: &[&[0], &[0], &[0, 0], &[0, 0, 0]],
                answers: [&[0, 0, 0, 0, 0], &[0, 0, 0, 0], &[0, 0]],
                then: (
                    "Each is the sum of the two before it. As they are.",
                    "Chacun est la somme des deux d'avant. Comme eux.",
                ),
            },
        ],
        wrong: (
            "A crystal cracks somewhere, softly. The rhythm starts again, slower.",
            "Un cristal se fêle quelque part, doucement. Le rythme reprend, plus lent.",
        ),
        greeting: (
            "“Late, and out of tune, and alone in your shell: welcome. We are always two. One of \
             us speaks on the fast star, the other on the slow. When they agree, it is a word.”",
            "« En retard, désaccordé, et seul dans ta coquille : bienvenue. Nous sommes toujours \
             deux. L'un de nous parle sur l'étoile rapide, l'autre sur la lente. Quand ils \
             s'accordent, c'est un mot. »",
        ),
        talk: [
            (
                ("Who are you?", "Qui êtes-vous ?"),
                (
                    "“Salt, once, in the crust of a planet that is no more. When its suns burst, the \
                     salt that did not shatter had learnt to ring. We grow one ring a century. The \
                     tallest of us remembers both explosions, and hums them to the young.”",
                    "« Du sel, jadis, dans la croûte d'une planète qui n'est plus. Quand ses soleils \
                     ont éclaté, le sel qui ne s'est pas brisé avait appris à sonner. Nous poussons \
                     d'un anneau par siècle. Le plus grand d'entre nous se souvient des deux \
                     explosions, et les fredonne aux jeunes. »",
                ),
            ),
            (
                ("The two stars?", "Les deux étoiles ?"),
                (
                    "“They fall toward each other, seven millimetres a day. In eighty-five million \
                     years they will be one, and the choir will end on a single note. We have been \
                     writing that note since before you had hands.”",
                    "« Elles tombent l'une vers l'autre, de sept millimètres par jour. Dans \
                     quatre-vingt-cinq millions d'années elles ne feront qu'une, et le chœur finira \
                     sur une seule note. Nous écrivons cette note depuis avant que vous ayez des \
                     mains. »",
                ),
            ),
            (
                ("The Big Rip?", "Le Big Rip ?"),
                (
                    "“We hear it. The slow star is late, each year, by less than it should be: \
                     space is stretching under its beat. You look for a door. We think it is a \
                     rhythm: what is torn on one beat may be tied on the next.”",
                    "« Nous l'entendons. L'étoile lente est en retard, chaque année, d'un peu moins \
                     qu'elle ne devrait : l'espace s'étire sous son battement. Vous cherchez une \
                     porte. Nous pensons que c'est un rythme : ce qui se déchire sur un temps peut \
                     se nouer sur le suivant. »",
                ),
            ),
            (
                ("What do you think of us?", "Que pensez-vous de nous ?"),
                (
                    "“You each have one heart, and it is never on time. We found it sad. Then two \
                     of you slept side by side near here, and by morning their hearts agreed. We \
                     have been less worried since.”",
                    "« Vous n'avez chacun qu'un cœur, et il n'est jamais à l'heure. Nous trouvions \
                     cela triste. Puis deux des vôtres ont dormi côte à côte près d'ici, et au matin \
                     leurs cœurs s'accordaient. Depuis, nous nous inquiétons moins. »",
                ),
            ),
        ],
        gift: (
            "A tuning fork of salt: it rings when space stretches.",
            "Un diapason de sel : il sonne quand l'espace s'étire.",
        ),
        farewell: ("“Go. Come back two.”", "« Va. Reviens à deux. »"),
        color: Color::srgb(0.55, 0.8, 1.0),
    },
    People {
        id: "met-eye",
        name: ("THE PATIENT", "LES PATIENTS"),
        first: (
            "The pupil has turned to you; it had already begun to when you decided to come. Signs \
             light up on the innermost ring, one by one, at the pace of an hour hand. They leave \
             you the last one.",
            "La pupille s'est tournée vers vous ; elle avait déjà commencé quand vous avez décidé \
             de venir. Des signes s'allument sur l'anneau intérieur, un à un, à l'allure d'une \
             petite aiguille. On vous laisse le dernier.",
        ),
        signals: [
            Signal {
                given: &[&[1], &[2], &[4], &[2]],
                answers: [&[1], &[4], &[2, 1]],
                then: (
                    "What opened closes the same way. The ring turns by one notch.",
                    "Ce qui s'est ouvert se referme pareil. L'anneau tourne d'un cran.",
                ),
            },
            Signal {
                given: &[&[0, 0, 0, 0, 0, 0, 0, 0], &[0, 0, 0, 0], &[0, 0]],
                answers: [&[0], &[0, 0], &[1]],
                then: (
                    "Half, and half again: so does time, the nearer one is to the black hole.",
                    "La moitié, puis la moitié encore : ainsi va le temps, plus on est près du trou \
                     noir.",
                ),
            },
            Signal {
                given: &[&[0, 0], &[0, 0, 0], &[0, 0, 0, 0, 0]],
                answers: [
                    &[0, 0, 0, 0, 0, 0, 0],
                    &[0, 0, 0, 0, 0, 0],
                    &[0, 0, 0, 0, 0, 0, 0, 0],
                ],
                then: (
                    "The numbers nothing divides. They seem fond of those.",
                    "Les nombres que rien ne partage. Ils ont l'air d'y tenir.",
                ),
            },
        ],
        wrong: (
            "Nothing moves. It takes you a while to see that the signs have gone back to the start. \
             There is no hurry here.",
            "Rien ne bouge. Il vous faut un moment pour voir que les signes sont revenus au début. \
             Ici, rien ne presse.",
        ),
        greeting: (
            "“You took eleven minutes. Your species, four million years. Both are quick. Sit, if \
             you do that.”",
            "« Tu as mis onze minutes. Ton espèce, quatre millions d'années. C'est rapide, dans les \
             deux cas. Assieds-toi, si c'est une chose que tu fais. »",
        ),
        talk: [
            (
                ("Who are you?", "Qui êtes-vous ?"),
                (
                    "“Those who chose to wait. Our people wished to know how it ends, and life is \
                     short; so we came to live where time is slow. One of our days is a thousand \
                     years of the others'. There are nineteen of us left. Nobody has died: the rest \
                     are asleep, lower down.”",
                    "« Ceux qui ont choisi d'attendre. Notre peuple voulait savoir comment cela \
                     finit, et la vie est courte ; alors nous sommes venus vivre là où le temps est \
                     lent. Un de nos jours en vaut mille ans aux autres. Nous restons dix-neuf. \
                     Personne n'est mort : les autres dorment, plus bas. »",
                ),
            ),
            (
                ("The steles?", "Les stèles ?"),
                (
                    "“One for each thing we watched to its end. Four thousand suns. Two hundred \
                     peoples. A song. We write what they were like, not how they finished: \
                     everything finishes the same way, it is the least interesting part.”",
                    "« Une pour chaque chose que nous avons regardée jusqu'au bout. Quatre mille \
                     soleils. Deux cents peuples. Une chanson. Nous écrivons comment ils étaient, \
                     pas comment ils ont fini : tout finit pareil, c'est ce qu'il y a de moins \
                     intéressant. »",
                ),
            ),
            (
                ("The Big Rip?", "Le Big Rip ?"),
                (
                    "“Yes. We saw its edge, from below, where light climbs back late. It is not a \
                     wall. It has a grain, like wood, and things have passed along the grain: they \
                     came from the other side. We have kept a stele blank for you. We should like \
                     not to have to carve it.”",
                    "« Oui. Nous en avons vu le bord, d'en bas, là où la lumière remonte en retard. \
                     Ce n'est pas un mur. Il a un fil, comme le bois, et des choses sont passées dans \
                     le sens du fil : elles venaient de l'autre côté. Nous vous avons gardé une \
                     stèle vierge. Nous aimerions ne pas avoir à la graver. »",
                ),
            ),
            (
                (
                    "Did you know I would come?",
                    "Saviez-vous que je viendrais ?",
                ),
                (
                    "“Someone, yes. We see a ship leave, we turn an eye, the ship is there. It is \
                     not foresight; you are simply fast. We had prepared a remark on your ship's \
                     colours, but you will have changed them by the time we finish it.”",
                    "« Quelqu'un, oui. Nous voyons un vaisseau partir, nous tournons un œil, le \
                     vaisseau est là. Ce n'est pas de la prescience ; vous allez vite, voilà tout. \
                     Nous avions préparé une remarque sur les couleurs de ton vaisseau, mais tu en \
                     auras changé avant que nous l'ayons finie. »",
                ),
            ),
        ],
        gift: (
            "A splinter of a blank stele: held to the light, it shows which way the grain runs.",
            "Un éclat de stèle vierge : à la lumière, il montre dans quel sens va le fil.",
        ),
        farewell: (
            "“Goodbye. It will seem to us that you never left.”",
            "« Au revoir. Il nous semblera que tu n'es jamais parti. »",
        ),
        color: Color::srgb(1.0, 0.78, 0.36),
    },
    People {
        id: "met-garden",
        name: ("THE ASH-SOWERS", "LES SEMEURS DE CENDRE"),
        first: (
            "One of the lanterns has come close to your canopy. Lights go down its threads, bud, \
             stop. The others gather, very quiet, as round a child about to say its first word.",
            "L'une des lanternes s'est approchée de votre verrière. Des lueurs descendent le long de \
             ses fils, bourgeonnent, s'arrêtent. Les autres se rassemblent, sans bruit, comme autour \
             d'un enfant qui va dire son premier mot.",
        ),
        signals: [
            Signal {
                given: &[&[0], &[0, 0], &[0, 0, 0, 0]],
                answers: [
                    &[0, 0, 0, 0, 0, 0, 0, 0],
                    &[0, 0, 0, 0, 0],
                    &[0, 0, 0, 0, 0, 0],
                ],
                then: (
                    "Each seed makes two. The whole garden brightens.",
                    "Chaque graine en fait deux. Tout le jardin s'éclaire.",
                ),
            },
            Signal {
                given: &[&[1], &[1, 0], &[1, 0, 1]],
                answers: [&[1, 0, 1, 0], &[1, 0, 1, 1], &[0, 1]],
                then: (
                    "A stem, a leaf, a stem: so grows everything here.",
                    "Une tige, une feuille, une tige : tout pousse ainsi, ici.",
                ),
            },
            Signal {
                given: &[&[2], &[4], &[1], &[2], &[4]],
                answers: [&[1], &[2], &[4]],
                then: (
                    "Seed, flower, ash; seed, flower... ash. They were waiting for you to dare say \
                     it.",
                    "Graine, fleur, cendre ; graine, fleur... cendre. Ils attendaient que vous osiez \
                     le dire.",
                ),
            },
        ],
        wrong: (
            "The lanterns dim, then come back, a little nearer: again, gently.",
            "Les lanternes pâlissent, puis reviennent, un peu plus près : encore, doucement.",
        ),
        greeting: (
            "“It talks! It is made of ash, like us, and it talks! Mind the seedlings. Are you \
             warm enough in there?”",
            "« Ça parle ! C'est fait de cendre, comme nous, et ça parle ! Attention aux jeunes \
             pousses. Tu n'as pas froid, là-dedans ? »",
        ),
        talk: [
            (
                ("Who are you?", "Qui êtes-vous ?"),
                (
                    "“Our sun swelled, and coughed, and went out; that is its breath, all round \
                     you. We were moss on a small warm moon. We let go of it in time. What a star \
                     throws away when it dies is the best soil there is, so we stayed to garden.”",
                    "« Notre soleil a gonflé, toussé, et s'est éteint ; c'est son souffle, tout \
                     autour de toi. Nous étions de la mousse sur une petite lune tiède. Nous avons \
                     lâché prise à temps. Ce qu'une étoile jette en mourant est la meilleure terre \
                     qui soit, alors nous sommes restés jardiner. »",
                ),
            ),
            (
                ("What are you sowing?", "Que semez-vous ?"),
                (
                    "“Seas, mostly. A seed takes a million years to reach a young planet, and most \
                     fall on stones. One went toward a yellow sun, a long time ago, a wet blue one, \
                     third from the fire. We never heard back. Why are you looking at us like that?”",
                    "« Des mers, surtout. Une graine met un million d'années à atteindre une planète \
                     jeune, et la plupart tombent sur des cailloux. L'une est partie vers un soleil \
                     jaune, il y a longtemps, une bleue, bien humide, la troisième à partir du feu. \
                     Aucune nouvelle. Pourquoi nous regardes-tu comme ça ? »",
                ),
            ),
            (
                ("The Big Rip?", "Le Big Rip ?"),
                (
                    "“The great winter, yes. Winter is when one buries things. Nobody saves a garden \
                     by holding on to the leaves! You find a seed, you put in it all that matters, \
                     and you make the shell very, very hard. What would you put in yours?”",
                    "« Le grand hiver, oui. L'hiver, c'est le moment d'enterrer. On ne sauve pas un \
                     jardin en s'accrochant aux feuilles ! On trouve une graine, on y met tout ce qui \
                     compte, et on lui fait une coque très, très dure. Tu mettrais quoi, dans la \
                     tienne ? »",
                ),
            ),
            (
                ("May I help?", "Puis-je aider ?"),
                (
                    "“You already do. Your engine leaves warm ash behind it, the little ones love \
                     it. When you land somewhere bare, stay a while. Drop something. It is how all \
                     of this began.”",
                    "« Tu le fais déjà. Ton moteur laisse de la cendre tiède derrière lui, les \
                     petits adorent. Quand tu te poses quelque part où il n'y a rien, reste un peu. \
                     Laisse tomber quelque chose. C'est comme ça que tout a commencé. »",
                ),
            ),
        ],
        gift: (
            "A seed with a very hard shell. It is warm. It is not for now.",
            "Une graine à la coque très dure. Elle est tiède. Ce n'est pas pour maintenant.",
        ),
        farewell: ("“Go on, then. Grow!”", "« Allez, file. Pousse ! »"),
        color: Color::srgb(0.5, 1.0, 0.68),
    },
];

fn say(said: Said) -> &'static str {
    t(said.0, said.1)
}

/// Where one is with a people.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Step {
    /// Coming: what one sees and hears.
    #[default]
    First,
    /// So many signals understood; whether the last answer was wrong.
    Signal(usize, bool),
    /// Understood: what was asked last, if anything was.
    Talk(Option<usize>),
    Farewell,
}

#[derive(Resource, Default)]
pub struct Contact {
    /// The people here, and where one is with them.
    here: Option<usize>,
    step: Step,
    /// What was asked of them, a bit each.
    asked: u8,
    /// Peoples understood, and those who have said all.
    met: [bool; 3],
    all: [bool; 3],
    /// Put away until one comes back.
    closed: bool,
}

impl Contact {
    /// Which answer stands on which button for a signal: not always the right one first.
    fn order(&self, signal: usize) -> [usize; 3] {
        let k = self.here.unwrap_or(0) * 2 + signal;
        [[1, 0, 2], [2, 1, 0], [0, 2, 1], [1, 2, 0], [2, 0, 1]][k % 5]
    }

    /// A button pressed: what comes of it.
    fn choose(&mut self, button: usize) -> Option<Outcome> {
        let people = self.here?;
        match self.step {
            Step::First if button == 0 => {
                self.step = if self.met[people] {
                    Step::Talk(None)
                } else {
                    Step::Signal(0, false)
                };
            }
            Step::First => self.closed = true,
            Step::Signal(k, _) if button < 3 => {
                if self.order(k)[button] != 0 {
                    self.step = Step::Signal(k, true);
                } else if k + 1 < PEOPLES[people].signals.len() {
                    self.step = Step::Signal(k + 1, false);
                } else {
                    self.step = Step::Talk(None);
                    if !self.met[people] {
                        self.met[people] = true;
                        return Some(Outcome::Met(people));
                    }
                }
            }
            Step::Signal(..) => self.closed = true,
            Step::Talk(_) if button < 4 => {
                self.step = Step::Talk(Some(button));
                self.asked |= 1 << button;
                if self.asked == 0b1111 && !self.all[people] {
                    self.all[people] = true;
                    return Some(Outcome::Given(people));
                }
            }
            Step::Talk(_) => self.step = Step::Farewell,
            Step::Farewell => self.closed = true,
        }
        None
    }

    /// Whether all of them were understood.
    pub fn everyone(&self) -> bool {
        self.met.iter().all(|m| *m)
    }

    /// Whether their panel is shown.
    pub fn open(&self) -> bool {
        self.here.is_some() && !self.closed
    }
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Met(usize),
    Given(usize),
}

fn remember(session: Res<Session>, mut contact: ResMut<Contact>) {
    let done = |id: String| session.welcome.quests_done.contains(&id);
    *contact = Contact {
        met: std::array::from_fn(|i| done(PEOPLES[i].id.to_string())),
        all: std::array::from_fn(|i| done(format!("{}-all", PEOPLES[i].id))),
        ..default()
    };
}

/// Near one of them, one hears them.
fn hear(mut contact: ResMut<Contact>, flown: Query<(&Ship, &Transform), With<Helmed>>) {
    let here = flown.single().ok().and_then(|(ship, at)| {
        let sight = crate::sights::sight_of(ship.frame).filter(|_| ship.warp.is_none())?;
        let near = at.translation.length() < SIGHTS[sight].stand * 1.6;
        sight.checked_sub(CONTACTS).filter(|_| near)
    });
    if contact.here != here {
        contact.here = here;
        contact.step = Step::First;
        contact.asked = 0;
        contact.closed = false;
    }
}

#[derive(Component)]
struct Card;
#[derive(Component, Clone, Copy, PartialEq)]
enum Line {
    Name,
    Words,
    Gift,
}
/// The signs they send.
#[derive(Component)]
struct Series;
#[derive(Component, Clone, Copy, PartialEq)]
struct Choice(usize);
#[derive(Component)]
struct ChoiceWords(usize);
/// The signs of an answer.
#[derive(Component)]
struct ChoiceSigns(usize);

const KEYS: [KeyCode; 5] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
];

fn spawn_card(mut commands: Commands) {
    commands
        .spawn((
            InGame,
            Card,
            Visibility::Hidden,
            Interaction::default(),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(16.0),
                top: Val::Px(if crate::touch::on() { 12.0 } else { 120.0 }),
                width: Val::Px(430.0),
                max_width: Val::Percent(52.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                ..ui::panel(UiRect::all(Val::Px(16.0)))
            },
            ui::paper(ACCENT),
        ))
        .with_children(|card| {
            card.spawn((Line::Name, ui::kicker("", ACCENT)));
            card.spawn((Line::Words, ui::label("", 15.0, 400, BRIGHT)));
            card.spawn((
                Series,
                Node {
                    min_height: Val::Px(34.0),
                    align_items: AlignItems::Center,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(12.0),
                    row_gap: Val::Px(8.0),
                    margin: UiRect::vertical(Val::Px(4.0)),
                    ..default()
                },
            ));
            card.spawn((Line::Gift, ui::label("", 13.0, 600, GO)));
            for i in 0..KEYS.len() {
                let rest = ui::REST;
                card.spawn((
                    Choice(i),
                    Button,
                    Lights(rest, ui::LIT),
                    BackgroundColor(rest),
                    BorderColor::all(Color::NONE),
                    Node {
                        min_height: Val::Px(38.0),
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: ui::corners(9.0),
                        ..default()
                    },
                    children![
                        ui::small_key(["1", "2", "3", "4", "5"][i]),
                        (ChoiceWords(i), ui::label("", 14.0, 600, BRIGHT)),
                        (
                            ChoiceSigns(i),
                            Node {
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(4.0),
                                ..default()
                            },
                        ),
                    ],
                ));
            }
        });
}

/// One of their signs, drawn: a dot, a ring, a square, a bar, a diamond's outline.
fn sign(which: u8, color: Color) -> impl Bundle {
    let (wide, high, round, full) = [
        (12.0, 12.0, 6.0, true),
        (16.0, 16.0, 8.0, false),
        (13.0, 13.0, 2.0, true),
        (32.0, 9.0, 4.0, true),
        (16.0, 16.0, 2.0, false),
    ][usize::from(which).min(4)];
    (
        Pickable::IGNORE,
        Node {
            width: Val::Px(wide),
            height: Val::Px(high),
            border: UiRect::all(Val::Px(if full { 0.0 } else { 3.0 })),
            border_radius: BorderRadius::all(Val::Px(round)),
            ..default()
        },
        BackgroundColor(if full { color } else { Color::NONE }),
        BorderColor::all(color),
    )
}

fn answer(
    keys: Res<ButtonInput<KeyCode>>,
    pressed: Query<(&Interaction, &Choice), Changed<Interaction>>,
    connection: Option<Res<Connection>>,
    mut contact: ResMut<Contact>,
    mut toasts: ResMut<Toasts>,
) {
    if !contact.open() {
        return;
    }
    let clicked = pressed
        .iter()
        .find(|(i, _)| **i == Interaction::Pressed)
        .map(|(_, c)| c.0);
    let typed = KEYS.iter().position(|k| keys.just_pressed(*k));
    let Some(button) = clicked.or(typed) else {
        return;
    };
    let Some(outcome) = contact.choose(button) else {
        return;
    };
    let (quest, kicker, title) = match outcome {
        Outcome::Met(i) => (
            PEOPLES[i].id.to_string(),
            t("FIRST CONTACT", "PREMIER CONTACT"),
            format!(
                "{}  ·  {}/{}",
                say(PEOPLES[i].name),
                contact.met.iter().filter(|m| **m).count(),
                PEOPLES.len()
            ),
        ),
        Outcome::Given(i) => (
            format!("{}-all", PEOPLES[i].id),
            t("A GIFT", "UN PRÉSENT"),
            say(PEOPLES[i].gift).to_string(),
        ),
    };
    if let Some(connection) = &connection {
        connection.send(ClientMessage::QuestDone { quest });
    }
    toasts.say(Toast {
        icon: ui::Icon::Star,
        kicker,
        title,
        color: GO,
    });
}

/// What a button says now; nothing for one that is not there.
fn choice(contact: &Contact, people: &People, button: usize) -> &'static str {
    let last = t("Leave them in peace", "Les laisser en paix");
    match (contact.step, button) {
        (Step::First, 0) if contact.here.is_some_and(|i| contact.met[i]) => {
            t("Talk with them again", "Leur parler encore")
        }
        (Step::First, 0) => t("Listen", "Écouter"),
        (Step::First, 1) | (Step::Signal(..), 3) => last,
        (Step::Talk(_), k) if k < 4 => say(people.talk[k].0),
        (Step::Talk(_), 4) => t("Say goodbye", "Prendre congé"),
        (Step::Farewell, 0) => t("Go", "Partir"),
        _ => "",
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    contact: Res<Contact>,
    mut cards: Query<&mut Visibility, With<Card>>,
    mut lines: Query<(&Line, &mut Text, &mut TextColor, &mut Node), Without<ChoiceWords>>,
    mut words: Query<(&ChoiceWords, &mut Text), Without<Line>>,
    mut buttons: Query<(&Choice, &mut Node), Without<Line>>,
    series: Query<Entity, With<Series>>,
    signs: Query<(Entity, &ChoiceSigns)>,
) {
    if !contact.is_changed() {
        return;
    }
    let Ok(mut seen) = cards.single_mut() else {
        return;
    };
    seen.set_if_neq(ui::shown(contact.open()));
    let Some(here) = contact.here.filter(|_| !contact.closed) else {
        return;
    };
    let people = &PEOPLES[here];
    let said = match contact.step {
        Step::First if contact.met[here] => say(people.greeting),
        Step::First => say(people.first),
        Step::Signal(_, true) => say(people.wrong),
        Step::Signal(0, _) => t(
            "A series, and a silence after it. How does it go on?",
            "Une série, puis un silence. Comment continue-t-elle ?",
        ),
        Step::Signal(k, _) => say(people.signals[k - 1].then),
        Step::Talk(None) => say(people.greeting),
        Step::Talk(Some(k)) => say(people.talk[k].1),
        Step::Farewell => say(people.farewell),
    };
    for (line, mut text, mut color, mut node) in &mut lines {
        let said = match line {
            Line::Name if contact.met[here] => say(people.name),
            Line::Name => t("UNKNOWN SIGNAL", "SIGNAL INCONNU"),
            Line::Words => said,
            Line::Gift if contact.all[here] && matches!(contact.step, Step::Talk(_)) => {
                say(people.gift)
            }
            Line::Gift => "",
        };
        if *line == Line::Name {
            color.set_if_neq(TextColor(people.color));
        }
        let display = if said.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
        ui::set_text(&mut text, said);
    }
    let signal = match contact.step {
        Step::Signal(k, _) => Some((k, &people.signals[k])),
        _ => None,
    };
    if let Ok(series) = series.single() {
        commands.entity(series).despawn_related::<Children>();
        if let Some((_, signal)) = signal {
            commands.entity(series).with_children(|row| {
                for group in signal.given {
                    row.spawn(Node {
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(4.0),
                        ..default()
                    })
                    .with_children(|together| {
                        for s in *group {
                            together.spawn(sign(*s, people.color));
                        }
                    });
                }
                row.spawn(ui::label("?", 20.0, 700, SOFT));
            });
        }
    }
    for (entity, of) in &signs {
        commands.entity(entity).despawn_related::<Children>();
        if let Some((k, signal)) = signal
            && of.0 < 3
        {
            let group = signal.answers[contact.order(k)[of.0]];
            commands.entity(entity).with_children(|row| {
                for s in group {
                    row.spawn(sign(*s, BRIGHT));
                }
            });
        }
    }
    for (of, mut text) in &mut words {
        ui::set_text(&mut text, choice(&contact, people, of.0));
    }
    for (of, mut node) in &mut buttons {
        let there = !choice(&contact, people, of.0).is_empty() || (signal.is_some() && of.0 < 3);
        let display = if there { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_people_is_understood_then_says_all() {
        assert_eq!(PEOPLES.len(), SIGHTS.len() - CONTACTS);
        for people in 0..PEOPLES.len() {
            let mut contact = Contact {
                here: Some(people),
                ..default()
            };
            assert_eq!(contact.choose(0), None);
            for k in 0..3 {
                let order = contact.order(k);
                let wrong = order.iter().position(|o| *o == 1).unwrap();
                assert_eq!(contact.choose(wrong), None);
                assert_eq!(contact.step, Step::Signal(k, true));
                let right = order.iter().position(|o| *o == 0).unwrap();
                let outcome = contact.choose(right);
                assert_eq!(outcome, (k == 2).then_some(Outcome::Met(people)));
            }
            for k in 0..4 {
                let outcome = contact.choose(k);
                assert_eq!(outcome, (k == 3).then_some(Outcome::Given(people)));
            }
            contact.choose(4);
            assert!(contact.open());
            contact.choose(0);
            assert!(!contact.open());
        }
    }

    #[test]
    fn no_two_answers_are_the_same() {
        for signal in PEOPLES.iter().flat_map(|p| &p.signals) {
            let [a, b, c] = signal.answers;
            assert!(a != b && b != c && a != c);
        }
    }
}
