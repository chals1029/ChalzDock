# Benchmark Sheet: Windows Translucent Glass & Icon-First Settings UX

## 1. Translucent Readability & Contrast
- **WCAG 2.1 SC 1.4.3 / 1.4.11 (W3C):** Normal text requires >= 4.5:1 contrast; large text and UI controls/icons require >= 3:1 against their immediate backing surface.
- **Microsoft Fluent 2 Acrylic / Smoke Material (learn.microsoft.com/windows/apps/design/style/acrylic):** Translucent surfaces stay legible over bright or busy wallpapers by pairing a dark tinted scrim (`alpha 0.68–0.88`) with an inset luminance border (`1px` subtle highlight) and slightly elevated card containers (`+5–8%` white fill) behind interactive controls.

## 2. Icon-First Settings Ergonomics
- **Apple Human Interface Guidelines — Settings & Control Center (developer.apple.com/design/human-interface-guidelines):** Prefer recognizable glyphs, concise 1–2 word labels, and live numeric value readouts (`105%`, `48 px`) over explanatory paragraphs. Group related controls inside inset rounded containers with hairline dividers and >= 32–40 DIP vertical row height.
- **Direct Manipulation Feedback:** Sliders should support both click-to-jump and continuous click-and-drag with real-time live preview on the Dock and Dynamic Island.

## 3. App Icon Legibility
- **Windows & macOS App Icon Guidelines:** Primary symbol (settings gear) and focal contrast must remain clearly recognizable at `16px`, `24px`, `32px`, and `48px`. Secondary branding (mascot) should sit behind or frame the primary symbol in lower-contrast dark tones so the gear and nearby text read first.

## 4. High-DPI & Viewport Safety (Win32 / Direct2D)
- **Win32 Per-Monitor DPI Awareness (learn.microsoft.com/windows/win32/hidpi):** Scale layout coordinates and window backing surfaces together via a single effective scale factor (`dpi_scale * user_scale`), clamped to available monitor work area so no control ever clips off-screen.
