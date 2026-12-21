use eframe::egui;
use std::{
    env,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

static CANCELLED: AtomicBool = AtomicBool::new(false);
pub fn reset() {
    CANCELLED.store(false, Ordering::Relaxed);
}
pub fn observe(stderr: &[u8]) {
    let text = String::from_utf8_lossy(stderr);
    if text.contains("could not read Username")
        || text.contains("could not read Password")
        || text.contains("Authentication failed")
    {
        CANCELLED.store(true, Ordering::Relaxed);
    }
}

thread_local! {static SILENT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub fn background() {
    SILENT.set(true)
}
pub fn configure(command: &mut Command) {
    if SILENT.get() {
        command
            .env("GIT_ASKPASS", "")
            .env("SSH_ASKPASS_REQUIRE", "never")
            .env("GCM_INTERACTIVE", "never")
            .env("GH_PROMPT_DISABLED", "1");
        return;
    }
    if CANCELLED.load(Ordering::Relaxed)
        || env::var_os("GIT_ASKPASS").is_some()
        || env::var_os("SSH_ASKPASS").is_some()
    {
        return;
    }
    if let Ok(path) = env::current_exe() {
        command
            .env("GIT_ASKPASS", path)
            .env("DASHBOARD_ASKPASS", "1")
            .env("LC_ALL", "C");
    }
}

fn token_prompt(prompt: &str) -> Option<bool> {
    let (kind, url) = prompt.trim().trim_end_matches(':').split_once(" for ")?;
    let authority = url
        .strip_prefix("'https://")?
        .strip_suffix('\'')?
        .split('/')
        .next()?;
    if authority.rsplit('@').next() != Some("github.com") {
        return None;
    }
    match kind {
        "Username" => Some(false),
        "Password" => Some(true),
        _ => None,
    }
}

struct Prompt {
    token: bool,
    value: String,
    focus: bool,
}
impl eframe::App for Prompt {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Sign in to github.com");
            ui.add_space(8.);
            if self.token {
                ui.label("Enter a GitHub personal access token for this repository.");
                ui.hyperlink_to(
                    "Manage GitHub tokens",
                    "https://github.com/settings/personal-access-tokens",
                );
            } else {
                ui.label("Enter your GitHub username.");
            }
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.value)
                    .password(self.token)
                    .desired_width(f32::INFINITY),
            );
            if self.focus {
                field.request_focus();
                self.focus = false;
            }
            ui.label("Git may save your login using its configured credential helper.");
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    std::process::exit(1)
                }
                let valid =
                    !self.value.trim().is_empty() && !self.value.contains(['\r', '\n', '\0']);
                if valid
                    && (ui.input(|i| i.key_pressed(egui::Key::Enter))
                        || ui.button("Continue").clicked())
                {
                    use std::io::Write;
                    let mut out = std::io::stdout().lock();
                    if writeln!(out, "{}", self.value.trim())
                        .and_then(|_| out.flush())
                        .is_ok()
                    {
                        std::process::exit(0)
                    }
                    std::process::exit(1)
                }
            });
        });
    }
}
pub fn dispatch() {
    if env::var_os("DASHBOARD_ASKPASS").is_none() {
        return;
    }
    let Some(token) = env::args().nth(1).and_then(|s| token_prompt(&s)) else {
        std::process::exit(1)
    };
    let _ = eframe::run_native(
        "Ilmek · GitHub",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_icon(crate::tray::icon())
                .with_inner_size([440., 230.])
                .with_always_on_top(),
            ..Default::default()
        },
        Box::new(move |_| {
            Ok(Box::new(Prompt {
                token,
                value: String::new(),
                focus: true,
            }))
        }),
    );
    std::process::exit(1)
}

#[test]
fn github_prompts_only() {
    assert_eq!(
        token_prompt("Username for 'https://github.com': "),
        Some(false)
    );
    assert_eq!(
        token_prompt("Password for 'https://user@github.com/org/project.git': "),
        Some(true)
    );
    assert_eq!(
        token_prompt("Password for 'https://github.com@other.test': "),
        None
    );
    assert_eq!(token_prompt("Password for 'http://github.com': "), None);
}
