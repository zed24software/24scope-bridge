# Changelog

All notable changes to the 24Scope Bridge project will be documented in this file.

## [1.2.0]

### Added
- `/rpc/speaking` also returns `speakers`, the Roblox names of the other people transmitting in the current voice channel, read from their ATC24 server nickname

---

## [1.1.0] - Rust rewrite

### Changed
- **Rewritten in Rust**: The bridge is now a single native executable per platform built with tokio, axum and reqwest. No JavaScript runtime is bundled anymore greatly reducing the final binary size
- **Same REST API**: Port `57330`, all endpoints, JSON response shapes and CORS origins are unchanged, so 24Scope needs no changes
- **Same data files**: App data directory, `token-<key>.json` and `voice-creds.json` keep their location and format, so existing sign-ins and voice credentials carry over
- **System tray**: Windows and macOS use a native tray (`tray-icon`). Linux uses StatusNotifierItem over D-Bus (`ksni`), so no GTK or bundled tray helper binary is needed
- **Update notifications**: When an update is found, the tray item changes to "Download update (vX)" and opens the releases page. The notification itself is no longer clickable
- `/rpc/voice-connection-status` falls back to the activity client's status while the voice client is not connected, instead of returning `503`
- **Release workflow**: Builds with Cargo and takes the app version from the release tag. Linux builds run natively for x64 and arm64 on Ubuntu 22.04 for wider glibc compatibility, and Linux zips contain the executable at the top level
- **Installer**: No longer ships `tray_windows_release.exe`, removes it on upgrade, and closes a running bridge before copying files

### Added
- **Automatic reconnect**: Activity and voice clients reconnect to Discord every 5 seconds after Discord restarts or when the bridge starts before Discord
- **Request timeouts**: Discord RPC requests time out after 10 seconds (120 seconds for the authorization prompt). Pending requests fail immediately when Discord disconnects instead of hanging
- **Voice sign-in status**: Tray shows "Voice: Sign-in failed" when authorizing the voice app fails, and the bridge stops retrying until new credentials are saved

### Removed
- Local OAuth callback server on `127.0.0.1:57331`. The authorization code arrives over RPC, so the server was never part of the flow. The redirect URI is still sent during the token exchange
- Bun, Express, axios, node-ipc, node-notifier and systray2 dependencies

---

## [1.0.11] - 2026-11-28

### Added
- **Speaking state**: New `GET /rpc/speaking` endpoint returns whether you (`tx`) or anyone else (`rx`) is speaking in the selected voice channel
- `GET /` now includes the bridge `version`

### Fixed
- Selected voice channel is now tracked through `VOICE_CHANNEL_SELECT` events, so `/rpc/selected-voice-channel` and the tray stay correct when you switch channels in Discord
- Discord app setup warning is now also shown when Discord refuses the RPC scopes with `invalid_scope`

---

## [1.0.10] - 2026-11-28

### Changed
- **Renamed to 24Scope Bridge**: App display name, repository, build artifacts (`24scope-bridge*`), installer and README now use the new name
- App data directory moved from `pilot-client-bridge` to `24scope-bridge`, with automatic migration of the old directory
- Installer removes a legacy 24Client Bridge installation, its shortcuts and its autostart entry
- More detailed console warning when the Discord application for voice switching is not set up

### Fixed
- Installer source executable path now points to `24scope-bridge.exe`

---

## [1.0.9] - 2026-11-26

### Added
- **Controller mode**: `POST /state` accepts a `controller` object (`station`, `kind`, `aircraftCount`, `startedAt`) and shows "Controlling <station>" with the aircraft count as Discord status
- `DELETE /state` clears the flight and controller state and the Discord activity

### Fixed
- System tray failing to start is now handled gracefully instead of affecting the bridge

---

## [1.0.8] - 2026-10-24

### Added
- **Activity sign-in**: The activity client now authorizes with the `rpc`, `rpc.voice.read` and `identify` scopes and exchanges the code through the 24Scope auth server (`auth_server` in `rpc-config.json`), so the selected voice channel is available without a personal Discord app
- **Reworked tray menu**: Discord status now distinguishes disconnected, connected without sign-in and signed in as user. Adds a voice status line and actions to re-authenticate Discord, open the data folder and check for updates
- `https://24client.zedruc.net` added to the allowed CORS origins

### Changed
- Windows executable now carries icon, title, description and copyright metadata

### Fixed
- Errors in the system tray no longer crash the main process

---

## [1.0.7] - 2026-10-15

### Added
- **Linux support**: x64 and arm64 builds, with the tray helper binary embedded for Linux

### Changed
- Migrated package management and builds from pnpm to Bun

### Fixed
- Corrected frequency to Discord channel mappings in `channels.json`
- Publisher certificate handling in the installer
- Ko-fi funding link format

---

## [1.0.6] - 2026-07-20

### Added
- **macOS support**: The bridge now builds and ships for both Apple Silicon and Intel Macs (`bun-darwin-arm64` / `bun-darwin-x64`), with the systray helper binary embedded for both platforms via `scripts/embed-tray-bin.mjs`
- **Cross-platform app data paths**: New `paths.ts` resolves the correct config directory per OS (`%APPDATA%` on Windows, `~/Library/Application Support` on macOS), used by `voice-creds.ts` and `token-cache.ts`
- **Windows publisher certificate**: Installer now bundles the Zed's Software code-signing certificate and offers to install it as a Trusted Publisher
- **CI**: Release workflow now signs the Windows installer with `signtool` and builds/uploads signed macOS zip artifacts via a dedicated Blacksmith macOS runner

