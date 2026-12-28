//! Explicit, local rendering only. Never invoked by inspection or thumbnails.
use super::*;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

type Output = (material::Library, Fields);
#[derive(Default)]
pub(super) struct Panel {
    job: Option<HistoryLoad<Output>>,
}

impl Panel {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        root: &Path,
        src: &Source,
        i: usize,
        asset: &mut Asset,
    ) -> bool {
        if !src.name().to_ascii_lowercase().ends_with(".sbsar")
            || asset.source_charge.is_none()
            || asset.bytes.is_empty()
            || asset.missing_object.is_some()
            || asset.bytes.starts_with(b"version https://git-lfs.")
        {
            return false;
        }
        let Some(exe) = std::env::var_os("ILMEK_SBSRENDER") else {
            return false;
        };
        let side = ["Before", "After"][i];
        if self.job.is_none() {
            ui.label(format!("{side} · External renderer runs with your account privileges. Only render trusted archives."));
            if !ui
                .button(format!("Render trusted archive · {side}"))
                .clicked()
            {
                return false;
            }
            self.job = Some(HistoryLoad::Idle);
        }
        if ui.button(format!("Dismiss render · {side}")).clicked() {
            self.job = None;
            return false;
        }
        let root = root.to_owned();
        let bytes = asset.bytes.clone();
        let charge = asset.source_charge.clone();
        let job = self.job.as_mut().unwrap();
        if job
            .request(ui, false, move |cancel| {
                let _hold = charge;
                render(&root, Path::new(&exe), &bytes, cancel)
            })
            .is_none()
        {
            return false;
        }
        let Some(HistoryLoad::Ready(Ok((library, fields)))) = self.job.take() else {
            return false;
        };
        asset.material = Some(library);
        asset.fields.remove("Preview issue");
        asset
            .fields
            .retain(|k, _| !k.starts_with("Resource · ") && !k.starts_with("Texture "));
        asset.fields.extend(fields);
        ui.ctx().request_repaint();
        true
    }
}

fn render(
    root: &Path,
    exe: &Path,
    bytes: &[u8],
    cancel: &dyn Fn() -> bool,
) -> Result<Output, String> {
    let invalid =
        "Configure ILMEK_SBSRENDER with an absolute path to sbsrender outside the checkout.";
    let name = if cfg!(windows) {
        "sbsrender.exe"
    } else {
        "sbsrender"
    };
    if !exe.is_absolute() || !exe.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(invalid.into());
    }
    let exe = exe.canonicalize().map_err(|_| invalid)?;
    if exe.file_name() != Some(name.as_ref())
        || exe.starts_with(root.canonicalize().map_err(|_| invalid)?)
    {
        return Err(invalid.into());
    }
    if cancel() || bytes.is_empty() || bytes.len() > 32 * 1024 * 1024 {
        return Err("Cancelled or archive exceeds 32 MiB.".into());
    }
    let io = "Cannot prepare private render directory.";
    let mut builder = tempfile::Builder::new();
    builder.prefix("ilmek-material-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir().map_err(|_| io)?;
    let path = dir.path();
    let out = path.join("maps");
    fs::create_dir(&out).map_err(|_| io)?;
    fs::write(path.join("input.sbsar"), bytes).map_err(|_| io)?;
    let mut cmd = Command::new(exe);
    cmd.env_clear();
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "SystemRoot",
        "TEMP",
        "TMP",
        "TMPDIR",
    ] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .current_dir(path)
        .args([
            "render",
            "--input",
            "input.sbsar",
            "--output-path",
            "maps",
            "--output-name",
            "map_{outputNodeName}",
            "--output-format",
            "png",
            "--set-value",
            "$outputsize@9,9",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Could not launch sbsrender.")?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => {
                return Err("sbsrender failed. Check the archive and local installation.".into())
            }
            Ok(None) if !cancel() && start.elapsed() < Duration::from_secs(20) => {
                std::thread::sleep(Duration::from_millis(40))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Render cancelled, failed or exceeded 20 seconds.".into());
            }
        }
    }
    if cancel() {
        return Err("Render cancelled.".into());
    }
    collect(path, &out)
}

