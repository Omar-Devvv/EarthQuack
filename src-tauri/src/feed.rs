//! The USGS earthquake feed: which URLs we call, how we call them, and how
//! the reply is checked before anything reaches the screen.
//!
//! Security notes, since this is the only code that touches the network:
//! - The webview never names a URL. It picks a `Feed` variant; serde rejects
//!   anything else. The four URLs below are the only ones the app requests.
//! - Replies are capped in size and time, parsed into typed structs, and every
//!   field is range-checked. Text is stripped of control characters and
//!   truncated. Records that fail a check are dropped, not "fixed".
//! - Event-page links are rebuilt from the validated id instead of trusting
//!   the `url` field in the feed.

use crate::projection::project;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

const MAX_BODY_BYTES: usize = 12 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const EVENT_PAGE_PREFIX: &str = "https://earthquake.usgs.gov/earthquakes/eventpage/";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Feed {
    Hour,
    Day,
    Week,
    Month,
}

impl Feed {
    pub const fn url(self) -> &'static str {
        match self {
            Feed::Hour => "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/all_hour.geojson",
            Feed::Day => "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/all_day.geojson",
            Feed::Week => "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_week.geojson",
            Feed::Month => "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/4.5_month.geojson",
        }
    }

    /// The fixture file name used by debug builds (see `poller::fixture`).
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    pub const fn file_name(self) -> &'static str {
        match self {
            Feed::Hour => "all_hour.geojson",
            Feed::Day => "all_day.geojson",
            Feed::Week => "2.5_week.geojson",
            Feed::Month => "4.5_month.geojson",
        }
    }
}

/// One earthquake, validated and projected. This is exactly what the webview
/// receives; nothing else from the feed crosses the boundary.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quake {
    pub id: String,
    pub mag: f32,
    pub mag_type: String,
    pub place: String,
    /// Milliseconds since the Unix epoch, UTC.
    pub time: i64,
    pub depth_km: Option<f32>,
    pub lon: f32,
    pub lat: f32,
    /// Position on the unit map (see `projection`).
    pub x: f32,
    pub y: f32,
    pub felt: Option<u32>,
    pub tsunami: bool,
    pub reviewed: bool,
    pub alert: Option<&'static str>,
    /// `None` for ordinary earthquakes, otherwise e.g. "quarry blast".
    pub kind: Option<String>,
}

pub struct Parsed {
    pub generated: i64,
    pub quakes: Vec<Quake>,
}

#[derive(Debug)]
pub enum FeedError {
    Unreachable,
    TimedOut,
    Status(u16),
    TooLarge,
    Unreadable,
}

/// Written for the person looking at the window, not for a log file.
impl fmt::Display for FeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FeedError::Unreachable => f.write_str("Can't reach the USGS feed. Check your internet connection"),
            FeedError::TimedOut => f.write_str("The USGS feed took too long to answer"),
            FeedError::Status(code) => write!(f, "The USGS feed answered with error {code}"),
            FeedError::TooLarge => f.write_str("The USGS feed sent more data than expected"),
            FeedError::Unreadable => f.write_str("The USGS feed sent data this app couldn't read"),
        }
    }
}

pub enum Fetched {
    NotModified,
    Body { bytes: Vec<u8>, last_modified: Option<String> },
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Earthquack/", env!("CARGO_PKG_VERSION"), " (desktop earthquake map)"))
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(Duration::from_secs(10))
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("TLS backend available")
}

/// GET the feed. Sends `If-Modified-Since` when we have a previous copy, so an
/// unchanged feed costs a few hundred bytes instead of a few hundred kilobytes.
pub async fn fetch(
    client: &reqwest::Client,
    feed: Feed,
    last_modified: Option<&str>,
) -> Result<Fetched, FeedError> {
    let mut request = client.get(feed.url()).header("Accept", "application/geo+json, application/json");
    if let Some(stamp) = last_modified {
        request = request.header("If-Modified-Since", stamp);
    }
    let mut response = request.send().await.map_err(classify)?;

    let status = response.status();
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(Fetched::NotModified);
    }
    if !status.is_success() {
        return Err(FeedError::Status(status.as_u16()));
    }
    if response.content_length().is_some_and(|n| n as usize > MAX_BODY_BYTES) {
        return Err(FeedError::TooLarge);
    }
    let last_modified = response
        .headers()
        .get(reqwest::header::LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .filter(|v| v.len() < 64)
        .map(str::to_owned);

    // Read in chunks so a server that lies about (or omits) Content-Length
    // still can't make us buffer more than the cap.
    let mut bytes = Vec::with_capacity(256 * 1024);
    while let Some(chunk) = response.chunk().await.map_err(classify)? {
        if bytes.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(FeedError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Fetched::Body { bytes, last_modified })
}

fn classify(err: reqwest::Error) -> FeedError {
    if err.is_timeout() {
        FeedError::TimedOut
    } else if err.is_decode() || err.is_body() {
        FeedError::Unreadable
    } else {
        FeedError::Unreachable
    }
}

// ---- Parsing and validation -------------------------------------------------

#[derive(Deserialize)]
struct RawCollection<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
    #[serde(default)]
    metadata: Option<RawMetadata>,
    #[serde(borrow)]
    features: Vec<RawFeature<'a>>,
}

