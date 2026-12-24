//! Voxels: everything built aboard is made of cubes on a grid. A [`Grid`] holds them sparsely, in
//! chunks of 16³, each voxel an index into the grid's palette of [`Paint`]s; [`Grid::meshes`]
//! turns them into meshes, face by face where they meet air, merged into the largest rectangles
//! that share a paint and a shading (greedy meshing), darkened in the corners (ambient occlusion
//! baked into the vertex colours).
//!
//! A grid has its own size of voxel: a quarter of a metre aboard, a sixteenth for a person, metres
//! for the giant station seen from afar.

use std::collections::VecDeque;

// (Faster to hash than the standard ones: the station is millions of voxels.)
use bevy::platform::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::device;

/// A chunk is this many voxels a side.
const CHUNK: i32 = 16;
const CHUNK_VOLUME: usize = (CHUNK * CHUNK * CHUNK) as usize;
/// Meshes are cut in regions of this many chunks a side, so what is off screen is not drawn and
/// a change draws again only its region. Grids that never change and are seen whole from afar
/// take larger regions: fewer meshes to move every frame.
const REGION: i32 = 4;
/// What glows is drawn this bright: windows and lights read without dazzling.
const GLOW: f32 = 0.6;

/// How a voxel is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Finish {
    /// Stucco, fabric, wood, leaves: rough.
    Matte,
    /// Marble, lacquer: smooth and shining.
    Polished,
    /// Gold, bronze.
    Metal,
    /// Lights, screens, windows: unlit, bright enough for the bloom.
    Glow,
    /// Stained glass: see-through, faintly lit.
    Glass,
    /// An active block's, which is not a plain cube: a small machine with screens
    /// ([`crate::device`]).
    Screen,
}

/// A voxel's paint: its colour (linear, alpha for glass) and its finish.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Paint {
    pub color: [f32; 4],
    pub finish: Finish,
}

/// A voxel: an index into its grid's palette; 0 is air.
pub type Voxel = u8;
pub const AIR: Voxel = 0;

#[derive(Clone)]
pub struct Grid {
    /// Metres a side of a voxel.
    pub scale: f32,
    /// Where voxel (0, 0, 0)'s lowest corner is, in metres.
    pub origin: Vec3,
    palette: Vec<Paint>,
    chunks: HashMap<IVec3, Box<[Voxel; CHUNK_VOLUME]>>,
    /// Chunks a side of a region.
    region: i32,
}

fn split(p: IVec3) -> (IVec3, usize) {
    let chunk = p.div_euclid(IVec3::splat(CHUNK));
    let l = p.rem_euclid(IVec3::splat(CHUNK));
    (chunk, (l.x + CHUNK * (l.y + CHUNK * l.z)) as usize)
}

impl Grid {
    pub fn new(scale: f32) -> Self {
        Self::with_origin(scale, Vec3::ZERO)
    }

    pub fn with_origin(scale: f32, origin: Vec3) -> Self {
        Self {
            scale,
            origin,
            palette: vec![Paint {
                color: [0.0; 4],
                finish: Finish::Matte,
            }],
            chunks: HashMap::new(),
            region: REGION,
        }
    }

    /// An empty grid with the same size of voxel and the same paints, voxel (0, 0, 0) centred on
    /// its origin: a ship's, from the station's.
    pub fn empty_like(&self) -> Self {
        Self {
            scale: self.scale,
            origin: Vec3::splat(-self.scale / 2.0),
            palette: self.palette.clone(),
            chunks: HashMap::new(),
            region: REGION,
        }
    }

