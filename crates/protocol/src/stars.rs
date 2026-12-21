//! The real stars of the Milky Way, as astronomers know them: every star of the catalogues (AT-HYG,
//! from Tycho-2, Gaia DR3, Hipparcos and HYG; see `stars/README.md`) placed where it truly is.
//! The sky the player sees is made of them, from wherever the player is: no picture of the sky.
//!
//! A catalogue is a compact binary file, built offline by `mmo-starmap` from the published
//! tables. Space is cut into cubes of [`Catalog::cell_ly`] light years; each cell holds its stars
//! brightest first, so that a far cell costs nothing but its line in the index (its brightest star
//! and its total light), and a reader takes only as many of its stars as it can see.
//!
//! Positions are from the Sun, in the game's frame (x toward the vernal equinox, y toward the
//! ecliptic's north, the ecliptic's y along -z, as [`crate::nav::sky_direction`]), in thousandths
//! of a light year.

/// Light years in a parsec.
pub const LY_PER_PARSEC: f64 = 3.261_563_777;

/// The stars of the sky as the game ships them: every catalogued star brighter than magnitude 8
/// seen from the Sun, and every star within 100 light years.
pub const BRIGHT: &[u8] = include_bytes!("../stars/bright.bin");
/// The proper names of the stars (IAU), by catalogue id: `id<TAB>name` lines.
pub const NAMES: &str = include_str!("../stars/names.tsv");
/// The known planets of other stars (NASA Exoplanet Archive), by the id of their star.
pub const PLANETS: &str = include_str!("../stars/planets.tsv");

/// The catalogue ids of a few stars the game names.
pub const SUN: u32 = 1;
pub const PROXIMA_CENTAURI: u32 = 1_440_825;
pub const ALPHA_CENTAURI_A: u32 = 1_455_072;
pub const ALPHA_CENTAURI_B: u32 = 1_455_030;

const MAGIC: &[u8; 8] = b"MMOSTAR1";
const HEADER_BYTES: usize = 8 + 4 + 4 + 4;
const CELL_BYTES: usize = 24;
pub const RECORD_BYTES: usize = 20;

/// The star has a proper name in [`NAMES`].
pub const FLAG_NAMED: u8 = 1;
/// The star has known planets in [`PLANETS`].
pub const FLAG_PLANETS: u8 = 2;

/// One star of a catalogue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CatalogStar {
    /// The AT-HYG id: stable, it names the star's system in the game.
    pub id: u32,
    /// Thousandths of a light year from the Sun, in the game's frame.
    pub position: [i32; 3],
    /// Absolute visual magnitude, thousandths.
    pub absmag: i16,
    /// B−V colour index: `(bv + 0.5) * 100`, or 255 when unknown.
    pub bv: u8,
    pub flags: u8,
}

impl CatalogStar {
    /// Light years from the Sun, in the game's frame.
    pub fn position_ly(&self) -> [f64; 3] {
        self.position.map(|c| c as f64 / 1000.0)
    }

    pub fn absolute_magnitude(&self) -> f64 {
        self.absmag as f64 / 1000.0
    }

    pub fn color_index(&self) -> Option<f64> {
        (self.bv != 255).then(|| self.bv as f64 / 100.0 - 0.5)
    }

    /// How bright it looks from `viewer` (light years from the Sun).
    pub fn magnitude_from(&self, viewer: [f64; 3]) -> f64 {
        let p = self.position_ly();
        let d =
            ((p[0] - viewer[0]).powi(2) + (p[1] - viewer[1]).powi(2) + (p[2] - viewer[2]).powi(2))
                .sqrt();
        apparent_magnitude(self.absolute_magnitude(), d)
    }

    /// Linear RGB, its brightest channel at 1.
    pub fn color(&self) -> [f32; 3] {
        bv_color(self.color_index().unwrap_or(0.65))
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.id.to_le_bytes());
        for c in self.position {
            out.extend_from_slice(&c.to_le_bytes());
        }
        out.extend_from_slice(&self.absmag.to_le_bytes());
        out.push(self.bv);
        out.push(self.flags);
    }

    fn read(b: &[u8]) -> Self {
        let u = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        CatalogStar {
            id: u(0),
            position: [u(4) as i32, u(8) as i32, u(12) as i32],
            absmag: i16::from_le_bytes([b[16], b[17]]),
            bv: b[18],
            flags: b[19],
        }
    }
}

/// The apparent magnitude of a star of absolute magnitude `absmag` at `distance_ly`.
pub fn apparent_magnitude(absmag: f64, distance_ly: f64) -> f64 {
    let parsecs = (distance_ly / LY_PER_PARSEC).max(1e-9);
    absmag + 5.0 * parsecs.log10() - 5.0
}

