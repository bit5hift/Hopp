//! Touche Windows seule comme raccourci.
//!
//! RegisterHotKey ne sait pas capter la touche Windows toute seule. On pose donc
//! un hook clavier bas niveau : si la touche Windows est pressée puis relâchée
//! sans autre touche entre les deux, on bloque son relâchement, on envoie une
//! touche « masque » inutilisée (0xE8, comme AutoHotkey) puis le relâchement :
//! Windows n'ouvre pas le menu Démarrer, et Hopp apparaît à la place.
//! Win + lettre (Win+E, Win+L…) continue de marcher normalement.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::OnceLock;

/// 0 = inactif, 1 = la touche Windows ouvre Hopp, 2 = enregistrement d'un raccourci.
static MODE: AtomicU8 = AtomicU8::new(0);
static CALLBACK: OnceLock<Box<dyn Fn(Tap) + Send + Sync>> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub enum Tap {
    /// La touche Windows a été tapée seule alors qu'elle sert de raccourci.
    Toggle,
    /// La touche Windows a été tapée seule pendant l'enregistrement d'un raccourci.
    Recorded,
}

pub fn set_mode_toggle(on: bool) {
    MODE.store(if on { 1 } else { 0 }, Ordering::SeqCst);
}

pub fn set_mode_record() {
    MODE.store(2, Ordering::SeqCst);
}

static INSTALLED: AtomicBool = AtomicBool::new(false);

pub fn install(cb: impl Fn(Tap) + Send + Sync + 'static) {
    let _ = CALLBACK.set(Box::new(cb));
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(windows)]
    imp::spawn();
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_LWIN, VK_RWIN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
        KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
        WM_SYSKEYUP,
    };

    static WIN_DOWN: AtomicBool = AtomicBool::new(false);
    static OTHER: AtomicBool = AtomicBool::new(false);

    fn key(vk: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            let mode = MODE.load(Ordering::SeqCst);
            if mode != 0 && (kb.flags.0 & LLKHF_INJECTED.0) == 0 {
                let vk = kb.vkCode as u16;
                let is_win = vk == VK_LWIN.0 || vk == VK_RWIN.0;
                let msg = wparam.0 as u32;
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                if is_win && down {
                    if !WIN_DOWN.swap(true, Ordering::SeqCst) {
                        OTHER.store(false, Ordering::SeqCst);
                    }
                } else if !is_win && down && WIN_DOWN.load(Ordering::SeqCst) {
                    OTHER.store(true, Ordering::SeqCst);
                } else if is_win && up {
                    WIN_DOWN.store(false, Ordering::SeqCst);
                    if !OTHER.load(Ordering::SeqCst) {
                        // Masque + relâchement : pas de menu Démarrer.
                        let inputs = [key(0xE8, false), key(0xE8, true), key(vk, true)];
                        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                        let tap = if mode == 2 { Tap::Recorded } else { Tap::Toggle };
                        std::thread::spawn(move || {
                            if let Some(cb) = CALLBACK.get() {
                                cb(tap);
                            }
                        });
                        return LRESULT(1);
                    }
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    pub fn spawn() {
        std::thread::Builder::new()
            .name("hopp-winkey".into())
            .spawn(|| unsafe {
                let hmod = GetModuleHandleW(None).ok();
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), hmod.map(|h| h.into()), 0);
                if hook.is_err() {
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .ok();
    }
}
