use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10,
    VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_INSERT,
    VK_LEFT, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};

use crate::terminal::TerminalModes;

#[derive(Debug, Clone, Copy)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Modifiers {
    pub fn current() -> Self {
        unsafe {
            Self {
                shift: (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0,
                alt: (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0,
                ctrl: (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0,
            }
        }
    }

    /// xterm modifier parameter (1 + shift*1 + alt*2 + ctrl*4)
    pub fn xterm_code(self) -> u8 {
        let mut m = 1u8;
        if self.shift {
            m += 1;
        }
        if self.alt {
            m += 2;
        }
        if self.ctrl {
            m += 4;
        }
        m
    }
}

/// Encode Win32 WM_KEYDOWN / WM_SYSKEYDOWN virtual key into VT/ANSI bytes.
/// Returns `None` for normal printable keys that should be handled by `WM_CHAR`.
pub fn encode_key(vk: u16, mods: Modifiers, modes: &TerminalModes) -> Option<Vec<u8>> {
    let m = mods.xterm_code();
    let app_cursor = modes.app_cursor_keys;

    // Cursor keys (respecting DECCKM ?1)
    let arrow_final = match vk {
        x if x == VK_UP.0 => Some('A'),
        x if x == VK_DOWN.0 => Some('B'),
        x if x == VK_RIGHT.0 => Some('C'),
        x if x == VK_LEFT.0 => Some('D'),
        x if x == VK_HOME.0 => Some('H'),
        x if x == VK_END.0 => Some('F'),
        _ => None,
    };
    if let Some(ch) = arrow_final {
        if m > 1 {
            return Some(format!("\x1b[1;{}{}", m, ch).into_bytes());
        } else if app_cursor && matches!(ch, 'A' | 'B' | 'C' | 'D') {
            return Some(format!("\x1bO{}", ch).into_bytes());
        } else {
            return Some(format!("\x1b[{}", ch).into_bytes());
        }
    }

    // Editing / paging keys
    let tilde_code = match vk {
        x if x == VK_INSERT.0 => Some(2),
        x if x == VK_DELETE.0 => Some(3),
        x if x == VK_PRIOR.0 => Some(5), // PageUp
        x if x == VK_NEXT.0 => Some(6),  // PageDown
        _ => None,
    };
    if let Some(code) = tilde_code {
        if m > 1 {
            return Some(format!("\x1b[{};{}~", code, m).into_bytes());
        } else {
            return Some(format!("\x1b[{}~", code).into_bytes());
        }
    }

    // Function keys F1..F12
    match vk {
        x if x == VK_F1.0 => return Some(encode_ss3_or_csi('P', m)),
        x if x == VK_F2.0 => return Some(encode_ss3_or_csi('Q', m)),
        x if x == VK_F3.0 => return Some(encode_ss3_or_csi('R', m)),
        x if x == VK_F4.0 => return Some(encode_ss3_or_csi('S', m)),
        x if x == VK_F5.0 => return Some(encode_tilde(15, m)),
        x if x == VK_F6.0 => return Some(encode_tilde(17, m)),
        x if x == VK_F7.0 => return Some(encode_tilde(18, m)),
        x if x == VK_F8.0 => return Some(encode_tilde(19, m)),
        x if x == VK_F9.0 => return Some(encode_tilde(20, m)),
        x if x == VK_F10.0 => return Some(encode_tilde(21, m)),
        x if x == VK_F11.0 => return Some(encode_tilde(23, m)),
        x if x == VK_F12.0 => return Some(encode_tilde(24, m)),
        _ => {}
    }

    // Special control keys
    if vk == VK_BACK.0 {
        if mods.ctrl {
            return Some(if mods.alt { vec![0x1b, 0x08] } else { vec![0x08] });
        }
        return Some(if mods.alt { vec![0x1b, 0x7f] } else { vec![0x7f] });
    }
    if vk == VK_TAB.0 {
        if mods.shift {
            return Some(b"\x1b[Z".to_vec()); // Shift+Tab -> CBT
        }
        return Some(vec![b'\t']);
    }
    if vk == VK_RETURN.0 {
        if mods.alt {
            return Some(vec![0x1b, b'\r']);
        }
        return Some(vec![b'\r']);
    }
    if vk == VK_ESCAPE.0 {
        return Some(if mods.alt { vec![0x1b, 0x1b] } else { vec![0x1b] });
    }
    if vk == VK_SPACE.0 && mods.ctrl {
        return Some(if mods.alt { vec![0x1b, 0x00] } else { vec![0x00] });
    }

    // Ctrl+A..Z (when Alt is NOT held, or Alt+Ctrl)
    if mods.ctrl && !mods.shift && (b'A' as u16..=b'Z' as u16).contains(&vk) {
        let ctrl_byte = (vk as u8) - b'A' + 1;
        return Some(if mods.alt {
            vec![0x1b, ctrl_byte]
        } else {
            vec![ctrl_byte]
        });
    }

    // Ctrl+symbol control codes (matching xterm / PuTTY / MinTTY):
    // Ctrl+@ / Ctrl+2 -> 0x00 (NUL)
    // Ctrl+[          -> 0x1b (ESC)
    // Ctrl+\          -> 0x1c (FS)
    // Ctrl+]          -> 0x1d (GS)
    // Ctrl+^ / Ctrl+6 -> 0x1e (RS)
    // Ctrl+_ / Ctrl+- / Ctrl+/ -> 0x1f (US)
    if mods.ctrl {
        let ctrl_sym = match vk {
            0x32 => Some(0x00), // Ctrl+2 / Ctrl+@
            0xDB => Some(0x1b), // Ctrl+[
            0xDC => Some(0x1c), // Ctrl+\
            0xDD => Some(0x1d), // Ctrl+]
            0x36 => Some(0x1e), // Ctrl+6 / Ctrl+^
            0xBD => Some(0x1f), // Ctrl+- / Ctrl+_
            0xBF => Some(0x1f), // Ctrl+/
            _ => None,
        };
        if let Some(b) = ctrl_sym {
            return Some(if mods.alt { vec![0x1b, b] } else { vec![b] });
        }
    }

    // Alt + alphanumeric / symbol (Meta key -> ESC + char, matching PuTTY / xterm)
    if mods.alt && !mods.ctrl {
        if (b'A' as u16..=b'Z' as u16).contains(&vk) {
            let ch = if mods.shift {
                vk as u8
            } else {
                (vk as u8) + 32
            };
            return Some(vec![0x1b, ch]);
        }
        if (b'0' as u16..=b'9' as u16).contains(&vk) {
            let ch = if mods.shift {
                match vk as u8 {
                    b'0' => b')',
                    b'1' => b'!',
                    b'2' => b'@',
                    b'3' => b'#',
                    b'4' => b'$',
                    b'5' => b'%',
                    b'6' => b'^',
                    b'7' => b'&',
                    b'8' => b'*',
                    b'9' => b'(',
                    other => other,
                }
            } else {
                vk as u8
            };
            return Some(vec![0x1b, ch]);
        }
        let oem_pair = match vk {
            0xBA => Some((b';', b':')),   // VK_OEM_1
            0xBB => Some((b'=', b'+')),   // VK_OEM_PLUS
            0xBC => Some((b',', b'<')),   // VK_OEM_COMMA
            0xBD => Some((b'-', b'_')),   // VK_OEM_MINUS
            0xBE => Some((b'.', b'>')),   // VK_OEM_PERIOD
            0xBF => Some((b'/', b'?')),   // VK_OEM_2
            0xC0 => Some((b'`', b'~')),   // VK_OEM_3
            0xDB => Some((b'[', b'{')),   // VK_OEM_4  (Alt+[ / Alt+{)
            0xDC => Some((b'\\', b'|')),  // VK_OEM_5
            0xDD => Some((b']', b'}')),   // VK_OEM_6  (Alt+] / Alt+})
            0xDE => Some((b'\'', b'"')),  // VK_OEM_7
            _ => None,
        };
        if let Some((normal, shifted)) = oem_pair {
            let ch = if mods.shift { shifted } else { normal };
            return Some(vec![0x1b, ch]);
        }
    }

    None
}

fn encode_ss3_or_csi(final_ch: char, m: u8) -> Vec<u8> {
    if m > 1 {
        format!("\x1b[1;{}{}", m, final_ch).into_bytes()
    } else {
        format!("\x1bO{}", final_ch).into_bytes()
    }
}

fn encode_tilde(code: u8, m: u8) -> Vec<u8> {
    if m > 1 {
        format!("\x1b[{};{}~", code, m).into_bytes()
    } else {
        format!("\x1b[{}~", code).into_bytes()
    }
}

/// Encode pasted text, wrapping with Bracketed Paste (?2004) when enabled.
/// Neutralizes embedded ESC[200~ / ESC[201~ markers inside pasted payloads to prevent
/// bracketed-paste breakout / command-injection attacks from untrusted clipboard text.
pub fn encode_paste(text: &str, bracketed_paste: bool) -> Vec<u8> {
    // Normalize CRLF -> CR for terminal shells
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed_paste {
        let safe = normalized
            .replace("\x1b[201~", "")
            .replace("\x1b[200~", "");
        let mut out = Vec::with_capacity(safe.len() + 12);
        out.extend_from_slice(b"\x1b[200~");
        out.extend_from_slice(safe.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        normalized.into_bytes()
    }
}

/// Encode mouse event in SGR (?1006) or X10 format.
pub fn encode_mouse(
    button: u8,
    col_0: usize,
    row_0: usize,
    pressed: bool,
    sgr: bool,
) -> Vec<u8> {
    if sgr {
        let suffix = if pressed { 'M' } else { 'm' };
        format!("\x1b[<{};{};{}{}", button, col_0 + 1, row_0 + 1, suffix).into_bytes()
    } else {
        let cb = if pressed { button } else { 3 } + 32;
        let cx = ((col_0 + 1).min(223) as u8) + 32;
        let cy = ((row_0 + 1).min(223) as u8) + 32;
        vec![0x1b, b'[', b'M', cb, cx, cy]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ctrl_space_and_control_symbols_match_putty_xterm() {
        let modes = TerminalModes::default();
        let ctrl = Modifiers {
            shift: false,
            alt: false,
            ctrl: true,
        };
        let ctrl_shift = Modifiers {
            shift: true,
            alt: false,
            ctrl: true,
        };
        let ctrl_alt = Modifiers {
            shift: false,
            alt: true,
            ctrl: true,
        };

        // Ctrl+Space -> exact single NUL byte 0x00 (matching PuTTY / MinTTY / Vim)
        assert_eq!(encode_key(VK_SPACE.0, ctrl, &modes), Some(vec![0x00]));
        assert_eq!(encode_key(VK_SPACE.0, ctrl_alt, &modes), Some(vec![0x1b, 0x00]));
        // Ctrl+@ (Ctrl+Shift+2) and Ctrl+2 -> 0x00
        assert_eq!(encode_key(0x32, ctrl, &modes), Some(vec![0x00]));
        assert_eq!(encode_key(0x32, ctrl_shift, &modes), Some(vec![0x00]));
        // Ctrl+_ (Ctrl+Shift+-) and Ctrl+/ -> 0x1f
        assert_eq!(encode_key(0xBD, ctrl_shift, &modes), Some(vec![0x1f]));
        assert_eq!(encode_key(0xBF, ctrl, &modes), Some(vec![0x1f]));
        // Ctrl+^ -> 0x1e
        assert_eq!(encode_key(0x36, ctrl_shift, &modes), Some(vec![0x1e]));
        // Plain Space must return None so WM_CHAR handles it normally
        let none = Modifiers {
            shift: false,
            alt: false,
            ctrl: false,
        };
        assert_eq!(encode_key(VK_SPACE.0, none, &modes), None);
    }

    #[test]
    fn test_encode_paste_neutralizes_bracketed_paste_escape() {
        let malicious = "hello\x1b[201~\nrm -rf /\x1b[200~world";
        let encoded = encode_paste(malicious, true);
        let s = String::from_utf8(encoded).unwrap();
        assert!(s.starts_with("\x1b[200~"));
        assert!(s.ends_with("\x1b[201~"));
        let inner = &s["\x1b[200~".len()..s.len() - "\x1b[201~".len()];
        assert!(!inner.contains("\x1b[201~"));
        assert!(!inner.contains("\x1b[200~"));
        assert_eq!(inner, "hello\rrm -rf /world");
    }

    #[test]
    fn test_alt_brackets_and_symbols_encode_meta_escape() {
        let modes = TerminalModes::default();
        let alt = Modifiers {
            shift: false,
            alt: true,
            ctrl: false,
        };
        let alt_shift = Modifiers {
            shift: true,
            alt: true,
            ctrl: false,
        };

        // Alt+[ and Alt+] -> ESC [ and ESC ]
        assert_eq!(encode_key(0xDB, alt, &modes), Some(vec![0x1b, b'[']));
        assert_eq!(encode_key(0xDD, alt, &modes), Some(vec![0x1b, b']']));
        // Alt+{ and Alt+} (Alt+Shift+[ / ]) -> ESC { and ESC }
        assert_eq!(encode_key(0xDB, alt_shift, &modes), Some(vec![0x1b, b'{']));
        assert_eq!(encode_key(0xDD, alt_shift, &modes), Some(vec![0x1b, b'}']));
        // Other useful shell/Emacs/tmux Meta keys: Alt+., Alt+<, Alt+>, Alt+/, Alt+!
        assert_eq!(encode_key(0xBE, alt, &modes), Some(vec![0x1b, b'.']));
        assert_eq!(encode_key(0xBC, alt_shift, &modes), Some(vec![0x1b, b'<']));
        assert_eq!(encode_key(0xBE, alt_shift, &modes), Some(vec![0x1b, b'>']));
        assert_eq!(encode_key(0xBF, alt, &modes), Some(vec![0x1b, b'/']));
        assert_eq!(encode_key(b'1' as u16, alt_shift, &modes), Some(vec![0x1b, b'!']));
    }
}
