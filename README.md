# Earthquack

A live desktop earthquake map and seismogram for macOS and Windows, built with **Rust** and **Tauri 2**.

![Earthquack desktop preview](design/preview.png)

Earthquack polls the U.S. Geological Survey (USGS) real-time GeoJSON feeds every 60 seconds, validates and projects every earthquake's latitude and longitude into screen space in Rust using the Natural Earth projection, and plots them on a high-DPI world map with a synchronized seismogram drum.

---

## Download

Pre-built installers for macOS and Windows are published on the **Releases** page of this repository:

| Platform | Architecture | Installer |
| --- | --- | --- |
| **macOS** (11.0+) | Apple Silicon (`M1`/`M2`/`M3`/`M4`) | `Earthquack_<version>_aarch64.dmg` |
| **macOS** (11.0+) | Intel (`x86_64`) | `Earthquack_<version>_x64.dmg` |
| **Windows** (10/11) | 64-bit (`x64`) | `Earthquack_<version>_x64-setup.exe` or `.msi` |

### Installing on macOS

1. Download the `.dmg` for your Mac from the [Releases](../../releases) page.
2. Open the `.dmg` and drag **Earthquack.app** into your **Applications** folder.
3. Because community builds are not notarized with an Apple Developer ID, macOS Gatekeeper may warn on first launch. Right-click **Earthquack.app** in Applications → **Open** → **Open** (or allow it in **System Settings → Privacy & Security**).

### Installing on Windows

1. Download `Earthquack_<version>_x64-setup.exe` (or `.msi`) from the [Releases](../../releases) page.
2. Run the installer. If Windows SmartScreen warns about an unrecognized publisher, click **More info → Run anyway**.
3. Earthquack uses the built-in Microsoft Edge WebView2 runtime (already included on Windows 11 and updated Windows 10; the installer automatically fetches it if missing).

---

## Features

- **Real-time USGS polling**: Polls the official USGS summary feeds every 60 seconds with `If-Modified-Since` conditional requests and exponential backoff (1m → 2m → 4m → 8m → 10m cap) on network errors.
- **Four time windows**: Past hour (all magnitudes), Past day (all magnitudes), Past week (M 2.5+), and Past month (M 4.5+).
- **Natural Earth projection in Rust**: Coastlines (`land-110m.json`, bundled directly into the binary) and earthquake coordinates are decoded and projected in Rust (`src-tauri/src/projection.rs` & `src-tauri/src/geography.rs`) so the app never fetches external map tiles.
- **Magnitude-scaled circles & age coloring**: Circle area scales with magnitude; color encodes recency (past hour, past day, earlier). Newly arrived earthquakes emit a one-shot seismic ripple (respecting `prefers-reduced-motion`).
- **Synchronized seismogram drum**: A calibrated time-series strip along the bottom of the map plots every event in the current window; hovering or clicking syncs with both the map and sidebar list.
- **Keyboard navigation**: Use `↑` / `↓` to step through earthquakes and `Esc` to close the detail panel.
- **Light & dark observatory themes**: Follows your OS appearance automatically.

---

## Build from Source

No Node.js or npm is required—everything is built with Cargo and `tauri-cli`.

### Prerequisites

- **Rust** 1.80+ (`rustup` or Homebrew `rust`)
- **Tauri CLI v2**:
  ```bash
  cargo install tauri-cli --version "^2" --locked
  ```
- **macOS**: Xcode Command Line Tools (`xcode-select --install`)
- **Windows**: Visual Studio C++ Build Tools (Desktop development with C++) and WebView2

### Run in Development Mode

```bash
git clone https://github.com/<your-username>/Earthquack.git
cd Earthquack/src-tauri
cargo tauri dev
```

To develop or test offline using the included USGS fixture snapshots (the first poll holds back the 3 newest earthquakes and releases them 8 seconds later so you can see the arrival ripple):

```bash
EARTHQUACK_FIXTURES=../test/fixtures cargo tauri dev
```

### Build a Release Installer

```bash
cd src-tauri
cargo tauri build
```

Bundles are written to:
- **macOS**: `src-tauri/target/release/bundle/macos/Earthquack.app` and `src-tauri/target/release/bundle/dmg/Earthquack_<version>_<arch>.dmg`
- **Windows**: `src-tauri/target/release/bundle/nsis/` and `src-tauri/target/release/bundle/msi/`

### Automated Releases via GitHub Actions

