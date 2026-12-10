use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON,
    VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetWindowThreadProcessId, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, KBDLLHOOKSTRUCT_FLAGS, LLKHF_INJECTED, WH_KEYBOARD_LL,
    WM_APP, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

pub const WM_CHALZDOCK_WIN_KEY: u32 = WM_APP + 41;
pub const WM_CHALZDOCK_RUN_DIALOG: u32 = WM_APP + 42;
pub const WM_CHALZDOCK_CONTROL_CENTER: u32 = WM_APP + 43;

const MENU_MASK_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
const RUN_KEY: u32 = 0x52;
const A_KEY: u32 = 0x41;
static HOOK_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_STATE: AtomicWinKeyState = AtomicWinKeyState(AtomicU32::new(LEGACY_OPTIONS));

const LEFT_WIN_HELD: u32 = 1 << 0;
const RIGHT_WIN_HELD: u32 = 1 << 1;
const WIN_HELD: u32 = LEFT_WIN_HELD | RIGHT_WIN_HELD;
const SOLO_CANDIDATE: u32 = 1 << 2;
const SUPPRESSED: u32 = 1 << 3;
const INTERCEPT_WIN_KEY: u32 = 1 << 4;
const INTERCEPT_WIN_R: u32 = 1 << 5;
const CHORD_USED: u32 = 1 << 6;
const RUN_KEY_CAPTURED: u32 = 1 << 7;
const RUN_KEY_DOWN: u32 = 1 << 8;
const INTERCEPT_WIN_A: u32 = 1 << 9;
const A_KEY_CAPTURED: u32 = 1 << 10;
const A_KEY_DOWN: u32 = 1 << 11;
const LEGACY_OPTIONS: u32 = INTERCEPT_WIN_KEY | INTERCEPT_WIN_R;
const OPTIONS: u32 = LEGACY_OPTIONS | INTERCEPT_WIN_A;