/// A colour index for a star whose spectral class alone is known (its first letter).
pub fn spectral_color_index(spectral: &str) -> Option<f64> {
    Some(match spectral.trim_start().chars().next()? {
        'O' => -0.32,
        'B' => -0.16,
        'A' => 0.1,
        'F' => 0.42,
        'G' => 0.65,
        'K' => 1.1,
        'M' => 1.5,
        'L' | 'T' | 'Y' => 2.0,
        'D' => 0.0,
        _ => return None,
    })
}

/// The colour of a star of B−V index `bv`, linear RGB with its brightest channel at 1: its
/// temperature (Ballesteros' formula), then a black body's colour at it.
pub fn bv_color(bv: f64) -> [f32; 3] {
    let bv = bv.clamp(-0.4, 2.0);
    let t = 4600.0 * (1.0 / (0.92 * bv + 1.7) + 1.0 / (0.92 * bv + 0.62));
    blackbody(t)
}

/// A black body's colour at `kelvin`, linear RGB with its brightest channel at 1 (after Tanner
/// Helland's fit, in sRGB, then made linear).
pub fn blackbody(kelvin: f64) -> [f32; 3] {
    let t = kelvin.clamp(1000.0, 40_000.0) / 100.0;
    let r = if t <= 66.0 {
        255.0
    } else {
        329.698_727_446 * (t - 60.0).powf(-0.133_204_759_2)
    };
    let g = if t <= 66.0 {
        99.470_802_586_1 * t.ln() - 161.119_568_166_1
    } else {
        288.122_169_528_3 * (t - 60.0).powf(-0.075_514_849_2)
    };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.517_731_223_1 * (t - 10.0).ln() - 305.044_792_730_7
    };
    let linear = |c: f64| {
        let s = (c / 255.0).clamp(0.0, 1.0);
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let c = [linear(r), linear(g), linear(b)];
    let m = c[0].max(c[1]).max(c[2]).max(1e-9);
    c.map(|x| (x / m) as f32)
}

/// From J2000 equatorial axes (x toward the vernal equinox, z toward the north celestial pole) to
/// the game's frame, as [`crate::nav::sky_direction`].
pub fn equatorial_to_game(q: [f64; 3]) -> [f64; 3] {
    let e = 23.439_29f64.to_radians();
    let ecl_y = q[1] * e.cos() + q[2] * e.sin();
    let ecl_z = -q[1] * e.sin() + q[2] * e.cos();
    [q[0], ecl_z, -ecl_y]
}

/// A cell of a catalogue: a cube of space and what it holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// Which cube: its corner is `coords * cell_ly` light years from the Sun.
    pub coords: [i16; 3],
    first: u32,
    pub count: u32,
    /// The absolute magnitude of its brightest star.
    pub brightest: f32,
    /// The light of all its stars, in Suns.
    pub luminosity: f32,
}