    /// Every voxel that is not air, and where.
    pub fn voxels(&self) -> impl Iterator<Item = (IVec3, Voxel)> + '_ {
        self.chunks.iter().flat_map(|(key, chunk)| {
            chunk.iter().enumerate().filter_map(move |(i, &v)| {
                let i = i as i32;
                let local = IVec3::new(i % CHUNK, (i / CHUNK) % CHUNK, i / (CHUNK * CHUNK));
                (v != AIR).then_some((*key * CHUNK + local, v))
            })
        })
    }

    /// The box its chunks fill, in metres in its frame; none when it is empty.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let mut keys = self.chunks.keys();
        let first = *keys.next()?;
        let (lo, hi) = keys.fold((first, first), |(lo, hi), k| (lo.min(*k), hi.max(*k)));
        let size = self.scale * CHUNK as f32;
        Some((
            self.origin + lo.as_vec3() * size,
            self.origin + (hi + IVec3::ONE).as_vec3() * size,
        ))
    }

    /// The voxel a point (metres, in the grid's frame) is in.
    pub fn at_point(&self, p: Vec3) -> Voxel {
        self.get(((p - self.origin) / self.scale).floor().as_ivec3())
    }

    /// Cut in regions of this many chunks a side.
    pub fn with_region(mut self, chunks: i32) -> Self {
        self.region = chunks.max(1);
        self
    }

    /// The voxel of this paint (the same one each time it is asked for).
    pub fn paint(&mut self, color: [f32; 3], finish: Finish) -> Voxel {
        self.paint_rgba([color[0], color[1], color[2], 1.0], finish)
    }

    pub fn paint_rgba(&mut self, color: [f32; 4], finish: Finish) -> Voxel {
        let paint = Paint { color, finish };
        if let Some(i) = self.palette.iter().skip(1).position(|p| *p == paint) {
            return (i + 1) as Voxel;
        }
        assert!(
            self.palette.len() < 256,
            "a grid's palette holds 255 paints"
        );
        self.palette.push(paint);
        (self.palette.len() - 1) as Voxel
    }

    /// One more paint, though the grid may have the same already: what tells them apart is not
    /// how they are painted.
    pub fn add_paint(&mut self, color: [f32; 3], finish: Finish) {
        assert!(
            self.palette.len() < 256,
            "a grid's palette holds 255 paints"
        );
        let [r, g, b] = color;
        self.palette.push(Paint {
            color: [r, g, b, 1.0],
            finish,
        });
    }

    pub fn finish(&self, voxel: Voxel) -> Finish {
        self.palette[voxel as usize].finish
    }

    pub fn get(&self, p: IVec3) -> Voxel {
        let (chunk, i) = split(p);
        self.chunks.get(&chunk).map_or(AIR, |c| c[i])
    }

    pub fn set(&mut self, p: IVec3, voxel: Voxel) {
        let (chunk, i) = split(p);
        if voxel == AIR {
            if let Some(c) = self.chunks.get_mut(&chunk) {
                c[i] = AIR;
            }
            return;
        }
        self.chunks
            .entry(chunk)
            .or_insert_with(|| Box::new([AIR; CHUNK_VOLUME]))[i] = voxel;
    }

    /// A voxel's centre, in metres.
    pub fn center(&self, p: IVec3) -> Vec3 {
        self.origin + (p.as_vec3() + 0.5) * self.scale
    }

    /// Every voxel whose centre lies in the box between two corners (metres) set to `voxel`.
    pub fn fill(&mut self, min: Vec3, max: Vec3, voxel: Voxel) {
        self.shape(min, max, |_| Some(voxel));
    }

    /// Every voxel whose centre lies in the box between two corners (metres) asked what it is
    /// (from its centre): `Some` sets it (to air too), `None` leaves it as it is.
    pub fn shape(&mut self, min: Vec3, max: Vec3, mut what: impl FnMut(Vec3) -> Option<Voxel>) {
        let lo = ((min - self.origin) / self.scale - 0.5).ceil().as_ivec3();
        let hi = ((max - self.origin) / self.scale - 0.5).floor().as_ivec3();
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let p = IVec3::new(x, y, z);
                    if let Some(v) = what(self.center(p)) {
                        self.set(p, v);
                    }
                }
            }
        }
    }

    /// The meshes, one per region and finish, in the grid's frame (metres).
    pub fn meshes(&self) -> Vec<(Finish, Mesh)> {
        self.regions()
            .into_iter()
            .flat_map(|region| self.region_meshes(region))
            .collect()
    }

    /// The regions that have voxels.
    pub fn regions(&self) -> HashSet<IVec3> {
        self.chunks
            .keys()
            .map(|key| key.div_euclid(IVec3::splat(self.region)))
            .collect()
    }

    /// The region a voxel is in.
    pub fn region_of(&self, p: IVec3) -> IVec3 {
        p.div_euclid(IVec3::splat(CHUNK))
            .div_euclid(IVec3::splat(self.region))
    }

    /// One region's meshes, one per finish.
    pub fn region_meshes(&self, region: IVec3) -> Vec<(Finish, Mesh)> {
        let mut faces: HashMap<Finish, Faces> = HashMap::new();
        let n = self.region;
        for z in 0..n {
            for y in 0..n {
                for x in 0..n {
                    let key = region * n + IVec3::new(x, y, z);
                    let Some(chunk) = self.chunks.get(&key) else {
                        continue;
                    };
                    if chunk.iter().all(|v| *v == AIR) {
                        continue;
                    }
                    let padded = self.padded(key, chunk);
                    self.mesh_chunk(key, &padded, &mut faces);
                }
            }
        }
        faces
            .into_iter()
            .filter(|(_, faces)| !faces.indices.is_empty())
            .map(|(finish, faces)| (finish, faces.build()))
            .collect()
    }

    /// The voxels a box (metres, in the grid's frame) overlaps, from the lowest to the highest.
    fn cells_of(&self, min: Vec3, max: Vec3) -> (IVec3, IVec3) {
        let lo = ((min - self.origin) / self.scale).floor().as_ivec3();
        let hi = ((max - self.origin) / self.scale).ceil().as_ivec3() - IVec3::ONE;
        (lo, hi)
    }

    /// Whether any voxel overlaps the box between two corners (metres, in the grid's frame).
    pub fn solid_in(&self, min: Vec3, max: Vec3) -> bool {
        let (lo, hi) = self.cells_of(min, max);
        (lo.z..=hi.z).any(|z| {
            (lo.y..=hi.y).any(|y| (lo.x..=hi.x).any(|x| self.get(IVec3::new(x, y, z)) != AIR))
        })
    }

    /// The top of the highest voxel under a footprint (`min` and `max` on x and z), between two
    /// heights: what a body standing there would rest on.
    pub fn floor_under(&self, min: Vec2, max: Vec2, from: f32, down_to: f32) -> Option<f32> {
        let (lo, hi) = self.cells_of(
            Vec3::new(min.x, down_to, min.y),
            Vec3::new(max.x, from, max.y),
        );
        (lo.y..=hi.y).rev().find_map(|y| {
            let hit =
                (lo.z..=hi.z).any(|z| (lo.x..=hi.x).any(|x| self.get(IVec3::new(x, y, z)) != AIR));
            let top = self.origin.y + (y + 1) as f32 * self.scale;
            (hit && top <= from + 1e-4).then_some(top)
        })
    }

    /// The paints of a finish, in order.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn paints_of(&self, finish: Finish) -> Vec<Voxel> {
        (1..self.palette.len())
            .filter(|&i| self.palette[i].finish == finish && !self.is_spare(i as Voxel))
            .map(|i| i as Voxel)
            .collect()
    }

    /// How many paints the grid has (air included).
    pub fn paint_count(&self) -> usize {
        self.palette.len()
    }

    /// The palette filled up to `index` (the next paint's) with spare paints: unseen, offered
    /// by no wheel, there so that the paints after them have the indices they must have.
    pub fn pad_to(&mut self, index: usize) {
        while self.palette.len() < index {
            self.palette.push(Paint {
                color: [0.0; 4],
                finish: Finish::Glass,
            });
        }
    }

    /// Whether a paint is one of those spare ones.
    pub fn is_spare(&self, voxel: Voxel) -> bool {
        self.palette
            .get(voxel as usize)
            .is_some_and(|p| p.color == [0.0; 4] && p.finish == Finish::Glass)
    }

    /// A paint's colour.
    pub fn color(&self, voxel: Voxel) -> [f32; 4] {
        self.palette[voxel as usize].color
    }

    /// The first voxel a ray meets within `reach` metres, and the face it meets (the normal of
    /// that face, pointing back toward where the ray came from).
    pub fn raycast(&self, from: Vec3, dir: Vec3, reach: f32) -> Option<(IVec3, IVec3)> {
        let dir = dir.try_normalize()?;
        let o = (from - self.origin) / self.scale;
        let mut cell = o.floor().as_ivec3();
        let step = dir.signum().as_ivec3();
        let inverse = dir.abs().recip();
        let mut next = Vec3::ZERO;
        for axis in 0..3 {
            next[axis] = if dir[axis] > 0.0 {
                (cell[axis] as f32 + 1.0 - o[axis]) * inverse[axis]
            } else if dir[axis] < 0.0 {
                (o[axis] - cell[axis] as f32) * inverse[axis]
            } else {
                f32::INFINITY
            };
        }
        let limit = reach / self.scale;
        let mut normal = IVec3::ZERO;
        loop {
            if self.get(cell) != AIR {
                return Some((cell, normal));
            }
            let axis = if next.x < next.y && next.x < next.z {
                0
            } else if next.y < next.z {
                1
            } else {
                2
            };
            if next[axis] > limit {
                return None;
            }
            cell[axis] += step[axis];
            normal = IVec3::ZERO;
            normal[axis] = -step[axis];
            next[axis] += inverse[axis];
        }
    }

    /// A chunk with a voxel of its neighbours' all round.
    fn padded(&self, key: IVec3, chunk: &[Voxel; CHUNK_VOLUME]) -> Vec<Voxel> {
        const P: i32 = CHUNK + 2;
        let mut out = vec![AIR; (P * P * P) as usize];
        let mut near: HashMap<IVec3, Option<&[Voxel; CHUNK_VOLUME]>> = HashMap::new();
        for z in -1..=CHUNK {
            for y in -1..=CHUNK {
                for x in -1..=CHUNK {
                    let inside = (0..CHUNK).contains(&x)
                        && (0..CHUNK).contains(&y)
                        && (0..CHUNK).contains(&z);
                    let v = if inside {
                        chunk[(x + CHUNK * (y + CHUNK * z)) as usize]
                    } else {
                        let p = key * CHUNK + IVec3::new(x, y, z);
                        let (other, i) = split(p);
                        near.entry(other)
                            .or_insert_with(|| self.chunks.get(&other).map(|b| &**b))
                            .map_or(AIR, |c| c[i])
                    };
                    out[((x + 1) + P * ((y + 1) + P * (z + 1))) as usize] = v;
                }
            }
        }
        out
    }

    fn mesh_chunk(&self, key: IVec3, padded: &[Voxel], out: &mut HashMap<Finish, Faces>) {
        const P: i32 = CHUNK + 2;
        let at = |p: IVec3| padded[((p.x + 1) + P * ((p.y + 1) + P * (p.z + 1))) as usize];
        let solid = |v: Voxel| v != AIR && self.finish(v) != Finish::Glass;
        // An active block does not fill its cell: what is behind it shows round its corners.
        let device = |v: Voxel| v != AIR && self.finish(v) == Finish::Screen;
        self.mesh_devices(key, padded, out);
        // Each of the six directions: the axis it is along, its sign.
        for axis in 0..3 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            for positive in [false, true] {
                let mut normal = IVec3::ZERO;
                normal[axis] = if positive { 1 } else { -1 };
                for d in 0..CHUNK {
                    // The faces of this slice: their voxel and their four corners' shading.
                    let mut mask: Vec<Option<(Voxel, [u8; 4])>> =
                        vec![None; (CHUNK * CHUNK) as usize];
                    for j in 0..CHUNK {
                        for i in 0..CHUNK {
                            let mut p = IVec3::ZERO;
                            p[axis] = d;
                            p[u] = i;
                            p[v] = j;
                            let here = at(p);
                            if here == AIR || device(here) {
                                continue;
                            }
                            let there = at(p + normal);
                            let glass = self.finish(here) == Finish::Glass;
                            let hidden = if glass { there != AIR } else { solid(there) };
                            if hidden && !device(there) {
                                continue;
                            }
                            // Ambient occlusion at the face's corners, from the voxels in front.
                            let front = p + normal;
                            let mut eu = IVec3::ZERO;
                            eu[u] = 1;
                            let mut ev = IVec3::ZERO;
                            ev[v] = 1;
                            let mut ao = [3u8; 4];
                            if self.finish(here) != Finish::Glow && !glass {
                                for (k, (su, sv)) in
                                    [(-1, -1), (1, -1), (1, 1), (-1, 1)].into_iter().enumerate()
                                {
                                    let s1 = solid(at(front + eu * su));
                                    let s2 = solid(at(front + ev * sv));
                                    let c = solid(at(front + eu * su + ev * sv));
                                    ao[k] = if (s1 && s2) || device(there) {
                                        0
                                    } else {
                                        3 - (s1 as u8 + s2 as u8 + c as u8)
                                    };
                                }
                            }
                            mask[(i + j * CHUNK) as usize] = Some((here, ao));
                        }
                    }
                    // Greedy: the widest run, then as many rows of it as match.
                    for j in 0..CHUNK {
                        let mut i = 0;
                        while i < CHUNK {
                            let Some(face) = mask[(i + j * CHUNK) as usize] else {
                                i += 1;
                                continue;
                            };
                            let mut w = 1;
                            while i + w < CHUNK && mask[(i + w + j * CHUNK) as usize] == Some(face)
                            {
                                w += 1;
                            }
                            let mut h = 1;
                            'rows: while j + h < CHUNK {
                                for k in 0..w {
                                    if mask[(i + k + (j + h) * CHUNK) as usize] != Some(face) {
                                        break 'rows;
                                    }
                                }
                                h += 1;
                            }
                            for jj in 0..h {
                                for k in 0..w {
                                    mask[(i + k + (j + jj) * CHUNK) as usize] = None;
                                }
                            }
                            // The quad's corners, in voxels from the grid's origin.
                            let mut base = key * CHUNK;
                            base[axis] += d + positive as i32;
                            base[u] += i;
                            base[v] += j;
                            let mut du = Vec3::ZERO;
                            du[u] = w as f32;
                            let mut dv = Vec3::ZERO;
                            dv[v] = h as f32;
                            let b = base.as_vec3();
                            let corners = [b, b + du, b + du + dv, b + dv];
                            let mut paint = self.palette[face.0 as usize];
                            if paint.finish == Finish::Glow {
                                for c in &mut paint.color[..3] {
                                    *c *= GLOW;
                                }
                            }
                            out.entry(paint.finish).or_default().quad(
                                corners.map(|c| self.origin + c * self.scale),
                                normal.as_vec3(),
                                paint.color,
                                face.1,
                                positive,
                            );
                            i += w;
                        }
                    }
                }
            }
        }
    }
}

