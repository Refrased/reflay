//! Windows global hotkeys + alt-tab auto-hide, so overlay states are
//! always recoverable and the overlay gets out of the way when you
//! alt-tab away from Minecraft:
//!   Ctrl+Alt+F9   toggle mouse passthrough (click-through)
//!   Ctrl+Alt+F10  hide / show the overlay (manual layer)
//!
//! Visibility has two independent layers:
//!   manual_visible — what the user asked for (Hide button / F10)
//!   auto_hidden    — alt-tab auto-hide (foreground is neither
//!                    Minecraft nor REFLAY itself)
//! Effective visibility = manual_visible && !(auto-hide enabled &&
//! auto_hidden). Auto logic only ever flips auto_hidden, so it can
//! never fight a manual hide: alt-tabbing back to Minecraft does not
//! resurrect an overlay the user hid on purpose. Pressing F10 while
//! auto-hidden is a manual show override: it clears auto_hidden and
//! suppresses auto-hide until Minecraft/REFLAY is foreground again
//! (re-arm), so the next alt-tab away hides it again.
//!
//! A Windows poll thread checks the foreground window every 250 ms
//! (title + process image name), classifies it, debounces changes
//! (~2 consecutive polls ≈ 500 ms, no flicker during alt-tab), and
//! applies ViewportCommand::Visible directly through a cloned egui
//! Context — necessary because a hidden window may not repaint/run
//! update(), so the UI thread alone cannot bring itself back.
//! Click-through state is untouched by hide/show.
//!
//! Non-Windows builds get no-op stubs: foreground stays Unknown,
//! which never auto-hides; passthrough is toggled from the UI and
//! Esc/F8 (while the overlay is focused) turns it off.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

/// What currently owns the foreground window.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ForegroundClass {
    /// Could not tell (no foreground window / no title or process).
    /// Treated as "keep current state" so transients never flicker.
    Unknown = 0,
    Minecraft = 1,
    /// REFLAY's own window — clicking Settings must not hide it.
    SelfWindow = 2,
    Other = 3,
}

impl ForegroundClass {
#[cfg_attr(not(windows), allow(dead_code))]
    fn from_u8(v: u8) -> ForegroundClass {
        match v {
            1 => ForegroundClass::Minecraft,
            2 => ForegroundClass::SelfWindow,
            3 => ForegroundClass::Other,
            _ => ForegroundClass::Unknown,
        }
    }
}

/// Pure classification from foreground window title + process image
/// path/name + PIDs. Unit-tested; the Win32 polling that feeds it is
/// Windows-only.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn classify_foreground(
    title: &str,
    process_image: &str,
    foreground_pid: u32,
    own_pid: u32,
) -> ForegroundClass {
    let base = process_image
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    // Own window first: same PID, or our exe name as a fallback.
    if (own_pid != 0 && foreground_pid == own_pid) || base == "reflay.exe" {
        return ForegroundClass::SelfWindow;
    }
    let title = title.to_ascii_lowercase();
    if title.contains("minecraft")
        || title.contains("lunar client")
        || title.contains("badlion")
        || title.contains("feather")
    {
        return ForegroundClass::Minecraft;
    }
    if base == "javaw.exe" || base == "java.exe" {
        return ForegroundClass::Minecraft;
    }
    if title.trim().is_empty() && base.is_empty() {
        return ForegroundClass::Unknown;
    }
    ForegroundClass::Other
}

/// Should the auto layer be hidden right now? Unknown keeps the
/// current auto state (no flicker on transients).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn desired_auto_hidden(
    enabled: bool,
    class: ForegroundClass,
    suppressed: bool,
    current_auto_hidden: bool,
) -> bool {
    if !enabled {
        return false;
    }
    match class {
        ForegroundClass::Other => !suppressed,
        ForegroundClass::Minecraft | ForegroundClass::SelfWindow => false,
        ForegroundClass::Unknown => current_auto_hidden,
    }
}

/// Effective visibility from the two layers + the setting.
pub fn effective_visible(manual_visible: bool, auto_hide_enabled: bool, auto_hidden: bool) -> bool {
    manual_visible && !(auto_hide_enabled && auto_hidden)
}

