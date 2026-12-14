//! Latitude/longitude → screen space.
//!
//! The whole app draws on a unit rectangle: x and y both run 0..1, with
//! (0, 0) at the top-left of the map. Rust does the spherical maths once; the
//! webview only multiplies by its pixel size. Change `raw` and every quake,
//! coastline and grid line moves together.
//!
//! Projection: Natural Earth (Šavrič, Jenny, Patterson & Jenny, 2011). It is a
//! polynomial, so it is cheap, and it keeps the poles from stretching the way
//! the simpler equirectangular "x = lon, y = lat" map does:
//!
//! ```text
//! equirectangular:  x = λ                y = φ
//! natural earth:    x = λ · A(φ)         y = φ · B(φ)
//! ```

use std::f64::consts::PI;

/// Southern edge of the map. Natural Earth's land data stops at 85.6° S, so
/// the map does too; below that there is nothing but the bottom of Antarctica.
pub const LAT_MIN: f64 = -85.609_037_774_597_77;
pub const LAT_MAX: f64 = 90.0;

/// Projected coordinates in "projection units" (radians-ish). Not normalised.
#[inline]
pub const fn raw(lon_deg: f64, lat_deg: f64) -> (f64, f64) {
    let lambda = lon_deg * PI / 180.0;
    let phi = lat_deg * PI / 180.0;
    let phi2 = phi * phi;
    let phi4 = phi2 * phi2;
    let x = lambda
        * (0.870_700 - 0.131_979 * phi2
            + phi4 * (-0.013_791 + phi4 * (0.003_971 * phi2 - 0.001_529 * phi4)));
    let y = phi
        * (1.007_226
            + phi2 * (0.015_085 + phi4 * (-0.044_475 + 0.028_874 * phi2 - 0.005_916 * phi4)));
    (x, y)
}

const X_MAX: f64 = raw(180.0, 0.0).0;
const Y_TOP: f64 = raw(0.0, LAT_MAX).1;
const Y_BOTTOM: f64 = raw(0.0, LAT_MIN).1;

/// Width ÷ height of the map. The UI letterboxes the unit rectangle with it.
pub const ASPECT: f64 = (2.0 * X_MAX) / (Y_TOP - Y_BOTTOM);

/// Map a point on Earth to the unit rectangle. Latitude is clamped to the
/// map's edges so a bad coordinate can never land outside the frame.
#[inline]
pub fn project(lon_deg: f64, lat_deg: f64) -> (f64, f64) {
    let lon = lon_deg.clamp(-180.0, 180.0);
    let lat = lat_deg.clamp(LAT_MIN, LAT_MAX);
    let (x, y) = raw(lon, lat);
    ((x + X_MAX) / (2.0 * X_MAX), (Y_TOP - y) / (Y_TOP - Y_BOTTOM))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn corners_and_centre() {
        let (x, _) = project(0.0, 0.0);
        assert!(close(x, 0.5));
        assert!(close(project(-180.0, 0.0).0, 0.0));
        assert!(close(project(180.0, 0.0).0, 1.0));
        assert!(close(project(0.0, LAT_MAX).1, 0.0));
        assert!(close(project(0.0, LAT_MIN).1, 1.0));
    }

    #[test]
    fn north_is_up_east_is_right() {
        let tokyo = project(139.69, 35.68);
        let lima = project(-77.04, -12.05);
        assert!(tokyo.0 > lima.0, "Tokyo is east of Lima");
        assert!(tokyo.1 < lima.1, "Tokyo is north of Lima");
    }

    #[test]
    fn out_of_range_input_stays_in_frame() {
        for &(lon, lat) in &[(999.0, 999.0), (-999.0, -999.0), (f64::MAX, f64::MIN)] {
            let (x, y) = project(lon, lat);
            assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y));
        }
    }

    #[test]
    fn aspect_is_natural_earth_like() {
        assert!(ASPECT > 1.85 && ASPECT < 2.0, "aspect {ASPECT}");
    }
}
