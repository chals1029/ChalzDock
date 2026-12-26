use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    MonitorFromRect, MonitorFromWindow, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId,
    IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed, SetWindowPos, ShowWindowAsync,
    GWL_EXSTYLE, GWL_STYLE, SHOW_WINDOW_CMD, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WINDOWPLACEMENT, WS_EX_TOOLWINDOW, WS_THICKFRAME,
};
use windows_core::Owned;

use super::taskbar::{enumerate_monitors, monitor_info, window_class_name, MonitorMetrics};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapZone {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    LeftThird,
    CenterThird,
    RightThird,
    Center,
    MaximizeToggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadialSnapAction {
    Zone(SnapZone),
    NextMonitor,
    PrevMonitor,
    Minimize,
    UndoSnap,
}

impl RadialSnapAction {
    pub const CENTER: Self = Self::Zone(SnapZone::MaximizeToggle);

    /// Clockwise from 12 o'clock.
    pub const INNER_RING: [Self; 8] = [
        Self::Zone(SnapZone::TopHalf),
        Self::Zone(SnapZone::TopRight),
        Self::Zone(SnapZone::RightHalf),
        Self::Zone(SnapZone::BottomRight),
        Self::Zone(SnapZone::BottomHalf),
        Self::Zone(SnapZone::BottomLeft),
        Self::Zone(SnapZone::LeftHalf),
        Self::Zone(SnapZone::TopLeft),
    ];

    /// Clockwise from 12 o'clock.
    pub const OUTER_RING: [Self; 8] = [
        Self::Zone(SnapZone::CenterThird),
        Self::NextMonitor,
        Self::Zone(SnapZone::RightThird),
        Self::Minimize,
        Self::Zone(SnapZone::Center),
        Self::UndoSnap,
        Self::Zone(SnapZone::LeftThird),
        Self::PrevMonitor,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapError {
    NotSnappable,
    AccessDenied,
    Failed,
}

/// Where a window was before ChalzDock moved it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedPlacement {
    visible_rect: RECT,
    zoomed: bool,
}

#[derive(Debug, Clone, Copy)]
struct UndoEntry {
    hwnd: isize,
    /// Windows reuses handles, so an entry only counts while the same process owns the window.
    pid: u32,
    placement: SavedPlacement,
}

/// Last pre-snap placement per window, oldest first.
#[derive(Debug, Default)]
pub struct SnapUndoHistory {
    entries: VecDeque<UndoEntry>,
}

impl SnapUndoHistory {
    const MAX_ENTRIES: usize = 64;

    fn record(&mut self, hwnd: HWND, placement: SavedPlacement) {
        self.prune(|hwnd| unsafe { IsWindow(hwnd) }.as_bool());
        if let Some(pid) = window_pid(hwnd) {
            self.record_with_pid(hwnd, pid, placement);
        }
    }

    fn record_with_pid(&mut self, hwnd: HWND, pid: u32, placement: SavedPlacement) {
        self.forget(hwnd);
        if self.entries.len() == Self::MAX_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(UndoEntry {
            hwnd: hwnd.0 as isize,
            pid,
            placement,
        });
    }

    pub fn contains(&self, hwnd: HWND) -> bool {
        self.get(hwnd).is_some()
    }

    fn get(&self, hwnd: HWND) -> Option<SavedPlacement> {
        self.get_with_pid(hwnd, window_pid(hwnd)?)
    }

    fn get_with_pid(&self, hwnd: HWND, pid: u32) -> Option<SavedPlacement> {
        self.entries
            .iter()
            .find(|entry| entry.hwnd == hwnd.0 as isize && entry.pid == pid)
            .map(|entry| entry.placement)
    }

    fn forget(&mut self, hwnd: HWND) {
        self.entries.retain(|entry| entry.hwnd != hwnd.0 as isize);
    }

    fn prune(&mut self, is_alive: impl Fn(HWND) -> bool) {
        self.entries.retain(|entry| is_alive(HWND(entry.hwnd as *mut _)));
    }
}

/// Owning process, or `None` once the window is gone.
fn window_pid(hwnd: HWND) -> Option<u32> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

fn snap_error(error: windows_core::Error) -> SnapError {
    if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
        SnapError::AccessDenied
    } else {
        SnapError::Failed
    }
}

pub fn compute_snap_target_rect(work: RECT, zone: SnapZone) -> Option<RECT> {
    use SnapZone::*;

    let width = work.right.checked_sub(work.left)?;
    let height = work.bottom.checked_sub(work.top)?;
    if width <= 0 || height <= 0 {
        return None;
    }
    let mid_x = work.left + width / 2;
    let mid_y = work.top + height / 2;
    let third_1 = work.left + width / 3;
    let third_2 = work.left + (i64::from(width) * 2 / 3) as i32;
    let mut target = work;
    match zone {
        MaximizeToggle => return None,
        Center => {
            let w = ((i64::from(width) * 70 / 100) as i32).max(160).min(width);
            let h = ((i64::from(height) * 75 / 100) as i32).max(100).min(height);
            target.left += (width - w) / 2;
            target.top += (height - h) / 2;
            target.right = target.left + w;
            target.bottom = target.top + h;
        }
        LeftHalf => target.right = mid_x,
        RightHalf => target.left = mid_x,
        TopHalf => target.bottom = mid_y,
        BottomHalf => target.top = mid_y,
        LeftThird => target.right = third_1,
        CenterThird => {
            target.left = third_1;
            target.right = third_2;
        }
        RightThird => target.left = third_2,
        TopLeft => {
            target.right = mid_x;
            target.bottom = mid_y;
        }
        TopRight => {
            target.left = mid_x;
            target.bottom = mid_y;
        }
        BottomLeft => {
            target.right = mid_x;
            target.top = mid_y;
        }
        BottomRight => {
            target.left = mid_x;
            target.top = mid_y;
        }
    }
    Some(target)
}

pub fn compute_compensated_snap_rect(target: RECT, win_rect: RECT, ext_rect: RECT) -> RECT {
    const MAX_DWM_BORDER_PX: i64 = 64;
    if win_rect.right <= win_rect.left
        || win_rect.bottom <= win_rect.top
        || ext_rect.right <= ext_rect.left
        || ext_rect.bottom <= ext_rect.top
    {
        return target;
    }
    let left_border = i64::from(ext_rect.left) - i64::from(win_rect.left);
    let top_border = i64::from(ext_rect.top) - i64::from(win_rect.top);
    let right_border = i64::from(win_rect.right) - i64::from(ext_rect.right);
    let bottom_border = i64::from(win_rect.bottom) - i64::from(ext_rect.bottom);
    if !(0..=MAX_DWM_BORDER_PX).contains(&left_border)
        || !(0..=MAX_DWM_BORDER_PX).contains(&top_border)
        || !(0..=MAX_DWM_BORDER_PX).contains(&right_border)
        || !(0..=MAX_DWM_BORDER_PX).contains(&bottom_border)
    {
        return target;
    }
    RECT {
        left: target.left.saturating_sub(left_border as i32),
        top: target.top.saturating_sub(top_border as i32),
        right: target.right.saturating_add(right_border as i32),
        bottom: target.bottom.saturating_add(bottom_border as i32),
    }
}

fn eligible_frame(class: &str, style: u32, ex_style: u32) -> bool {
    !matches!(
        class,
        "" | "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "Windows.UI.Core.CoreWindow"
    ) && style & WS_THICKFRAME.0 != 0
        && ex_style & WS_EX_TOOLWINDOW.0 == 0
}

pub fn is_snappable_window(hwnd: HWND, own_hwnds: &[HWND]) -> bool {
    if hwnd.0.is_null() || own_hwnds.contains(&hwnd) {
        return false;
    }
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        if window_pid(hwnd).is_none_or(|pid| pid == std::process::id()) {
            return false;
        }
        eligible_frame(
            &window_class_name(hwnd),
            GetWindowLongPtrW(hwnd, GWL_STYLE) as u32,
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32,
        )
    }
}