struct WinKeyState(u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WinKeyAction {
    PassThrough,
    TriggerStartMenu,
    TriggerRunDialog,
    TriggerControlCenter,
    Swallow,
}

fn win_bit(vk: u32) -> u32 {
    match vk as u16 {
        vk if vk == VK_LWIN.0 => LEFT_WIN_HELD,
        vk if vk == VK_RWIN.0 => RIGHT_WIN_HELD,
        _ => 0,
    }
}

impl WinKeyState {
    fn on_key(
        &mut self,
        vk: u32,
        down: bool,
        flags: KBDLLHOOKSTRUCT_FLAGS,
        chord_blocked: bool,
    ) -> WinKeyAction {
        if flags.contains(LLKHF_INJECTED) {
            return WinKeyAction::PassThrough;
        }

        let shortcut = match vk {
            RUN_KEY => Some((
                RUN_KEY_DOWN,
                RUN_KEY_CAPTURED,
                INTERCEPT_WIN_R,
                WinKeyAction::TriggerRunDialog,
            )),
            A_KEY => Some((
                A_KEY_DOWN,
                A_KEY_CAPTURED,
                INTERCEPT_WIN_A,
                WinKeyAction::TriggerControlCenter,
            )),
            _ => None,
        };
        if let Some((down_bit, capture_bit, _, _)) = shortcut {
            if !down || self.0 & down_bit != 0 {
                let captured = self.0 & capture_bit != 0;
                if !down {
                    self.0 &= !(down_bit | capture_bit);
                }
                return if captured {
                    WinKeyAction::Swallow
                } else {
                    WinKeyAction::PassThrough
                };
            }
            self.0 |= down_bit;
        }

        let win = win_bit(vk);
        if down {
            if win == 0 {
                self.0 &= !SOLO_CANDIDATE;
                if self.0 & WIN_HELD != 0 {
                    self.0 |= CHORD_USED;
                    if let Some((_, _, option, action)) = shortcut {
                        if self.0 & (option | SUPPRESSED) == option && !chord_blocked {
                            return action;
                        }
                    }
                }
            } else if self.0 & win == 0 {
                let first_win = self.0 & WIN_HELD == 0;
                self.0 = (self.0 & !SOLO_CANDIDATE) | win;
                if !first_win {
                    self.0 |= CHORD_USED;
                } else if !chord_blocked
                    && self.0 & (INTERCEPT_WIN_KEY | SUPPRESSED | RUN_KEY_DOWN | A_KEY_DOWN)
                        == INTERCEPT_WIN_KEY
                {
                    self.0 |= SOLO_CANDIDATE;
                }
            }
        } else if win != 0 && self.0 & win != 0 {
            let trigger = self.0 & (SOLO_CANDIDATE | INTERCEPT_WIN_KEY | SUPPRESSED | CHORD_USED)
                == (SOLO_CANDIDATE | INTERCEPT_WIN_KEY);
            self.0 &= !(win | SOLO_CANDIDATE);
            if self.0 & WIN_HELD == 0 {
                self.0 &= !CHORD_USED;
            }
            if trigger {
                return WinKeyAction::TriggerStartMenu;
            }
        }
        WinKeyAction::PassThrough
    }
}

// Suppression and input transitions share one atomic so they cannot restore a canceled tap.
struct AtomicWinKeyState(AtomicU32);

impl AtomicWinKeyState {
    fn update(&self, mut transition: impl FnMut(u32) -> u32) {
        let mut bits = self.0.load(Ordering::Relaxed);
        loop {
            let next = transition(bits);
            if next == bits {
                return;
            }
            match self
                .0
                .compare_exchange_weak(bits, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return,
                Err(current) => bits = current,
            }
        }
    }

    fn set_suppressed(&self, suppressed: bool) {
        self.update(|bits| {
            if suppressed {
                (bits | SUPPRESSED) & !SOLO_CANDIDATE
            } else {
                bits & !SUPPRESSED
            }
        });
    }

    fn set_options(&self, intercept_win_key: bool, intercept_win_r: bool) {
        self.update(|bits| {
            let mut next = bits & !LEGACY_OPTIONS;
            if intercept_win_key {
                next |= INTERCEPT_WIN_KEY;
            } else {
                next &= !SOLO_CANDIDATE;
            }
            if intercept_win_r {
                next |= INTERCEPT_WIN_R;
            }
            next
        });
    }

    fn set_win_a_enabled(&self, enabled: bool) {
        if enabled {
            self.0.fetch_or(INTERCEPT_WIN_A, Ordering::Relaxed);
        } else {
            self.0.fetch_and(!INTERCEPT_WIN_A, Ordering::Relaxed);
        }
    }

    fn has_active_capture(&self) -> bool {
        (self.0.load(Ordering::Relaxed) & (RUN_KEY_CAPTURED | A_KEY_CAPTURED | WIN_HELD)) != 0
    }

    fn on_key(
        &self,
        vk: u32,
        down: bool,
        flags: KBDLLHOOKSTRUCT_FLAGS,
        chord_blocked: bool,
    ) -> WinKeyAction {
        let mut action = WinKeyAction::PassThrough;
        self.update(|bits| {
            let mut state = WinKeyState(bits);
            action = state.on_key(vk, down, flags, chord_blocked);
            state.0
        });
        action
    }
}

pub struct WinKeyHook {
    hook: HHOOK,
}

impl WinKeyHook {
    /// Installs one hook on the target window's message-pump thread.
    pub fn install(target_hwnd: HWND) -> Option<Self> {
        let target = target_hwnd.0 as isize;
        if target == 0
            || unsafe { GetWindowThreadProcessId(target_hwnd, None) != GetCurrentThreadId() }
        {
            return None;
        }
        let module = unsafe { GetModuleHandleW(None) }.ok()?;
        HOOK_TARGET_HWND
            .compare_exchange(0, target, Ordering::AcqRel, Ordering::Acquire)
            .ok()?;

        // Keys held across installation must finish their existing press first.
        let mut held = 0;
        for key in [VK_LWIN, VK_RWIN] {
            if key_is_down(key) {
                held |= win_bit(u32::from(key.0));
            }
        }
        if held != 0 {
            held |= CHORD_USED;
        }
        if key_is_down(VIRTUAL_KEY(RUN_KEY as u16)) {
            held |= RUN_KEY_DOWN;
        }
        if key_is_down(VIRTUAL_KEY(A_KEY as u16)) {
            held |= A_KEY_DOWN;
        }
        HOOK_STATE.0.fetch_or(held, Ordering::Relaxed);

        match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0) } {
            Ok(hook) => Some(Self { hook }),
            Err(_) => {
                clear_hook_state();
                None
            }
        }
    }

    /// Installs the hook and opts into the requested shortcuts on the message-pump thread.
    pub fn start_with_options(
        target_hwnd: HWND,
        intercept_win_key: bool,
        intercept_win_r: bool,
        intercept_win_a: bool,
    ) -> Option<Self> {
        let hook = Self::install(target_hwnd)?;
        Self::set_options(intercept_win_key, intercept_win_r);
        Self::set_win_a_enabled(intercept_win_a);
        Some(hook)
    }

    pub fn set_suppressed(suppressed: bool) {
        HOOK_STATE.set_suppressed(suppressed);
    }

    pub fn set_options(intercept_win_key: bool, intercept_win_r: bool) {
        HOOK_STATE.set_options(intercept_win_key, intercept_win_r);
    }

    pub fn set_win_a_enabled(enabled: bool) {
        HOOK_STATE.set_win_a_enabled(enabled);
    }

    pub fn has_active_capture(&self) -> bool {
        HOOK_STATE.has_active_capture()
    }
}

