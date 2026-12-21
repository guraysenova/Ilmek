// Login registration belongs to the current OS account, never to imported settings.
use std::io;
#[cfg(not(windows))]
use std::path::PathBuf;
pub const FLAG: &str = "--start-in-tray";

#[cfg(not(windows))]
fn entry() -> io::Result<PathBuf> {
    #[cfg(target_os = "macos")]
    let path =
        dirs::home_dir().map(|p| p.join("Library/LaunchAgents/io.github.guraysenova.ilmek.plist"));
    #[cfg(target_os = "linux")]
    let path = dirs::config_dir().map(|p| p.join("autostart/ilmek.desktop"));
    path.ok_or_else(|| io::Error::other("Cannot find login folder"))
}

#[cfg(any(target_os = "macos", test))]
fn plist(path: &str) -> String {
    let path = path
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>io.github.guraysenova.ilmek</string>
<key>ProgramArguments</key><array><string>{path}</string><string>{FLAG}</string></array>
<key>LimitLoadToSessionType</key><string>Aqua</string>
<key>RunAtLoad</key><true/>
</dict></plist>
"#
    )
}

#[cfg(any(target_os = "linux", test))]
fn desktop(path: &str) -> String {
    let mut quoted = String::new();
    for c in path.chars() {
        match c {
            '\\' | '$' | '"' | '`' => quoted.push('\\'),
            '%' => quoted.push('%'),
            _ => (),
        }
        quoted.push(c);
    }
    let quoted = quoted.replace('\\', "\\\\");
    format!(
        "[Desktop Entry]\nType=Application\nName=Ilmek\nExec=\"{quoted}\" {FLAG}\nTerminal=false\n"
    )
}

#[cfg(not(windows))]
pub fn enabled() -> bool {
    entry().is_ok_and(|p| p.is_file())
}

#[cfg(not(windows))]
fn register(path: PathBuf, exe: Option<&str>) -> io::Result<()> {
    use std::fs;
    if let Some(exe) = exe {
        #[cfg(target_os = "macos")]
        let data = plist(exe);
        #[cfg(target_os = "linux")]
        let data = desktop(exe);
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, data)?;
        fs::rename(tmp, path)
    } else {
        match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

#[cfg(windows)]
fn registry(action: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("reg.exe");
    cmd.creation_flags(0x08000000).args([
        action,
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
        "/v",
        "Ilmek",
    ]);
    cmd
}
#[cfg(windows)]
pub fn enabled() -> bool {
    registry("query").output().is_ok_and(|r| r.status.success())
}

pub fn set(on: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let exe = exe
        .to_str()
        .filter(|s| !s.chars().any(char::is_control))
        .ok_or_else(|| io::Error::other("Unsupported executable path"))?;
    #[cfg(target_os = "macos")]
    if on && exe.contains("/AppTranslocation/") {
        return Err(io::Error::other(
            "Move Ilmek to Applications and reopen it first",
        ));
    }
    #[cfg(not(windows))]
    return register(entry()?, on.then_some(exe));
    #[cfg(windows)]
    {
        let mut cmd = registry(if on { "add" } else { "delete" });
        if on {
            cmd.args(["/t", "REG_SZ", "/d", &format!("\"{exe}\" {FLAG}")]);
        }
        let result = cmd.arg("/f").output()?;
        if !result.status.success() {
            return Err(io::Error::other(
                String::from_utf8_lossy(&result.stderr).into_owned(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arguments_are_separate_and_escaped() {
        let mac = plist("/A & B/<Dashboard>");
        assert!(mac.contains("/A &amp; B/&lt;Dashboard&gt;</string><string>--start-in-tray"));
        let linux = desktop("/Ilmek/100%/$app");
        assert!(linux.contains(r#"Exec="/Ilmek/100%%/\\$app" --start-in-tray"#));
    }
    #[cfg(not(windows))]
    #[test]
    fn toggle_in_temporary_folder() {
        let dir = std::env::temp_dir().join(format!("ilmek-login-{}", std::process::id()));
        let file = dir.join("entry");
        register(file.clone(), Some("/Applications/Ilmek")).unwrap();
        assert!(std::fs::read_to_string(&file).unwrap().contains(FLAG));
        register(file.clone(), None).unwrap();
        assert!(!file.exists());
        std::fs::remove_dir(dir).unwrap();
    }
}
