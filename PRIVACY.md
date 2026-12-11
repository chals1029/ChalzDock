# ChalzDock Privacy Policy

ChalzDock is a local-first Windows desktop utility distributed under the GNU General Public License v3.0.

- **No telemetry or analytics:** ChalzDock does not collect, track, sell, or send usage analytics, crash dumps, or telemetry to the developer; network requests occur only for the user-facing features listed below.
- **Local storage & capture only:** Preferences, pinned apps, calendar notes, clipboard shelf items, and on-demand screen captures (Color Picker / Region Snip) remain local to your Windows machine — ChalzDock never writes captured pixels to disk or transmits them over the network. Region Snip copies captured pixels to the Windows clipboard, so if Windows Clipboard History or Cloud Sync is enabled in Windows Settings, Windows itself may retain or sync those clipboard entries. Global Caps/Num Lock HUD detection subscribes to local Raw Input keyboard events and filters strictly for Caps Lock and Num Lock toggles (never logging or transmitting keystrokes), and the Windows Update badge reads a single local registry key with no network calls.
- **Network requests (built-in & optional features):**
  - **Weather (active whenever Dynamic Island is enabled, at startup or when re-enabled):** Polls public weather data from Open-Meteo (`api.open-meteo.com`). Searching for a city sends your typed city query to Open-Meteo Geocoding (`geocoding-api.open-meteo.com`); when a custom city is saved, ChalzDock skips third-party IP geolocation and sends only the saved coordinates to Open-Meteo. In Auto mode, it resolves approximate city coordinates via IP geolocation (`ipwho.is` / `get.geojs.io`) before querying Open-Meteo.
  - **AI Quota Monitor:** Connects directly to configured AI providers using credentials you sign in with or existing local CLI credentials on your machine; tokens remain stored locally.
  - **Update checks & installation (checks on by default):** Checks `api.github.com/repos/chals1029/ChalzDock/releases` for new versions, and when you choose to install an update, downloads the release `ChalzDock.exe` directly from GitHub Releases. Turn off automatic checks in Settings → General.
  - **Web Search (user-initiated):** Submitting a query in Spotlight or Dynamic Island Search opens the URL or Google Search query directly in your default browser; ChalzDock does not log or transmit search queries elsewhere.

For questions or privacy concerns, open an issue at https://github.com/chals1029/ChalzDock/issues.
