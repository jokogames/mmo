//! Many voxels in few letters: a ship's or a base's voxels as they travel and are kept. A few are a
//! plain list, as they always were; many are one string, some two letters for a run of the same
//! paint along z, in the order they come. Both are read, wherever voxels are.

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

type Voxels = Vec<([i32; 3], u8)>;

/// Fewer than this stay a list.
const FEW: usize = 48;
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Five bits a letter, the sixth says that more come.
fn write(mut n: u32, out: &mut String) {
    loop {
        let more = n > 31;
        out.push(LETTERS[(n & 31) as usize | usize::from(more) << 5] as char);
        if !more {
            return;
        }
        n >>= 5;
    }
}

fn read(letters: &mut impl Iterator<Item = u8>) -> Option<u32> {
    let mut n = 0u32;
    for shift in (0..32).step_by(5) {
        let letter = letters.next()?;
        let six = LETTERS.iter().position(|l| *l == letter)? as u32;
        n |= (six & 31).checked_shl(shift)?;
        if six < 32 {
            return Some(n);
        }
    }
    None
}

fn signed(n: i32) -> u32 {
    ((n << 1) ^ (n >> 31)) as u32
}

fn unsigned(n: u32) -> i32 {
    (n >> 1) as i32 ^ -((n & 1) as i32)
}

/// From where the last run ended: how far the next starts, its paint, how long it goes on.
pub fn pack(voxels: &[([i32; 3], u8)]) -> String {
    let mut out = String::new();
    let mut end = [0i32; 3];
    let mut rest = voxels;
    while let Some((&(at, paint), _)) = rest.split_first() {
        let run = rest
            .iter()
            .enumerate()
            .take_while(|(k, (p, v))| *v == paint && *p == [at[0], at[1], at[2] + *k as i32])
            .count();
        for axis in 0..3 {
            write(signed(at[axis].wrapping_sub(end[axis])), &mut out);
        }
        write(u32::from(paint), &mut out);
        write(run as u32 - 1, &mut out);
        end = [at[0], at[1], at[2] + run as i32];
        rest = &rest[run..];
    }
    out
}

/// None if it is not such a string, or says too much.
pub fn unpack(text: &str) -> Option<Voxels> {
    const MOST: usize = 4_000_000;
    let mut letters = text.bytes().peekable();
    let mut voxels = Vec::new();
    let mut end = [0i32; 3];
    while letters.peek().is_some() {
        let mut at = [0; 3];
        for axis in 0..3 {
            at[axis] = end[axis].checked_add(unsigned(read(&mut letters)?))?;
        }
        let paint = u8::try_from(read(&mut letters)?).ok()?;
        let run = read(&mut letters)? as usize + 1;
        if voxels.len() + run > MOST {
            return None;
        }
        end = [at[0], at[1], at[2].checked_add(run as i32)?];
        voxels.extend((at[2]..end[2]).map(|z| ([at[0], at[1], z], paint)));
    }
    Some(voxels)
}

pub fn serialize<S: Serializer>(voxels: &Voxels, to: S) -> Result<S::Ok, S::Error> {
    if voxels.len() < FEW {
        voxels.serialize(to)
    } else {
        to.serialize_str(&pack(voxels))
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Either {
    Packed(String),
    List(Voxels),
}

pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Voxels, D::Error> {
    match Either::deserialize(from)? {
        Either::List(voxels) => Ok(voxels),
        Either::Packed(text) => unpack(&text).ok_or_else(|| D::Error::custom("not voxels")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Holder {
        #[serde(with = "super")]
        voxels: Voxels,
    }

    #[test]
    fn voxels_come_back_as_they_went_and_old_lists_are_read() {
        let voxels: Voxels = crate::platform::plan()
            .0
            .iter()
            .map(|(at, v)| (*at, *v))
            .collect();
        let packed = pack(&voxels);
        println!("{} letters for {} voxels", packed.len(), voxels.len());
        assert!(packed.len() < voxels.len() * 5);
        for voxels in [voxels, vec![([-1, 2, -300], 7), ([5, 5, 5], 255)]] {
            assert_eq!(unpack(&pack(&voxels)).as_ref(), Some(&voxels));
            let holder = Holder { voxels };
            let text = serde_json::to_string(&holder).unwrap();
            assert_eq!(serde_json::from_str::<Holder>(&text).unwrap(), holder);
            let old = format!(
                "{{\"voxels\":{}}}",
                serde_json::to_string(&holder.voxels).unwrap()
            );
            assert_eq!(serde_json::from_str::<Holder>(&old).unwrap(), holder);
        }
        assert_eq!(unpack("AAA"), None);
        assert_eq!(unpack("é"), None);
    }
}
