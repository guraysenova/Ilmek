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

// GitHub API access and Git HTTPS authentication are separate. Append the
// CLI after existing helpers, only for this process and the exact HTTPS host.
// Git appends the credential operation (get/store/erase) to this fixed script.
fn github_helper(command: &mut Command, executable: &std::ffi::OsStr) {
    command.env("ILMEK_GH_HELPER", executable).args([
        "-c",
        r#"credential.https://github.com.helper=!"$ILMEK_GH_HELPER" auth git-credential"#,
    ]);
}

pub fn configure_git(command: &mut Command) {
    let cli = crate::tools::github_cli();
    if !cfg!(windows) || std::path::Path::new(cli.get_program()).is_absolute() {
        github_helper(command, cli.get_program());
    }
    configure(command);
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
fn github_helper_is_scoped_and_respects_existing_helpers() {
    use std::{fs, io::Write, process::Stdio};
    let root = env::temp_dir().join(format!("ilmek helper {}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let helper = root.join("mock gh");
    fs::write(&helper, b"#!/bin/sh\n[ \"$1 $2 $3\" = 'auth git-credential get' ] || exit 1\necho username=sample\necho password=dummy\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let lookup = |url: &str, existing: bool| {
        let mut cmd = crate::git(&root);
        cmd.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("empty.config"))
            .env_remove("GIT_CONFIG_PARAMETERS")
            .env("GIT_CONFIG_COUNT", "0")
            .env("GIT_ASKPASS", "")
            .env_remove("SSH_ASKPASS")
            .args(["-c", "credential.https://github.com.helper="]);
        if existing {
            cmd.args([
                "-c",
                "credential.helper=!echo username=existing; echo password=local; :",
            ]);
        }
        github_helper(&mut cmd, helper.as_os_str());
        let mut child = cmd
            .args(["credential", "fill"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "url={url}\n").unwrap();
        child.wait_with_output().unwrap()
    };
    let github = "https://github.com/example/sample.git";
    let result = lookup(github, false);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("username=sample"));
    assert!(String::from_utf8_lossy(&lookup(github, true).stdout).contains("username=existing"));
    for url in [
        "https://github.com.example.org/a",
        "http://github.com/a",
        "https://gitlab.com/a",
    ] {
        assert!(!lookup(url, false).status.success());
    }
    fs::remove_dir_all(root).unwrap();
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
