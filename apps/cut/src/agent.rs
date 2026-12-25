//! Finding the AI app that is open, and dropping things into its message box.
use crate::shot::{self, Win};
use crate::sys;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// The choices offered in Settings.
pub const NAMES: [&str; 5] = ["Auto", "T3 Code", "ChatGPT", "Claude", "Cursor"];

/// The app's own mark.
pub fn mark(name: &str) -> &'static str {
    match name {
        "T3 Code" => crate::ic::T3,
        "ChatGPT" => crate::ic::OPENAI,
        "Claude" => crate::ic::CLAUDE,
        "Cursor" => crate::ic::CURSOR_APP,
        "Auto" => crate::ic::SPARKLE,
        _ => crate::ic::ROBOT,
    }
}
/// The name of the AI in this window, if it is one.
fn which(w: &Win) -> Option<&'static str> {
    let app = w.app.to_lowercase();
    match app.as_str() {
        a if a.starts_with("t3 code") => return Some("T3 Code"),
        // Codex lives in the ChatGPT app
        "chatgpt" | "codex" => return Some("ChatGPT"),
        "claude" => return Some("Claude"),
        "cursor" => return Some("Cursor"),
        "chrome" | "msedge" | "opera" | "firefox" | "brave" => {}
        _ => return None,
    }
    // "Some chat - Claude - Google Chrome": the site's name is a whole part of the title
    w.title.split(" - ").flat_map(|p| p.split(" | ")).find_map(|p| match p.trim() {
        "ChatGPT" => Some("ChatGPT"),
        "Claude" => Some("Claude"),
        _ => None,
    })
}
#[derive(Clone, Debug)]
pub struct Target {
    pub hwnd: isize,
    pub name: String,
}
/// The chosen app; on Auto, the AI window used most recently.
pub fn find() -> Option<Target> {
    let want = crate::store::cfg().agent;
    if let Ok(t) = std::env::var("CUT_TEST_TARGET") {
        return shot::windows(true).into_iter().find(|w| w.title == t).map(|w| Target { hwnd: w.hwnd, name: t });
    }
    // windows come front to back, so the first match was used last
    shot::windows(true).iter().find_map(|w| which(w).filter(|n| want == "Auto" || want == *n).map(|n| Target { hwnd: w.hwnd, name: n.into() }))
}

pub enum What {
    /// the picture is already on the clipboard
    Paste,
    Nothing,
}
/// Brings the app forward, pastes, types, and presses Enter if asked. Stops at once if another
/// window comes to the front, so nothing ever lands in the wrong place.
pub fn give(t: &Target, what: What, words: &str, enter: bool) -> Result<(), String> {
    let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
    // fingers may still be on Win + Shift
    for _ in 0..200 {
        if ![VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU].iter().any(|k| sys::key_down(*k)) {
            break;
        }
        nap(15);
    }
    let h = HWND(t.hwnd as _);
    let there = || unsafe { GetForegroundWindow() } == h;
    for _ in 0..12 {
        if sys::front(h) {
            break;
        }
        nap(40);
    }
    // the app needs a moment to put the cursor back in its message box
    nap(220);
    let gone = || Err(format!("{} did not come to the front, so nothing was pasted", t.name));
    if !there() {
        return gone();
    }
    if let What::Paste = what {
        sys::press(&[VK_CONTROL, VK_V]);
        nap(if words.is_empty() && !enter { 60 } else { 700 });
    }
    for c in words.chars() {
        if !there() {
            return Err(format!("{} lost focus while typing", t.name));
        }
        // Enter would send a half-written message
        sys::type_char(if c.is_control() { ' ' } else { c });
        nap(2);
    }
    if enter {
        // let the picture finish attaching
        nap(900);
        if !there() {
            return Err(format!("{} lost focus, so it was not sent. It is waiting in the message box", t.name));
        }
        sys::press(&[VK_RETURN]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn knows_ai_windows() {
        let w = |app: &str, title: &str| which(&Win { app: app.into(), title: title.into(), ..Default::default() });
        assert_eq!(w("T3 Code (Beta)", "x"), Some("T3 Code"));
        assert_eq!(w("chrome", "Plan - Claude - Google Chrome"), Some("Claude"));
        assert_eq!(w("chrome", "Jean-Claude Van Damme - YouTube - Google Chrome"), None);
        assert_eq!(w("notepad", "Claude"), None);
    }
}
