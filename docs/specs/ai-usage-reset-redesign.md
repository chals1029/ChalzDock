# AI Usage reset redesign

## Overview & scope

- **Providers:** Claude and ChatGPT / Codex AI Usage views inside Dynamic Island.
- **Layout & display:** Put limits first on the existing smoked-glass panel. Each available five-hour or weekly limit gets a percentage, bar, live countdown, and local reset day and time. Keep activity and usage totals below, and make cached readings visible. When a deadline is missing, show “Reset time unavailable”. After it passes, show “Awaiting update” until fresh data arrives.
- **Claude Banked resets shortcut:** Click-only link opening `https://claude.ai/settings/usage` in the default browser for manual review. Never invent or infer a reset balance without a verified per-account source, never pass account identifiers, and never redeem a reset from ChalzDock.
- **Non-goals:** No new background service, no additional polling interval, no new credentials, and no account mutations. Existing activity charts stay functional.

## Benchmarks applied

- Provider behavior and privacy follow [Claude limit resets](https://support.claude.com/en/articles/17007452-what-is-a-limit-reset) and [quota window evidence](../benchmarks/ai-usage-resets.md).
- Timekeeping and caching follow [RFC 3339](https://www.rfc-editor.org/rfc/rfc3339#section-5.6) and [Windows local time conversion](https://learn.microsoft.com/en-us/windows/win32/api/timezoneapi/nf-timezoneapi-systemtimetotzspecificlocaltimeex).
- Layout, typography, accessibility and performance follow [Windows glass and high DPI](../benchmarks/windows-glass-settings-ux.md), [Island telemetry](../benchmarks/island-hub-telemetry-and-converter-ux.md) and [DESIGN.md](../../DESIGN.md).

## Acceptance criteria

- Preserve the 428 DIP height, provider and account navigation, privacy blur, range controls, refresh, settings, and icon-only universal actions. Keep localized labels and align hit regions with the artwork.
- Store optional absolute deadlines per window. Convert offsets on input and format locally at display time. Anchor ChatGPT relative seconds once per response. Preserve weekly-only labels. Never treat legacy cached strings as fresh timestamps. Keep the existing refresh interval and recompute visible countdowns from the clock.
- Link only to `https://claude.ai/settings/usage` on an explicit click. No scraping, invented fields, redemption, additional authentication, or passing account identifiers.
- Cover missing, malformed, elapsed, offset, day rollover, sleep, stale cache, account switching, and one or two windows with deterministic fixtures. Verify representative renders at 100% and 150% scale with synthetic data, and pass `cargo check`, Clippy, and workspace tests.

## Review cases

- Replace account A with B in the same CLI slot, then fail the next refresh. During loading and after failure, B must never see A's usage, tier or deadlines. Repeat across restart with a legacy cache. Show cached values only when the account matches.
- Display a 23:59:40 deadline at 23:59:50 on the same local date. The time must read 23:59 or 11:59 PM. The cached observation must also keep its actual minute.
- With no local logs and a failed quota request, show independent activity and provider messages in the selected language. Neither message may claim that quota is tracking.
- Hold a provider request open while switching accounts. Reopen the Hub and then enter AI Usage. From the first frame, hide previous readings until local verification completes. A delayed response from before the switch must not restore them. Reopening with the same account must not add provider requests.
- Change only the ChatGPT workspace while reusing an opaque token. A missing user identifier must never let a reading follow the user to a different workspace.
- During a simulated renewal for each provider, replace or remove the original sign-in file. The late response must leave the new sign-in intact or the removed file absent. A valid renewal must preserve unrelated fields. Use temporary synthetic data throughout.
- Between existing provider refreshes, count local account reads with the panel open and closed. Idle time and countdown changes alone must cause zero additional credential reads. Reopening or switching accounts must still check the identity before revealing cached values. Test a credential replacement while a provider request is blocked.
