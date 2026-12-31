//! Unified hotkey parser, human formatter, Win32 VK mapper, and single/combo/mouse matcher.

use std::collections::HashSet;

pub const HOTKEY_PRESETS: &[(&str, &str)] = &[
    ("Right Alt", "alt_r"),
    ("Right Ctrl", "ctrl_r"),
    ("Ctrl + Space", "ctrl+space"),
    ("F8", "f8"),
    ("F9", "f9"),
    ("F10", "f10"),
    ("Pause", "pause"),
    ("Insert", "insert"),
    ("Mouse4 (Back)", "mouse_x1"),
    ("Mouse5 (Forward)", "mouse_x2"),
];

pub fn normalize_hotkey_spec(spec: &str) -> String {
    let raw = spec.trim().to_lowercase().replace(' ', "");
    let alias = |p: &str| -> String {
        match p {
            "right_alt" | "alt_gr" => "alt_r".into(),
            "right_ctrl" => "ctrl_r".into(),
            "mouse4" => "mouse_x1".into(),
            "mouse5" => "mouse_x2".into(),
            other => other.into(),
        }
    };
    let parts: Vec<String> = raw
        .split('+')
        .filter(|p| !p.is_empty())
        .map(alias)
        .collect();
    if parts.is_empty() {
        return "alt_r".into();
    }
    if parts.len() == 1 {
        return parts[0].clone();
    }
    let mut collapsed = Vec::new();
    for p in parts {
        let c = match p.as_str() {
            "ctrl_l" | "ctrl_r" => "ctrl".to_string(),
            "alt_l" | "alt_r" | "alt_gr" => "alt".to_string(),
            "shift_l" | "shift_r" => "shift".to_string(),
            "cmd_l" | "cmd_r" | "win" => "cmd".to_string(),
            _ => p,
        };
        if !collapsed.contains(&c) {
            collapsed.push(c);
        }
    }
    let mut ordered = Vec::new();
    for m in ["ctrl", "alt", "shift", "cmd"] {
        if collapsed.iter().any(|x| x == m) {
            ordered.push(m.to_string());
        }
    }
    for p in collapsed {
        if !matches!(p.as_str(), "ctrl" | "alt" | "shift" | "cmd") {
            ordered.push(p);
        }
    }
    ordered.join("+")
}