#[derive(Deserialize)]
struct RawMetadata {
    #[serde(default)]
    generated: Option<f64>,
}

#[derive(Deserialize)]
struct RawFeature<'a> {
    #[serde(default, borrow)]
    id: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    properties: Option<RawProperties<'a>>,
    #[serde(default)]
    geometry: Option<RawGeometry>,
}

#[derive(Deserialize)]
struct RawProperties<'a> {
    #[serde(default)]
    mag: Option<f64>,
    #[serde(default, rename = "magType", borrow)]
    mag_type: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    place: Option<Cow<'a, str>>,
    #[serde(default)]
    time: Option<f64>,
    #[serde(default)]
    felt: Option<f64>,
    #[serde(default)]
    tsunami: Option<f64>,
    #[serde(default, borrow)]
    status: Option<Cow<'a, str>>,
    #[serde(default, borrow)]
    alert: Option<Cow<'a, str>>,
    #[serde(default, rename = "type", borrow)]
    event_type: Option<Cow<'a, str>>,
}

#[derive(Deserialize)]
struct RawGeometry {
    #[serde(default, deserialize_with = "deserialize_coords")]
    coordinates: [Option<f64>; 3],
}

/// Deserialize GeoJSON Point coordinates `[lon, lat, depth]` directly onto the
/// stack without allocating a `Vec` per feature.
fn deserialize_coords<'de, D>(deserializer: D) -> Result<[Option<f64>; 3], D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct CoordsVisitor;
    impl<'de> serde::de::Visitor<'de> for CoordsVisitor {
        type Value = [Option<f64>; 3];

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a coordinate array")
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: serde::de::SeqAccess<'de>,
        {
            let mut out = [None; 3];
            let mut i = 0;
            while let Some(v) = seq.next_element::<Option<f64>>()? {
                if i < 3 {
                    out[i] = v;
                }
                i += 1;
            }
            Ok(out)
        }
    }
    deserializer.deserialize_seq(CoordsVisitor)
}

pub fn parse(bytes: &[u8], now_ms: i64) -> Result<Parsed, FeedError> {
    let raw: RawCollection<'_> = serde_json::from_slice(bytes).map_err(|_| FeedError::Unreadable)?;
    if raw.kind != "FeatureCollection" {
        return Err(FeedError::Unreadable);
    }
    let generated = raw
        .metadata
        .and_then(|m| m.generated)
        .filter(|t| t.is_finite() && *t > 0.0)
        .map_or(now_ms, |t| t as i64);

    let mut seen: HashSet<Cow<'_, str>> = HashSet::with_capacity(raw.features.len());
    let mut quakes = Vec::with_capacity(raw.features.len());
    for feature in raw.features {
        if let Some((id_key, quake)) = validate(feature, now_ms) {
            if seen.insert(id_key) {
                quakes.push(quake);
            }
        }
    }
    // Newest first: the order the UI wants for its default list and replay.
    quakes.sort_unstable_by(|a, b| b.time.cmp(&a.time));
    Ok(Parsed { generated, quakes })
}

fn validate<'a>(feature: RawFeature<'a>, now_ms: i64) -> Option<(Cow<'a, str>, Quake)> {
    let id = feature.id.filter(|id| is_valid_id(id))?;
    let props = feature.properties?;
    let coords = feature.geometry?.coordinates;

    let lon = finite_in(coords[0], -180.0, 180.0)?;
    let lat = finite_in(coords[1], -90.0, 90.0)?;
    let depth_km = coords[2].and_then(|d| finite_in(Some(d), -15.0, 800.0));

    let mag = finite_in(props.mag, -2.0, 10.5)?;
    // Allow a little clock skew between USGS and this machine, nothing more.
    let time = finite_in(props.time, 0.0, (now_ms + 10 * 60_000) as f64)? as i64;

    let (x, y) = project(lon, lat);
    let kind = props
        .event_type
        .as_deref()
        .filter(|t| !t.is_empty() && *t != "earthquake")
        .map(|t| clean_text(t, 32))
        .filter(|t| !t.is_empty() && t != "earthquake");

    let quake = Quake {
        mag_type: props.mag_type.as_deref().map(|t| clean_text(t, 8)).unwrap_or_default(),
        place: props
            .place
            .as_deref()
            .map(|p| clean_text(p, 160))
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| format!("{lat:.2}°, {lon:.2}°")),
        felt: props.felt.and_then(|f| finite_in(Some(f), 0.0, 10_000_000.0)).map(|f| f as u32),
        tsunami: props.tsunami.is_some_and(|t| t >= 1.0),
        reviewed: props.status.as_deref() == Some("reviewed"),
        alert: match props.alert.as_deref() {
            Some("green") => Some("green"),
            Some("yellow") => Some("yellow"),
            Some("orange") => Some("orange"),
            Some("red") => Some("red"),
            _ => None,
        },
        id: id.as_ref().to_owned(),
        mag: mag as f32,
        time,
        depth_km: depth_km.map(|d| d as f32),
        lon: lon as f32,
        lat: lat as f32,
        x: x as f32,
        y: y as f32,
        kind,
    };
    Some((id, quake))
}

