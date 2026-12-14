use earthquack_lib::{feed, geography, projection};
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let day_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../test/fixtures/all_day.geojson"))
        .expect("all_day.geojson fixture");
    let week_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../test/fixtures/2.5_week.geojson"))
        .expect("2.5_week.geojson fixture");

    let now_ms = 1_797_194_400_000;

    if let Some(dir) = std::env::args().nth(1) {
        let map = geography::map_geometry();
        let parsed = feed::parse(&day_bytes, now_ms).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(format!("{dir}/map.json"), serde_json::to_string(map).unwrap()).unwrap();
        let snap = serde_json::json!({
            "feed": "day",
            "generated": parsed.generated,
            "quakes": parsed.quakes,
            "newIds": []
        });
        std::fs::write(format!("{dir}/snapshot.json"), serde_json::to_string(&snap).unwrap()).unwrap();
        println!("dumped preview data to {dir}");
        return;
    }

    // 1. One-time geography decode + projection + JSON serialization
    let t0 = Instant::now();
    let map = geography::map_geometry();
    let geo_decode = t0.elapsed();

    let t1 = Instant::now();
    let map_json = serde_json::to_string(map).unwrap();
    let geo_json = t1.elapsed();

    // 2. Feed parse + validate + project + sort (200 iterations on week feed, 294 KB)
    let iters = 200u32;
    let t2 = Instant::now();
    let mut total_quakes = 0usize;
    for _ in 0..iters {
        let parsed = feed::parse(black_box(&week_bytes), now_ms).unwrap();
        total_quakes += parsed.quakes.len();
    }
    let parse_week = t2.elapsed();

    // 3. Feed parse on day feed (200 iterations, 142 KB)
    let t3 = Instant::now();
    for _ in 0..iters {
        let parsed = feed::parse(black_box(&day_bytes), now_ms).unwrap();
        black_box(parsed.quakes.len());
    }
    let parse_day = t3.elapsed();

    // 4. Snapshot JSON serialization (200 iterations on week feed)
    let parsed_week = feed::parse(&week_bytes, now_ms).unwrap();
    let t4 = Instant::now();
    let mut snap_bytes = 0usize;
    for _ in 0..iters {
        let s = serde_json::to_string(black_box(&parsed_week.quakes)).unwrap();
        snap_bytes = s.len();
    }
    let serialize_week = t4.elapsed();

    // 5. Pure projection throughput (1,000,000 points)
    let t5 = Instant::now();
    let mut acc = 0.0f64;
    for i in 0..1_000_000 {
        let lon = -180.0 + (i % 360) as f64;
        let lat = -85.0 + ((i / 360) % 170) as f64;
        let (x, y) = projection::project(black_box(lon), black_box(lat));
        acc += x + y;
    }
    let proj_1m = t5.elapsed();
    black_box(acc);

    println!("geography decode (once):   {:>8.3} ms ({} rings)", geo_decode.as_secs_f64() * 1e3, map.land.len());
    println!("geography json   (once):   {:>8.3} ms ({} KB)", geo_json.as_secs_f64() * 1e3, map_json.len() / 1024);
    println!(
        "feed::parse week (x{iters}): {:>8.3} ms ({:.3} ms/call, {} quakes/call)",
        parse_week.as_secs_f64() * 1e3,
        parse_week.as_secs_f64() * 1e3 / iters as f64,
        total_quakes / iters as usize
    );
    println!(
        "feed::parse day  (x{iters}): {:>8.3} ms ({:.3} ms/call)",
        parse_day.as_secs_f64() * 1e3,
        parse_day.as_secs_f64() * 1e3 / iters as f64
    );
    println!(
        "serialize week   (x{iters}): {:>8.3} ms ({:.3} ms/call, {} KB)",
        serialize_week.as_secs_f64() * 1e3,
        serialize_week.as_secs_f64() * 1e3 / iters as f64,
        snap_bytes / 1024
    );
    println!("project 1M pts:            {:>8.3} ms ({:.2} ns/pt)", proj_1m.as_secs_f64() * 1e3, proj_1m.as_nanos() as f64 / 1e6);
}
