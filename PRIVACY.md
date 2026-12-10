# ChalzDock Privacy Policy

ChalzDock is a local-first Windows desktop utility distributed under the GNU General Public License v3.0.

- **No telemetry or analytics:** ChalzDock does not collect, track, sell, or send usage analytics, crash dumps, or telemetry to the developer; network requests occur only for the user-facing features listed below.
- **Local storage only:** Preferences, pinned apps, calendar notes, and clipboard shelf items remain strictly on your local Windows machine.
- **Network requests (built-in & optional features):**
  - **Weather (active while Dynamic Island is enabled at startup):** Polls public weather data from Open-Meteo (`api.open-meteo.com`). Searching for a city sends your typed city query to Open-Meteo Geocoding (`geocoding-api.open-meteo.com`); when a custom city is saved, ChalzDock skips third-party IP geolocation and sends only the saved coordinates to Open-Meteo. In Auto mode, it resolves approximate city coordinates via IP geolocation (`ipwho.is` / `get.geojs.io`) before querying Open-Meteo.
  - **AI Quota Monitor:** Connects directly to configured AI providers using credentials you sign in with or existing local CLI credentials on your machine; tokens remain stored locally.
  - **Update checks (on by default):** Checks `api.github.com/repos/chals1029/ChalzDock/releases` for new versions. Turn off automatic checks in Settings → General.
  - **Web Search (user-initiated):** Submitting a query in Spotlight or Dynamic Island Search opens the URL or Google Search query directly in your default browser; ChalzDock does not log or transmit search queries elsewhere.

For questions or privacy concerns, open an issue at https://github.com/chals1029/ChalzDock/issues.
