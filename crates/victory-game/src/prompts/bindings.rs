//! Dynamic prompt-glyph bindings derived from `native-keys.txt` (primary) or
//! `keys.txt` (fallback), hot-reloaded whenever the user applies changes in
//! Vertex Settings.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use victory_core::pad::{KeySpec, MOUSE_MOVES, PadControl, prompt_key};

use super::actions::BINDINGS;

/// Resolved key/combo shown in prompts for every [`PadControl`], plus a
/// deterministic fingerprint so [`super::hook`] only redraws the GFx icon movie
/// when a binding actually changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptBindings {
    keys: [KeySpec; 24],
    pub fingerprint: u64,
}

impl PromptBindings {
    /// Default PC layout bindings (`pc == true`) or classic stand-in pad bindings.
    #[must_use]
    pub fn defaults(pc: bool) -> Self {
        let mut keys = [KeySpec::plain(0); 24];
        for (i, &control) in PadControl::ALL.iter().enumerate() {
            keys[i] = KeySpec::plain(prompt_key(control, pc));
        }
        Self::from_array(keys)
    }

    fn from_array(keys: [KeySpec; 24]) -> Self {
        // FNV-1a 64-bit over the 24 (modifiers, key) pairs.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for k in keys {
            h ^= u64::from(k.modifiers.bits());
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
            h ^= u64::from(k.key);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Self {
            keys,
            fingerprint: h,
        }
    }

    /// The bound key/combo for `control`.
    #[must_use]
    pub fn key_of(&self, control: PadControl) -> KeySpec {
        let idx = control_index(control);
        self.keys[idx]
    }

    /// Returns a copy with `control` overridden to `spec`.
    #[must_use]
    pub fn with(mut self, control: PadControl, spec: KeySpec) -> Self {
        self.keys[control_index(control)] = spec;
        Self::from_array(self.keys)
    }

    /// Derives prompt bindings from a `native-keys.txt` file's contents.
    ///
    /// Supports both single keys (`E = INPUT_CONTEXT`) and modifier combinations
    /// (`Ctrl+E = INPUT_CONTEXT`), plus optional explicit prompt overrides via
    /// `# @prompt <BUTTON> = <KeySpec>` comments.
    #[must_use]
    pub fn from_native_keys(text: &str) -> Self {
        Self::build_native(text, Context::Play)
    }

    /// The prompt bindings for menu screens: each button shows the key whose *menu* actions
    /// (the part after `|`) press it, so a menu prompt never shows a gameplay key. Seen in the
    /// Auto Care menu: the tab prompts showed MB4 (on foot: weapon wheel; in menus: Back) and Q
    /// (on foot: cover; in menus: previous tab) instead of Q and E.
    #[must_use]
    pub fn from_native_keys_menu(text: &str) -> Self {
        Self::build_native(text, Context::Menu)
    }

    /// The prompt bindings for screens shown in a vehicle (the radio carousel): each button
    /// shows the key whose *vehicle* actions press it. Seen in the radio carousel: LB/RB showed
    /// MB4/Q (on foot: weapon wheel, cover) while in a car Right Click (vehicle aim = LB) and
    /// Left Click (vehicle attack = RB) are the keys that press them.
    #[must_use]
    pub fn from_native_keys_vehicle(text: &str) -> Self {
        Self::build_native(text, Context::Vehicle)
    }