fn collect(path: &Path, out: &Path) -> Result<Output, String> {
    let invalid = "Unexpected or oversized renderer output.";
    if !out.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(invalid.into());
    }
    let mut total = 0;
    for (i, item) in fs::read_dir(out).map_err(|_| invalid)?.enumerate() {
        let item = item.map_err(|_| invalid)?;
        if i >= 32 || !item.file_type().map_err(|_| invalid)?.is_file() {
            return Err(invalid.into());
        }
        let len = item.metadata().map_err(|_| invalid)?.len();
        if len > 4194304 {
            return Err(invalid.into());
        }
        total += len;
        if total > 32 * 1024 * 1024 {
            return Err(invalid.into());
        }
        let file = item
            .file_name()
            .into_string()
            .map_err(|_| invalid)?
            .to_ascii_lowercase();
        let id = file
            .strip_prefix("map_")
            .and_then(|s| s.strip_suffix(".png"))
            .ok_or(invalid)?;
        let suffix = match id.replace(['_', '-'], "").as_str() {
            "basecolor" | "diffuse" | "albedo" => "BaseColor",
            "normal" => "Normal",
            "roughness" => "Roughness",
            "metallic" | "metalness" => "Metallic",
            "height" => "Height",
            "emission" | "emissive" => "Emissive",
            "opacity" => "Opacity",
            _ => continue,
        };
        let dest = path.join(format!("preview_{suffix}.png"));
        if dest.try_exists().map_err(|_| invalid)? {
            return Err("Ambiguous material outputs.".into());
        }
        fs::rename(item.path(), dest).map_err(|_| invalid)?;
    }
    let mut fields = Fields::new();
    let lib = material::exports(path, &Source::Disk("preview.sbsar".into()), &mut fields)
        .ok_or("No usable BaseColor, Diffuse or Albedo output.")?;
    fields.insert(
        "Material source".into(),
        "Local sbsrender · default parameters".into(),
    );
    Ok((lib, fields))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_ambiguous_oversized_and_non_file_maps() {
        for case in 0..3 {
            let d = tempfile::tempdir().unwrap();
            let out = d.path().join("maps");
            fs::create_dir(&out).unwrap();
            image::RgbImage::new(2, 2)
                .save(out.join("map_basecolor.png"))
                .unwrap();
            let other = out.join("map_albedo.png");
            match case {
                0 => fs::write(other, b"duplicate").unwrap(),
                1 => fs::File::create(other).unwrap().set_len(4194305).unwrap(),
                _ => fs::create_dir(other).unwrap(),
            }
            assert!(collect(d.path(), &out).is_err());
        }
    }
    #[cfg(unix)]
    #[test]
    fn renders_snapshot_only_with_external_tool() {
        use std::os::unix::fs::PermissionsExt;
        let repo = tempfile::tempdir().unwrap();
        let tool = tempfile::tempdir().unwrap();
        let exe = tool.path().join("sbsrender");
        image::RgbImage::new(2, 2)
            .save(tool.path().join("sample.png"))
            .unwrap();
        fs::write(
            &exe,
            br#"#!/bin/sh
[ "$1" = render ] && [ "$3" = input.sbsar ] && [ "$(cat input.sbsar)" = snapshot ] || exit 1
cp "${0%/*}/sample.png" maps/map_base_color.png
"#,
        )
        .unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(render(tool.path(), &exe, b"snapshot", &|| false).is_err());
        assert!(render(repo.path(), &exe, b"snapshot", &|| true).is_err());
        let (_, fields) = render(repo.path(), &exe, b"snapshot", &|| false).unwrap();
        assert!(fields["Material source"].contains("sbsrender"));
        assert_eq!(fs::read_dir(repo.path()).unwrap().count(), 0);
    }
}