Push a version tag to build macOS (Apple Silicon + Intel) and Windows installers automatically into a draft GitHub Release (see [.github/workflows/release.yml](.github/workflows/release.yml)):

```bash
git tag v1.0.0
git push origin v1.0.0
```

---

## Testing & Performance

Run the Rust unit test suite (projection math, TopoJSON decoding, feed validation/sanitization, backoff logic, and navigation allowlist):

```bash
cd src-tauri
cargo test
```

Run the release-mode core benchmark (`src-tauri/examples/profile_core.rs`) on the bundled USGS fixtures:

```bash
cd src-tauri
cargo run --release --example profile_core
```

Typical release measurements on Apple Silicon:
- Bundled Natural Earth TopoJSON decode (once at startup): **~0.5 ms**
- `feed::parse` (294 KB week feed, 413 quakes, zero-copy `Cow<'a, str>` borrowing & stack-allocated coordinates): **~0.53 ms/call**
- `projection::project`: **~4 ns/point** (~250M points/sec)

---

## Architecture

```text
Earthquack/
├── src-tauri/
│   ├── src/
│   │   ├── main.rs          # Desktop entrypoint (hides console on Windows)
│   │   ├── lib.rs           # Tauri setup, IPC commands, navigation allowlist
│   │   ├── projection.rs    # Natural Earth polynomial lat/lon → [0, 1]²
│   │   ├── geography.rs     # Bundled Natural Earth 1:110m TopoJSON decoder
│   │   ├── feed.rs          # HTTPS-only USGS client, size/time caps, validation
│   │   └── poller.rs        # 60s background poller, diffing, exponential backoff
│   ├── capabilities/main.json # Strict least-privilege Tauri capability manifest
│   ├── assets/land-110m.json  # Bundled world coastlines (world-atlas 2.0.2)
│   ├── examples/profile_core.rs
│   └── tauri.conf.json
├── ui/
│   ├── index.html           # Semantic desktop shell (no inline scripts)
│   ├── styles.css           # Observatory dark/light tokens, 4px grid, motion
│   ├── fonts/               # Self-hosted IBM Plex Sans, Condensed & Mono
│   └── js/
│       ├── app.js           # IPC bridge, state, keyboard nav, DOM rendering
│       ├── map.js           # Offscreen-cached high-DPI map + arrival ripples
│       ├── drum.js          # High-DPI synchronized seismogram strip
│       └── format.js        # Magnitude scale and locale formatting
├── test/fixtures/           # Saved USGS GeoJSON feeds for tests & offline dev
└── .github/workflows/release.yml
```

---

## Security

Earthquack is built with defense-in-depth across the Rust backend and webview boundary:

- **Strict Content Security Policy**: `default-src 'self'`, `script-src 'self'`, `style-src 'self'`, `object-src 'none'`, `frame-src 'none'`, `freezePrototype: true`. All fonts and map data are self-hosted; zero third-party scripts or CDNs.
- **Zero DOM XSS sinks**: The frontend never uses `innerHTML`, `outerHTML`, `insertAdjacentHTML`, `document.write`, `eval`, or inline event handlers. Every row and field is constructed via `document.createElement` and `textContent`.
- **Least-privilege Tauri capabilities**: `capabilities/main.json` grants the window only the five app commands (`get_map`, `get_snapshot`, `set_feed`, `refresh_now`, `open_event`), event listening, and window dragging—no filesystem, shell, or arbitrary HTTP access from the webview.
- **Navigation lock**: `on_navigation` blocks all navigations away from bundled app assets.
- **Safe external links**: Opening a USGS event page passes only a validated alphanumeric quake ID that exists in the currently displayed snapshot; Rust reconstructs the fixed `https://earthquake.usgs.gov/earthquakes/eventpage/<id>` URL before launching the system browser.
- **Bounded, validated network I/O**: HTTPS-only `reqwest` with `rustls` (no redirects, 20s timeout, 12 MB streaming cap). Every field is range-checked and stripped of control and Unicode bidi-override characters before reaching the UI.

---

## Attribution & License

- **Earthquake data**: [U.S. Geological Survey (USGS) Earthquake Hazards Program](https://earthquake.usgs.gov/earthquakes/feed/v1.0/geojson.php) (public domain).
- **Map coastlines**: [Natural Earth](https://www.naturalearthdata.com/) via `world-atlas` 2.0.2 (public domain).
- **Typography**: [IBM Plex](https://github.com/IBM/plex) (SIL Open Font License 1.1, see `ui/fonts/OFL.txt`).
- **Code**: MIT License.