    fn build_native(text: &str, context: Context) -> Self {
        let mut keys = Self::defaults(true).keys;
        let mut lines: Vec<(KeySpec, Vec<String>, Vec<String>)> = Vec::new();
        let mut overrides: Vec<(PadControl, KeySpec)> = Vec::new();

        for raw in text.lines() {
            let trimmed = raw.trim();
            if let Some(rest) = trimmed
                .strip_prefix("# @prompt")
                .or_else(|| trimmed.strip_prefix("#@prompt"))
            {
                if let Some((lhs, rhs)) = rest.split_once('=')
                    && let Some(ctrl) = parse_pad_control(lhs.trim())
                    && let Some(spec) = KeySpec::parse(rhs.trim())
                {
                    overrides.push((ctrl, spec));
                }
                continue;
            }
            let body = raw.split('#').next().unwrap_or("").trim();
            let Some((lhs, rhs)) = body.split_once('=') else {
                continue;
            };
            let Some(spec) = KeySpec::parse(lhs) else {
                continue;
            };
            let (play_part, menu_part) = rhs.split_once('|').unwrap_or((rhs, ""));
            let split = |s: &str| -> Vec<String> {
                s.split(',')
                    .map(|a| a.trim().trim_end_matches(['+', '-']).trim())
                    .filter(|a| !a.is_empty())
                    .map(str::to_ascii_uppercase)
                    .collect()
            };
            let play = split(play_part);
            let menu = split(menu_part);
            if !play.is_empty() || !menu.is_empty() {
                lines.push((spec, play, menu));
            }
        }

        // Build lookup: action_name -> (pad_source_name, half)
        let mut action_pad: HashMap<&str, (&str, u8)> = HashMap::with_capacity(BINDINGS.len());
        for &(action, source, half) in BINDINGS {
            action_pad.entry(action).or_insert((source, half));
        }

        // Direct movement stick mappings (so rebinding WASD -> ESDF/Arrows updates LS cluster).
        let direct_axes: &[(PadControl, &str)] = &[
            (PadControl::LeftStickUp, "INPUT_MOVE_UP_ONLY"),
            (PadControl::LeftStickDown, "INPUT_MOVE_DOWN_ONLY"),
            (PadControl::LeftStickLeft, "INPUT_MOVE_LEFT_ONLY"),
            (PadControl::LeftStickRight, "INPUT_MOVE_RIGHT_ONLY"),
        ];
        for &(ctrl, target_action) in direct_axes {
            if let Some((spec, _, _)) = lines
                .iter()
                .find(|(_, play, _)| play.iter().any(|a| a == target_action))
            {
                keys[control_index(ctrl)] = *spec;
            }
        }

        // Right stick always remains Mouse in native KB/M mode.
        for ctrl in [
            PadControl::RightStickUp,
            PadControl::RightStickDown,
            PadControl::RightStickLeft,
            PadControl::RightStickRight,
        ] {
            keys[control_index(ctrl)] = KeySpec::plain(MOUSE_MOVES);
        }

        // Weighted action scoring per console pad button.
        let button_sources: &[(PadControl, &str)] = &[
            (PadControl::A, "A"),
            (PadControl::B, "B"),
            (PadControl::X, "X"),
            (PadControl::Y, "Y"),
            (PadControl::LeftShoulder, "LB"),
            (PadControl::RightShoulder, "RB"),
            (PadControl::LeftTrigger, "LT"),
            (PadControl::RightTrigger, "RT"),
            (PadControl::LeftStick, "L3"),
            (PadControl::RightStick, "R3"),
            (PadControl::Up, "DUp"),
            (PadControl::Down, "DDown"),
            (PadControl::Left, "DLeft"),
            (PadControl::Right, "DRight"),
            (PadControl::Menu, "Menu"),
            (PadControl::View, "View"),
        ];

        for &(ctrl, source_name) in button_sources {
            let best = if context == Context::Vehicle {
                // As in menus: keep the gameplay key where one of its vehicle actions presses
                // this button too, otherwise the key whose vehicle actions press it most.
                let play = best_key_for_source(&lines, &action_pad, source_name);
                let veh_hits = |spec: &KeySpec| {
                    lines
                        .iter()
                        .filter(|(s, _, _)| s == spec)
                        .flat_map(|(_, play, _)| play.iter())
                        .filter(|a| a.starts_with("INPUT_VEH_"))
                        .filter(|a| {
                            action_pad
                                .get(a.as_str())
                                .is_some_and(|&(src, _)| src == source_name)
                        })
                        .count()
                };
                if play.is_some_and(|spec| veh_hits(&spec) > 0) {
                    play
                } else {
                    lines
                        .iter()
                        .map(|(spec, _, _)| (veh_hits(spec), *spec))
                        .filter(|&(hits, _)| hits > 0)
                        .fold(None::<(usize, KeySpec)>, |best, cand| match best {
                            Some(b) if b.0 >= cand.0 => Some(b),
                            _ => Some(cand),
                        })
                        .map(|(_, spec)| spec)
                        .or(play)
                }
            } else if context == Context::Menu {
                // Keep the gameplay hint where its key also presses this button in menus (C
                // stays C for R3, though Ctrl has more R3 menu actions); change it only where
                // it would be wrong (Ctrl for Back, Q for next tab).
                let play = best_key_for_source(&lines, &action_pad, source_name);
                let play_works_in_menus = play.is_some_and(|spec| {
                    lines.iter().any(|(s, _, menu)| {
                        *s == spec
                            && menu.iter().any(|a| {
                                action_pad
                                    .get(a.as_str())
                                    .is_some_and(|&(src, _)| src == source_name)
                            })
                    })
                });
                if play_works_in_menus {
                    play
                } else {
                    best_menu_key_for_source(&lines, &action_pad, source_name).or(play)
                }
            } else {
                best_key_for_source(&lines, &action_pad, source_name)
            };
            if let Some(best) = best {
                keys[control_index(ctrl)] = best;
            }
        }

        // Explicit `# @prompt` overrides win last.
        for (ctrl, spec) in overrides {
            keys[control_index(ctrl)] = spec;
        }

        Self::from_array(keys)
    }

