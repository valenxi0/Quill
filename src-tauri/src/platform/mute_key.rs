//! Holds F13 down while Quill records, so a call app with "push to mute" bound
//! to F13 (Discord, for one) keeps you muted for exactly that long. No
//! keyboard has F13, so nothing else reacts to it, and holding it, unlike a
//! toggle, never unmutes someone who was already muted.

use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_F13,
};

/// Recordings holding the key. A new one can start before the last is dropped.
static HOLDS: AtomicU32 = AtomicU32::new(0);

/// The key stays down until this is dropped.
pub struct Hold(());

pub fn hold() -> Hold {
    if HOLDS.fetch_add(1, SeqCst) == 0 {
        send(KEYBD_EVENT_FLAGS(0));
    }
    Hold(())
}

impl Drop for Hold {
    fn drop(&mut self) {
        if HOLDS.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)) == Ok(1) {
            send(KEYEVENTF_KEYUP);
        }
    }
}

/// Lets go on exit, when a recording is never dropped.
pub fn release() {
    if HOLDS.swap(0, SeqCst) > 0 {
        send(KEYEVENTF_KEYUP);
    }
}

fn send(flags: KEYBD_EVENT_FLAGS) {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VK_F13, wScan: 0x64, dwFlags: flags, time: 0, dwExtraInfo: super::input_activity::QUILL_INPUT },
        },
    };
    if unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) } != 1 {
        log::warn!("mute key: Windows refused the F13 event");
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

    use super::*;

    fn down() -> bool {
        std::thread::sleep(std::time::Duration::from_millis(50));
        unsafe { GetAsyncKeyState(VK_F13.0 as i32) < 0 }
    }

    #[test]
    #[ignore = "sends F13 to the desktop"]
    fn the_key_stays_down_until_the_last_hold_is_dropped() {
        let first = hold();
        assert!(down());
        let second = hold();
        drop(first);
        assert!(down());
        drop(second);
        assert!(!down());
    }
}
