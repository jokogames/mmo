//! The sights round Everlasting Encounter: places worth the way, some tens of kilometres off, each
//! on a side of its own, a few seconds of ultra-boost from the station and from one another. Each
//! is a beacon like any other ([`crate::nav::Anchor::Sight`]), its frame's origin in the middle of
//! what there is to see, the station far behind it. What they look like is the client's
//! (`sights.rs` there); where they are, what they are called and which bear ore is everyone's.

use crate::rules;

pub struct Sight {
    /// Its name as a quest done, once seen (kept by the server with the player's others).
    pub id: &'static str,
    pub en: &'static str,
    pub fr: &'static str,
    /// What is told of it.
    pub story: (&'static str, &'static str),
    /// Where it is from what it goes round, kilometres: in the station's frame; sunward, north and
    /// aside of a world; or as the ecliptic lies, from a star.
    pub at: [f64; 3],
    /// How far from its middle ships arrive, and go round it, metres.
    pub stand: f32,
    /// The radius of what bears ore in its middle, if any does, metres.
    pub ore: Option<f32>,
    pub round: Round,
}

/// In this order, always: their beacons go by it.
pub const SIGHTS: [Sight; 14] = [
    Sight {
        id: "sight-wrecks",
        en: "Graveyard of Titans",
        fr: "Cimetière des Titans",
        story: (
            "Three great ships came to rest here, nobody knows from where. Their holds can still \
             be mined.",
            "Trois grands vaisseaux se sont échoués ici, nul ne sait d'où ils venaient. Leurs \
             soutes se minent encore.",
        ),
        at: [70.0, 12.0, -60.0],
        stand: 2_600.0,
        ore: Some(420.0),
        round: Round::Station,
    },
    Sight {
        id: "sight-rings",
        en: "Circuit of Rings",
        fr: "Circuit des Anneaux",
        story: (
            "The pilots' race: through the twelve rings in order, against the clock.",
            "La course des pilotes : les douze anneaux dans l'ordre, contre la montre.",
        ),
        at: [-55.0, 20.0, -50.0],
        stand: 1_500.0,
        ore: None,
        round: Round::Station,
    },
    Sight {
        id: "sight-whales",
        en: "Song of the Leviathans",
        fr: "Chant des Léviathans",
        story: (
            "They sleep as they swim, a century to each dream. Go round them gently.",
            "Ils nagent en dormant, un siècle par rêve. Tournez autour d'eux doucement.",
        ),
        at: [20.0, 60.0, -110.0],
        stand: 1_900.0,
        ore: None,
        round: Round::Station,
    },
    Sight {
        id: "sight-tree",
        en: "World Tree",
        fr: "Arbre-Monde",
        story: (
            "A seed of the Earth in a globe of glass. The first settlers' children planted it.",
            "Une graine de la Terre dans un globe de verre. Les enfants des premiers colons \
             l'ont plantée.",
        ),
        at: [-100.0, -10.0, 40.0],
        stand: 2_300.0,
        ore: None,
        round: Round::Station,
    },
    Sight {
        id: "sight-clock",
        en: "Clock of Worlds",
        fr: "Horloge des Mondes",
        story: (
            "Rings within rings, and the eight planets at their pace: it has not been wound for \
             three hundred years, and keeps time.",
            "Des anneaux dans des anneaux, et les huit planètes à leur allure : on ne l'a pas \
             remontée depuis trois cents ans, et elle est à l'heure.",
        ),
        at: [90.0, 35.0, 50.0],
        stand: 2_400.0,
        ore: None,
        round: Round::Station,
    },
    Sight {
        id: "sight-ice",
        en: "Heart of the Comet",
        fr: "Cœur de la Comète",
        story: (
            "Caught on its way to the Sun and kept as it was: ice older than the Earth. It can \
             be mined.",
            "Attrapée en route vers le Soleil et gardée telle quelle : une glace plus vieille que \
             la Terre. Elle se mine.",
        ),
        at: [-30.0, -60.0, -120.0],
        stand: 2_200.0,
        ore: Some(620.0),
        round: Round::Station,
    },
    Sight {
        id: "sight-light",
        en: "Lighthouse of the Lost",
        fr: "Phare des Disparus",
        story: (
            "It turns for those who have not come back. Each lantern round it is someone who came \
             aboard this galaxy.",
            "Il tourne pour ceux qui ne sont pas rentrés. Chaque lanterne autour de lui est \
             quelqu'un qui est venu dans cette galaxie.",
        ),
        at: [0.0, 45.0, 90.0],
        stand: 2_300.0,
        ore: None,
        round: Round::Station,
    },
    Sight {
        id: "sight-colossus",
        en: "Colossus of the Threshold",
        fr: "Colosse du Seuil",
        story: (
            "The star-bearer, two kilometres high. Whoever leaves for the first time passes \
             before it.",
            "Le porteur d'étoile, haut de deux kilomètres. Qui part pour la première fois passe \
             devant lui.",
        ),
        at: [130.0, -30.0, -20.0],
        stand: 2_700.0,
        ore: None,
        round: Round::Station,
    },
    // The powers' own.
    Sight {
        id: "power-sol",
        en: "House of the Assembly",
        fr: "Maison de l'Assemblée",
        story: (
            "Twelve tiers of seats round one lectern, open to the stars: whoever speaks here is \
             heard on every world of the Sun. Anyone may ask for the floor.",
            "Douze rangs de sièges autour d'un seul pupitre, ouverts sur les étoiles : qui parle \
             ici est entendu sur tous les mondes du Soleil. N'importe qui peut demander la parole.",
        ),
        at: [19_000.0, 5_000.0, 9_000.0],
        stand: 2_300.0,
        ore: None,
        round: Round::World("Sol", crate::nav::EARTH),
    },
    Sight {
        id: "power-proxima",
        en: "Citadel of the Service",
        fr: "Citadelle du Service",
        story: (
            "Six bastions, one spire, forty warships in ranks that never break. Over the gate: \
             SERVE, THEN SPEAK. Recruits enter by the bottom. Some come out by the top.",
            "Six bastions, une flèche, quarante vaisseaux de guerre en rangs jamais rompus. Sur la \
             porte : SERS, PUIS PARLE. Les recrues entrent par le bas. Quelques-unes sortent par \
             le haut.",
        ),
        at: [17_000.0, 5_500.0, -9_000.0],
        stand: 2_700.0,
        ore: None,
        round: Round::World("Proxima", 1),
    },
    Sight {
        id: "power-merry",
        en: "Great Orbital Brewery",
        fr: "Grande Brasserie orbitale",
        story: (
            "The tankard is a kilometre high, and full. Barrels go down to the seven worlds from \
             here, day and night; the foam has its own weather.",
            "La chope fait un kilomètre de haut, et elle est pleine. D'ici, les tonneaux descendent \
             jour et nuit vers les sept mondes ; la mousse a sa propre météo.",
        ),
        at: [18_000.0, 5_000.0, 8_000.0],
        stand: 2_300.0,
        ore: None,
        round: Round::World(crate::powers::MERRY, 5),
    },
    // Those who are not of the Earth ([`crate::contact`]).
    Sight {
        id: "contact-beat",
        en: "Choir of the Two Hearts",
        fr: "Chœur des Deux Cœurs",
        story: (
            "Crystals as tall as towers, ringing in time with two dead stars. It is no echo: they \
             answer.",
            "Des cristaux hauts comme des tours, qui sonnent au rythme de deux étoiles mortes. Ce \
             n'est pas un écho : ils répondent.",
        ),
        at: [520.0, 260.0, 640.0],
        stand: 2_200.0,
        ore: None,
        round: Round::Star("PSR J0737−3039, the double pulsar"),
    },
    Sight {
        id: "contact-eye",
        en: "Eye of the Patient",
        fr: "Œil des Patients",
        story: (
            "Rings within rings, turned to the black hole, and steles without number round them. \
             Something in the middle has been looking at you since before you left.",
            "Des anneaux dans des anneaux, tournés vers le trou noir, et des stèles sans nombre \
             autour. Quelque chose au milieu vous regarde depuis avant votre départ.",
        ),
        at: [900.0, 320.0, -760.0],
        stand: 2_300.0,
        ore: None,
        round: Round::Star("Gaia BH1"),
    },
    Sight {
        id: "contact-garden",
        en: "Garden of the Ash-Sowers",
        fr: "Jardin des Semeurs de cendre",
        story: (
            "Under the shroud their sun left when it died, lanterns drift, alive, each a gardener. \
             They are sowing.",
            "Sous le linceul que leur soleil a laissé en mourant, des lanternes dérivent, vivantes, \
             jardinières chacune. Elles sèment.",
        ),
        at: [150_000.0, 60_000.0, 120_000.0],
        stand: 2_200.0,
        ore: None,
        round: Round::Star("Helix Nebula"),
    },
];