impl Grid {
    /// The active blocks of a chunk, each drawn on its own.
    fn mesh_devices(&self, key: IVec3, padded: &[Voxel], out: &mut HashMap<Finish, Faces>) {
        const P: i32 = CHUNK + 2;
        let at = |p: IVec3| padded[((p.x + 1) + P * ((p.y + 1) + P * (p.z + 1))) as usize];
        for z in 0..CHUNK {
            for y in 0..CHUNK {
                for x in 0..CHUNK {
                    let p = IVec3::new(x, y, z);
                    let here = at(p);
                    if here == AIR || self.finish(here) != Finish::Screen {
                        continue;
                    }
                    let near = device::SIDES_OF.map(|n| at(p + n));
                    let shut = |v: Voxel| {
                        v != AIR && !matches!(self.finish(v), Finish::Glass | Finish::Screen)
                    };
                    if near.iter().all(|v| shut(*v)) {
                        continue;
                    }
                    device::draw(
                        out,
                        device::Spot {
                            center: self.center(key * CHUNK + p),
                            scale: self.scale,
                        },
                        here,
                        self.palette[here as usize].color,
                        near.map(|v| v == AIR || self.finish(v) == Finish::Glass),
                    );
                }
            }
        }
    }
}

/// How dark each level of ambient occlusion makes a corner.
const SHADE: [f32; 4] = [0.42, 0.62, 0.8, 1.0];