/// F10 manual toggle. Returns
/// (manual_visible, auto_hidden, auto_suppressed).
/// Visible -> manual hide. Hidden (either layer) -> manual show
/// override that also clears/suppresses the auto layer until
/// Minecraft/REFLAY is foreground again.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn manual_toggle(
    manual_visible: bool,
    auto_hide_enabled: bool,
    auto_hidden: bool,
) -> (bool, bool, bool) {
    if effective_visible(manual_visible, auto_hide_enabled, auto_hidden) {
        (false, auto_hidden, false)
    } else {
        (true, false, true)
    }
}

/// Debounce for auto-hide changes: a new desired state must be seen
/// on 2 consecutive polls (~500 ms at 250 ms polling) before it is
/// applied. `actual` is the current auto_hidden value, passed in so
/// external changes (F10 override, setting toggled off) resync it.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Default)]
pub struct AutoHideDebouncer {
    pending: Option<(bool, u8)>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl AutoHideDebouncer {
    pub fn observe(&mut self, desired: bool, actual: bool) -> Option<bool> {
        if desired == actual {
            self.pending = None;
            return None;
        }
        match self.pending {
            Some((value, count)) if value == desired => {
                if count + 1 >= 2 {
                    self.pending = None;
                    Some(desired)
                } else {
                    self.pending = Some((desired, count + 1));
                    None
                }
            }
            _ => {
                self.pending = Some((desired, 1));
                None
            }
        }
    }
}

#[derive(Clone)]
#[allow(dead_code)] // several atomics are read mainly on Windows threads
pub struct OverlayState {
    pub passthrough: Arc<AtomicBool>,
    /// Manual layer: Hide button / Ctrl+Alt+F10.
    pub manual_visible: Arc<AtomicBool>,
    /// Auto layer: alt-tab auto-hide.
    pub auto_hidden: Arc<AtomicBool>,
    /// Mirror of config.hide_when_not_in_minecraft, synced by the UI
    /// so the poll/hotkey threads can decide without the config.
    pub auto_hide_enabled: Arc<AtomicBool>,
    /// Manual-show override: suppress auto-hide until re-armed by
    /// Minecraft/REFLAY becoming foreground.
    pub auto_suppressed: Arc<AtomicBool>,
    pub foreground: Arc<AtomicU8>,
    pub hotkeys_active: Arc<AtomicBool>,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self::new()
    }
}

impl OverlayState {
    pub fn new() -> OverlayState {
        OverlayState {
            passthrough: Arc::new(AtomicBool::new(false)),
            manual_visible: Arc::new(AtomicBool::new(true)),
            auto_hidden: Arc::new(AtomicBool::new(false)),
            auto_hide_enabled: Arc::new(AtomicBool::new(true)),
            auto_suppressed: Arc::new(AtomicBool::new(false)),
            foreground: Arc::new(AtomicU8::new(ForegroundClass::Unknown as u8)),
            hotkeys_active: Arc::new(AtomicBool::new(false)),
        }
    }

#[cfg_attr(not(windows), allow(dead_code))]
    pub fn foreground_class(&self) -> ForegroundClass {
        ForegroundClass::from_u8(self.foreground.load(Ordering::SeqCst))
    }

    pub fn effective_visible(&self) -> bool {
        effective_visible(
            self.manual_visible.load(Ordering::SeqCst),
            self.auto_hide_enabled.load(Ordering::SeqCst),
            self.auto_hidden.load(Ordering::SeqCst),
        )
    }

    /// Push the current effective visibility to the window.
    pub fn apply_visibility(&self, ctx: &eframe::egui::Context) {
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Visible(
            self.effective_visible(),
        ));
        ctx.request_repaint();
    }
}