### Fixed
- Discord RPC IPC socket path resolution now follows Discord's documented lookup order, improving connection reliability
- macOS builds reported "damaged file" in Gatekeeper — caused by a Bun 1.3.12 regression that truncates ad-hoc code signatures on larger binaries; builds now skip Bun's built-in signing and are explicitly ad-hoc signed with `codesign`

### Changed
- Windows executable now compiled against the x64 baseline target for compatibility with older CPUs
- Installer versioning and NSIS packaging fixes so the installer version is derived correctly from the release tag
- README simplified and reorganized, now covers macOS installation alongside Windows
- Release workflow no longer relies on static tokens for authentication

### Dependencies
- Bumped **axios** to `^1.18.1`
- Bumped **@types/node** to `^25.9.4`

Full Changelog: [`v1.0.5-beta...v1.0.6`](../../compare/v1.0.5-beta...v1.0.6)

---

## [1.0.5] - 2026-05-29

### Added
- **Local OAuth flow**: New local auth server (`127.0.0.1:57331`) handles Discord OAuth2 callback directly, eliminating dependency on the external `auth_server` config field
- **Voice credentials persistence**: New `voice-creds.ts` stores voice channel credentials to `%APPDATA%/pilot-client-bridge/voice-creds.json`, surviving restarts
- **Per-scope token caching**: Token cache now keyed by scope (`token-activity.json`, `token-voice.json`, etc.) so activity and voice tokens no longer overwrite each other
- **Callsign tray display**: System tray now shows current callsign via `updateCallsign()`
- **Systray binary bundling**: Systray executable embedded at build time via `scripts/embed-tray-bin.mjs` and bundled in the NSIS installer

### Fixed
- Voice channel switching broken when Discord's RPC `AUTHENTICATE` command returned errors under certain account configurations — now works around the limitation with a local OAuth exchange
- Token refresh would silently fail after expiry due to stale cached token file being shared between scopes
- Installer created shortcut pointing to wrong path
- CJS import error on startup in certain environments
- Update checker failed to compare versions correctly in some cases
- Systray icon not loading when binary path differed between dev and production builds

### Changed
- `auth_server` field removed from `rpc-config.json` — auth is now handled locally
- Token cache file renamed from `token.json` to `token-<key>.json` to support multiple scopes (manual deletion of old `token.json` may be needed on upgrade)
- Contributing guidelines added to README

### Dependencies
- Added **axios** (^1.16.1) for OAuth token exchange HTTP requests
- Added **node-notifier** (^10.0.1) and **open** (^11.0.0)

---

## [1.0.0-beta.1] - 2026-05-24

### Added - Initial Beta Release

#### Core Features
- **Discord RPC Integration**: Full integration with Discord Rich Presence API for seamless status updates
- **Dynamic Flight Status Display**: Real-time Discord activity updates showing:
  - Current altitude
  - Heading information
  - Aircraft callsign and type
  - Automatic status clearing when not in flight
- **Voice Channel Switching**: Programmatic Discord voice channel switching based on radio frequencies
- **REST API**: Full-featured REST API for interacting with Discord RPC functionality
- **System Tray Integration**: Background service with system tray icon for quick status monitoring and control
- **Multi-platform Support**: Windows with pre-compiled installer and Linux with self-compile option

#### API Endpoints
- `GET /` - Health check endpoint
- `POST /rpc/select-voice-channel` - Switch voice channels by frequency
- `GET /rpc/voice-connection-status` - Get current voice connection status
- `POST /rpc/set-activity` - Manually set Discord activity status
- `GET /rpc/get-channels` - Retrieve available voice channels
- `POST /rpc/set-user-voice-settings` - Configure voice settings

#### Configuration
- `rpc-config.json` - Discord RPC client configuration
- `channels.json` - Radio frequency to Discord channel mappings for Italian airspace (20+ airports supported)

#### Development Features
- TypeScript support with strict type checking
- Development mode with hot-reload (`pnpm run dev`)
- Production build system using Bun
- Windows installer generation with NSIS
- Comprehensive error handling and logging

#### Platform Support
- **Windows**: Pre-compiled executable installer with automatic installation to Program Files
- **Linux**: Full source compilation support with clear build instructions

### Installation

#### Windows
- Pre-compiled installer available at: https://zedruc.net/downloads/24Client%20Bridge_Setup_latest.exe
- One-click installation with automatic shortcuts and system tray integration

#### Linux
- Self-compile from source using `pnpm run build`
- Requires Node.js 18+ or Bun runtime

### Known Limitations (Beta)

- Activity updates occur every 10 seconds (not real-time)
- System tray integration Windows-only in this release
- OAuth token caching may require manual refresh in certain scenarios

### Technical Details

- **Runtime**: Bun/Node.js
- **Framework**: Express.js for REST API
- **IPC Protocol**: Custom Discord RPC handshake implementation
- **API Port**: 127.0.0.1:57330
- **CORS Origins**: https://zedruc.net, http://localhost:5174

### Testing Notes

This is a beta release intended for testing and feedback. Please report any issues or unexpected behavior through the project's issue tracker.

### System Requirements

Electricity

### Breaking Changes

None - initial release.

### Deprecations

None - initial release.

### Security Notes

- API server binds to 127.0.0.1 only (no external network access)
- Discord IPC authentication required for all operations
- Discord token cached locally for session persistence
- CORS restricted to specific origins

---

For more information, see [README.md](README.md).
