use super::*;
use egui::{Key, Modifiers};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Find,
    Refresh,
    Actions,
    Preferences,
    Back,
}
use Action::*;

const ALL: [Action; 5] = [Find, Refresh, Actions, Preferences, Back];

#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct Binding {
    key: String,
    command: bool,
    #[serde(default)]
    mac_ctrl: bool,
    alt: bool,
    shift: bool,
}

impl Binding {
    fn new(key: Key, mods: Modifiers) -> Self {
        Self {
            key: key.name().into(),
            command: mods.command || (mods.ctrl && !cfg!(target_os = "macos")),
            mac_ctrl: mods.ctrl && cfg!(target_os = "macos"),
            alt: mods.alt,
            shift: mods.shift,
        }
    }
    fn valid(&self) -> bool {
        let Some(key) = Key::from_name(&self.key) else {
            return false;
        };
        key.name() == self.key
            && (!self.mac_ctrl || cfg!(target_os = "macos"))
            && (self.command
                || self.mac_ctrl
                || self.alt
                || key == Key::Escape
                || (Key::F1 as usize..=Key::F35 as usize).contains(&(key as usize)))
    }
    fn label(&self) -> String {
        let mut parts = vec![];
        if self.mac_ctrl {
            parts.push("Ctrl");
        }
        if self.command {
            parts.push(if cfg!(target_os = "macos") {
                "Cmd"
            } else {
                "Ctrl"
            });
        }
        if self.alt {
            parts.push(if cfg!(target_os = "macos") {
                "Option"
            } else {
                "Alt"
            });
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(Key::from_name(&self.key).unwrap().symbol_or_name());
        parts.join(" + ")
    }
}

impl Action {
    fn description(self) -> (&'static str, &'static str, Key) {
        match self {
            Find => ("find", "Find a repository", Key::F),
            Refresh => ("refresh", "Rescan and fetch", Key::R),
            Actions => ("actions", "Search Git actions", Key::K),
            Preferences => ("settings", "Open Settings", Key::Comma),
            Back => ("back", "Return to repositories", Key::Escape),
        }
    }
    fn binding(self, prefs: &desk::Prefs) -> Binding {
        let (id, _, key) = self.description();
        prefs
            .shortcuts
            .get(id)
            .filter(|b| b.valid())
            .cloned()
            .unwrap_or_else(|| {
                Binding::new(
                    key,
                    if self == Back {
                        Modifiers::NONE
                    } else {
                        Modifiers::COMMAND
                    },
                )
            })
    }
    pub fn label(self, prefs: &desk::Prefs) -> String {
        self.binding(prefs).label()
    }
    pub fn pressed(self, ctx: &egui::Context, prefs: &desk::Prefs) -> bool {
        let binding = self.binding(prefs);
        ctx.input(|input| {
            input.events.iter().any(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = event
                else {
                    return false;
                };
                key.name() == binding.key && Binding::new(*key, *modifiers) == binding
            })
        })
    }
    fn assign(self, prefs: &mut desk::Prefs, binding: Binding) -> Result<(), String> {
        if !binding.valid() {
            return Err("Include Ctrl / Cmd or Alt, or use a function key.".into());
        }
        if let Some(other) = ALL
            .into_iter()
            .find(|&a| a != self && a.binding(prefs) == binding)
        {
            return Err(format!(
                "Already assigned to {}. Try another combination.",
                other.description().1
            ));
        }
        prefs.shortcuts.insert(self.description().0.into(), binding);
        Ok(())
    }
}

#[derive(Default)]
pub struct Editor {
    recording: Option<Action>,
    message: String,
}