/// USGS ids look like `us7000abcd` or `ak0261abcdef`: short and alphanumeric.
pub fn is_valid_id(id: &str) -> bool {
    (2..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The event page for a validated id. The only external URL the app opens.
pub fn event_page(id: &str) -> Option<String> {
    is_valid_id(id).then(|| format!("{EVENT_PAGE_PREFIX}{id}"))
}

fn finite_in(value: Option<f64>, min: f64, max: f64) -> Option<f64> {
    value.filter(|v| v.is_finite() && (min..=max).contains(v))
}

/// Remove control and bidi-override characters, collapse whitespace, cap length.
fn clean_text(input: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_chars * 4));
    let mut last_space = true;
    let mut count = 0;
    for c in input.chars() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if c.is_control() || is_bidi_control(c) {
            continue;
        }
        if c == ' ' {
            if last_space {
                continue;
            }
            last_space = true;
        } else {
            last_space = false;
        }
        out.push(c);
        count += 1;
        if count >= max_chars {
            break;
        }
    }
    out.trim_end().to_owned()
}

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_797_194_400_000;

    fn feature(json: &str) -> Vec<u8> {
        format!(r#"{{"type":"FeatureCollection","metadata":{{"generated":{NOW}}},"features":[{json}]}}"#).into_bytes()
    }

    #[test]
    fn parses_real_feed_fixture() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../test/fixtures/all_day.geojson")).unwrap();
        let parsed = parse(&bytes, NOW + 3_600_000).unwrap();
        assert!(parsed.quakes.len() > 50);
        assert!(parsed.quakes.windows(2).all(|w| w[0].time >= w[1].time));
    }

    #[test]
    fn keeps_a_good_record() {
        let bytes = feature(
            r#"{"type":"Feature","id":"us7000abcd","properties":{"mag":5.4,"magType":"mww","place":"80 km SSE of Hachinohe, Japan","time":1797190000000,"tsunami":1,"status":"reviewed","alert":"green","type":"earthquake"},"geometry":{"type":"Point","coordinates":[141.9,39.8,35.2]}}"#,
        );
        let q = &parse(&bytes, NOW).unwrap().quakes[0];
        assert_eq!(q.id, "us7000abcd");
        assert!(q.tsunami && q.reviewed);
        assert_eq!(q.alert, Some("green"));
        assert_eq!(q.kind, None);
        assert_eq!(q.depth_km, Some(35.2));
    }

    #[test]
    fn drops_records_that_fail_checks() {
        for bad in [
            r#"{"id":"../../etc","properties":{"mag":3,"time":1},"geometry":{"coordinates":[0,0,1]}}"#,
            r#"{"id":"ok1","properties":{"mag":3,"time":1},"geometry":{"coordinates":[200,0,1]}}"#,
            r#"{"id":"ok2","properties":{"mag":99,"time":1},"geometry":{"coordinates":[0,0,1]}}"#,
            r#"{"id":"ok3","properties":{"mag":null,"time":1},"geometry":{"coordinates":[0,0,1]}}"#,
            r#"{"id":"ok4","properties":{"mag":3,"time":9e18},"geometry":{"coordinates":[0,0,1]}}"#,
            r#"{"id":"ok5","properties":{"mag":3,"time":1},"geometry":{"coordinates":[0]}}"#,
        ] {
            assert!(parse(&feature(bad), NOW).unwrap().quakes.is_empty(), "{bad}");
        }
    }

    #[test]
    fn rejects_non_feed_json() {
        assert!(parse(b"{\"type\":\"Topology\",\"features\":[]}", NOW).is_err());
        assert!(parse(b"<html>", NOW).is_err());
    }

    #[test]
    fn cleans_text() {
        assert_eq!(clean_text("  a\u{202E}b\n\tc\u{0007}  ", 50), "ab c");
        assert_eq!(clean_text(&"x".repeat(500), 10).len(), 10);
    }

    #[test]
    fn event_pages_only_for_valid_ids() {
        assert_eq!(event_page("us7000abcd").unwrap(), "https://earthquake.usgs.gov/earthquakes/eventpage/us7000abcd");
        assert!(event_page("x/../evil").is_none());
        assert!(event_page("javascript:alert(1)").is_none());
    }
}
