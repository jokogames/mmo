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
    /// Where it is from the station, in its frame, kilometres.
    pub at: [f64; 3],
    /// How far from its middle ships arrive, and go round it, metres.
    pub stand: f32,
    /// The radius of what bears ore in its middle, if any does, metres.
    pub ore: Option<f32>,
}

/// In this order, always: their beacons go by it.
pub const SIGHTS: [Sight; 8] = [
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
    },
];

impl Sight {
    pub fn name(&self, french: bool) -> &'static str {
        if french { self.fr } else { self.en }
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
        for (i, a) in SIGHTS.iter().enumerate() {
            let far = |b: [f64; 3]| (0..3).map(|k| (a.at[k] - b[k]).powi(2)).sum::<f64>().sqrt();
            // Clear of the station and its sisters, and near enough to be there in no time.
            assert!((60.0..200.0).contains(&far([0.0; 3])), "{}", a.en);
            assert!(SIGHTS[i + 1..].iter().all(|b| far(b.at) > 50.0), "{}", a.en);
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