pub fn format_hotkey(spec: &str) -> String {
    let norm = normalize_hotkey_spec(spec);
    norm.split('+')
        .map(|p| match p {
            "alt_r" => "Right Alt".into(),
            "alt_l" => "Left Alt".into(),
            "alt" => "Alt".into(),
            "ctrl_r" => "Right Ctrl".into(),
            "ctrl_l" => "Left Ctrl".into(),
            "ctrl" => "Ctrl".into(),
            "shift_r" => "Right Shift".into(),
            "shift_l" => "Left Shift".into(),
            "shift" => "Shift".into(),
            "cmd" => "Win".into(),
            "space" => "Space".into(),
            "pause" => "Pause".into(),
            "insert" => "Insert".into(),
            "scroll_lock" => "Scroll Lock".into(),
            "caps_lock" => "Caps Lock".into(),
            "tab" => "Tab".into(),
            "enter" => "Enter".into(),
            "backspace" => "Backspace".into(),
            "mouse_x1" => "Mouse4 (Back)".into(),
            "mouse_x2" => "Mouse5 (Forward)".into(),
            other if other.starts_with('f') && other[1..].chars().all(|c| c.is_ascii_digit()) => {
                other.to_uppercase()
            }
            other if other.len() == 1 => other.to_uppercase(),
            other => {
                let mut cs = other.chars();
                match cs.next() {
                    Some(c) => format!("{}{}", c.to_uppercase(), cs.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

pub fn is_mouse_hotkey(spec: &str) -> bool {
    matches!(normalize_hotkey_spec(spec).as_str(), "mouse_x1" | "mouse_x2")
}

/// Map Windows virtual-key code (from WH_KEYBOARD_LL KBDLLHOOKSTRUCT) to a canonical token.
pub fn vk_to_token(vk: u32) -> Option<String> {
    let name = match vk {
        0x1B => "esc",
        0x20 => "space",
        0x09 => "tab",
        0x0D => "enter",
        0x08 => "backspace",
        0x13 => "pause",
        0x14 => "caps_lock",
        0x2D => "insert",
        0x91 => "scroll_lock",
        0xA0 => "shift_l",
        0xA1 => "shift_r",
        0xA2 => "ctrl_l",
        0xA3 => "ctrl_r",
        0xA4 => "alt_l",
        0xA5 => "alt_r",
        0x5B | 0x5C => "cmd",
        0x70..=0x7B => return Some(format!("f{}", vk - 0x70 + 1)),
        0x41..=0x5A => return Some(((vk as u8) as char).to_ascii_lowercase().to_string()),
        0x30..=0x39 => return Some(((vk as u8) as char).to_string()),
        _ => return None,
    };
    Some(name.to_string())
}

pub fn is_modifier_token(tok: &str) -> bool {
    matches!(
        tok,
        "ctrl_l" | "ctrl_r" | "ctrl" | "alt_l" | "alt_r" | "alt" | "shift_l" | "shift_r" | "shift" | "cmd"
    )
}

fn canonical_mod(tok: &str) -> &str {
    match tok {
        "ctrl_l" | "ctrl_r" | "ctrl" => "ctrl",
        "alt_l" | "alt_r" | "alt" => "alt",
        "shift_l" | "shift_r" | "shift" => "shift",
        "cmd" => "cmd",
        other => other,
    }
}

pub struct HotkeyMatcher {
    pub spec: String,
    pub is_combo: bool,
    pub is_mouse: bool,
    required: HashSet<String>,
    pressed_exact: HashSet<String>,
    pressed_canon: HashSet<String>,
    active: bool,
}

impl HotkeyMatcher {
    pub fn new(spec: &str) -> Self {
        let mut m = Self {
            spec: String::new(),
            is_combo: false,
            is_mouse: false,
            required: HashSet::new(),
            pressed_exact: HashSet::new(),
            pressed_canon: HashSet::new(),
            active: false,
        };
        m.set_spec(spec);
        m
    }

    pub fn set_spec(&mut self, spec: &str) {
        self.spec = normalize_hotkey_spec(spec);
        let parts: Vec<String> = self.spec.split('+').map(String::from).collect();
        self.is_mouse = matches!(self.spec.as_str(), "mouse_x1" | "mouse_x2");
        self.is_combo = parts.len() > 1;
        self.required = parts.into_iter().collect();
        self.pressed_exact.clear();
        self.pressed_canon.clear();
        self.active = false;
    }

    pub fn on_key_press(&mut self, token: &str) -> bool {
        if self.is_mouse || token.is_empty() {
            return false;
        }
        self.pressed_exact.insert(token.to_string());
        self.pressed_canon.insert(canonical_mod(token).to_string());
        if self.active {
            return false;
        }
        if self.is_matched() {
            self.active = true;
            return true;
        }
        false
    }

    pub fn on_key_release(&mut self, token: &str) -> bool {
        if self.is_mouse || token.is_empty() {
            return false;
        }
        self.pressed_exact.remove(token);
        self.pressed_canon = self
            .pressed_exact
            .iter()
            .map(|k| canonical_mod(k).to_string())
            .collect();
        if self.active && !self.is_matched() {
            self.active = false;
            return true;
        }
        false
    }

    pub fn on_mouse_button(&mut self, token: &str, pressed: bool) -> (bool, bool) {
        if !self.is_mouse || token != self.spec {
            return (false, false);
        }
        if pressed && !self.active {
            self.active = true;
            return (true, false);
        }
        if !pressed && self.active {
            self.active = false;
            return (false, true);
        }
        (false, false)
    }

    fn is_matched(&self) -> bool {
        if self.is_combo {
            return self.required.is_subset(&self.pressed_canon);
        }
        if let Some(req) = self.required.iter().next() {
            if matches!(req.as_str(), "ctrl" | "alt" | "shift" | "cmd") {
                return self.pressed_canon.contains(req);
            }
            return self.pressed_exact.contains(req);
        }
        false
    }
}