    /// Derives prompt bindings from legacy `keys.txt` (`[walk]` section).
    #[must_use]
    pub fn from_keys_txt(text: &str) -> Self {
        let mut keys = Self::defaults(false).keys;
        let mut section = String::new();
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
                continue;
            }
            if section != "walk" {
                continue;
            }
            let Some((lhs, rhs)) = line.split_once('=') else {
                continue;
            };
            let Some(ctrl) = parse_pad_control(lhs.trim()) else {
                continue;
            };
            if let Some(first_key) = rhs.split(',').filter_map(KeySpec::parse).next() {
                keys[control_index(ctrl)] = first_key;
            }
        }
        Self::from_array(keys)
    }
}

fn action_weight(action: &str) -> u32 {
    if action.starts_with("INPUT_CONTEXT") {
        12
    } else if matches!(
        action,
        "INPUT_JUMP"
            | "INPUT_SPRINT"
            | "INPUT_DUCK"
            | "INPUT_ENTER"
            | "INPUT_RELOAD"
            | "INPUT_ATTACK"
            | "INPUT_AIM"
            | "INPUT_COVER"
            | "INPUT_OPEN_WHEEL_MENU"
            | "INPUT_FRONTEND_PAUSE"
            | "INPUT_MAP"
            | "INPUT_PHONE"
            | "INPUT_LOOK_BEHIND"
    ) {
        8
    } else if action.starts_with("INPUT_SCRIPT_") {
        4
    } else if action.starts_with("INPUT_VEH_")
        || action.starts_with("INPUT_PARACHUTE_")
        || action.starts_with("INPUT_MINIGAME_")
        || action.starts_with("INPUT_SHOP_")
        || action.starts_with("INPUT_FRONTEND_")
        || action.starts_with("INPUT_GAME_MENU_")
        || action.starts_with("INPUT_MAP_MENU_")
        || action.starts_with("INPUT_CINEMATIC_")
    {
        1
    } else {
        2
    }
}

fn best_key_for_source(
    lines: &[(KeySpec, Vec<String>, Vec<String>)],
    action_pad: &HashMap<&str, (&str, u8)>,
    source_name: &str,
) -> Option<KeySpec> {
    let mut best: Option<(u32, KeySpec)> = None;
    for (spec, play, menu) in lines {
        let mut score = 0u32;
        for a in play {
            if let Some(&(src, _)) = action_pad.get(a.as_str())
                && src == source_name
            {
                score = score.saturating_add(action_weight(a));
            }
        }
        // If no play action matched, allow menu actions at low weight so View/Menu/Cancel resolve.
        if score == 0 {
            for a in menu {
                if let Some(&(src, _)) = action_pad.get(a.as_str())
                    && src == source_name
                {
                    score = score.saturating_add(1);
                }
            }
        }
        if score > 0 && best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, *spec));
        }
    }
    best.map(|(_, spec)| spec)
}