impl Dashboard {
    pub fn capture_shortcut(&mut self, ctx: &egui::Context) -> bool {
        let editor = &mut self.nav.shortcuts;
        if self.desk.page != "Shortcuts" {
            *editor = Editor::default();
            return false;
        }
        let Some(action) = editor.recording else {
            return false;
        };
        let event = ctx.input_mut(|input| {
            let event = input.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            });
            input
                .events
                .retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
            event
        });
        if let Some((key, mods)) = event {
            if key == Key::Escape && mods.is_none() {
                *editor = Editor::default();
            } else if let Err(message) =
                action.assign(&mut self.settings.prefs, Binding::new(key, mods))
            {
                editor.message = message;
            } else {
                *editor = Editor::default();
                self.persist();
            }
        }
        true
    }
    pub fn shortcut_settings(&mut self, ui: &mut egui::Ui) {
        let editor = &mut self.nav.shortcuts;
        for action in ALL {
            let recording = editor.recording == Some(action);
            ui.push_id(action.description().0, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add_sized([175., 26.], egui::Label::new(action.description().1));
                    let label = if recording {
                        "Cancel".into()
                    } else {
                        action.label(&self.settings.prefs)
                    };
                    if ui
                        .add_sized([132., 26.], egui::Button::new(label).selected(recording))
                        .clicked()
                    {
                        editor.recording = if recording { None } else { Some(action) };
                        editor.message.clear();
                    }
                });
                if recording {
                    if editor.message.is_empty() {
                        ui.weak("Press a combination or function key. Esc cancels.");
                    } else {
                        ui.colored_label(ui.visuals().warn_fg_color, &editor.message);
                    }
                }
            });
        }
        ui.separator();
        if ui
            .add_enabled(
                !self.settings.prefs.shortcuts.is_empty(),
                egui::Button::new("Restore default shortcuts"),
            )
            .clicked()
        {
            self.settings.prefs.shortcuts.clear();
            *editor = Editor::default();
            self.persist();
        }
        ui.weak("Shift + click selects a range of checkboxes. Right-click a repository name for quick actions.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_defaults_conflicts_and_round_trip() {
        let mut prefs: desk::Prefs = serde_json::from_str("{}").unwrap();
        assert!(Find.binding(&prefs) == Binding::new(Key::F, Modifiers::COMMAND));
        assert!(Find
            .assign(&mut prefs, Refresh.binding(&desk::Prefs::default()))
            .is_err());
        assert!(Find
            .assign(&mut prefs, Binding::new(Key::X, Modifiers::NONE))
            .is_err());
        Find.assign(&mut prefs, Binding::new(Key::F6, Modifiers::NONE))
            .unwrap();
        let loaded = serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(Find.label(&loaded), "F6");
        prefs.shortcuts.clear();
        assert!(Find.binding(&prefs).command);
    }
    #[test]
    fn shortcut_replacement_opens_settings_only_on_new_key() {
        let ctx = egui::Context::default();
        let mut app = Dashboard::default();
        Preferences
            .assign(
                &mut app.settings.prefs,
                Binding::new(Key::F6, Modifiers::NONE),
            )
            .unwrap();
        for (key, modifiers, expected) in [
            (Key::Comma, Modifiers::COMMAND, ""),
            (Key::F6, Modifiers::NONE, "Workspace"),
        ] {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| app.navigation(ctx, true));
            assert_eq!(app.desk.page, expected);
        }
    }
    #[test]
    fn shortcut_capture_prevents_navigation_and_checks_exact_modifiers() {
        let ctx = egui::Context::default();
        let mut app = Dashboard::default();
        app.desk.page = "Shortcuts".into();
        app.nav.shortcuts.recording = Some(Find);
        let raw = |modifiers| egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Comma,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        };
        let _ = ctx.run(raw(Modifiers::COMMAND), |ctx| app.navigation(ctx, true));
        assert_eq!(app.desk.page, "Shortcuts");
        assert!(!app.nav.shortcuts.message.is_empty());
        let _ = ctx.run(raw(Modifiers::COMMAND | Modifiers::SHIFT), |ctx| {
            assert!(!Preferences.pressed(ctx, &app.settings.prefs))
        });
    }
}
