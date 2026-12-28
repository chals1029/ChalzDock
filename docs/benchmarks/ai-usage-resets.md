# AI usage and reset times

## Provider semantics and privacy

- [Claude Code status line](https://code.claude.com/docs/en/statusline) documents independent five-hour and seven-day windows. The status line and the usage response are different interfaces. Verify types against the integration in use. An absent time says nothing about when a session starts.
- [Claude limit resets](https://support.claude.com/en/articles/17007452-what-is-a-limit-reset) describes optional manual resets. Keep them separate from the scheduled weekly deadline. Link to [Claude Usage](https://claude.ai/settings/usage) without identifiers. Only show a count with a verified source for the selected account. Never infer eligibility from the percentage.
- [ChalzDock quota integration](../../src/ai/quota.rs) covers relative seconds, variable window lengths and weekly-only plans. Keep each deadline paired with its account, provider and window. Test with synthetic responses.

## Time, cache and performance

- [RFC 3339 §5.6](https://www.rfc-editor.org/rfc/rfc3339#section-5.6) defines timestamps with offsets. Normalize complete instants, including fractional seconds and numeric offsets. For relative seconds, add once at observation time using checked arithmetic.
- [Win32 local time conversion](https://learn.microsoft.com/en-us/windows/win32/api/timezoneapi/nf-timezoneapi-systemtimetotzspecificlocaltimeex) supports daylight saving rules at the target instant. Format in the current local zone. Derive remaining time from the clock even after sleep. Never restart a countdown when loading a cache.
- Apply the [telemetry budget](island-hub-telemetry-and-converter-ux.md). Update labels while visible without adding network requests. Show when a sample is stale, including after the deadline passes.

## Windows layout, typography and accessibility

- Follow [ChalzDock glass and DPI guidance](windows-glass-settings-ux.md) and [WCAG contrast guidance](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html). Use legible numbers, paired text and rails, and a persistent textual freshness indicator. Check long localized reset times at multiple scales against bright and dark backdrops.
- Placing an undated weekly bar under a large empty plot obscures reset timing. Group each limit with its own time, then show activity below.
