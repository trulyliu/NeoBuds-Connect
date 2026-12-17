# AGENTS.md

Guide for contributors and coding agents working on **NeoBuds-Connect** — a Rust (`eframe`/`egui`) Linux desktop controller for Edifier NeoBuds Evo Bluetooth earbuds.

## 1. Repository Layout

| Path | Purpose |
| --- | --- |
| `src/main.rs` | CLI parsing (`--tab`, `--screenshot`), CJK font setup, dark theme, Linux X11/XWayland backend selection. |
| `src/protocol.rs` | Edifier Protocol V2 framing (`0xAA`/`0xBB`, AppCode `0xEC`, XOR `0xA5`, 8-bit sum checksum), command builders, response parsers, and unit tests. |
| `src/bluetooth.rs` | BlueZ D-Bus device discovery (`org.bluez.Device1`), live A2DP codec/sample-rate parsing (`org.bluez.MediaTransport1`), fast RFCOMM SPP transport + BlueZ `ProfileManager1` fallback, initial sync, and polling. |
| `src/tray.rs` | Native Linux StatusNotifierItem (`ksni`) system tray icon, live battery/codec tooltip, left-click show/hide, scroll-wheel ambient gain, and right-click quick controls. |
| `src/single_instance.rs` | Per-user Unix domain socket (`$XDG_RUNTIME_DIR/neobuds-evo-pc.sock`) single-instance lock and foreground-activation IPC (bypassed in `--screenshot` mode). |
| `src/ui.rs` | Main `EarbudApp` state machine and all 4 UI tabs (`Home`, `Controls`, `Codec`, `Device`), toast notifications, close/minimize-to-tray lifecycle, and `--screenshot` automation. |
| `src/artwork.rs` | Procedural dark-matte vector graphics (earbuds, charging case, ANC icons, audio badges, nav & header icons). |
| `MECHANICS.md` / `mechanics.json` | Reverse-engineered Edifier Protocol V2 specification, opcodes, formulas, and verified bytecode references. |
| `packaging/` | Freedesktop `.desktop` entry, RPM `.spec`, and original 256×256 PNG + SVG app icons. |
| `.github/workflows/` | `ci.yml` (test/build on `main` & PRs) and `release.yml` (builds `.deb`, `.rpm`, `.AppImage`, binary, `.tar.gz`, and `SHA256SUMS.txt` on `v*` tag push). |

## 2. Build, Test, and Verification Commands

```bash
# Run all unit tests (protocol framing + BlueZ A2DP codec decoding)
cargo test --locked

# Development build
cargo build

# Release build (matches CI)
cargo build --release --locked

# Capture an unfocused UI screenshot without touching system tray
./target/debug/neobuds-evo-pc --screenshot shots/now.png
./target/debug/neobuds-evo-pc --tab controls --screenshot shots/controls.png
./target/debug/neobuds-evo-pc --tab codec --screenshot shots/codec.png
```

Linux build packages (Ubuntu/Debian):
`pkg-config libdbus-1-dev libxkbcommon-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl1-mesa-dev`

## 3. Protocol & Hardware Invariants (Do Not Break)

Consult `MECHANICS.md` before changing any Bluetooth command or parser. Critical verified rules:

1. **Protocol V2 Framing (`src/protocol.rs`)**:
   - TX header `0xAA`, RX header `0xBB` (or legacy `0xCC`), AppCode `0xEC`, big-endian `u16` payload length, payload XORed byte-by-byte with `0xA5` (`Encryption10`), trailing 8-bit wrapping sum checksum computed **after** XOR encryption.
2. **ANC Mode Switch vs. Ambient Gain (`0xC1`)**:
   - Switching ANC modes — **including entering Ambient Sound (`0x04`)** — MUST send a **2-byte** payload `[ancArrayIndex, mode]` (`build_set_anc_mode`, e.g. `[0x1F, 0x04]`).
   - NeoBuds Evo firmware ignores a 3-byte `[0x1F, 0x04, gain]` packet when switching *into* Ambient Sound from another ANC mode.
   - The **3-byte** payload `[ancArrayIndex, 0x04, wire_gain]` (`build_set_ambient_gain`, wire `3..=9`, display `wire - 6` -> `-3..=+3`) ONLY adjusts gain while already in Ambient Sound mode.
   - When adjusting ambient level while currently in another mode (slider drag or tray scroll/menu), always send a sequenced 2-byte switch, wait ~400 ms, then send the 3-byte gain packet (`BtRequest::SendPacketSequence`).
