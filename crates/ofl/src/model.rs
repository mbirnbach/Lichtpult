//! How large a 3D model is. Nothing else of it is used.

use super::gdtf::{times, Matrix, HERE};
use serde_json::Value as Json;

/// Smallest and largest corner.
pub type Bounds = ([f64; 3], [f64; 3]);

pub fn around(points: impl Iterator<Item = [f64; 3]>) -> Option<Bounds> {
    points.filter(|p| p.iter().all(|v| v.is_finite())).fold(None, |b: Option<Bounds>, p| {
        let (lo, hi) = b.unwrap_or((p, p));
        Some((std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i]))))
    })
}

pub fn corners((lo, hi): Bounds) -> impl Iterator<Item = [f64; 3]> {
    (0..8).map(move |i| std::array::from_fn(|a| if i >> a & 1 == 0 { lo[a] } else { hi[a] }))
}

pub fn put(m: &Matrix, p: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}

/// In millimetres with z up, as stage plans count.
pub fn bounds(name: &str, data: &[u8]) -> Option<Bounds> {
    let name = name.to_lowercase();
    if name.ends_with(".3ds") {
        let mut points = vec![];
        chunks(data, 0, &mut points);
        around(points.into_iter())
    } else if name.ends_with(".glb") || name.ends_with(".gltf") {
        gltf(data)
    } else {
        None
    }
}

/// 3DS files are chunks in chunks: a number, a length, the content.
fn chunks(mut d: &[u8], depth: usize, points: &mut Vec<[f64; 3]>) {
    while d.len() >= 6 && depth < 8 {
        let kind = u16::from_le_bytes([d[0], d[1]]);
        let len = (u32::from_le_bytes([d[2], d[3], d[4], d[5]]) as usize).clamp(6, d.len());
        let body = &d[6..len];
        match kind {
            0x4d4d | 0x3d3d | 0x4100 => chunks(body, depth + 1, points),
            // An object starts with its name.
            0x4000 => if let Some(end) = body.iter().position(|b| *b == 0) {
                chunks(&body[end + 1..], depth + 1, points);
            },
            0x4110 => points.extend(body.get(2..).unwrap_or(&[]).chunks_exact(12).map(|p| {
                std::array::from_fn(|i| f32::from_le_bytes([p[i * 4], p[i * 4 + 1], p[i * 4 + 2], p[i * 4 + 3]]) as f64)
            })),
            _ => {}
        }
        d = &d[len..];
    }
}

fn gltf(d: &[u8]) -> Option<Bounds> {
    let text = if d.starts_with(b"glTF") {
        let len = u32::from_le_bytes(d.get(12..16)?.try_into().ok()?) as usize;
        d.get(20..20usize.checked_add(len)?)?
    } else {
        d
    };
    let j: Json = serde_json::from_slice(text).ok()?;
    let (mut points, mut left) = (vec![], 20_000);
    let scene = &j["scenes"][j["scene"].as_u64().unwrap_or(0) as usize];
    for n in scene["nodes"].as_array()? {
        node(&j, n, &HERE, 0, &mut left, &mut points);
    }
    // Metres with y up to millimetres with z up.
    around(points.into_iter().map(|[x, y, z]| [x * 1000.0, -z * 1000.0, y * 1000.0]))
}

/// `left` ends files that refer in circles.
fn node(j: &Json, n: &Json, at: &Matrix, depth: usize, left: &mut u32, points: &mut Vec<[f64; 3]>) {
    let Some(n) = n.as_u64().map(|i| &j["nodes"][i as usize]) else { return };
    if depth > 16 || *left == 0 {
        return;
    }
    *left -= 1;
    let list = |v: &Json| -> Vec<f64> { v.as_array().into_iter().flatten().filter_map(Json::as_f64).collect() };
    let own: Matrix = if let Ok(m) = <[f64; 16]>::try_from(list(&n["matrix"])) {
        std::array::from_fn(|r| std::array::from_fn(|c| m[c * 4 + r]))
    } else {
        let t = <[f64; 3]>::try_from(list(&n["translation"])).unwrap_or([0.0; 3]);
        let s = <[f64; 3]>::try_from(list(&n["scale"])).unwrap_or([1.0; 3]);
        let [x, y, z, w] = <[f64; 4]>::try_from(list(&n["rotation"])).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let r = [
            [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
            [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
            [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
        ];
        std::array::from_fn(|i| std::array::from_fn(|c| match (i, c) {
            (3, 3) => 1.0,
            (3, _) => 0.0,
            (_, 3) => t[i],
            _ => r[i][c] * s[c],
        }))
    };
    let at = times(at, &own);
    if let Some(m) = n["mesh"].as_u64() {
        for p in j["meshes"][m as usize]["primitives"].as_array().into_iter().flatten() {
            let Some(a) = p["attributes"]["POSITION"].as_u64().map(|a| &j["accessors"][a as usize]) else { continue };
            if let (Ok(lo), Ok(hi)) = (list(&a["min"]).try_into(), list(&a["max"]).try_into()) {
                points.extend(corners((lo, hi)).map(|c| put(&at, c)));
            }
        }
    }
    for c in n["children"].as_array().into_iter().flatten() {
        node(j, c, &at, depth + 1, left, points);
    }
}