#[derive(Default)]
pub struct Faces {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    /// Only the screens have them.
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Faces {
    /// A face through its corners (in the order u, u+w, u+w+v, v), facing `normal`.
    fn quad(
        &mut self,
        corners: [Vec3; 4],
        normal: Vec3,
        color: [f32; 4],
        ao: [u8; 4],
        positive: bool,
    ) {
        let first = self.positions.len() as u32;
        for (c, a) in corners.iter().zip(ao) {
            self.positions.push(c.to_array());
            self.normals.push(normal.to_array());
            let k = SHADE[a as usize];
            self.colors
                .push([color[0] * k, color[1] * k, color[2] * k, color[3]]);
        }
        // Counter-clockwise seen from the side the face looks to; split along the diagonal that
        // keeps the shading even.
        let flip = ao[0] as u32 + ao[2] as u32 > ao[1] as u32 + ao[3] as u32;
        let order: [u32; 6] = match (positive, flip) {
            (true, false) => [0, 1, 2, 0, 2, 3],
            (true, true) => [1, 2, 3, 1, 3, 0],
            (false, false) => [0, 2, 1, 0, 3, 2],
            (false, true) => [1, 3, 2, 1, 0, 3],
        };
        self.indices.extend(order.iter().map(|k| first + k));
    }

    /// A flat convex shape through its corners, in order either way round, facing `normal`.
    pub fn polygon(
        &mut self,
        corners: &[Vec3],
        normal: Vec3,
        color: [f32; 4],
        uvs: Option<&[Vec2]>,
    ) {
        let first = self.positions.len() as u32;
        for c in corners {
            self.positions.push(c.to_array());
            self.normals.push(normal.to_array());
            self.colors.push(color);
        }
        self.uvs
            .extend(uvs.into_iter().flatten().map(|uv| uv.to_array()));
        let turn = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        let outward = turn.dot(normal) > 0.0;
        for k in 1..corners.len() as u32 - 1 {
            let (a, b) = if outward { (k, k + 1) } else { (k + 1, k) };
            self.indices.extend([first, first + a, first + b]);
        }
    }

    /// A rounded side: a face with a normal at each of its corners, seen from outside.
    pub fn smooth(
        &mut self,
        corners: [Vec3; 4],
        normals: [Vec3; 4],
        color: [f32; 4],
        uvs: [Vec2; 4],
    ) {
        let first = self.positions.len();
        self.polygon(&corners, normals[0] + normals[1], color, Some(&uvs));
        for (at, normal) in self.normals[first..].iter_mut().zip(normals) {
            *at = normal.to_array();
        }
    }

    pub fn build(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices));
        if !self.uvs.is_empty() {
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        }
        mesh
    }
}