#[cfg(windows)]
pub fn spawn_hotkeys(ctx: eframe::egui::Context, state: OverlayState) {
    spawn_foreground_poll(ctx.clone(), state.clone());
    std::thread::spawn(move || {
        use std::ptr::null_mut;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_F10, VK_F9,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

        const ID_PASSTHROUGH: i32 = 1;
        const ID_VISIBILITY: i32 = 2;

        unsafe {
            let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            let ok1 = RegisterHotKey(null_mut(), ID_PASSTHROUGH, mods, VK_F9 as u32);
            let ok2 = RegisterHotKey(null_mut(), ID_VISIBILITY, mods, VK_F10 as u32);
            if ok1 == 0 && ok2 == 0 {
                // Both taken by something else; UI buttons still work.
                return;
            }
            state.hotkeys_active.store(true, Ordering::SeqCst);

            let mut msg: MSG = std::mem::zeroed();
            loop {
                let ret = GetMessageW(&mut msg, null_mut(), 0, 0);
                if ret <= 0 {
                    break;
                }
                if msg.message == WM_HOTKEY {
                    match msg.wParam as i32 {
                        ID_PASSTHROUGH => {
                            let now = !state.passthrough.load(Ordering::SeqCst);
                            state.passthrough.store(now, Ordering::SeqCst);
                            ctx.send_viewport_cmd(
                                eframe::egui::ViewportCommand::MousePassthrough(now),
                            );
                            ctx.request_repaint();
                        }
                        ID_VISIBILITY => {
                            let (manual, auto, suppressed) = manual_toggle(
                                state.manual_visible.load(Ordering::SeqCst),
                                state.auto_hide_enabled.load(Ordering::SeqCst),
                                state.auto_hidden.load(Ordering::SeqCst),
                            );
                            state.manual_visible.store(manual, Ordering::SeqCst);
                            state.auto_hidden.store(auto, Ordering::SeqCst);
                            state.auto_suppressed.store(suppressed, Ordering::SeqCst);
                            state.apply_visibility(&ctx);
                        }
                        _ => {}
                    }
                }
            }
        }
    });
}

/// Windows foreground poll: classify every 250 ms, debounce, and
/// apply auto-hide/show. Runs regardless of hotkey registration.
#[cfg(windows)]
fn spawn_foreground_poll(ctx: eframe::egui::Context, state: OverlayState) {
    std::thread::spawn(move || {
        use std::ptr::null_mut;
        use std::time::Duration;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW,
            PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
        };

        let own_pid = unsafe { GetCurrentProcessId() };
        let mut debouncer = AutoHideDebouncer::default();

        loop {
            std::thread::sleep(Duration::from_millis(250));

            let (title, process_image, fg_pid) = unsafe {
                let hwnd = GetForegroundWindow();
                if hwnd.is_null() {
                    (String::new(), String::new(), 0u32)
                } else {
                    let mut title_buf = [0u16; 512];
                    let title_len = GetWindowTextW(
                        hwnd,
                        title_buf.as_mut_ptr(),
                        title_buf.len() as i32,
                    );
                    let title = if title_len > 0 {
                        String::from_utf16_lossy(&title_buf[..title_len as usize])
                    } else {
                        String::new()
                    };

                    let mut pid: u32 = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);

                    let mut image = String::new();
                    if pid != 0 && pid != own_pid {
                        let handle =
                            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                        if !handle.is_null() {
                            let mut buf = [0u16; 1024];
                            let mut size = buf.len() as u32;
                            let ok = QueryFullProcessImageNameW(
                                handle,
                                PROCESS_NAME_WIN32,
                                buf.as_mut_ptr(),
                                &mut size,
                            );
                            if ok != 0 && size > 0 {
                                image =
                                    String::from_utf16_lossy(&buf[..size as usize]);
                            }
                            CloseHandle(handle);
                        }
                    }
                    (title, image, pid)
                }
            };

            let class = classify_foreground(&title, &process_image, fg_pid, own_pid);
            let previous = state.foreground.swap(class as u8, Ordering::SeqCst);
            if previous != class as u8 {
                ctx.request_repaint();
            }
            // Re-arm auto-hide once the user is back in Minecraft or
            // interacting with REFLAY itself.
            if matches!(
                class,
                ForegroundClass::Minecraft | ForegroundClass::SelfWindow
            ) {
                state.auto_suppressed.store(false, Ordering::SeqCst);
            }

            let desired = desired_auto_hidden(
                state.auto_hide_enabled.load(Ordering::SeqCst),
                class,
                state.auto_suppressed.load(Ordering::SeqCst),
                state.auto_hidden.load(Ordering::SeqCst),
            );
            if let Some(new_auto_hidden) =
                debouncer.observe(desired, state.auto_hidden.load(Ordering::SeqCst))
            {
                state.auto_hidden.store(new_auto_hidden, Ordering::SeqCst);
                state.apply_visibility(&ctx);
            }
        }
    });
}

