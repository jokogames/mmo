//! The powers that share the known sky in 2144, one to a system: how each is ruled, what it is
//! like to live there, and what its worlds are known for. Beyond them, nobody's space.

use crate::nav::{PROXIMA, SOL};

pub struct Power {
    pub en: &'static str,
    pub fr: &'static str,
    /// How it is ruled, in a few words.
    pub regime: (&'static str, &'static str),
    pub motto: (&'static str, &'static str),
    pub story: (&'static str, &'static str),
    /// Its colour, sRGB.
    pub color: [f32; 3],
}

pub const POWERS: [Power; 3] = [
    Power {
        en: "Assembly of Sol",
        fr: "Assemblée de Sol",
        regime: ("Democracy", "Démocratie"),
        motto: ("Every voice, every world.", "Chaque voix, chaque monde."),
        story: (
            "Twelve worlds and hundreds of moons send their deputies to one Assembly, drawn by lot \
             and by vote. It argues about everything, slowly, and has not fought a war in sixty \
             years. It paid for Everlasting Encounter: the vote on leaving lasted nine days.",
            "Douze mondes et des centaines de lunes envoient leurs députés, tirés au sort et élus, \
             à une seule Assemblée. Elle débat de tout, lentement, et n'a pas fait la guerre depuis \
             soixante ans. Elle a payé l'Éternelle Rencontre : le vote du départ a duré neuf jours.",
        ),
        color: [0.42, 0.68, 1.0],
    },
    Power {
        en: "Proxima Command",
        fr: "Commandement de Proxima",
        regime: ("Military dictatorship", "Dictature militaire"),
        motto: ("Serve, then speak.", "Sers, puis parle."),
        story: (
            "The first colony starved, and its soldiers took over. They never gave power back: only \
             those who have served may vote, and only for those who command. Everyone is free to \
             leave; those who stay are fed, taught, drilled, and told that the Big Rip is an enemy \
             like any other.",
            "La première colonie est morte de faim, et ses soldats ont pris les choses en main. Ils \
             n'ont jamais rendu le pouvoir : seul vote qui a servi, et seulement pour qui commande. \
             Chacun est libre de partir ; qui reste est nourri, instruit, entraîné, et apprend que \
             le Big Rip est un ennemi comme un autre.",
        ),
        color: [1.0, 0.27, 0.2],
    },
    Power {
        en: "Seven Merry Worlds",
        fr: "Les Sept Mondes en Fête",
        regime: ("Festival committee", "Comité des fêtes"),
        motto: ("Last orders? Never.", "La dernière ? Jamais."),
        story: (
            "Seven worlds packed round a small red star, seven ways of brewing. There is no \
             government but a festival committee, elected by applause each spring. People come from \
             everywhere for the beer, the shows and the holidays; a good many forget to go home.",
            "Sept mondes serrés autour d'une petite étoile rouge, sept façons de brasser. Pas de \
             gouvernement, mais un comité des fêtes, élu à l'applaudimètre chaque printemps. On \
             vient de partout pour la bière, les spectacles et les vacances ; beaucoup oublient de \
             rentrer.",
        ),
        color: [1.0, 0.68, 0.2],
    },
];

/// The star system of the festivals.
pub const MERRY: &str = "TRAPPIST-1";

/// What each of its seven worlds brews, from the star outwards.
pub const BEERS: [(&str, &str); 7] = [
    (
        "Volcano stout, roasted on the ground itself",
        "Stout des volcans, torréfiée à même le sol",
    ),
    (
        "Red ale, sour as its rain",
        "Rousse, acide comme ses pluies",
    ),
    (
        "Night lager, the one of the city that never sleeps",
        "Blonde de nuit, celle de la ville qui ne dort jamais",
    ),
    (
        "Wheat beer, brewed by the station's biologists",
        "Blanche, brassée par les biologistes de la station",
    ),
    (
        "Abbey triple: the monks of the far shore keep the recipe",
        "Triple d'abbaye : les moines de l'autre rive gardent la recette",
    ),
    (
        "Wild lambic, left open to the wind for three winters",
        "Lambic sauvage, laissée au vent trois hivers",
    ),
    (
        "Ice bock, eighteen degrees, cut with an axe",
        "Bock de glace, dix-huit degrés, se coupe à la hache",
    ),
];

impl Power {
    pub fn name(&self, french: bool) -> &'static str {
        if french { self.fr } else { self.en }
    }
}

/// The merry system's number.
pub fn merry() -> usize {
    static AT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *AT.get_or_init(|| system_named(MERRY).expect("a listed star"))
}

/// The number of a listed system, by its star's English name.
pub fn system_named(name: &str) -> Option<usize> {
    match name {
        "Sol" => return Some(SOL),
        "Proxima" => return Some(PROXIMA),
        _ => {}
    }
    (crate::reach::reachable().iter())
        .position(|r| r.name == name)
        .map(|k| crate::reach::FIRST + k)
        .or_else(|| {
            (crate::exotic::exotics().iter())
                .position(|e| e.en == name)
                .map(|k| crate::nav::first_exotic() + k)
        })
}

/// Who holds a system, if anyone does.
pub fn power_of(system: usize) -> Option<&'static Power> {
    let i = match system {
        SOL => 0,
        PROXIMA => 1,
        s if s == merry() => 2,
        _ => return None,
    };
    Some(&POWERS[i])
}

/// What a world brews.
pub fn beer_of(system: usize, planet: usize) -> Option<(&'static str, &'static str)> {
    (system == merry())
        .then(|| BEERS.get(planet).copied())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_systems_have_their_power_and_the_others_none() {
        assert_eq!(power_of(SOL).unwrap().regime.0, "Democracy");
        assert_eq!(power_of(PROXIMA).unwrap().regime.0, "Military dictatorship");
        assert_eq!(power_of(merry()).unwrap().regime.0, "Festival committee");
        assert!(power_of(crate::nav::first_exotic()).is_none());
        let worlds = &crate::nav::systems()[merry()].planets;
        assert_eq!(worlds.len(), BEERS.len());
    }
}