/// The materials voxels are drawn with, one per finish: white, the colour is in the vertices.
#[derive(Resource, Clone)]
pub struct VoxelMaterials {
    plain: HashMap<Finish, Handle<StandardMaterial>>,
    screen: Handle<device::ScreenMaterial>,
}

impl VoxelMaterials {
    /// Gives a mesh its finish's material.
    fn put_on(&self, part: &mut EntityCommands, finish: Finish) {
        match self.plain.get(&finish) {
            Some(plain) => part.insert(MeshMaterial3d(plain.clone())),
            None => part.insert(MeshMaterial3d(self.screen.clone())),
        };
    }
}

pub struct VoxelPlugin;

impl Plugin for VoxelPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(device::DevicePlugin)
            .init_resource::<MeshQueue>()
            .init_resource::<MeshBudget>()
            .add_systems(PreStartup, make_materials)
            .add_systems(PostUpdate, (redraw_bodies, release_meshes));
    }
}

fn make_materials(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut screens: ResMut<Assets<device::ScreenMaterial>>,
) {
    let plain = [
        (
            Finish::Matte,
            StandardMaterial {
                perceptual_roughness: 0.85,
                ..default()
            },
        ),
        (
            Finish::Polished,
            StandardMaterial {
                perceptual_roughness: 0.5,
                reflectance: 0.3,
                ..default()
            },
        ),
        (
            Finish::Metal,
            StandardMaterial {
                perceptual_roughness: 0.55,
                metallic: 0.4,
                reflectance: 0.4,
                ..default()
            },
        ),
        (
            Finish::Glow,
            StandardMaterial {
                unlit: true,
                ..default()
            },
        ),
        (
            Finish::Glass,
            StandardMaterial {
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            },
        ),
    ];
    commands.insert_resource(VoxelMaterials {
        plain: plain
            .into_iter()
            .map(|(finish, material)| (finish, materials.add(material)))
            .collect(),
        screen: screens.add(device::ScreenMaterial::default()),
    });
}