/// The key whose menu actions press `source_name` most; ties go to the dedicated menu keys
/// (Esc, Enter, Backspace, Space), then to keyboard keys over mouse buttons, then to file order.
fn best_menu_key_for_source(
    lines: &[(KeySpec, Vec<String>, Vec<String>)],
    action_pad: &HashMap<&str, (&str, u8)>,
    source_name: &str,
) -> Option<KeySpec> {
    use victory_core::pad::{VK_BACK, VK_ESCAPE, VK_RETURN, VK_SPACE};
    let mut best: Option<(u32, KeySpec)> = None;
    for (spec, play, menu) in lines {
        let hits = menu
            .iter()
            .filter(|a| {
                action_pad
                    .get(a.as_str())
                    .is_some_and(|&(src, _)| src == source_name)
            })
            .count() as u32;
        if hits == 0 {
            continue;
        }
        let dedicated = matches!(spec.key, VK_ESCAPE | VK_RETURN | VK_BACK | VK_SPACE)
            && spec.modifiers.is_empty();
        let keyboard = spec.key > 0x06 && spec.key < 0xF0;
        // A key with no gameplay action is a menu key through and through (Backspace = Back,
        // where Esc is also Pause): it wins a tie over a key that does something else too.
        let menu_only = play.is_empty();
        let score =
            hits * 8 + u32::from(dedicated) * 4 + u32::from(menu_only) * 2 + u32::from(keyboard);
        if best.is_none_or(|(b, _)| score > b) {
            best = Some((score, *spec));
        }
    }
    best.map(|(_, spec)| spec)
}

/// Which screen a binding set is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Play,
    Menu,
    Vehicle,
}

fn control_index(control: PadControl) -> usize {
    PadControl::ALL
        .iter()
        .position(|&c| c == control)
        .unwrap_or(0)
}

fn parse_pad_control(name: &str) -> Option<PadControl> {
    use PadControl as C;
    Some(match name.trim().to_ascii_uppercase().as_str() {
        "MENU" | "START" => C::Menu,
        "VIEW" | "BACK" | "SELECT" => C::View,
        "A" => C::A,
        "B" => C::B,
        "X" => C::X,
        "Y" => C::Y,
        "UP" | "DUP" => C::Up,
        "DOWN" | "DDOWN" => C::Down,
        "LEFT" | "DLEFT" => C::Left,
        "RIGHT" | "DRIGHT" => C::Right,
        "LB" | "LEFTSHOULDER" => C::LeftShoulder,
        "RB" | "RIGHTSHOULDER" => C::RightShoulder,
        "L3" | "LS" | "LSB" | "LEFTSTICK" => C::LeftStick,
        "R3" | "RS" | "RSB" | "RIGHTSTICK" => C::RightStick,
        "LT" | "LEFTTRIGGER" => C::LeftTrigger,
        "RT" | "RIGHTTRIGGER" => C::RightTrigger,
        "MOVE_UP" | "LSUP" | "LEFTSTICKUP" => C::LeftStickUp,
        "MOVE_DOWN" | "LSDOWN" | "LEFTSTICKDOWN" => C::LeftStickDown,
        "MOVE_LEFT" | "LSLEFT" | "LEFTSTICKLEFT" => C::LeftStickLeft,
        "MOVE_RIGHT" | "LSRIGHT" | "LEFTSTICKRIGHT" => C::LeftStickRight,
        "LOOK_UP" | "RSUP" | "RIGHTSTICKUP" => C::RightStickUp,
        "LOOK_DOWN" | "RSDOWN" | "RIGHTSTICKDOWN" => C::RightStickDown,
        "LOOK_LEFT" | "RSLEFT" | "RIGHTSTICKLEFT" => C::RightStickLeft,
        "LOOK_RIGHT" | "RSRIGHT" | "RIGHTSTICKRIGHT" => C::RightStickRight,
        _ => return None,
    })
}