/// A catalogue, read in place from its bytes.
pub struct Catalog<'a> {
    bytes: &'a [u8],
    pub cell_ly: f32,
    cells: Vec<Cell>,
    pub star_count: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct BadCatalog(pub &'static str);

impl<'a> Catalog<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, BadCatalog> {
        if bytes.len() < HEADER_BYTES || &bytes[..8] != MAGIC {
            return Err(BadCatalog("not a star catalogue"));
        }
        let u = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        let cell_ly = f32::from_bits(u(8));
        let cell_count = u(12) as usize;
        let star_count = u(16);
        let records = HEADER_BYTES + cell_count * CELL_BYTES;
        if bytes.len() != records + star_count as usize * RECORD_BYTES {
            return Err(BadCatalog("the catalogue's length is wrong"));
        }
        let mut cells = Vec::with_capacity(cell_count);
        for i in 0..cell_count {
            let at = HEADER_BYTES + i * CELL_BYTES;
            let c = |k: usize| i16::from_le_bytes([bytes[at + k], bytes[at + k + 1]]);
            let cell = Cell {
                coords: [c(0), c(2), c(4)],
                first: u(at + 8),
                count: u(at + 12),
                brightest: f32::from_bits(u(at + 16)),
                luminosity: f32::from_bits(u(at + 20)),
            };
            if cell.first as u64 + cell.count as u64 > star_count as u64 {
                return Err(BadCatalog("a cell lies past the end"));
            }
            cells.push(cell);
        }
        Ok(Catalog {
            bytes: &bytes[records..],
            cell_ly,
            cells,
            star_count,
        })
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// The brightest `limit` stars of a cell, brightest first.
    pub fn cell_stars(&self, cell: &Cell, limit: usize) -> impl Iterator<Item = CatalogStar> + '_ {
        let first = cell.first as usize;
        (first..first + (cell.count as usize).min(limit))
            .map(move |i| CatalogStar::read(&self.bytes[i * RECORD_BYTES..(i + 1) * RECORD_BYTES]))
    }

    pub fn stars(&self) -> impl Iterator<Item = CatalogStar> + '_ {
        self.bytes
            .as_chunks::<RECORD_BYTES>()
            .0
            .iter()
            .map(|b| CatalogStar::read(b))
    }

    /// The light of a cell seen from `viewer` (light years from the Sun), as a magnitude, from its
    /// centre: what it is worth drawing it as a whole.
    pub fn cell_magnitude(&self, cell: &Cell, viewer: [f64; 3]) -> f64 {
        let size = self.cell_ly as f64;
        let centre = cell.coords.map(|c| (c as f64 + 0.5) * size);
        let d = ((centre[0] - viewer[0]).powi(2)
            + (centre[1] - viewer[1]).powi(2)
            + (centre[2] - viewer[2]).powi(2))
        .sqrt();
        let absmag = SUN_ABSOLUTE_MAGNITUDE - 2.5 * (cell.luminosity.max(1e-9) as f64).log10();
        apparent_magnitude(absmag, d.max(size * 0.5))
    }

    /// Writes a catalogue of `stars`, in cells of `cell_ly` light years.
    pub fn write(mut stars: Vec<CatalogStar>, cell_ly: f32) -> Vec<u8> {
        let size = cell_ly as f64;
        let cell_of = |s: &CatalogStar| {
            s.position_ly()
                .map(|c| (c / size).floor().clamp(i16::MIN as f64, i16::MAX as f64) as i16)
        };
        stars.sort_by(|a, b| {
            cell_of(a)
                .cmp(&cell_of(b))
                .then(a.absmag.cmp(&b.absmag))
                .then(a.id.cmp(&b.id))
        });
        let mut cells: Vec<Cell> = Vec::new();
        for (i, s) in stars.iter().enumerate() {
            let coords = cell_of(s);
            let light = 10f64.powf(0.4 * (SUN_ABSOLUTE_MAGNITUDE - s.absolute_magnitude())) as f32;
            match cells.last_mut() {
                Some(cell) if cell.coords == coords => {
                    cell.count += 1;
                    cell.luminosity += light;
                }
                _ => cells.push(Cell {
                    coords,
                    first: i as u32,
                    count: 1,
                    brightest: s.absolute_magnitude() as f32,
                    luminosity: light,
                }),
            }
        }
        let mut out = Vec::with_capacity(
            HEADER_BYTES + cells.len() * CELL_BYTES + stars.len() * RECORD_BYTES,
        );
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&cell_ly.to_bits().to_le_bytes());
        out.extend_from_slice(&(cells.len() as u32).to_le_bytes());
        out.extend_from_slice(&(stars.len() as u32).to_le_bytes());
        for c in &cells {
            for k in c.coords {
                out.extend_from_slice(&k.to_le_bytes());
            }
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&c.first.to_le_bytes());
            out.extend_from_slice(&c.count.to_le_bytes());
            out.extend_from_slice(&c.brightest.to_bits().to_le_bytes());
            out.extend_from_slice(&c.luminosity.to_bits().to_le_bytes());
        }
        for s in &stars {
            s.write(&mut out);
        }
        out
    }
}

/// The Sun's absolute visual magnitude.
pub const SUN_ABSOLUTE_MAGNITUDE: f64 = 4.83;