/// A grid in the scene that can change: its meshes, by region, are drawn again where it changed
/// (by [`redraw_bodies`]). Anything may change it, and the player in build mode.
#[derive(Component)]
pub struct VoxelBody {
    pub grid: Grid,
    /// What each region is drawn with: a mesh for each finish.
    drawn: HashMap<IVec3, Vec<(Finish, Entity, Handle<Mesh>)>>,
    dirty: HashSet<IVec3>,
}

impl VoxelBody {
    pub fn new(grid: Grid) -> Self {
        let dirty = grid.regions();
        Self {
            grid,
            drawn: HashMap::new(),
            dirty,
        }
    }

    /// Changes a voxel; the regions it shades (its neighbours') are drawn again.
    pub fn set(&mut self, p: IVec3, voxel: Voxel) {
        self.grid.set(p, voxel);
        for z in -1..=1 {
            for y in -1..=1 {
                for x in -1..=1 {
                    self.dirty
                        .insert(self.grid.region_of(p + IVec3::new(x, y, z)));
                }
            }
        }
    }

    /// Regions still to be drawn.
    pub fn dirty_regions(&self) -> usize {
        self.dirty.len()
    }
}

/// Triangles handed to the GPU in one frame at most: a burst of millions at once (the station
/// spawning) can make the driver give up the device.
pub const TRIANGLES_PER_FRAME: usize = 40_000;

/// Triangles handed to the GPU this frame at most: [`TRIANGLES_PER_FRAME`] in game, more on the
/// loading screen.
#[derive(Resource)]
pub struct MeshBudget(pub usize);

impl Default for MeshBudget {
    fn default() -> Self {
        Self(TRIANGLES_PER_FRAME)
    }
}

fn triangles(mesh: &Mesh) -> usize {
    mesh.indices().map_or(0, |i| i.len() / 3)
}

/// Meshes waiting to be shown, a frame's worth at a time: under which entity, their finish,
/// whether they cast shadows.
#[derive(Resource, Default)]
pub struct MeshQueue(VecDeque<(Entity, Finish, Mesh, bool)>);

impl MeshQueue {
    /// Meshes still waiting.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// A mesh made elsewhere, to show under an entity (it casts no shadows).
    pub fn show(&mut self, under: Entity, finish: Finish, mesh: Mesh) {
        self.0.push_back((under, finish, mesh, false));
    }
}

fn release_meshes(
    mut commands: Commands,
    mut queue: ResMut<MeshQueue>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<VoxelMaterials>,
    most: Res<MeshBudget>,
) {
    let mut budget = most.0;
    while let Some((_, _, mesh, _)) = queue.0.front() {
        let n = triangles(mesh);
        if n > budget && budget < most.0 {
            break;
        }
        budget = budget.saturating_sub(n);
        let Some((parent, finish, mesh, shadows)) = queue.0.pop_front() else {
            break;
        };
        // Gone with the session.
        if commands.get_entity(parent).is_err() {
            continue;
        }
        let mut part = commands.spawn((Mesh3d(meshes.add(mesh)), ChildOf(parent)));
        materials.put_on(&mut part, finish);
        if !shadows {
            part.insert(bevy::light::NotShadowCaster);
        }
    }
}