/// The first of them are the wonders round the station, those of the journal's quest; then the
/// powers' own; then the places of those who are not of the Earth.
pub const WONDERS: usize = 8;
pub const CONTACTS: usize = 11;

/// What a sight goes along with, its system by its name ([`crate::powers::system_named`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Round {
    Station,
    World(&'static str, usize),
    Star(&'static str),
}

impl Sight {
    pub fn name(&self, french: bool) -> &'static str {
        if french { self.fr } else { self.en }
    }

    /// The system it is in, by its number.
    pub fn system(&self) -> usize {
        match self.round {
            Round::Station => crate::nav::SOL,
            Round::World(name, _) | Round::Star(name) => {
                crate::powers::system_named(name).expect("a listed system")
            }
        }
    }

    /// Whether a ship there (in its frame) can mine it.
    pub fn within_mining_range(&self, p: [f32; 3]) -> bool {
        self.ore
            .is_some_and(|r| rules::distance(p, [0.0; 3]) <= r + rules::MINING_RANGE)
    }
}

/// The race of the [`SIGHTS`]' second: the rings' middles in its frame, in their order, and the
/// way each is gone through. They wind round the middle, up and down.
pub const RINGS: usize = 12;
pub const RING_RADIUS: f32 = 70.0;
/// The times under which one takes gold, silver, bronze, seconds.
pub const MEDALS: [f32; 3] = [52.0, 65.0, 90.0];