/// The radial wheel only makes sense while its window is on screen.
pub fn is_radial_target(hwnd: HWND, own_hwnds: &[HWND]) -> bool {
    is_snappable_window(hwnd, own_hwnds) && !unsafe { IsIconic(hwnd) }.as_bool()
}

fn process_is_elevated(process: HANDLE) -> windows_core::Result<bool> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let token = Owned::new(token);
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0;
        GetTokenInformation(
            *token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )?;
        Ok(elevation.TokenIsElevated != 0)
    }
}

/// Treat access-denied targets as protected even if we cannot inspect their token.
pub fn is_window_elevated_above_self(hwnd: HWND) -> bool {
    static SELF_ELEVATED: OnceLock<bool> = OnceLock::new();
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        let target = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .map(|handle| Owned::new(handle))
            .and_then(|process| process_is_elevated(*process));
        match target {
            Ok(elevated) => {
                elevated
                    && !*SELF_ELEVATED
                        .get_or_init(|| process_is_elevated(GetCurrentProcess()).unwrap_or(false))
            }
            Err(error) => error.code() == ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}

fn clamp_rect_into(rect: RECT, work: RECT) -> RECT {
    let width = (rect.right - rect.left).min(work.right - work.left);
    let height = (rect.bottom - rect.top).min(work.bottom - work.top);
    let left = rect.left.clamp(work.left, work.right - width);
    let top = rect.top.clamp(work.top, work.bottom - height);
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

/// Keep a window's share of its work area when it moves to another monitor.
fn fit_rect_between_work_areas(rect: RECT, from: RECT, to: RECT) -> Option<RECT> {
    let (from_w, from_h) = (from.right - from.left, from.bottom - from.top);
    let (to_w, to_h) = (to.right - to.left, to.bottom - to.top);
    if from_w <= 0 || from_h <= 0 || to_w <= 0 || to_h <= 0 {
        return None;
    }
    // Scale edges, not sizes, so windows that share a seam still share it afterwards.
    let scale = |offset: i32, from_len: i32, to_len: i32| {
        (i64::from(offset) * i64::from(to_len) / i64::from(from_len)) as i32
    };
    let left = to.left + scale(rect.left - from.left, from_w, to_w);
    let top = to.top + scale(rect.top - from.top, from_h, to_h);
    let right = to.left + scale(rect.right - from.left, from_w, to_w);
    let bottom = to.top + scale(rect.bottom - from.top, from_h, to_h);
    Some(clamp_rect_into(
        RECT {
            left,
            top,
            right: right.max(left + 160),
            bottom: bottom.max(top + 100),
        },
        to,
    ))
}

/// Next or previous monitor in `(work.left, work.top)` order, wrapping. `None` with one monitor.
fn adjacent_monitor(
    mut monitors: Vec<MonitorMetrics>,
    current_bounds: RECT,
    forward: bool,
) -> Option<MonitorMetrics> {
    let count = monitors.len();
    if count < 2 {
        return None;
    }
    monitors.sort_by_key(|monitor| (monitor.work.left, monitor.work.top));
    let current = monitors
        .iter()
        .position(|monitor| monitor.bounds == current_bounds)?;
    let step = if forward { 1 } else { count - 1 };
    Some(monitors[(current + step) % count])
}

fn window_monitor(hwnd: HWND) -> Option<MonitorMetrics> {
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    monitor_info(monitor).map(MonitorMetrics::from)
}

/// Outer window rect and the DWM frame the user actually sees.
fn frame_rects(hwnd: HWND) -> Option<(RECT, RECT)> {
    let mut win_rect = RECT::default();
    let mut ext_rect = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut win_rect).ok()?;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut ext_rect as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
        .ok()?;
    }
    Some((win_rect, ext_rect))
}

