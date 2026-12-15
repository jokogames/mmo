//! Great things made of blocks and only looked at: a star, a portal, the rocks of a belt, the great
//! asteroid. A set of coloured blocks of one size, of which the faces that show are drawn. (What is
//! built and walked on is in `voxel.rs`; the planets, in `terrain.rs`.)

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// Blocks by where they are, each with its colour (linear).
pub struct Blocks {
    size: f32,
    blocks: HashMap<IVec3, [f32; 3]>,
    /// Blocks behind those, not drawn: no face looks in to them.
    behind: HashSet<IVec3>,
}

impl Blocks {
    /// Blocks so big; the block (0, 0, 0) goes from the origin to `size` along each axis.
    pub fn new(size: f32) -> Self {
        Blocks {
            size,
            blocks: HashMap::new(),
            behind: HashSet::new(),
        }
    }

    pub fn add(&mut self, at: IVec3, color: [f32; 3]) {
        self.blocks.insert(at, color);
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    #[cfg(test)]
    pub fn middles(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.blocks
            .keys()
            .map(|at| (at.as_vec3() + 0.5) * self.size)
    }

    /// The faces between a block and nothing.
    pub fn mesh(&self) -> Mesh {
        let mut positions: Vec<[f32; 3]> = Vec::new();
        let mut normals: Vec<[f32; 3]> = Vec::new();
        let mut colors: Vec<[f32; 4]> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        // In order, for the same mesh every time.
        let mut all: Vec<(&IVec3, &[f32; 3])> = self.blocks.iter().collect();
        all.sort_by_key(|(at, _)| at.to_array());
        for (at, color) in all {
            for axis in 0..3 {
                for way in [-1, 1] {
                    let mut out = IVec3::ZERO;
                    out[axis] = way;
                    let next = *at + out;
                    if self.blocks.contains_key(&next) || self.behind.contains(&next) {
                        continue;
                    }
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let mut corner = at.as_vec3();
                    if way > 0 {
                        corner[axis] += 1.0;
                    }
                    let first = positions.len() as u32;
                    for (a, b) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                        let mut p = corner;
                        p[u] += a;
                        p[v] += b;
                        positions.push((p * self.size).to_array());
                        normals.push(out.as_vec3().to_array());
                        colors.push([color[0], color[1], color[2], 1.0]);
                    }
                    // Counter-clockwise seen from outside.
                    let order = if way > 0 {
                        [0, 1, 2, 0, 2, 3]
                    } else {
                        [0, 2, 1, 0, 3, 2]
                    };
                    indices.extend(order.map(|k: u32| first + k));
                }
            }
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices))
    }
}

/// The blocks whose middles `color` gives a colour to, within `reach` of the origin. Only those near
/// the outside are kept: nobody sees the others.
pub fn carve(size: f32, reach: f32, color: impl Fn(Vec3) -> Option<[f32; 3]>) -> Blocks {
    let n = (reach / size).ceil() as i32;
    let side = (2 * n + 2) as usize;
    let mut full = vec![None; side * side * side];
    let index = |p: IVec3| {
        let [x, y, z] = (p + n + 1).to_array().map(|v| v as usize);
        (z * side + y) * side + x
    };
    for z in -n..n {
        for y in -n..n {
            for x in -n..n {
                let p = IVec3::new(x, y, z);
                full[index(p)] = color((p.as_vec3() + 0.5) * size);
            }
        }
    }
    let mut blocks = Blocks::new(size);
    for z in -n..n {
        for y in -n..n {
            for x in -n..n {
                let p = IVec3::new(x, y, z);
                let Some(c) = full[index(p)] else {
                    continue;
                };
                let around = [
                    IVec3::X,
                    IVec3::NEG_X,
                    IVec3::Y,
                    IVec3::NEG_Y,
                    IVec3::Z,
                    IVec3::NEG_Z,
                ];
                if around.iter().any(|d| full[index(p + *d)].is_none()) {
                    blocks.add(p, c);
                } else {
                    blocks.behind.insert(p);
                }
            }
        }
    }
    blocks
}

/// A ball of blocks, so many along its radius, each a shade of its own (`spread`, from 0 to 1).
pub fn ball(radius: f32, across: i32, spread: f32) -> Blocks {
    let size = radius / across as f32;
    carve(size, radius, |p| {
        (p.length() < radius).then(|| {
            let cell = (p / size).floor().as_ivec3();
            let k = (crate::voxel::hash(cell, 5) % 1_000) as f32 / 1_000.0;
            [1.0 - spread * k; 3]
        })
    })
}
