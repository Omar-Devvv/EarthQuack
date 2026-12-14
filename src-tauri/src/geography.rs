//! World outline, coastlines and the lat/lon grid, already projected.
//!
//! The land comes from Natural Earth's 1:110m data in TopoJSON form
//! (world-atlas 2.0.2), compiled into the binary so the app never downloads
//! map data. TopoJSON stores shared borders once as "arcs" of delta-encoded
//! integers; we rebuild each ring, project it, and send flat `[x0, y0, x1, ...]`
//! arrays to the webview.

use crate::projection::{project, ASPECT, LAT_MAX, LAT_MIN};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const LAND_TOPOJSON: &[u8] = include_bytes!("../assets/land-110m.json");

/// Everything the webview needs to draw the base map, in unit coordinates.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapGeometry {
    pub aspect: f64,
    pub outline: Vec<f32>,
    pub land: Vec<Vec<f32>>,
    pub graticule: Vec<Vec<f32>>,
}

#[derive(Deserialize)]
struct Topology {
    transform: Transform,
    arcs: Vec<Vec<[i64; 2]>>,
    objects: Objects,
}

#[derive(Deserialize)]
struct Transform {
    scale: [f64; 2],
    translate: [f64; 2],
}

#[derive(Deserialize)]
struct Objects {
    land: Collection,
}

#[derive(Deserialize)]
struct Collection {
    geometries: Vec<Geometry>,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Geometry {
    Polygon { arcs: Vec<Vec<i64>> },
    MultiPolygon { arcs: Vec<Vec<Vec<i64>>> },
}

/// Built once on first request, then shared. Building takes about a millisecond.
pub fn map_geometry() -> &'static MapGeometry {
    static CACHE: OnceLock<MapGeometry> = OnceLock::new();
    CACHE.get_or_init(|| build().expect("bundled land data is valid"))
}

fn build() -> Result<MapGeometry, serde_json::Error> {
    let topo: Topology = serde_json::from_slice(LAND_TOPOJSON)?;
    let arcs = decode_arcs(&topo);

    let mut land = Vec::new();
    for geometry in &topo.objects.land.geometries {
        let polygons: Vec<&Vec<Vec<i64>>> = match geometry {
            Geometry::Polygon { arcs } => vec![arcs],
            Geometry::MultiPolygon { arcs } => arcs.iter().collect(),
        };
        for polygon in polygons {
            for ring in polygon {
                let flat = stitch_ring(ring, &arcs);
                if flat.len() >= 6 {
                    land.push(flat);
                }
            }
        }
    }

    Ok(MapGeometry {
        aspect: ASPECT,
        outline: outline(),
        land,
        graticule: graticule(),
    })
}

/// Undo TopoJSON's quantisation: running sums of integer deltas, then the
/// affine transform back to degrees.
fn decode_arcs(topo: &Topology) -> Vec<Vec<(f64, f64)>> {
    let [sx, sy] = topo.transform.scale;
    let [tx, ty] = topo.transform.translate;
    topo.arcs
        .iter()
        .map(|arc| {
            let (mut x, mut y) = (0i64, 0i64);
            arc.iter()
                .map(|&[dx, dy]| {
                    x += dx;
                    y += dy;
                    (x as f64 * sx + tx, y as f64 * sy + ty)
                })
                .collect()
        })
        .collect()
}

/// Join a ring's arcs into one projected, flattened polyline. A negative index
/// `!i` means "arc i, walked backwards". Consecutive arcs share an endpoint, so
/// the first point of every arc after the first is skipped.
fn stitch_ring(ring: &[i64], arcs: &[Vec<(f64, f64)>]) -> Vec<f32> {
    let mut out = Vec::new();
    for (n, &index) in ring.iter().enumerate() {
        let (arc, reversed) = if index >= 0 {
            (&arcs[index as usize], false)
        } else {
            (&arcs[!index as usize], true)
        };
        let skip = usize::from(n > 0);
        let mut push = |&(lon, lat): &(f64, f64)| {
            let (x, y) = project(lon, lat);
            out.push(round(x));
            out.push(round(y));
        };
        if reversed {
            arc.iter().rev().skip(skip).for_each(&mut push);
        } else {
            arc.iter().skip(skip).for_each(&mut push);
        }
    }
    out
}

/// The map's edge: down the antimeridian on the east, along the southern cut,
/// up the western antimeridian, along the pole line.
fn outline() -> Vec<f32> {
    let mut out = Vec::new();
    let mut push = |lon: f64, lat: f64| {
        let (x, y) = project(lon, lat);
        out.push(round(x));
        out.push(round(y));
    };
    let steps = 90;
    for i in 0..=steps {
        push(180.0, lerp(LAT_MAX, LAT_MIN, i as f64 / steps as f64));
    }
    for i in 0..=steps {
        push(-180.0, lerp(LAT_MIN, LAT_MAX, i as f64 / steps as f64));
    }
    out
}

/// Meridians every 30° and parallels every 30°, plus the equator. Sampled every
/// 2° so the curved meridians stay smooth.
fn graticule() -> Vec<Vec<f32>> {
    let mut lines = Vec::new();
    for lon in (-150..=150).step_by(30) {
        let mut line = Vec::new();
        let mut lat = LAT_MIN;
        while lat <= LAT_MAX {
            let (x, y) = project(lon as f64, lat);
            line.extend([round(x), round(y)]);
            lat += 2.0;
        }
        lines.push(line);
    }
    for lat in (-60..=60).step_by(30) {
        let (x0, y) = project(-180.0, lat as f64);
        let (x1, _) = project(180.0, lat as f64);
        lines.push(vec![round(x0), round(y), round(x1), round(y)]);
    }
    lines
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Five decimals of the unit square is 0.02 px on a 4K-wide map. Rounding
/// keeps the JSON sent over IPC small.
fn round(v: f64) -> f32 {
    ((v * 100_000.0).round() / 100_000.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_land_decodes() {
        let map = build().unwrap();
        assert!(map.land.len() > 100, "rings: {}", map.land.len());
        let points: usize = map.land.iter().map(|r| r.len() / 2).sum();
        assert!(points > 3_000, "points: {points}");
        for ring in &map.land {
            assert!(ring.iter().all(|v| (0.0..=1.0).contains(v)));
        }
    }

    #[test]
    fn graticule_has_eleven_meridians_and_five_parallels() {
        assert_eq!(graticule().len(), 16);
    }
}