/// The proper name of a star, if it has one.
pub fn proper_name(id: u32) -> Option<&'static str> {
    NAMES.lines().find_map(|line| {
        let (i, name) = line.split_once('\t')?;
        (i.parse::<u32>().ok()? == id).then_some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn star(id: u32, ly: [f64; 3], absmag: f64) -> CatalogStar {
        CatalogStar {
            id,
            position: ly.map(|c| (c * 1000.0).round() as i32),
            absmag: (absmag * 1000.0).round() as i16,
            bv: 115,
            flags: 0,
        }
    }

    #[test]
    fn a_catalogue_reads_back_what_was_written() {
        let stars = vec![
            star(3, [10.0, 0.0, 0.0], 5.0),
            star(1, [0.0, 0.0, 0.0], 4.83),
            star(2, [12.0, 1.0, 3.0], -1.0),
            star(4, [-900.0, 20.0, 5.0], 0.5),
        ];
        let bytes = Catalog::write(stars.clone(), 500.0);
        let catalog = Catalog::parse(&bytes).unwrap();
        assert_eq!(catalog.star_count, 4);
        assert_eq!(catalog.cells().len(), 2);
        let mut back: Vec<_> = catalog.stars().collect();
        back.sort_by_key(|s| s.id);
        let mut want = stars;
        want.sort_by_key(|s| s.id);
        assert_eq!(back, want);
        // Within a cell, the brightest first.
        let near = catalog
            .cells()
            .iter()
            .find(|c| c.coords == [0, 0, 0])
            .unwrap();
        let ids: Vec<_> = catalog.cell_stars(near, 10).map(|s| s.id).collect();
        assert_eq!(ids, vec![2, 1, 3]);
        assert_eq!(catalog.cell_stars(near, 1).count(), 1);
        assert!((near.brightest + 1.0).abs() < 1e-3);
    }

    #[test]
    fn a_damaged_catalogue_is_refused() {
        let bytes = Catalog::write(vec![star(1, [0.0; 3], 4.83)], 500.0);
        assert!(Catalog::parse(&bytes[..bytes.len() - 1]).is_err());
        assert!(Catalog::parse(b"nothing at all here").is_err());
    }

    #[test]
    fn magnitudes_follow_distance() {
        // At ten parsecs, apparent is absolute.
        assert!((apparent_magnitude(4.83, 10.0 * LY_PER_PARSEC) - 4.83).abs() < 1e-9);
        // The Sun from the Earth.
        let au_in_ly = 1.0 / 63_241.077;
        assert!((apparent_magnitude(4.83, au_in_ly) + 26.74).abs() < 0.05);
        // Ten times as far: five magnitudes fainter.
        let s = star(9, [100.0, 0.0, 0.0], 0.0);
        let near = s.magnitude_from([90.0, 0.0, 0.0]);
        let far = s.magnitude_from([0.0, 0.0, 0.0]);
        assert!((far - near - 5.0).abs() < 1e-6);
    }

    #[test]
    fn colours_go_from_blue_to_red() {
        let blue = bv_color(-0.3);
        let sun = bv_color(0.65);
        let red = bv_color(1.8);
        assert!(blue[2] >= blue[0]);
        assert!(red[0] > red[2] * 3.0);
        assert!(sun[0] >= sun[2] && sun[2] > 0.5);
        for c in [blue, sun, red] {
            assert!(c.iter().all(|x| (0.0..=1.0).contains(x)));
            assert!(c.contains(&1.0));
        }
        assert_eq!(spectral_color_index("M5Ve"), Some(1.5));
        assert_eq!(spectral_color_index(""), None);
    }

    #[test]
    fn the_frame_agrees_with_the_sky_directions() {
        let (ra, dec) = (101.287f64.to_radians(), (-16.716f64).to_radians());
        let q = [dec.cos() * ra.cos(), dec.cos() * ra.sin(), dec.sin()];
        let a = equatorial_to_game(q);
        let b = crate::nav::sky_direction(101.287, -16.716);
        for k in 0..3 {
            assert!((a[k] - b[k]).abs() < 1e-12);
        }
    }

    #[test]
    fn the_shipped_sky_holds_the_stars_it_should() {
        let catalog = Catalog::parse(BRIGHT).unwrap();
        let ids: std::collections::HashSet<_> = catalog.stars().map(|s| s.id).collect();
        for id in [SUN, PROXIMA_CENTAURI, ALPHA_CENTAURI_A, ALPHA_CENTAURI_B] {
            assert!(ids.contains(&id), "{id}");
        }
        assert!(catalog.star_count > 30_000);
        let sirius = catalog
            .stars()
            .find(|s| proper_name(s.id) == Some("Sirius"));
        let sirius = sirius.expect("Sirius is named");
        assert!((sirius.magnitude_from([0.0; 3]) + 1.46).abs() < 0.4);
        assert_eq!(proper_name(PROXIMA_CENTAURI), Some("Proxima Centauri"));
        // Proxima from the catalogue, where the game's portal puts it.
        let proxima = catalog.stars().find(|s| s.id == PROXIMA_CENTAURI).unwrap();
        let p = proxima.position_ly();
        let d = crate::nav::sky_direction(217.4290, -62.6795);
        let r = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        assert!((r - 4.2465).abs() < 0.01, "{r}");
        for k in 0..3 {
            assert!((p[k] / r - d[k]).abs() < 1e-3);
        }
    }
}