impl Drop for WinKeyHook {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.hook) };
        clear_hook_state();
    }
}

fn clear_hook_state() {
    HOOK_STATE.0.fetch_and(OPTIONS, Ordering::Relaxed);
    HOOK_TARGET_HWND.store(0, Ordering::Release);
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let swallow = match wparam.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => handle_key(&*(lparam.0 as *const KBDLLHOOKSTRUCT), true),
            WM_KEYUP | WM_SYSKEYUP => handle_key(&*(lparam.0 as *const KBDLLHOOKSTRUCT), false),
            _ => false,
        };
        if swallow {
            return LRESULT(1);
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

fn handle_key(key: &KBDLLHOOKSTRUCT, down: bool) -> bool {
    let target = HOOK_TARGET_HWND.load(Ordering::Acquire);
    if target == 0 || key.flags.contains(LLKHF_INJECTED) {
        return false;
    }

    let win_held = HOOK_STATE.0.load(Ordering::Relaxed) & WIN_HELD != 0;
    let shortcut_candidate = win_held && matches!(key.vkCode, RUN_KEY | A_KEY);
    let chord_blocked = down
        && (shortcut_candidate || (!win_held && win_bit(key.vkCode) != 0))
        && ([VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(key_is_down)
            || (key.vkCode == RUN_KEY && mouse_button_held()));
    let action = HOOK_STATE.on_key(key.vkCode, down, key.flags, chord_blocked);
    let (message, capture_bit) = match action {
        WinKeyAction::TriggerStartMenu if !mouse_button_held() => (WM_CHALZDOCK_WIN_KEY, 0),
        WinKeyAction::TriggerRunDialog => (WM_CHALZDOCK_RUN_DIALOG, RUN_KEY_CAPTURED),
        WinKeyAction::TriggerControlCenter => (WM_CHALZDOCK_CONTROL_CENTER, A_KEY_CAPTURED),
        WinKeyAction::Swallow => return true,
        _ => return false,
    };

    if !send_menu_mask()
        || unsafe { PostMessageW(HWND(target as *mut _), message, WPARAM(0), LPARAM(0)) }.is_err()
    {
        return false;
    }
    if capture_bit != 0 {
        HOOK_STATE.0.fetch_or(capture_bit, Ordering::Relaxed);
    }
    capture_bit != 0
}

fn mouse_button_held() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .into_iter()
        .any(key_is_down)
}

fn key_is_down(key: VIRTUAL_KEY) -> bool {
    (unsafe { GetAsyncKeyState(i32::from(key.0)) }) < 0
}

fn send_menu_mask() -> bool {
    let inputs = [KEYBD_EVENT_FLAGS::default(), KEYEVENTF_KEYUP].map(|flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: MENU_MASK_KEY,
                dwFlags: flags,
                ..Default::default()
            },
        },
    });
    let input_size = std::mem::size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(&inputs, input_size) };
    if sent == 1 {
        // The mask keydown was accepted. Attempt to release it before passing on the Win keyup.
        let _ = unsafe { SendInput(&inputs[1..], input_size) };
        return false;
    }
    sent == inputs.len() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_A, VK_E, VK_LSHIFT, VK_R, VK_S};
    use WinKeyAction::{
        PassThrough, Swallow, TriggerControlCenter, TriggerRunDialog, TriggerStartMenu,
    };

    impl Default for WinKeyState {
        fn default() -> Self {
            Self(OPTIONS)
        }
    }

    fn key(state: &mut WinKeyState, vk: VIRTUAL_KEY, down: bool) -> WinKeyAction {
        state.on_key(vk.0.into(), down, Default::default(), false)
    }

    #[test]
    fn solo_left_and_right_win_taps_trigger() {
        for win in [VK_LWIN, VK_RWIN] {
            let mut state = WinKeyState::default();
            assert_eq!(key(&mut state, win, true), PassThrough);
            assert_eq!(key(&mut state, win, false), TriggerStartMenu);
            assert_eq!(key(&mut state, win, false), PassThrough);
        }
    }

    #[test]
    fn solo_win_repeat_still_triggers_once() {
        let mut state = WinKeyState::default();
        for _ in 0..3 {
            assert_eq!(key(&mut state, VK_LWIN, true), PassThrough);
        }
        assert_eq!(key(&mut state, VK_LWIN, false), TriggerStartMenu);
        assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
    }

    #[test]
    fn win_e_passes_through_even_with_win_repeat() {
        let mut state = WinKeyState::default();
        for (vk, down) in [
            (VK_LWIN, true),
            (VK_E, true),
            (VK_E, false),
            (VK_LWIN, true),
            (VK_LWIN, false),
        ] {
            assert_eq!(key(&mut state, vk, down), PassThrough);
        }
    }

    #[test]
    fn win_shift_s_passes_through() {
        let mut state = WinKeyState::default();
        for (vk, down) in [
            (VK_LWIN, true),
            (VK_LSHIFT, true),
            (VK_S, true),
            (VK_S, false),
            (VK_LSHIFT, false),
            (VK_LWIN, false),
        ] {
            assert_eq!(key(&mut state, vk, down), PassThrough);
        }
    }

    #[test]
    fn pressing_both_win_keys_passes_through() {
        let mut state = WinKeyState::default();
        for (vk, down) in [
            (VK_LWIN, true),
            (VK_RWIN, true),
            (VK_LWIN, false),
            (VK_RWIN, true),
            (VK_RWIN, false),
        ] {
            assert_eq!(key(&mut state, vk, down), PassThrough);
        }
    }

    #[test]
    fn injected_keys_neither_trigger_nor_change_physical_tap() {
        let mut state = WinKeyState::default();
        for down in [true, false] {
            assert_eq!(
                state.on_key(VK_LWIN.0.into(), down, LLKHF_INJECTED, false),
                PassThrough
            );
        }
        assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
        assert_eq!(key(&mut state, VK_LWIN, true), PassThrough);
        assert_eq!(
            state.on_key(VK_E.0.into(), true, LLKHF_INJECTED, false),
            PassThrough
        );
        assert_eq!(
            state.on_key(VK_LWIN.0.into(), false, LLKHF_INJECTED, false),
            PassThrough
        );
        assert_eq!(key(&mut state, VK_LWIN, false), TriggerStartMenu);
    }

    #[test]
    fn suppression_at_either_edge_prevents_interception() {
        for (down_suppressed, up_suppressed) in [(true, false), (false, true), (true, true)] {
            let state = AtomicWinKeyState(AtomicU32::new(OPTIONS));
            state.set_suppressed(down_suppressed);
            assert_eq!(
                state.on_key(VK_LWIN.0.into(), true, Default::default(), false),
                PassThrough
            );
            state.set_suppressed(up_suppressed);
            assert_eq!(
                state.on_key(VK_LWIN.0.into(), false, Default::default(), false),
                PassThrough
            );
        }
    }

    #[test]
    fn suppression_toggled_mid_hold_cancels_tap_but_allows_next_press() {
        let state = AtomicWinKeyState(AtomicU32::new(OPTIONS));
        let press = |down| state.on_key(VK_LWIN.0.into(), down, Default::default(), false);
        assert_eq!(press(true), PassThrough);

        state.set_suppressed(true);
        state.set_suppressed(false);

        assert_eq!(press(true), PassThrough); // Auto-repeat cannot re-arm the canceled tap.
        assert_eq!(press(false), PassThrough);
        assert_eq!(press(true), PassThrough);
        assert_eq!(press(false), TriggerStartMenu);
    }

    #[test]
    fn existing_modifier_prevents_win_repeat_from_arming_tap() {
        let mut state = WinKeyState::default();
        assert_eq!(
            state.on_key(
                VK_LWIN.0.into(),
                true,
                KBDLLHOOKSTRUCT_FLAGS::default(),
                true
            ),
            PassThrough
        );
        assert_eq!(key(&mut state, VK_LWIN, true), PassThrough);
        assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
    }

    #[test]
    fn win_r_requests_capture_and_win_release_does_not_trigger_start() {
        let mut state = WinKeyState::default();
        assert_eq!(key(&mut state, VK_LWIN, true), PassThrough);
        assert_eq!(key(&mut state, VK_R, true), TriggerRunDialog);

        // The hook records capture only after the mask and message both succeed.
        state.0 |= RUN_KEY_CAPTURED;
        assert_eq!(key(&mut state, VK_R, true), Swallow);
        assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
        assert_eq!(key(&mut state, VK_R, false), Swallow);
        assert_eq!(key(&mut state, VK_R, true), PassThrough);
    }

    #[test]
    fn win_r_triggers_on_each_fresh_press_during_one_win_hold() {
        let mut state = WinKeyState::default();
        assert_eq!(key(&mut state, VK_LWIN, true), PassThrough);
        for _ in 0..2 {
            assert_eq!(key(&mut state, VK_R, true), TriggerRunDialog);
            state.0 |= RUN_KEY_CAPTURED;
            assert_eq!(key(&mut state, VK_R, false), Swallow);
        }
        assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
    }

    #[test]
    fn r_held_before_win_passes_through_until_released() {
        let mut state = WinKeyState::default();
        for (vk, down) in [
            (VK_R, true),
            (VK_LWIN, true),
            (VK_R, true),
            (VK_R, false),
            (VK_LWIN, false),
        ] {
            assert_eq!(key(&mut state, vk, down), PassThrough);
        }
        assert_eq!(key(&mut state, VK_LWIN, true), PassThrough);
        assert_eq!(key(&mut state, VK_R, true), TriggerRunDialog);
    }

    #[test]
    fn unsuccessful_win_r_capture_passes_through_repeat_and_release() {
        let mut state = WinKeyState::default();
        assert_eq!(key(&mut state, VK_LWIN, true), PassThrough);
        assert_eq!(key(&mut state, VK_R, true), TriggerRunDialog);

        // A failed mask or message leaves the matching down event uncaptured.
        assert_eq!(key(&mut state, VK_R, true), PassThrough);
        assert_eq!(key(&mut state, VK_R, false), PassThrough);
        assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
    }

    #[test]
    fn win_r_passes_through_when_disabled_suppressed_or_blocked_by_modifier_or_mouse() {
        for (options, chord_blocked) in [
            (INTERCEPT_WIN_KEY, false),
            (OPTIONS | SUPPRESSED, false),
            (OPTIONS, true),
        ] {
            let mut state = WinKeyState(options);
            key(&mut state, VK_LWIN, true);
            assert_eq!(
                state.on_key(RUN_KEY, true, Default::default(), chord_blocked),
                PassThrough
            );
            assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
        }
        for modifier in [VK_CONTROL, VK_SHIFT, VK_MENU] {
            let mut state = WinKeyState::default();
            key(&mut state, VK_LWIN, true);
            key(&mut state, modifier, true);
            assert_eq!(
                state.on_key(RUN_KEY, true, Default::default(), true),
                PassThrough
            );
            assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
        }
    }

    #[test]
    fn solo_win_can_be_disabled_independently_of_win_r() {
        let state = AtomicWinKeyState(AtomicU32::new(OPTIONS));
        state.set_options(false, true);
        let press =
            |vk: VIRTUAL_KEY, down| state.on_key(vk.0.into(), down, Default::default(), false);
        assert_eq!(press(VK_LWIN, true), PassThrough);
        assert_eq!(press(VK_LWIN, false), PassThrough);
        assert_eq!(press(VK_LWIN, true), PassThrough);
        assert_eq!(press(VK_R, true), TriggerRunDialog);
    }

    #[test]
    fn win_a_captures_each_fresh_press_and_swallows_repeats_and_release() {
        for win in [VK_LWIN, VK_RWIN] {
            let mut state = WinKeyState::default();
            assert_eq!(key(&mut state, win, true), PassThrough);
            for release_win_first in [false, true] {
                assert_eq!(key(&mut state, VK_A, true), TriggerControlCenter);
                // Capture is recorded after the hook sends the mask and posts the message.
                state.0 |= A_KEY_CAPTURED;
                assert_eq!(key(&mut state, VK_A, true), Swallow);
                if release_win_first {
                    assert_eq!(key(&mut state, win, false), PassThrough);
                    assert_eq!(key(&mut state, VK_A, true), Swallow);
                }
                assert_eq!(key(&mut state, VK_A, false), Swallow);
            }
            assert_eq!(key(&mut state, VK_A, true), PassThrough);
        }
    }

    #[test]
    fn win_a_passes_through_with_a_modifier_even_when_it_is_released_mid_press() {
        for modifier in [VK_CONTROL, VK_MENU, VK_SHIFT] {
            let mut state = WinKeyState::default();
            assert_eq!(key(&mut state, VK_LWIN, true), PassThrough);
            assert_eq!(key(&mut state, modifier, true), PassThrough);
            assert_eq!(
                state.on_key(A_KEY, true, Default::default(), true),
                PassThrough
            );
            assert_eq!(key(&mut state, modifier, false), PassThrough);
            assert_eq!(key(&mut state, VK_A, true), PassThrough);
            assert_eq!(key(&mut state, VK_A, false), PassThrough);
            assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
        }
    }

    #[test]
    fn win_a_passes_through_when_disabled_or_suppressed() {
        for options in [LEGACY_OPTIONS, OPTIONS | SUPPRESSED] {
            let mut state = WinKeyState(options);
            for (vk, down) in [
                (VK_LWIN, true),
                (VK_A, true),
                (VK_A, true),
                (VK_A, false),
                (VK_LWIN, false),
            ] {
                assert_eq!(key(&mut state, vk, down), PassThrough);
            }
        }
    }

    #[test]
    fn preheld_a_or_failed_capture_passes_through_until_release() {
        let mut state = WinKeyState::default();
        for (vk, down) in [(VK_A, true), (VK_LWIN, true), (VK_A, true), (VK_A, false)] {
            assert_eq!(key(&mut state, vk, down), PassThrough);
        }
        assert_eq!(key(&mut state, VK_A, true), TriggerControlCenter);
        assert_eq!(key(&mut state, VK_A, true), PassThrough);
        assert_eq!(key(&mut state, VK_A, false), PassThrough);
        assert_eq!(key(&mut state, VK_LWIN, false), PassThrough);
    }

    #[test]
    fn win_a_options_and_capture_are_independent_of_start_and_run() {
        let state = AtomicWinKeyState(AtomicU32::new(LEGACY_OPTIONS));
        let press =
            |vk: VIRTUAL_KEY, down| state.on_key(vk.0.into(), down, Default::default(), false);

        state.set_win_a_enabled(true);
        state.set_options(true, true);
        assert_eq!(press(VK_LWIN, true), PassThrough);
        assert_eq!(press(VK_LWIN, false), TriggerStartMenu);

        assert_eq!(press(VK_LWIN, true), PassThrough);
        assert_eq!(press(VK_A, true), TriggerControlCenter);
        state.0.fetch_or(A_KEY_CAPTURED, Ordering::Relaxed);
        assert_eq!(press(VK_R, true), TriggerRunDialog);
        state.0.fetch_or(RUN_KEY_CAPTURED, Ordering::Relaxed);

        state.set_win_a_enabled(false);
        assert_eq!(press(VK_A, true), Swallow);
        assert_eq!(press(VK_A, false), Swallow);
        assert_eq!(press(VK_R, false), Swallow);
        assert_eq!(press(VK_A, true), PassThrough);
        assert_eq!(press(VK_A, false), PassThrough);
        assert_eq!(press(VK_LWIN, false), PassThrough);
    }

    #[test]
    fn disabling_all_options_mid_win_a_capture_keeps_swallowing_until_release() {
        let state = AtomicWinKeyState(AtomicU32::new(INTERCEPT_WIN_A));
        let press =
            |vk: VIRTUAL_KEY, down| state.on_key(vk.0.into(), down, Default::default(), false);

        assert!(!state.has_active_capture());
        assert_eq!(press(VK_LWIN, true), PassThrough);
        assert!(state.has_active_capture());

        assert_eq!(press(VK_A, true), TriggerControlCenter);
        state.0.fetch_or(A_KEY_CAPTURED, Ordering::Relaxed);
        assert!(state.has_active_capture());

        // Disabling the last enabled Win-hook option mid-capture must not drop capture state.
        state.set_options(false, false);
        state.set_win_a_enabled(false);
        assert!(state.has_active_capture());

        // Auto-repeats and keyup of A stay swallowed even after Win releases first.
        assert_eq!(press(VK_A, true), Swallow);
        assert_eq!(press(VK_LWIN, false), PassThrough);
        assert!(state.has_active_capture());
        assert_eq!(press(VK_A, true), Swallow);
        assert_eq!(press(VK_A, false), Swallow);

        // Once both Win and captured A are released, active capture clears and hook may be dropped.
        assert!(!state.has_active_capture());

        // Subsequent Win+A passes through because INTERCEPT_WIN_A is disabled.
        assert_eq!(press(VK_LWIN, true), PassThrough);
        assert_eq!(press(VK_A, true), PassThrough);
        assert_eq!(press(VK_A, false), PassThrough);
        assert_eq!(press(VK_LWIN, false), PassThrough);
        assert!(!state.has_active_capture());
    }
}
