# The real stars

The game's sky is made of the stars astronomers have catalogued, each placed where it truly is
(`mmo_protocol::stars`). These files are built by `mmo-starmap` (`crates/starmap`) and are data,
not code: they keep the licences of their sources.

- `bright.bin`: every star brighter than magnitude 8 seen from the Sun, every star within 100
  light years and every star with known planets (about 49 000), in the game's binary format.
- `names.tsv`: the stars' proper names (IAU), and the names of planet-holding stars added from the
  NASA Exoplanet Archive.
- `planets.tsv`: the known planets of other stars, by the catalogue id of their star.

The whole catalogue (`all.bin`, about 2.5 million stars, 52 MB) is built the same way and is not
kept in the repository.

## Sources and licences

- **AT-HYG v4.0**, by David Nash (Astronexus), https://codeberg.org/astronexus/athyg, licensed
  under the Creative Commons Attribution-ShareAlike 4.0 International licence
  (https://creativecommons.org/licenses/by-sa/4.0/). It combines Tycho-2 (ESA, Høg et al. 2000),
  Gaia DR3 (ESA/Gaia/DPAC), Hipparcos (ESA) and the HYG database. `bright.bin` and `names.tsv` are
  adapted from it (selected, reprojected to the game's frame and packed), and are shared under the
  same licence: CC BY-SA 4.0.
- **NASA Exoplanet Archive**, Planetary Systems Composite Parameters table
  (https://exoplanetarchive.ipac.caltech.edu/), downloaded on 2026-12-21. This research has made
  use of the NASA Exoplanet Archive, which is operated by the California Institute of Technology,
  under contract with the National Aeronautics and Space Administration under the Exoplanet
  Exploration Program.
- This work has made use of data from the European Space Agency (ESA) mission Gaia
  (https://www.cosmos.esa.int/gaia), processed by the Gaia Data Processing and Analysis Consortium
  (DPAC). Credit: ESA/Gaia/DPAC.

## Building them again

```sh
mkdir -p catalogs/athyg catalogs/exoplanets
curl -L -o catalogs/athyg/athyg_40.csv.gz https://codeberg.org/astronexus/athyg/media/branch/main/data/athyg_40.csv.gz
curl -L -o catalogs/exoplanets/pscomppars.csv "https://exoplanetarchive.ipac.caltech.edu/TAP/sync?query=select+pl_name,hostname,hd_name,hip_name,gaia_dr3_id,sy_snum,sy_pnum,pl_orbper,pl_orbsmax,pl_orbeccen,pl_orbincl,pl_rade,pl_bmasse,pl_eqt,pl_dens,st_spectype,st_teff,st_rad,st_mass,st_lum,st_age,ra,dec,sy_dist,sy_vmag+from+pscomppars&format=csv"
cargo run -p mmo-starmap --release -- catalogs/athyg/athyg_40.csv.gz catalogs/exoplanets/pscomppars.csv catalogs/out
cp catalogs/out/shipped/* crates/protocol/stars/
```