/// Draws again the regions of voxel bodies that changed (all of a body's on its first frames),
/// a frame's worth of triangles at a time.
pub fn redraw_bodies(
    mut commands: Commands,
    mut bodies: Query<(Entity, &mut VoxelBody)>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<VoxelMaterials>,
    most: Res<MeshBudget>,
) {
    let mut budget = most.0;
    for (entity, mut body) in &mut bodies {
        // (Left untouched, so that what follows its changes does not run every frame.)
        if budget == 0 || body.dirty.is_empty() {
            continue;
        }
        let body = &mut *body;
        while budget > 0 {
            let Some(region) = body.dirty.iter().next().copied() else {
                break;
            };
            body.dirty.remove(&region);
            // Its meshes are changed in place: taken down and set up again, the region would be
            // missing for a frame, and blink at each signal of its circuits.
            let mut old = body.drawn.remove(&region).unwrap_or_default();
            let mut parts = Vec::new();
            for (finish, mesh) in body.grid.region_meshes(region) {
                budget = budget.saturating_sub(triangles(&mesh));
                if let Some(k) = old.iter().position(|(f, ..)| *f == finish) {
                    let part = old.swap_remove(k);
                    if meshes.insert(&part.2, mesh).is_ok() {
                        parts.push(part);
                    }
                    continue;
                }
                let mesh = meshes.add(mesh);
                let mut part = commands.spawn((Mesh3d(mesh.clone()), ChildOf(entity)));
                materials.put_on(&mut part, finish);
                parts.push((finish, part.id(), mesh));
            }
            for (_, gone, _) in old {
                if let Ok(mut e) = commands.get_entity(gone) {
                    e.despawn();
                }
            }
            if !parts.is_empty() {
                body.drawn.insert(region, parts);
            }
        }
    }
}

/// A grid's meshes, shown under an entity spawned under `parent`, a few each frame; casting
/// shadows or not (shadows are drawn again for every cascade: only what must hide the Sun casts
/// them).
pub fn spawn_grid(
    parent: &mut ChildSpawnerCommands,
    grid: Grid,
    queue: &mut MeshQueue,
    shadows: bool,
) {
    let holder = parent
        .spawn((Transform::default(), Visibility::default()))
        .id();
    for (finish, mesh) in grid.meshes() {
        queue.0.push_back((holder, finish, mesh, shadows));
    }
    // Kept, for what flies into it.
    if let Some((min, max)) = grid.bounds() {
        parent
            .commands()
            .entity(holder)
            .insert(Solid { grid, min, max });
    }
}

/// Voxels only drawn, but solid to ships: the grid, and its bounds in its frame (metres).
#[derive(Component)]
pub struct Solid {
    pub grid: Grid,
    pub min: Vec3,
    pub max: Vec3,
}