struct LiveBindings {
    data_dir: Option<PathBuf>,
    looked: Option<Instant>,
    source: Option<(PathBuf, Option<SystemTime>)>,
    current: PromptBindings,
    /// Menu-screen bindings ([`PromptBindings::from_native_keys_menu`]); legacy keys.txt: same.
    menu: PromptBindings,
    /// In-vehicle bindings ([`PromptBindings::from_native_keys_vehicle`]); legacy: same.
    vehicle: PromptBindings,
}

static LIVE: Mutex<Option<LiveBindings>> = Mutex::new(None);

/// Configures the data directory used to locate `native-keys.txt` / `keys.txt`, and lets the
/// native relay's prompt contract follow these glyphs ([`glyph_actions`]).
pub fn set_data_dir(dir: PathBuf) {
    victory_loader::keyboard_events::set_glyph_actions(glyph_actions);
    let mut guard = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
    *guard = Some(LiveBindings {
        data_dir: Some(dir),
        looked: None,
        source: None,
        current: PromptBindings::defaults(true),
        menu: PromptBindings::defaults(true),
        vehicle: PromptBindings::defaults(true),
    });
}

fn resolve_binding_file(data_dir: Option<&Path>) -> Option<(PathBuf, bool)> {
    if let Some(env_path) = std::env::var_os("VICTORY_NATIVE_KEYS").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some((p, true));
        }
    }
    let dir = data_dir.map(Path::to_path_buf).or_else(|| {
        std::env::var_os("VICTORY_DATA_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    });
    if let Some(dir) = dir {
        let native = dir.join("native-keys.txt");
        if native.is_file() {
            return Some((native, true));
        }
        let legacy = dir.join("keys.txt");
        if legacy.is_file() {
            return Some((legacy, false));
        }
    }
    None
}

/// Returns the current live prompt bindings, re-reading `native-keys.txt` or
/// `keys.txt` at most once per second if its modification timestamp changed.
#[must_use]
pub fn current() -> PromptBindings {
    let mut guard = LIVE.lock().unwrap_or_else(PoisonError::into_inner);
    let state = guard.get_or_insert_with(|| LiveBindings {
        data_dir: None,
        looked: None,
        source: None,
        current: PromptBindings::defaults(true),
        menu: PromptBindings::defaults(true),
        vehicle: PromptBindings::defaults(true),
    });
    let now = Instant::now();
    if state
        .looked
        .is_some_and(|t| now.duration_since(t) < Duration::from_secs(1))
    {
        return state.current.clone();
    }
    state.looked = Some(now);
    let Some((path, is_native)) = resolve_binding_file(state.data_dir.as_deref()) else {
        return state.current.clone();
    };
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if state
        .source
        .as_ref()
        .is_some_and(|(p, t)| *p == path && *t == mtime)
    {
        return state.current.clone();
    }
    if let Ok(text) = std::fs::read_to_string(&path) {
        let (parsed, menu, vehicle) = if is_native {
            (
                PromptBindings::from_native_keys(&text),
                PromptBindings::from_native_keys_menu(&text),
                PromptBindings::from_native_keys_vehicle(&text),
            )
        } else {
            let legacy = PromptBindings::from_keys_txt(&text);
            (legacy.clone(), legacy.clone(), legacy)
        };
        state.source = Some((path, mtime));
        state.current = parsed;
        state.menu = menu;
        state.vehicle = vehicle;
    }
    state.current.clone()
}

/// The pad source name (as [`BINDINGS`] writes it) of each button control.
fn source_name(control: PadControl) -> Option<&'static str> {
    Some(match control {
        PadControl::A => "A",
        PadControl::B => "B",
        PadControl::X => "X",
        PadControl::Y => "Y",
        PadControl::LeftShoulder => "LB",
        PadControl::RightShoulder => "RB",
        PadControl::LeftTrigger => "LT",
        PadControl::RightTrigger => "RT",
        PadControl::LeftStick => "L3",
        PadControl::RightStick => "R3",
        PadControl::Up => "DUp",
        PadControl::Down => "DDown",
        PadControl::Left => "DLeft",
        PadControl::Right => "DRight",
        PadControl::Menu => "Menu",
        PadControl::View => "View",
        _ => return None,
    })
}

/// For the native relay: the ids of the actions bound to the button(s) whose glyph shows this
/// key now (`key` as the title's keyboard device has it: mouse buttons as F13-F17).
fn glyph_actions(mods: u8, key: u32) -> Option<Vec<u32>> {
    let vk = match key {
        0x7c => victory_core::pad::VK_LBUTTON,
        0x7d => victory_core::pad::VK_RBUTTON,
        0x7e => victory_core::pad::VK_MBUTTON,
        0x7f => victory_core::pad::VK_XBUTTON1,
        0x80 => victory_core::pad::VK_XBUTTON2,
        k => u8::try_from(k).ok()?,
    };
    Some(glyph_actions_in(
        &current_for_context(),
        victory_core::pad::KeySpec::combo(victory_core::pad::Modifiers(mods), vk),
    ))
}

fn glyph_actions_in(bindings: &PromptBindings, spec: KeySpec) -> Vec<u32> {
    let sources: Vec<&str> = PadControl::ALL
        .iter()
        .filter(|&&c| bindings.key_of(c) == spec)
        .filter_map(|&c| source_name(c))
        .collect();
    BINDINGS
        .iter()
        .filter(|(_, src, _)| sources.contains(src))
        .map(|(action, _, _)| victory_loader::keyboard_events::joaat(action))
        .collect()
}

/// The bindings for the screen the title is loading prompts for now: the menu set while a
/// menu is open (native KB/M tells; see `keyboard_events::IN_MENU`), the gameplay set otherwise.
#[must_use]
pub fn current_for_context() -> PromptBindings {
    use std::sync::atomic::Ordering::Relaxed;
    use victory_loader::keyboard_events::{IN_MENU, IN_VEHICLE};
    let play = current();
    let (menu, vehicle) = (IN_MENU.load(Relaxed), IN_VEHICLE.load(Relaxed));
    if !menu && !vehicle {
        return play;
    }
    LIVE.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map_or(play, |l| {
            if menu {
                l.menu.clone()
            } else {
                l.vehicle.clone()
            }
        })
}

#[cfg(test)]
mod tests {
    use victory_core::pad::{
        Modifiers, VK_ESCAPE, VK_LBUTTON, VK_LSHIFT, VK_RBUTTON, VK_SPACE, VK_TAB,
    };

    use super::*;

    #[test]
    fn menu_prompts_show_the_menu_keys_not_the_gameplay_keys() {
        let text = "Mouse4 = INPUT_VEH_SELECT_NEXT_WEAPON, INPUT_OPEN_WHEEL_MENU | INPUT_MAP_MENU_CANCEL, INPUT_GAME_MENU_CANCEL, INPUT_FRONTEND_CANCEL
Tab = INPUT_VEH_SELECT_NEXT_WEAPON, INPUT_OPEN_WHEEL_MENU | INPUT_MAP_MENU_EXTRA_OPTION, INPUT_GAME_MENU_EXTRA_OPTION, INPUT_FRONTEND_Y
E = INPUT_VEH_HORN, INPUT_CONTEXT | INPUT_GAME_MENU_TAB_RIGHT, INPUT_FRONTEND_RB
Q = INPUT_VEH_NEXT_RADIO, INPUT_COVER | INPUT_GAME_MENU_TAB_LEFT, INPUT_FRONTEND_LB
RightClick = INPUT_AIM | INPUT_MAP_MENU_CANCEL, INPUT_GAME_MENU_CANCEL, INPUT_FRONTEND_CANCEL
Space = INPUT_JUMP | INPUT_MAP_MENU_ACCEPT, INPUT_GAME_MENU_ACCEPT, INPUT_FRONTEND_ACCEPT
Esc = INPUT_FRONTEND_PAUSE | INPUT_MAP_MENU_CANCEL, INPUT_GAME_MENU_CANCEL, INPUT_FRONTEND_CANCEL
Backspace =  | INPUT_MAP_MENU_CANCEL, INPUT_GAME_MENU_CANCEL, INPUT_FRONTEND_CANCEL
Ctrl = INPUT_DUCK | INPUT_MAP_MENU_RS, INPUT_GAME_MENU_RS, INPUT_FRONTEND_RS
C = INPUT_LOOK_BEHIND | INPUT_FRONTEND_RS
";
        let play = PromptBindings::from_native_keys(text);
        let menu = PromptBindings::from_native_keys_menu(text);
        // Gameplay: RB = cover (Q).
        assert_eq!(play.key_of(PadControl::RightShoulder), KeySpec::plain(b'Q'));
        // Menus: tab right is E, tab left is Q, back is Backspace (menu-only), accept is Space.
        assert_eq!(menu.key_of(PadControl::RightShoulder), KeySpec::plain(b'E'));
        assert_eq!(menu.key_of(PadControl::LeftShoulder), KeySpec::plain(b'Q'));
        assert_eq!(
            menu.key_of(PadControl::B),
            KeySpec::plain(victory_core::pad::VK_BACK)
        );
        assert_eq!(menu.key_of(PadControl::A), KeySpec::plain(VK_SPACE));
        // R3: C on foot (look behind) also presses R3 in menus, so it stays C (not Ctrl, which
        // has more R3 menu actions); Back is no longer Ctrl.
        assert_eq!(play.key_of(PadControl::RightStick), KeySpec::plain(b'C'));
        assert_eq!(menu.key_of(PadControl::RightStick), KeySpec::plain(b'C'));
        assert_ne!(
            menu.key_of(PadControl::B),
            KeySpec::plain(victory_core::pad::VK_LCONTROL)
        );
        assert_ne!(play.fingerprint, menu.fingerprint);
    }

    #[test]
    fn vehicle_prompts_show_the_keys_that_press_the_button_in_a_vehicle() {
        let text =
            "Mouse4 = INPUT_VEH_SELECT_NEXT_WEAPON, INPUT_OPEN_WHEEL_MENU | INPUT_FRONTEND_CANCEL
Q = INPUT_VEH_NEXT_RADIO, INPUT_COVER | INPUT_GAME_MENU_TAB_LEFT, INPUT_FRONTEND_LB
LeftClick = INPUT_VEH_CAR_ATTACK, INPUT_VEH_ATTACK, INPUT_ATTACK | INPUT_FRONTEND_ACCEPT
RightClick = INPUT_VEH_CAR_AIM, INPUT_VEH_AIM, INPUT_AIM | INPUT_FRONTEND_CANCEL
Space = INPUT_VEH_HANDBRAKE, INPUT_JUMP | INPUT_FRONTEND_ACCEPT
";
        let play = PromptBindings::from_native_keys(text);
        let veh = PromptBindings::from_native_keys_vehicle(text);
        // On foot: LB = weapon wheel (Mouse4), RB = cover (Q).
        assert_eq!(
            play.key_of(PadControl::LeftShoulder),
            KeySpec::plain(victory_core::pad::VK_XBUTTON1)
        );
        assert_eq!(play.key_of(PadControl::RightShoulder), KeySpec::plain(b'Q'));
        // In a vehicle: LB = vehicle aim (Right Click), RB = vehicle attack (Left Click).
        assert_eq!(
            veh.key_of(PadControl::LeftShoulder),
            KeySpec::plain(victory_core::pad::VK_RBUTTON)
        );
        assert_eq!(
            veh.key_of(PadControl::RightShoulder),
            KeySpec::plain(victory_core::pad::VK_LBUTTON)
        );
    }

    #[test]
    fn the_contract_only_presses_the_button_whose_glyph_shows_the_key() {
        let text = "RightClick = INPUT_VEH_CAR_AIM, INPUT_AIM | INPUT_FRONTEND_CANCEL
G = INPUT_DETONATE, INPUT_QUICK_USE_ITEM | INPUT_GAME_MENU_EXTRA_OPTION
E = INPUT_VEH_HORN, INPUT_CONTEXT | INPUT_GAME_MENU_TAB_RIGHT, INPUT_FRONTEND_RB
";
        let play = PromptBindings::from_native_keys(text);
        let j = victory_loader::keyboard_events::joaat;
        // Right Click is LT's glyph: INPUT_AIM (LT) is allowed.
        let rc = glyph_actions_in(&play, KeySpec::plain(victory_core::pad::VK_RBUTTON));
        assert!(rc.contains(&j("INPUT_AIM")));
        // D-pad Right's glyph is E (context), not G: G may not press D-pad Right by contract.
        let g = glyph_actions_in(&play, KeySpec::plain(b'G'));
        assert!(!g.contains(&j("INPUT_DETONATE")));
    }

    #[test]
    fn native_keys_derive_expected_controls_and_respect_rebinds_and_combos() {
        let text = "\
W = INPUT_MOVE_UP_ONLY
S = INPUT_MOVE_DOWN_ONLY
A = INPUT_MOVE_LEFT_ONLY
D = INPUT_MOVE_RIGHT_ONLY
Space = INPUT_JUMP | INPUT_FRONTEND_ACCEPT
Shift = INPUT_SPRINT
LeftClick = INPUT_ATTACK
RightClick = INPUT_AIM
Tab = INPUT_OPEN_WHEEL_MENU
Q = INPUT_COVER
R = INPUT_RELOAD
Ctrl+E = INPUT_CONTEXT
F = INPUT_ENTER
Esc = INPUT_FRONTEND_PAUSE | INPUT_FRONTEND_CANCEL
";
        let b = PromptBindings::from_native_keys(text);
        assert_eq!(b.key_of(PadControl::LeftStickUp), KeySpec::plain(b'W'));
        assert_eq!(b.key_of(PadControl::A), KeySpec::plain(VK_SPACE));
        assert_eq!(b.key_of(PadControl::LeftStick), KeySpec::plain(VK_LSHIFT));
        assert_eq!(
            b.key_of(PadControl::RightTrigger),
            KeySpec::plain(VK_LBUTTON)
        );
        assert_eq!(
            b.key_of(PadControl::LeftTrigger),
            KeySpec::plain(VK_RBUTTON)
        );
        assert_eq!(b.key_of(PadControl::LeftShoulder), KeySpec::plain(VK_TAB));
        assert_eq!(b.key_of(PadControl::RightShoulder), KeySpec::plain(b'Q'));
        assert_eq!(b.key_of(PadControl::X), KeySpec::plain(b'R'));
        assert_eq!(b.key_of(PadControl::Y), KeySpec::plain(b'F'));
        assert_eq!(b.key_of(PadControl::Menu), KeySpec::plain(VK_ESCAPE));
        // Modifier combination propagates to the D-pad right prompt!
        assert_eq!(
            b.key_of(PadControl::Right),
            KeySpec::combo(Modifiers::CTRL, b'E')
        );
        // Rebinding Jump changes A and changes the fingerprint.
        let b2 =
            PromptBindings::from_native_keys(&text.replace("Space = INPUT_JUMP", "G = INPUT_JUMP"));
        assert_eq!(b2.key_of(PadControl::A), KeySpec::plain(b'G'));
        assert_ne!(b.fingerprint, b2.fingerprint);
    }

    #[test]
    fn explicit_prompt_override_takes_precedence() {
        let text = "# @prompt LB = Alt+F4\nTab = INPUT_OPEN_WHEEL_MENU\n";
        let b = PromptBindings::from_native_keys(text);
        assert_eq!(
            b.key_of(PadControl::LeftShoulder),
            KeySpec::combo(Modifiers::ALT, victory_core::pad::VK_F4)
        );
    }
}
