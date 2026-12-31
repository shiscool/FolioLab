use eframe::egui;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(crate) enum TranslateEngine {
    #[default]
    Google,
    Ai,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(crate) enum TranslateSplitLayout {
    #[default]
    SideBySide,
    TopBottom,
    SidebarOnly,
}

fn zero_schema() -> u8 {
    0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ReaderPrefs {
    #[serde(default = "zero_schema")]
    pub schema_version: u8,
    pub restore_workspace: bool,
    pub translate_engine: TranslateEngine,
    pub translate_split: TranslateSplitLayout,
    pub key_pan: String,
    pub key_select: String,
    pub key_highlight: String,
    pub key_underline: String,
    pub key_strikeout: String,
    pub key_area: String,
    pub key_note: String,
    pub key_copy: String,
    pub key_translate: String,
    pub key_ask_ai: String,
    pub key_explain: String,
    pub key_undo: String,
    pub key_redo: String,

    pub key_toggle_comments: String,
    pub key_toggle_community: String,
    pub key_quick_blog: String,
    pub key_quick_search: String,

    pub menu_copy: bool,
    pub menu_translate: bool,
    pub menu_ask_ai: bool,
    pub menu_explain: bool,
    pub menu_highlight: bool,
    pub menu_underline: bool,
    pub menu_strikeout: bool,
    pub menu_note: bool,
}

impl Default for ReaderPrefs {
    fn default() -> Self {
        Self {
            schema_version: 2,
            restore_workspace: true,
            translate_engine: TranslateEngine::Google,
            translate_split: TranslateSplitLayout::SideBySide,
            key_pan: "Ctrl+1".to_owned(),
            key_select: "Ctrl+2".to_owned(),
            key_highlight: "Ctrl+H".to_owned(),
            key_underline: "Ctrl+U".to_owned(),
            key_strikeout: "Ctrl+D".to_owned(),
            key_area: "Ctrl+R".to_owned(),
            key_note: "Ctrl+N".to_owned(),
            key_copy: "Ctrl+C".to_owned(),
            key_translate: "Ctrl+T".to_owned(),
            key_ask_ai: "Ctrl+Q".to_owned(),
            key_explain: "Ctrl+E".to_owned(),
            key_undo: "Ctrl+Z".to_owned(),
            key_redo: "Ctrl+Y".to_owned(),

            key_toggle_comments: "Alt+C".to_owned(),
            key_toggle_community: "Alt+P".to_owned(),
            key_quick_blog: "Alt+N".to_owned(),
            key_quick_search: "Ctrl+K".to_owned(),

            menu_copy: true,
            menu_translate: true,
            menu_ask_ai: true,
            menu_explain: true,
            menu_highlight: true,
            menu_underline: true,
            menu_strikeout: true,
            menu_note: true,
        }
    }
}

impl ReaderPrefs {
    // Explicit bindings from an older profile take precedence over new defaults.
    pub fn uses_pressed_key(&self, ctx: &egui::Context) -> bool {
        [
            &self.key_pan,
            &self.key_select,
            &self.key_highlight,
            &self.key_underline,
            &self.key_strikeout,
            &self.key_area,
            &self.key_note,
            &self.key_copy,
            &self.key_translate,
            &self.key_ask_ai,
            &self.key_explain,
            &self.key_undo,
            &self.key_redo,
        ]
        .iter()
        .any(|spec| shortcut_pressed(ctx, spec))
    }

    /// Migrate v1 single-key defaults to v2 Ctrl+ combo defaults while preserving menu toggles.
    pub fn migrate(mut self) -> Self {
        let looks_like_v1 = self.schema_version < 2
            || (self.key_pan == "1" && self.key_highlight == "H" && self.key_translate == "T");
        if looks_like_v1 {
            let mut upgraded = Self::default();
            upgraded.restore_workspace = self.restore_workspace;
            upgraded.translate_engine = self.translate_engine;
            upgraded.translate_split = self.translate_split;
            upgraded.menu_copy = self.menu_copy;
            upgraded.menu_translate = self.menu_translate;
            upgraded.menu_ask_ai = self.menu_ask_ai;
            upgraded.menu_explain = self.menu_explain;
            upgraded.menu_highlight = self.menu_highlight;
            upgraded.menu_underline = self.menu_underline;
            upgraded.menu_strikeout = self.menu_strikeout;
            upgraded.menu_note = self.menu_note;
            self = upgraded;
        }
        self
    }
}

pub(crate) fn shortcut_pressed(ctx: &egui::Context, spec: &str) -> bool {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut need_ctrl = false;
    let mut need_shift = false;
    let mut need_alt = false;
    let mut key_token = "";
    for part in trimmed.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        if part.eq_ignore_ascii_case("ctrl") || part.eq_ignore_ascii_case("cmd") {
            need_ctrl = true;
        } else if part.eq_ignore_ascii_case("shift") {
            need_shift = true;
        } else if part.eq_ignore_ascii_case("alt") {
            need_alt = true;
        } else {
            key_token = part;
        }
    }
    let Some(key) = parse_key(key_token) else {
        return false;
    };
    ctx.input(|i| {
        let matches_mods = |m: egui::Modifiers| {
            let ctrl_ok = if need_ctrl {
                m.ctrl || m.command
            } else {
                !m.ctrl && !m.command
            };
            let shift_ok = if need_shift { m.shift } else { !m.shift };
            let alt_ok = if need_alt { m.alt } else { !m.alt };
            ctrl_ok && shift_ok && alt_ok
        };
        if matches_mods(i.modifiers) && i.key_pressed(key) {
            return true;
        }
        i.events.iter().any(|ev| {
            matches!(
                ev,
                egui::Event::Key {
                    key: k,
                    pressed: true,
                    repeat: false,
                    modifiers: m,
                    ..
                } if *k == key && matches_mods(*m)
            )
        })
    })
}

fn parse_key(token: &str) -> Option<egui::Key> {
    let up = token.trim().to_ascii_uppercase();
    match up.as_str() {
        "A" => Some(egui::Key::A),
        "B" => Some(egui::Key::B),
        "C" => Some(egui::Key::C),
        "D" => Some(egui::Key::D),
        "E" => Some(egui::Key::E),
        "F" => Some(egui::Key::F),
        "G" => Some(egui::Key::G),
        "H" => Some(egui::Key::H),
        "I" => Some(egui::Key::I),
        "J" => Some(egui::Key::J),
        "K" => Some(egui::Key::K),
        "L" => Some(egui::Key::L),
        "M" => Some(egui::Key::M),
        "N" => Some(egui::Key::N),
        "O" => Some(egui::Key::O),
        "P" => Some(egui::Key::P),
        "Q" => Some(egui::Key::Q),
        "R" => Some(egui::Key::R),
        "S" => Some(egui::Key::S),
        "T" => Some(egui::Key::T),
        "U" => Some(egui::Key::U),
        "V" => Some(egui::Key::V),
        "W" => Some(egui::Key::W),
        "X" => Some(egui::Key::X),
        "Y" => Some(egui::Key::Y),
        "Z" => Some(egui::Key::Z),
        "0" => Some(egui::Key::Num0),
        "1" => Some(egui::Key::Num1),
        "2" => Some(egui::Key::Num2),
        "3" => Some(egui::Key::Num3),
        "4" => Some(egui::Key::Num4),
        "5" => Some(egui::Key::Num5),
        "6" => Some(egui::Key::Num6),
        "7" => Some(egui::Key::Num7),
        "8" => Some(egui::Key::Num8),
        "9" => Some(egui::Key::Num9),
        "F1" => Some(egui::Key::F1),
        "F2" => Some(egui::Key::F2),
        "F3" => Some(egui::Key::F3),
        "F4" => Some(egui::Key::F4),
        "F5" => Some(egui::Key::F5),
        "F6" => Some(egui::Key::F6),
        "F7" => Some(egui::Key::F7),
        "F8" => Some(egui::Key::F8),
        "F9" => Some(egui::Key::F9),
        "F10" => Some(egui::Key::F10),
        "F11" => Some(egui::Key::F11),
        "F12" => Some(egui::Key::F12),
        "SPACE" => Some(egui::Key::Space),
        "TAB" => Some(egui::Key::Tab),
        "ESC" | "ESCAPE" => Some(egui::Key::Escape),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_v1_single_key_prefs_to_v2_ctrl_combos_preserving_menu_and_translation_prefs() {
        let raw = r#"{
            "key_pan": "1",
            "key_highlight": "H",
            "key_translate": "T",
            "menu_explain": false,
            "translate_engine": "Ai",
            "translate_split": "TopBottom"
        }"#;
        let parsed: ReaderPrefs = serde_json::from_str(raw).unwrap();
        let migrated = parsed.migrate();
        assert_eq!(migrated.schema_version, 2);
        assert_eq!(migrated.key_pan, "Ctrl+1");
        assert_eq!(migrated.key_highlight, "Ctrl+H");
        assert_eq!(migrated.key_translate, "Ctrl+T");
        assert!(!migrated.menu_explain);
        assert_eq!(migrated.translate_engine, TranslateEngine::Ai);
        assert_eq!(migrated.translate_split, TranslateSplitLayout::TopBottom);
    }
}