fn current_placement(hwnd: HWND) -> Option<SavedPlacement> {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            return None;
        }
        let zoomed = IsZoomed(hwnd).as_bool();
        frame_rects(hwnd).map(|(_, visible_rect)| SavedPlacement {
            visible_rect,
            zoomed,
        })
    }
}

fn ensure_placeable(hwnd: HWND, own_hwnds: &[HWND]) -> Result<(), SnapError> {
    if !is_snappable_window(hwnd, own_hwnds) {
        return Err(SnapError::NotSnappable);
    }
    if unsafe { IsHungAppWindow(hwnd) }.as_bool() {
        return Err(SnapError::Failed);
    }
    if is_window_elevated_above_self(hwnd) {
        return Err(SnapError::AccessDenied);
    }
    Ok(())
}

fn show_window(hwnd: HWND, command: SHOW_WINDOW_CMD) -> Result<(), SnapError> {
    unsafe { ShowWindowAsync(hwnd, command) }
        .ok()
        .map_err(snap_error)
}

/// Leave the minimized or maximized state so the frame can be measured and placed.
fn restore_frame(hwnd: HWND) -> Result<(), SnapError> {
    unsafe {
        if !IsIconic(hwnd).as_bool() && !IsZoomed(hwnd).as_bool() {
            return Ok(());
        }
        show_window(hwnd, SW_RESTORE)?;
        let deadline = Instant::now() + Duration::from_millis(60);
        while (IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool()) && Instant::now() < deadline {
            if IsHungAppWindow(hwnd).as_bool() {
                return Err(SnapError::Failed);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    Ok(())
}

/// Queue placement of the visible frame at `target` without raising or activating the window.
fn place_window(hwnd: HWND, target: RECT) -> Result<(), SnapError> {
    unsafe {
        let snap = if !IsIconic(hwnd).as_bool() && !IsZoomed(hwnd).as_bool() {
            frame_rects(hwnd).map_or(target, |(win_rect, ext_rect)| {
                compute_compensated_snap_rect(target, win_rect, ext_rect)
            })
        } else {
            target
        };
        SetWindowPos(
            hwnd,
            HWND::default(),
            snap.left,
            snap.top,
            (snap.right - snap.left).max(1),
            (snap.bottom - snap.top).max(1),
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        )
        .map_err(snap_error)
    }
}

/// Apps may resize themselves when they cross to a monitor with another DPI, so place once to
/// move, then again with the border widths measured there.
fn place_window_across_monitors(hwnd: HWND, target: RECT) -> Result<(), SnapError> {
    let destination = unsafe { MonitorFromRect(&target, MONITOR_DEFAULTTONEAREST) };
    let on_destination =
        || unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) } == destination;
    let same_monitor = on_destination();
    place_window(hwnd, target)?;
    if same_monitor {
        return Ok(());
    }
    let deadline = Instant::now() + Duration::from_millis(60);
    while !on_destination() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    place_window(hwnd, target)
}

/// Restore before measuring the visible frame, then queue placement without raising it.
fn snap_window(hwnd: HWND, zone: SnapZone, own_hwnds: &[HWND]) -> Result<(), SnapError> {
    ensure_placeable(hwnd, own_hwnds)?;
    if zone == SnapZone::MaximizeToggle {
        let zoomed = unsafe { IsZoomed(hwnd) }.as_bool();
        return show_window(hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
    }
    restore_frame(hwnd)?;
    let work = window_monitor(hwnd).ok_or(SnapError::Failed)?.work;
    let target = compute_snap_target_rect(work, zone).ok_or(SnapError::Failed)?;
    place_window(hwnd, target)
}

/// Snap and remember where the window was, so `UndoSnap` can put it back.
pub fn snap_window_recorded(
    hwnd: HWND,
    zone: SnapZone,
    own_hwnds: &[HWND],
    undo: &mut SnapUndoHistory,
) -> Result<(), SnapError> {
    let before = current_placement(hwnd);
    let target = window_monitor(hwnd).and_then(|m| compute_snap_target_rect(m.work, zone));
    snap_window(hwnd, zone, own_hwnds)?;
    // Repeating the same snap must not replace the placement worth going back to.
    if let Some(before) = before.filter(|b| b.zoomed || Some(b.visible_rect) != target) {
        undo.record(hwnd, before);
    }
    Ok(())
}

fn move_to_adjacent_monitor(
    hwnd: HWND,
    forward: bool,
    own_hwnds: &[HWND],
    undo: &mut SnapUndoHistory,
) -> Result<(), SnapError> {
    ensure_placeable(hwnd, own_hwnds)?;
    let source = window_monitor(hwnd).ok_or(SnapError::Failed)?;
    let Some(destination) = adjacent_monitor(enumerate_monitors(), source.bounds, forward) else {
        return Ok(());
    };
    let before = current_placement(hwnd);
    restore_frame(hwnd)?;
    let (_, visible) = frame_rects(hwnd).ok_or(SnapError::Failed)?;
    let target = fit_rect_between_work_areas(visible, source.work, destination.work)
        .ok_or(SnapError::Failed)?;
    place_window_across_monitors(hwnd, target)?;
    if let Some(before) = before {
        undo.record(hwnd, before);
        if before.zoomed {
            return show_window(hwnd, SW_MAXIMIZE);
        }
    }
    Ok(())
}

/// The saved rect, pulled back on screen if its monitor is gone.
fn undo_target_rect(saved: RECT) -> Option<(MonitorMetrics, RECT)> {
    unsafe {
        let nearest = MonitorFromRect(&saved, MONITOR_DEFAULTTONEAREST);
        let monitor = monitor_info(nearest).map(MonitorMetrics::from)?;
        let on_screen = !MonitorFromRect(&saved, MONITOR_DEFAULTTONULL).0.is_null();
        let target = if on_screen {
            saved
        } else {
            clamp_rect_into(saved, monitor.work)
        };
        Some((monitor, target))
    }
}

fn undo_snap(
    hwnd: HWND,
    own_hwnds: &[HWND],
    undo: &mut SnapUndoHistory,
) -> Result<(), SnapError> {
    ensure_placeable(hwnd, own_hwnds)?;
    let Some(saved) = undo.get(hwnd) else {
        return Ok(());
    };
    let (_, target) = undo_target_rect(saved.visible_rect).ok_or(SnapError::Failed)?;
    restore_frame(hwnd)?;
    place_window_across_monitors(hwnd, target)?;
    if saved.zoomed {
        show_window(hwnd, SW_MAXIMIZE)?;
    }
    undo.forget(hwnd);
    Ok(())
}

pub fn perform_radial_snap(
    hwnd: HWND,
    action: RadialSnapAction,
    own_hwnds: &[HWND],
    undo: &mut SnapUndoHistory,
) -> Result<(), SnapError> {
    match action {
        RadialSnapAction::Zone(zone) => snap_window_recorded(hwnd, zone, own_hwnds, undo),
        RadialSnapAction::NextMonitor => move_to_adjacent_monitor(hwnd, true, own_hwnds, undo),
        RadialSnapAction::PrevMonitor => move_to_adjacent_monitor(hwnd, false, own_hwnds, undo),
        RadialSnapAction::Minimize => {
            ensure_placeable(hwnd, own_hwnds)?;
            show_window(hwnd, SW_MINIMIZE)
        }
        RadialSnapAction::UndoSnap => undo_snap(hwnd, own_hwnds, undo),
    }
}

/// Screen rect a maximized window returns to. `rcNormalPosition` is in workspace coordinates.
fn restored_rect(hwnd: HWND, monitor: &MonitorMetrics) -> Option<RECT> {
    let mut placement = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(hwnd, &mut placement) }.ok()?;
    let normal = placement.rcNormalPosition;
    let dx = monitor.work.left - monitor.bounds.left;
    let dy = monitor.work.top - monitor.bounds.top;
    Some(RECT {
        left: normal.left + dx,
        top: normal.top + dy,
        right: normal.right + dx,
        bottom: normal.bottom + dy,
    })
}

/// Monitor bounds and target rect the action would produce, or `None` when nothing would move
/// to a visible place (minimize, only one monitor, nothing to undo).
pub fn compute_radial_preview(
    hwnd: HWND,
    action: RadialSnapAction,
    own_hwnds: &[HWND],
    undo_history: &SnapUndoHistory,
) -> Option<(RECT, RECT)> {
    if !is_snappable_window(hwnd, own_hwnds) {
        return None;
    }
    let source = window_monitor(hwnd)?;
    let zoomed = unsafe { IsZoomed(hwnd) }.as_bool();
    match action {
        RadialSnapAction::Zone(SnapZone::MaximizeToggle) => {
            let target = if zoomed {
                restored_rect(hwnd, &source)?
            } else {
                source.work
            };
            Some((source.bounds, target))
        }
        RadialSnapAction::Zone(zone) => {
            compute_snap_target_rect(source.work, zone).map(|target| (source.bounds, target))
        }
        RadialSnapAction::NextMonitor | RadialSnapAction::PrevMonitor => {
            let forward = action == RadialSnapAction::NextMonitor;
            let destination = adjacent_monitor(enumerate_monitors(), source.bounds, forward)?;
            let target = if zoomed {
                destination.work
            } else {
                let (_, visible) = frame_rects(hwnd)?;
                fit_rect_between_work_areas(visible, source.work, destination.work)?
            };
            Some((destination.bounds, target))
        }
        RadialSnapAction::Minimize => None,
        RadialSnapAction::UndoSnap => {
            let saved = undo_history.get(hwnd)?;
            undo_target_rect(saved.visible_rect).map(|(monitor, target)| (monitor.bounds, target))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::WS_EX_APPWINDOW;
    use SnapZone::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn halves_and_quadrants_share_exact_seams_on_offset_monitors() {
        for (work, x, y) in [
            (rect(0, 0, 1920, 1040), 960, 520),
            (rect(-1921, -1081, 0, -40), -961, -561),
            (rect(2020, 33, 3385, 800), 2702, 416),
        ] {
            let (l, t, r, b) = (work.left, work.top, work.right, work.bottom);
            for (zone, expected) in [
                (LeftHalf, rect(l, t, x, b)),
                (RightHalf, rect(x, t, r, b)),
                (TopHalf, rect(l, t, r, y)),
                (BottomHalf, rect(l, y, r, b)),
                (TopLeft, rect(l, t, x, y)),
                (TopRight, rect(x, t, r, y)),
                (BottomLeft, rect(l, y, x, b)),
                (BottomRight, rect(x, y, r, b)),
            ] {
                assert_eq!(
                    compute_snap_target_rect(work, zone),
                    Some(expected),
                    "{zone:?}"
                );
            }
        }
    }

    #[test]
    fn center_is_proportional_and_bounded_even_on_tiny_work_areas() {
        for (work, expected) in [
            (rect(-1920, 40, 0, 1080), rect(-1632, 170, -288, 950)),
            (rect(2000, -801, 3001, 0), rect(2150, -701, 2850, -101)),
            (rect(-25, 3, 25, 8), rect(-25, 3, 25, 8)),
            (rect(3, 4, 4, 5), rect(3, 4, 4, 5)),
        ] {
            assert_eq!(compute_snap_target_rect(work, Center), Some(expected));
        }
        assert_eq!(compute_snap_target_rect(RECT::default(), Center), None);
        assert_eq!(
            compute_snap_target_rect(rect(0, 0, 800, 600), MaximizeToggle),
            None
        );
    }

    #[test]
    fn thirds_tile_the_work_area_without_gaps_or_overlap() {
        for work in [
            rect(0, 0, 1920, 1040),
            rect(-2561, -300, 0, 1100),
            rect(1920, 40, 3286, 768), // 1366 wide: not divisible by 3
            rect(0, 0, 1000, 700),
        ] {
            let [left, center, right] = [LeftThird, CenterThird, RightThird]
                .map(|zone| compute_snap_target_rect(work, zone).unwrap());
            let width = work.right - work.left;
            assert_eq!(left.left, work.left);
            assert_eq!(left.right, work.left + width / 3);
            assert_eq!(left.right, center.left);
            assert_eq!(center.right, work.left + 2 * width / 3);
            assert_eq!(center.right, right.left);
            assert_eq!(right.right, work.right);
            for third in [left, center, right] {
                assert_eq!((third.top, third.bottom), (work.top, work.bottom));
                assert!((third.right - third.left - width / 3).abs() <= 1);
            }
        }
        for zone in [LeftThird, CenterThird, RightThird] {
            assert_eq!(compute_snap_target_rect(RECT::default(), zone), None);
        }
    }

    fn monitor(bounds: RECT) -> MonitorMetrics {
        MonitorMetrics {
            bounds,
            work: RECT {
                bottom: bounds.bottom - 40,
                ..bounds
            },
        }
    }

    #[test]
    fn monitor_cycling_is_position_ordered_and_wraps() {
        let left = monitor(rect(-1920, 0, 0, 1080));
        let main = monitor(rect(0, 0, 2560, 1440));
        let upper_right = monitor(rect(2560, -900, 4000, 0));
        let lower_right = monitor(rect(2560, 0, 4000, 900));
        let order = [left, main, upper_right, lower_right];
        // The primary monitor is enumerated first, whatever its position.
        let enumerated = vec![main, lower_right, left, upper_right];
        for (index, current) in order.iter().enumerate() {
            let next = adjacent_monitor(enumerated.clone(), current.bounds, true).unwrap();
            let prev = adjacent_monitor(enumerated.clone(), current.bounds, false).unwrap();
            assert_eq!(next.bounds, order[(index + 1) % 4].bounds);
            assert_eq!(prev.bounds, order[(index + 3) % 4].bounds);
        }
        assert!(adjacent_monitor(vec![main], main.bounds, true).is_none());
        assert!(adjacent_monitor(vec![main], main.bounds, false).is_none());
        assert!(adjacent_monitor(vec![main, left], rect(9, 9, 10, 10), true).is_none());
    }

    #[test]
    fn monitor_moves_keep_proportions_and_stay_inside_the_destination() {
        let from = rect(0, 0, 1920, 1040);
        let to = rect(-1280, 100, 0, 820);
        let fit = |r| fit_rect_between_work_areas(r, from, to).unwrap();
        assert_eq!(fit(from), to);
        assert_eq!(fit(rect(0, 0, 960, 1040)), rect(-1280, 100, -640, 820));
        assert_eq!(fit(rect(480, 260, 1440, 780)), rect(-960, 280, -320, 640));
        // Seams survive scaling.
        assert_eq!(
            fit(rect(0, 0, 701, 1040)).right,
            fit(rect(701, 0, 1920, 1040)).left
        );
        // Partly off-screen, oversized and tiny windows end up fully visible.
        for source in [
            rect(-300, -80, 500, 600),
            rect(1700, 900, 2600, 1500),
            rect(-100, -100, 4000, 3000),
            rect(10, 10, 20, 20),
        ] {
            let r = fit(source);
            assert!(r.left >= to.left && r.right <= to.right, "{r:?}");
            assert!(r.top >= to.top && r.bottom <= to.bottom, "{r:?}");
            assert!(r.right - r.left >= 160 && r.bottom - r.top >= 100, "{r:?}");
        }
        assert_eq!(fit_rect_between_work_areas(from, RECT::default(), to), None);
    }

    #[test]
    fn undo_history_restores_the_latest_placement_and_evicts_the_oldest() {
        let hwnd = |id: usize| HWND(id as *mut _);
        let placed = |left: i32| SavedPlacement {
            visible_rect: rect(left, 0, left + 500, 400),
            zoomed: false,
        };
        let mut undo = SnapUndoHistory::default();
        assert_eq!(undo.get_with_pid(hwnd(1), 7), None);

        for id in 1..=SnapUndoHistory::MAX_ENTRIES {
            undo.record_with_pid(hwnd(id), 7, placed(id as i32));
        }
        // Recording window 1 again refreshes it, so window 2 is now the oldest.
        undo.record_with_pid(hwnd(1), 7, placed(900));
        assert_eq!(undo.entries.len(), SnapUndoHistory::MAX_ENTRIES);
        undo.record_with_pid(hwnd(1000), 7, placed(1000));
        assert_eq!(undo.entries.len(), SnapUndoHistory::MAX_ENTRIES);
        assert_eq!(undo.get_with_pid(hwnd(2), 7), None);
        assert_eq!(undo.get_with_pid(hwnd(1), 7), Some(placed(900)));
        assert_eq!(undo.get_with_pid(hwnd(3), 7), Some(placed(3)));
        assert_eq!(undo.get_with_pid(hwnd(1000), 7), Some(placed(1000)));

        undo.forget(hwnd(1));
        assert_eq!(undo.get_with_pid(hwnd(1), 7), None);
        assert_eq!(undo.entries.len(), SnapUndoHistory::MAX_ENTRIES - 1);
    }

    #[test]
    fn undo_history_ignores_recycled_handles_and_drops_dead_windows() {
        let hwnd = |id: usize| HWND(id as *mut _);
        let placed = |left: i32| SavedPlacement {
            visible_rect: rect(left, 0, left + 500, 400),
            zoomed: false,
        };
        let mut undo = SnapUndoHistory::default();
        undo.record_with_pid(hwnd(1), 7, placed(10));
        // The handle now belongs to another process: the old placement is not its own.
        assert_eq!(undo.get_with_pid(hwnd(1), 8), None);
        undo.record_with_pid(hwnd(1), 8, placed(20));
        assert_eq!(undo.get_with_pid(hwnd(1), 8), Some(placed(20)));
        assert_eq!(undo.get_with_pid(hwnd(1), 7), None);
        assert_eq!(undo.entries.len(), 1);

        undo.record_with_pid(hwnd(2), 7, placed(30));
        undo.prune(|h| h == hwnd(2));
        assert_eq!(undo.entries.len(), 1);
        assert_eq!(undo.get_with_pid(hwnd(2), 7), Some(placed(30)));

        // A null handle has no owner, so nothing is stored or found.
        undo.record(HWND::default(), placed(40));
        assert!(!undo.contains(HWND::default()));
    }

    #[test]
    fn radial_actions_on_own_windows_change_nothing() {
        let own = HWND(std::ptr::dangling_mut());
        let mut undo = SnapUndoHistory::default();
        for action in RadialSnapAction::INNER_RING
            .into_iter()
            .chain(RadialSnapAction::OUTER_RING)
            .chain([RadialSnapAction::CENTER])
        {
            assert_eq!(
                perform_radial_snap(own, action, &[own], &mut undo),
                Err(SnapError::NotSnappable)
            );
            assert_eq!(compute_radial_preview(own, action, &[own], &undo), None);
        }
        assert!(undo.entries.is_empty());
    }

    #[test]
    fn compensation_expands_each_edge_by_its_invisible_border() {
        let target = rect(-960, 40, 0, 1080);
        let outer = rect(10, 10, 400, 300);
        assert_eq!(compute_compensated_snap_rect(target, outer, outer), target);
        assert_eq!(
            compute_compensated_snap_rect(target, outer, rect(17, 12, 392, 291)),
            rect(-967, 38, 8, 1089)
        );
    }

    #[test]
    fn compensation_validates_border_deltas_and_preserves_large_negative_virtual_coords() {
        let target = rect(0, 0, 960, 1040);
        let outer = rect(10, 10, 400, 300);
        let visible = rect(17, 10, 393, 293);
        // Invalid/zero-area or displaced/stale measurements must fall back to target
        for invalid in [
            rect(-32000, -32000, -31900, -31900),
            rect(10, 10, 10, 300),
            rect(10, 10, 400, 9),
            rect(200, 200, 600, 500), // displaced from `visible` (negative/oversized deltas)
        ] {
            assert_eq!(
                compute_compensated_snap_rect(target, invalid, visible),
                target
            );
        }
        // Invalid or displaced ext_rect (negative border or > 64px border) falls back to target
        for invalid_ext in [
            rect(17, 10, 16, 293),
            rect(17, 10, 393, 10),
            rect(5, 10, 393, 293),   // negative left_border
            rect(17, 10, 405, 293),  // negative right_border
            rect(80, 10, 393, 293),  // left_border = 70 > 64
            rect(17, 10, 320, 293),  // right_border = 80 > 64
        ] {
            assert_eq!(
                compute_compensated_snap_rect(target, outer, invalid_ext),
                target
            );
        }
        // Legitimate large negative virtual-desktop coordinates beyond -16000 must still compensate
        assert_eq!(
            compute_compensated_snap_rect(
                target,
                rect(-20000, -18000, -19600, -17700),
                rect(-19993, -18000, -19607, -17707)
            ),
            rect(-7, 0, 967, 1047)
        );
    }

    #[test]
    fn rejects_null_and_own_handles_before_placement() {
        let own = HWND(std::ptr::dangling_mut());
        assert!(!is_window_elevated_above_self(HWND::default()));
        assert!(!is_snappable_window(HWND::default(), &[]));
        assert!(!is_snappable_window(own, &[own]));
        // A closed target ends the radial session.
        assert!(!is_radial_target(HWND::default(), &[]));
        assert!(!is_radial_target(own, &[own]));
        assert_eq!(
            snap_window(own, MaximizeToggle, &[own]),
            Err(SnapError::NotSnappable)
        );
    }

    #[test]
    fn excludes_shell_classes_fixed_frames_and_all_tool_windows() {
        let style = WS_THICKFRAME.0;
        for class in [
            "",
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "NotifyIconOverflowWindow",
            "Windows.UI.Core.CoreWindow",
        ] {
            assert!(!eligible_frame(class, style, 0));
        }
        assert!(!eligible_frame("Editor", 0, 0));
        assert!(!eligible_frame("Editor", style, WS_EX_TOOLWINDOW.0));
        assert!(!eligible_frame(
            "Editor",
            style,
            WS_EX_TOOLWINDOW.0 | WS_EX_APPWINDOW.0
        ));
        assert!(eligible_frame("Editor", style, WS_EX_APPWINDOW.0));
        assert!(eligible_frame("Editor", style, 0));
    }

    #[test]
    fn distinguishes_access_denied_from_other_placement_failures() {
        assert_eq!(
            snap_error(windows_core::Error::from_hresult(
                ERROR_ACCESS_DENIED.to_hresult()
            )),
            SnapError::AccessDenied
        );
        assert_eq!(
            snap_error(windows_core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL
            )),
            SnapError::Failed
        );
    }
}