pub fn rings() -> [([f32; 3], [f32; 3]); RINGS] {
    let at = |k: f32| {
        let a = k / RINGS as f32 * std::f32::consts::TAU;
        // A long loop, folded: a figure of eight seen from ahead, coming nearer and going.
        [
            1_050.0 * a.sin(),
            420.0 * (2.0 * a).sin() * 0.9,
            -720.0 * a.cos(),
        ]
    };
    std::array::from_fn(|i| {
        let k = i as f32;
        let (a, b) = (at(k - 0.05), at(k + 0.05));
        let way = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let long = rules::distance(way, [0.0; 3]).max(1e-3);
        (at(k), way.map(|v| v / long))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sights_are_apart_and_near() {
        for (i, a) in SIGHTS.iter().enumerate().take(WONDERS) {
            let far = |b: [f64; 3]| (0..3).map(|k| (a.at[k] - b[k]).powi(2)).sum::<f64>().sqrt();
            // Clear of the station and its sisters, and near enough to be there in no time.
            assert!((60.0..200.0).contains(&far([0.0; 3])), "{}", a.en);
            assert!(
                SIGHTS[i + 1..WONDERS].iter().all(|b| far(b.at) > 50.0),
                "{}",
                a.en
            );
        }
    }

    #[test]
    fn those_farther_off_are_clear_of_what_they_go_round() {
        let nav = crate::nav::Nav::new();
        for (id, b) in (0u32..).zip(&nav.beacons) {
            let crate::nav::Anchor::Sight(i) = b.anchor else {
                continue;
            };
            let here = nav.system(b.system);
            assert_eq!(b.system, SIGHTS[i].system());
            let far = SIGHTS[i].at.map(|km| km * 1_000.0);
            let far = crate::orbit::length(far);
            let room = match SIGHTS[i].round {
                Round::Station => continue,
                Round::World(_, p) => here.planets[p].radius,
                Round::Star(_) => here.star.radius,
            };
            assert!(far > room * 2.0, "{}: {far} for {room}", b.en);
            let at = nav.beacon_world(id, 0.0);
            assert!(at.iter().all(|c| c.is_finite()));
        }
    }

    #[test]
    fn the_rings_leave_room_to_turn() {
        let rings = rings();
        for i in 0..RINGS {
            let next = (i + 1) % RINGS;
            let d = rules::distance(rings[i].0, rings[next].0);
            assert!((300.0..1_100.0).contains(&d), "{i}: {d}");
        }
    }
}