#[cfg(not(windows))]
pub fn spawn_hotkeys(_ctx: eframe::egui::Context, _state: OverlayState) {
    // No global hotkeys / foreground polling off Windows; UI toggles
    // + Esc/F8 still work, and auto-hide never triggers (Unknown).
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_foreground_fixtures() {
        use ForegroundClass::*;
        // Own window wins by PID even with a Minecraft-y title, and
        // by exe name as fallback.
        assert_eq!(classify_foreground("REFLAY", "", 42, 42), SelfWindow);
        assert_eq!(
            classify_foreground("Minecraft", r"C:\x\reflay.exe", 7, 42),
            SelfWindow
        );
        // Minecraft by title (vanilla + clients), case-insensitive.
        assert_eq!(
            classify_foreground("Minecraft 1.8.9", "", 7, 42),
            Minecraft
        );
        assert_eq!(classify_foreground("Lunar Client", "", 7, 42), Minecraft);
        assert_eq!(
            classify_foreground("Badlion Client", "", 7, 42),
            Minecraft
        );
        assert_eq!(
            classify_foreground("Feather Launcher", "", 7, 42),
            Minecraft
        );
        // Minecraft by process even with an odd title.
        assert_eq!(
            classify_foreground(
                "Hypixel",
                r"C:\Program Files\Java\bin\javaw.exe",
                7,
                42
            ),
            Minecraft
        );
        assert_eq!(
            classify_foreground("", "/usr/bin/java.exe", 7, 42),
            Minecraft
        );
        // Other apps, and unknown when we know nothing.
        assert_eq!(
            classify_foreground("Discord", r"C:\x\Discord.exe", 7, 42),
            Other
        );
        assert_eq!(classify_foreground("", "", 0, 42), Unknown);
    }

    #[test]
    fn auto_hide_decision_matrix() {
        use ForegroundClass::*;
        // Setting off: never auto-hide, and turning it off un-hides.
        for class in [Unknown, Minecraft, SelfWindow, Other] {
            assert!(!desired_auto_hidden(false, class, false, true));
        }
        // Setting on: only Other hides; Minecraft/Self show;
        // Unknown keeps whatever the auto layer already is.
        assert!(desired_auto_hidden(true, Other, false, false));
        assert!(!desired_auto_hidden(true, Minecraft, false, true));
        assert!(!desired_auto_hidden(true, SelfWindow, false, true));
        assert!(desired_auto_hidden(true, Unknown, false, true));
        assert!(!desired_auto_hidden(true, Unknown, false, false));
        // Manual-show suppression wins over Other until re-armed.
        assert!(!desired_auto_hidden(true, Other, true, false));
    }

    #[test]
    fn manual_and_auto_layers_do_not_fight() {
        // Manual hide survives auto layer clearing (alt-tab back).
        assert!(!effective_visible(false, true, false));
        // Auto-hide only applies when the setting is on.
        assert!(!effective_visible(true, true, true));
        assert!(effective_visible(true, false, true));
        assert!(effective_visible(true, true, false));

        // F10 while visible -> manual hide, auto layer untouched.
        assert_eq!(manual_toggle(true, true, false), (false, false, false));
        // F10 while manually hidden -> show override.
        assert_eq!(manual_toggle(false, true, false), (true, false, true));
        // F10 while auto-hidden -> show override, not a manual hide.
        assert_eq!(manual_toggle(true, true, true), (true, false, true));
        // F10 while both hidden -> show override.
        assert_eq!(manual_toggle(false, true, true), (true, false, true));
    }

    #[test]
    fn debouncer_needs_two_consecutive_polls() {
        let mut d = AutoHideDebouncer::default();
        // One poll away: no change yet (alt-tab flicker guard).
        assert_eq!(d.observe(true, false), None);
        // Second consecutive: apply.
        assert_eq!(d.observe(true, false), Some(true));
        // Settled: nothing more.
        assert_eq!(d.observe(true, true), None);
        // Bounce back to Minecraft for one poll, then away again:
        // the pending show is discarded, no toggle.
        assert_eq!(d.observe(false, true), None);
        assert_eq!(d.observe(true, true), None);
        // Two consecutive back: show.
        assert_eq!(d.observe(false, true), None);
        assert_eq!(d.observe(false, true), Some(false));
    }
}