/// A small hash of a voxel's place, for scattering colours.
pub fn hash(p: IVec3, seed: u32) -> u32 {
    let mut h = (p.x as u32).wrapping_mul(0x8da6_b343)
        ^ (p.y as u32).wrapping_mul(0xd816_3841)
        ^ (p.z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_are_drawn_where_voxels_meet_air_and_merged() {
        let mut grid = Grid::new(1.0);
        let stone = grid.paint([0.5, 0.5, 0.5], Finish::Matte);
        grid.set(IVec3::ZERO, stone);
        let count = |grid: &Grid| {
            grid.meshes()
                .iter()
                .map(|(_, m)| m.indices().unwrap().len() / 6)
                .sum::<usize>()
        };
        assert_eq!(count(&grid), 6);
        // Beside it in the same chunk: one long box, its faces merged.
        grid.set(IVec3::new(1, 0, 0), stone);
        assert_eq!(count(&grid), 6);
        // Across a chunk's border: drawn apart, but the faces where they touch are hidden.
        grid.set(IVec3::new(-1, 0, 0), stone);
        assert_eq!(count(&grid), 5 + 5);
    }

    #[test]
    fn an_active_block_shows_its_screens_and_what_is_behind_it() {
        let mut grid = Grid::new(0.25);
        let stone = grid.paint([0.5, 0.5, 0.5], Finish::Matte);
        crate::logic::paints(&mut grid);
        let gate = mmo_protocol::logic::Kind::And.paint();
        let quads = |grid: &Grid, finish: Finish| {
            grid.meshes()
                .iter()
                .filter(|(f, _)| *f == finish)
                .map(|(_, m)| m.indices().unwrap().len() / 6)
                .sum::<usize>()
        };
        grid.set(IVec3::ZERO, gate);
        assert_eq!(quads(&grid, Finish::Screen), 6);
        // Against a wall: no screen on that side, and the wall is not cut out behind it.
        grid.set(IVec3::NEG_X, stone);
        assert_eq!(quads(&grid, Finish::Screen), 5);
        assert_eq!(quads(&grid, Finish::Matte), 6);
        // It stays in its cell, but for the activator's buttons.
        for (_, mesh) in grid.meshes() {
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!()
            };
            assert!(
                p.iter()
                    .all(|p| p[0] < 0.2501 && p[1] > -1e-4 && p[2] < 0.2501)
            );
        }
        // Walled in, it is not drawn at all.
        for n in device::SIDES_OF {
            grid.set(n, stone);
        }
        assert_eq!(quads(&grid, Finish::Screen), 0);
    }

    #[test]
    fn faces_look_outward() {
        let mut grid = Grid::new(1.0);
        let stone = grid.paint([0.5, 0.5, 0.5], Finish::Matte);
        grid.set(IVec3::ZERO, stone);
        crate::logic::paints(&mut grid);
        grid.set(
            IVec3::new(3, 0, 0),
            mmo_protocol::logic::Kind::Activator.paint(),
        );
        for (_, mesh) in grid.meshes() {
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!()
            };
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(n)) =
                mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
            else {
                panic!()
            };
            for t in mesh.indices().unwrap().iter().collect::<Vec<_>>().chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(p[i]));
                let normal = Vec3::from(n[t[0]]);
                assert!((b - a).cross(c - a).dot(normal) > 0.0);
            }
        }
    }

    #[test]
    fn a_ship_grid_is_centred_on_its_core_and_lists_its_voxels() {
        let mut station = Grid::new(0.25);
        let stone = station.paint([0.5, 0.5, 0.5], Finish::Matte);
        let mut ship = station.empty_like();
        assert_eq!(ship.paint_count(), station.paint_count());
        ship.set(IVec3::ZERO, stone);
        ship.set(IVec3::new(-20, 3, 1), stone);
        assert_eq!(ship.center(IVec3::ZERO), Vec3::ZERO);
        assert_eq!(ship.at_point(Vec3::new(0.1, -0.1, 0.12)), stone);
        assert_eq!(ship.at_point(Vec3::new(0.13, 0.0, 0.0)), AIR);
        let mut all: Vec<_> = ship.voxels().collect();
        all.sort_by_key(|(p, _)| p.x);
        assert_eq!(
            all,
            vec![(IVec3::new(-20, 3, 1), stone), (IVec3::ZERO, stone)]
        );
    }

    #[test]
    fn shapes_fill_by_centres() {
        let mut grid = Grid::new(0.25);
        let stone = grid.paint([0.5, 0.5, 0.5], Finish::Matte);
        grid.fill(Vec3::ZERO, Vec3::splat(1.0), stone);
        assert_eq!(grid.get(IVec3::new(3, 3, 3)), stone);
        assert_eq!(grid.get(IVec3::new(4, 0, 0)), AIR);
        assert_eq!(grid.get(IVec3::new(-1, 0, 0)), AIR);
    }

    #[test]
    fn a_ray_finds_the_first_voxel_and_the_face_it_meets() {
        let mut grid = Grid::with_origin(0.25, Vec3::new(0.0, -0.5, 0.0));
        let stone = grid.paint([0.5, 0.5, 0.5], Finish::Matte);
        grid.set(IVec3::new(0, 0, -8), stone);
        grid.set(IVec3::new(0, 0, -12), stone);
        // From 1 m in front of it (z = 0), looking along -z, at the height of voxel row 0.
        let from = Vec3::new(0.1, -0.4, 0.1);
        let (cell, normal) = grid.raycast(from, Vec3::NEG_Z, 10.0).unwrap();
        assert_eq!(cell, IVec3::new(0, 0, -8));
        assert_eq!(normal, IVec3::Z);
        // Out of reach, nothing.
        assert!(grid.raycast(from, Vec3::NEG_Z, 1.5).is_none());
        // Up, nothing either.
        assert!(grid.raycast(from, Vec3::Y, 10.0).is_none());
    }

    #[test]
    fn a_box_meets_voxels_and_finds_the_floor() {
        let mut grid = Grid::new(0.25);
        let stone = grid.paint([0.5, 0.5, 0.5], Finish::Matte);
        // A floor at y = 0 and a block half a metre high on it.
        for z in -8..8 {
            for x in -8..8 {
                grid.set(IVec3::new(x, -1, z), stone);
            }
        }
        grid.set(IVec3::new(4, 0, 0), stone);
        grid.set(IVec3::new(4, 1, 0), stone);
        // Standing on the floor, clear of the block.
        assert!(!grid.solid_in(Vec3::new(-0.3, 0.02, -0.3), Vec3::new(0.3, 1.8, 0.3)));
        assert!(grid.solid_in(Vec3::new(0.8, 0.02, -0.1), Vec3::new(1.2, 1.8, 0.1)));
        let floor = |x: f32, from: f32| {
            grid.floor_under(
                Vec2::new(x - 0.1, -0.1),
                Vec2::new(x + 0.1, 0.1),
                from,
                -1.0,
            )
        };
        assert_eq!(floor(0.0, 1.0), Some(0.0));
        assert_eq!(floor(1.1, 1.0), Some(0.5));
        // Nothing whose top is above where it is asked from.
        assert_eq!(floor(1.1, 0.3), Some(0.25));
    }
}