3. **Touch Control Mapping (`0xF0` / `0xF1`)**:
   - NeoBuds Evo reports `0xD8[16] == 0x2D` and uses the `P0x2D` action table (`0x00` None, `0x01` Prev, `0x02` Next, `0x03` Vol+, `0x04` Vol-, `0x05` ANC Mode + 3rd-byte cycle bitmask, `0x06` Sound Mode, `0x07` Voice Assistant).
4. **Active Audio Codec Badge (`src/bluetooth.rs`, `src/ui.rs`)**:
   - The top-left Home badge must show the **real negotiated Linux BlueZ A2DP codec and sample rate** from `org.bluez.MediaTransport1` (`Codec` + `Configuration`), NOT the earbud firmware's advertised capabilities from `0x91` (Linux generally negotiates LDAC/SBC/AAC, not LHDC).
   - Only light up the `Hi-Res AUDIO WIRELESS` badge when `active.is_hi_res` is true (e.g., LDAC, LHDC, aptX HD).

## 4. Linux Desktop, Windowing & System Tray Rules

- **X11 / XWayland Backend (`src/main.rs`)**: `winit 0.30`'s Wayland backend implements `set_visible(false)` as a no-op and does not report `is_minimized()`. Keep the `EventLoopBuilderExtX11::with_x11()` hook when `DISPLAY` is present so hiding/restoring to the tray, minimize-to-tray, hidden-window repaint wakeups, and `--screenshot` all work reliably on KDE Plasma Wayland and X11.
- **Never Block the UI Thread**: All BlueZ D-Bus calls, RFCOMM I/O, and `ksni` tray updates run on background threads/tokio tasks communicating with `EarbudApp` via non-blocking channels (`BluetoothBridge`, `TrayBridge`). Deduplicate `TraySnapshot` updates before sending.
- **Screenshot Mode Isolation**: When `--screenshot <path>` is passed, do **not** spawn the system tray and do **not** intercept `ViewportCommand::Close`; the app must render ~120 unfocused frames, write the PNG, and exit cleanly.
- **Single-Client RFCOMM Channel**: Only one process can hold Edifier's RFCOMM channel (default `18`, UUID `edf00000-edfe-dfed-fedf-edfedfedfedf`) at a time. A second instance will receive `EBUSY` until the first exits. Keep the fast direct ch-18 attempt with `sdptool` + BlueZ `ProfileManager1` fallbacks.

## 5. Extending to Other Edifier Models

If adding support for other Edifier headsets:
- Keep `anc_array_index` (`0xCC` byte 0), `hd_codec_group` (`0x91` byte 0), and `D8Capabilities` (`0xD8`) dynamically read from the device rather than hardcoding NeoBuds Evo defaults.
- Gate model-specific UI controls behind `D8Capabilities` flags (`eq_group`, `control_product_index`, `support_game_mode`, `support_dual_device`, `support_hd_codec`).
- Add unit tests in `src/protocol.rs` / `src/bluetooth.rs` for any new packet builders or parsers.

## 6. Release Process

1. Update version in `Cargo.toml` and run `cargo test` so `Cargo.lock` updates to match (CI uses `--locked`).
2. Move release notes in `CHANGELOG.md` from `## [Unreleased]` under a new `## [X.Y.Z] - YYYY-MM-DD` heading (`release.yml` extracts this section automatically).
3. Commit and push to `main`, then create and push an annotated tag:
   ```bash
   git tag -a vX.Y.Z -m "Release vX.Y.Z"
   git push origin vX.Y.Z
   ```
4. `.github/workflows/release.yml` runs on `ubuntu-22.04` (broad glibc compatibility) and publishes `.deb`, `.rpm`, versioned `NeoBuds-Connect-<tag>-x86_64.AppImage` + `.zsync` (with embedded wildcard `gh-releases-zsync` update info `NeoBuds-Connect-*-x86_64.AppImage.zsync` and `X-AppImage-Version` for AppImageLauncher in-place updates), standalone binary, `.tar.gz`, and `SHA256SUMS.txt` to GitHub Releases.

## 7. Privacy & Asset Hygiene

- Never commit personal Bluetooth MAC addresses, local user paths, or raw device-list screenshots (keep `shots/`, `build/`, `dist/`, and `target/` in `.gitignore`).
- Keep `screenshots/` limited to clean, privacy-safe UI captures referenced by `README.md`.
- Do not copy proprietary icons, photos, or brand artwork from vendor apps; keep all graphics original in `src/artwork.rs` and `packaging/`.
