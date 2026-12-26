use super::*;
fn analyse(file: &str, bytes: &[u8]) -> Asset {
    let mut a = Asset::default();
    a.bytes = bytes.into();
    a.plot = formats::analyse(
        Path::new("."),
        &Source::Disk(file.into()),
        bytes,
        &mut a.fields,
    );
    a
}
#[test]
fn relative_resources_preserve_revision() {
    for prefix in ["HEAD:", ":0:", ":2:"] {
        let s = Source::Blob(format!("{prefix}models/a.gltf"));
        assert!(
            matches!(s.related("../textures/a.png"),Some(Source::Blob(v)) if v==format!("{prefix}textures/a.png"))
        );
        for bad in [
            "../../secret",
            "../.git/config",
            "C:/a",
            "https://host/file",
            "/etc/passwd",
            "..\\test",
        ] {
            assert!(s.related(bad).is_none());
        }
    }
}
#[test]
fn verified_local_lfs() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let id = format!("{:x}", Sha256::digest(b"abc"));
    let data = format!("version https://git-lfs.github.com/spec/v1\noid sha256:{id}\nsize 3\n");
    let src = Source::Disk("asset".into());
    fs::write(p.join("asset"), &data).unwrap();
    assert!(content(&src, p).is_err());
    let objects = p.join(format!(".git/lfs/objects/{}/{}", &id[..2], &id[2..4]));
    fs::create_dir_all(&objects).unwrap();
    fs::write(objects.join(&id), b"bad").unwrap();
    assert!(content(&src, p).is_err());
    fs::write(objects.join(&id), b"abc").unwrap();
    assert_eq!(content(&src, p).unwrap().0, b"abc");
    let saved = settings::current();
    Options {
        pointer_only: true,
        ..saved
    }
    .activate();
    let preview = inspect(p, &src);
    saved.activate();
    assert_eq!(&*preview.bytes, data.as_bytes());
    assert!(preview.fields.contains_key("Git LFS pointer"));
    assert!(pointer(data.replace("sha256", "sha1").as_bytes()).is_none());
}
#[test]
fn semantic_and_visual() {
    let a = analyse("data.JSON", br#"{"a/b":[true,42]}"#);
    assert_eq!(a.fields["$/a~1b/1"], "42");
    let a = analyse("a.obj", b"v 0 0 0\nv 1 1 0\nv 1 0 0\nf 1 2 3");
    assert!(matches!(a.plot,plot::Plot::Mesh(v) if v.len()==1));
    let mut stl = vec![0; 134];
    stl[80] = 1;
    assert_eq!(analyse("a.stl", &stl).fields["Triangles"], "1");
    assert!(matches!(
        analyse("x.xyz", b"1 2 3").plot,
        plot::Plot::Points(_)
    ));
    assert!(matches!(
        analyse("x.gpl", b"GIMP Palette\n255 0 128").plot,
        plot::Plot::Palette(_)
    ));
    let mut wave =
        b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x02\0\0\0\x04\0\0\0\x02\0\x10\0data\x04\0\0\0"
            .to_vec();
    wave.extend_from_slice(&[0, 128, 0, 0]);
    let a = analyse("x", &wave);
    assert_eq!(a.fields["Seconds"], "1.0000");
    assert!(matches!(a.plot,plot::Plot::Audio(v,_,_) if v==[1.,0.]));
    for i in 0..wave.len() {
        analyse("x", &wave[..i]);
    }
}
#[test]
fn resource_versions() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let run = |args: &[&str]| output(p, args).unwrap();
    run(&["init"]);
    fs::write(p.join("a.gltf"), br#"{"buffers":[{"uri":"b.bin"}]}"#).unwrap();
    fs::write(p.join("b.bin"), "old").unwrap();
    run(&["add", "-A"]);
    run(&[
        "-c",
        "user.name=Example",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "-m",
        "model",
    ]);
    fs::write(p.join("b.bin"), "index").unwrap();
    run(&["add", "b.bin"]);
    fs::write(p.join("b.bin"), "working").unwrap();
    let status = run(&["status", "--porcelain"]);
    let id = run(&["rev-parse", "HEAD"]);
    assert_eq!(
        timeline::exact_pair(p, "a.gltf", [id[..10].into(), id.clone()])
            .unwrap()
            .len(),
        2
    );
    assert!(timeline::exact_pair(p, "a.gltf", ["--help".into(), id]).is_err());
    assert_eq!(timeline::revisions(p, "a.gltf").unwrap().len(), 1);
    assert!(timeline::revisions(p, "*.gltf").unwrap().is_empty());
    let pair = Pair::load(
        p,
        [
            Source::Blob("HEAD:a.gltf".into()),
            Source::Blob(":0:a.gltf".into()),
        ],
    );
    assert!(pair.sides[0].fields["Resource · b.bin"].starts_with("3 B"));
    assert!(pair.sides[1].fields["Resource · b.bin"].starts_with("5 B"));
    assert_eq!(status, run(&["status", "--porcelain"]));
    run(&["rm", "--cached", "-f", "b.bin"]);
    run(&[
        "-c",
        "user.name=Example",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "--no-gpg-sign",
        "-m",
        "missing dependency",
    ]);
    let missing = inspect(p, &Source::Blob("HEAD:a.gltf".into()));
    assert!(missing.fields["Resource · b.bin"].starts_with("Missing"));
    assert!(p.join("b.bin").exists());
}
#[test]
fn inspect_layout() {
    let ctx = egui::Context::default();
    for (width, theme) in [
        (340., egui::Visuals::light()),
        (940., egui::Visuals::dark()),
    ] {
        ctx.set_visuals(theme);
        let sources = [Source::Absent, Source::Disk("x.obj".to_owned())];
        let mut inspector = Inspector {
            active: Some(true),
            hex: width < 400.,
            pair: HistoryLoad::Ready(Ok(Pair {
                sides: [
                    Asset::default(),
                    analyse("x.obj", b"v 1 1 0\nv 0 1 0\nv 0 0 0\nf 1 2 3"),
                ],
                keys: vec!["Vertices".into()],
                first: None,
                shift: None,
                regions: vec![],
                changed_bytes: 0,
            })),
            ..Default::default()
        };
        let frame = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 600.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(inspector.show(ui, Path::new("."), &sources, 440., false, false));
                });
            },
        );
        assert!(frame
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="After")));
    }
}
#[test]
fn diffuse_from_relative_library() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    fs::create_dir(path.join("sub")).unwrap();
    fs::write(
        path.join("sub/colors.mtl"),
        "newmtl hot\nKd 1 0 0\nmap_Kd texture.png",
    )
    .unwrap();
    fs::write(path.join("sub/texture.png"), "abc").unwrap();
    let mut fields = Fields::new();
    let model = formats::analyse(
        path,
        &Source::Disk("asset.obj".into()),
        b"mtllib sub/colors.mtl\nusemtl hot\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf -3 -2 -1",
        &mut fields,
    );
    assert!(matches!(model,plot::Plot::Painted(_,c) if c==[Some(Color32::RED)]));
    assert!(fields["Resource · texture.png"].starts_with("3 B"));
}
#[test]
fn linked_worktree_uses_shared_lfs_store() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let run = |args: &[&str]| output(p, args).unwrap();
    run(&["init"]);
    run(&[
        "-c",
        "user.name=Example",
        "-c",
        "user.email=test@example.invalid",
        "commit",
        "--allow-empty",
        "--no-gpg-sign",
        "-m",
        "initial",
    ]);
    run(&["worktree", "add", "--detach", "linked", "HEAD"]);
    let id = format!("{:x}", Sha256::digest(b"abc"));
    let objects = p.join(format!(".git/lfs/objects/{}/{}", &id[..2], &id[2..4]));
    fs::create_dir_all(&objects).unwrap();
    fs::write(objects.join(&id), b"abc").unwrap();
    fs::write(
        p.join("linked/asset"),
        format!("version https://git-lfs.github.com/spec/v1\noid sha256:{id}\nsize 3\n"),
    )
    .unwrap();
    assert_eq!(
        content(&Source::Disk("asset".into()), &p.join("linked"))
            .unwrap()
            .0,
        b"abc"
    );
}
#[test]
fn shared_inline_viewers() {
    let dir = tempfile::tempdir().unwrap();
    for (name, data, marker) in [
        ("matrix.csv", "id,name\n1,one\n2,two", "Row"),
        ("score.abc", "M:4/4\nC D E|F G", "Changes only"),
        ("shader.glsl", "void main() { }", "Contents"),
        (
            "rig.json",
            r#"{"bones":[{"name":"a"}],"skeleton":{}}"#,
            "Joint motion",
        ),
        ("graph.mmd", "flowchart LR\nA[Start] --> B[End]", "Start"),
        ("data.json", "{\"k\":{\"v\":2}}", "Changes only"),
    ] {
        fs::write(dir.path().join(name), data).unwrap();
        for (width, theme) in [
            (360., egui::Visuals::dark()),
            (960., egui::Visuals::light()),
        ] {
            let sources = [Source::Absent, Source::Disk(name.into())];
            let mut inspector = Inspector::for_sources(&sources);
            assert_eq!(inspector.active, Some(true));
            inspector.pair = HistoryLoad::Ready(Ok(Pair::load(dir.path(), sources.clone())));
            let ctx = egui::Context::default();
            ctx.set_visuals(theme);
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 800.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert!(inspector.show(ui, dir.path(), &sources, 720., false, false));
                    });
                },
            );
            assert!(
                frame
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==marker)),
                "{name} at {width}"
            );
        }
    }
}

#[test]
fn content_discovery_preserves_the_original_source() {
    let dir = tempfile::tempdir().unwrap();
    let path = "sample.bin";
    image::RgbaImage::new(3, 2)
        .save_with_format(dir.path().join(path), image::ImageFormat::Png)
        .unwrap();
    let sources = [Source::Absent, Source::Disk(path.into())];
    let mut inspector = Inspector::for_sources(&sources);
    assert!(!inspector.discovered_image());
    let pair = Pair::load(dir.path(), sources);
    assert_eq!(pair.sides[1].fields["Media type"], "image/png");
    assert_eq!(pair.sides[1].fields["Dimensions"], "3 × 2");
    inspector.pair = HistoryLoad::Ready(Ok(pair));
    assert!(inspector.discovered_image());
}

#[test]
fn cancellation_between_revisions_and_during_comparison() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("sample.bin"), vec![0; 131072]).unwrap();
    for stop in [1, 2, 3, 5] {
        let checks = std::cell::Cell::new(0);
        let result = Pair::try_load(
            dir.path(),
            [Source::Absent, Source::Disk("sample.bin".into())],
            &|| {
                checks.set(checks.get() + 1);
                checks.get() == stop
            },
        );
        assert!(result.is_err());
        assert_eq!(checks.get(), stop);
    }
}

#[test]
fn keyboard_and_reduced_motion() {
    let dir = tempfile::tempdir().unwrap();
    let paths = [Source::Absent, Source::Disk("anim.gif".into())];
    let mut asset = Asset::default();
    let frames = (0..3)
        .map(|_| animation::Frame {
            pixels: std::sync::Arc::new(egui::ColorImage::new([8, 8], Color32::WHITE)),
            ms: 100.,
        })
        .collect();
    asset.plot = plot::Plot::Animation(frames);
    let sides = [Asset::default(), asset];
    let ctx = egui::Context::default();
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new("preview_reduced_motion"), true);
        d.insert_temp(
            egui::Id::new("preview_options"),
            Options {
                autoplay: true,
                ..Default::default()
            },
        );
    });
    for (width, dpi, theme) in [
        (360., 1., egui::Visuals::dark()),
        (980., 2., egui::Visuals::light()),
    ] {
        ctx.set_pixels_per_point(dpi);
        ctx.set_visuals(theme);
        let mut player = animation::Playback::default();
        for (key, expected) in [
            (None, "Play"),
            (Some(egui::Key::ArrowRight), "00:00:00.100"),
            (Some(egui::Key::ArrowLeft), "00:00:00.000"),
            (Some(egui::Key::Space), "00:00:00.000"),
            (None, "Pause"),
        ] {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 840.),
                )),
                ..Default::default()
            };
            if let Some(key) = key {
                for pressed in [true, false] {
                    input.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Default::default(),
                    });
                }
            }
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    player.draw(ui, &sides, 640., dir.path(), &paths);
                });
            });
            let (playing, ms) = player.state();
            match expected {
                "Play" => assert!(!playing),
                "Pause" => assert!(playing),
                "00:00:00.100" => assert_eq!(ms, 100.),
                _ => assert_eq!(ms, 0.),
            }
        }
    }
}
#[test]
fn unavailable_files_and_nested_repositories() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("nested/.git")).unwrap();
    fs::write(root.join("nested/a.obj"), "v 0 0 0").unwrap();
    let pair = Pair::load(root, [Source::Absent, Source::Disk("nested/a.obj".into())]);
    assert!(pair.unavailable());
    assert!(pair.sides[1].fields["Unavailable"].contains("nested"));
    assert!(Source::Disk("../a.obj".into()).bytes(root, 1).is_err());
    let large = fs::File::create(root.join("large.bin")).unwrap();
    large.set_len(33 * 1024 * 1024).unwrap();
    assert!(Source::Disk("large.bin".into()).bytes(root, 32).is_err());
}

#[test]
fn divergent_revisions_and_merge_parents() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let git = |args: &[&str]| {
        let mut flags = vec![
            "-c",
            "user.name=Ilmek",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=.no-hooks",
        ];
        flags.extend_from_slice(args);
        output(p, &flags).unwrap()
    };
    git(&["init", "-b", "main"]);
    let commit = |name: &str, data: &str| {
        fs::write(p.join(name), data).unwrap();
        git(&["add", "--", name]);
        git(&["commit", "-m", name]);
    };
    commit("root.txt", "base");
    git(&["branch", "other"]);
    commit("main.json", "[1]");
    git(&["switch", "other"]);
    commit("other.json", "[2]");
    let before = git(&["rev-parse", "main"]);
    let after = git(&["rev-parse", "other"]);
    let data = |rev: &str, name: &str| Source::Blob(format!("{rev}:{name}")).bytes(p, 1);
    assert!(data(&before, "other.json").is_err());
    assert!(data(&after, "main.json").is_err());
    git(&["merge", "--no-edit", "main"]);
    fs::write(p.join("main.json"), "[3]").unwrap();
    let dirty = git(&["status", "--porcelain"]);
    assert_eq!(data("HEAD^2", "main.json").unwrap(), b"[1]");
    assert_eq!(data("HEAD^1", "other.json").unwrap(), b"[2]");
    assert_eq!(data("HEAD", "main.json").unwrap(), b"[1]");
    assert_eq!(dirty, git(&["status", "--porcelain"]));
}
#[test]
fn current_bytes_invalidate_cached_preview() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("a.stl");
    let s = Source::Disk("a.stl".into());
    fs::write(&path, b"solid a").unwrap();
    let first = inspect(root.path(), &s);
    fs::write(&path, b"solid b").unwrap();
    let second = inspect(root.path(), &s);
    assert_ne!(first.fields["SHA-256"], second.fields["SHA-256"]);
    assert_eq!(&*first.bytes, b"solid a");
    assert_eq!(&*second.bytes, b"solid b");
}
#[test]
fn rejected_files_keep_fallback() {
    let dir = tempfile::tempdir().unwrap();
    for (name, data) in [
        ("a.unknown", &b"\xff\xff\0"[..]),
        ("a.woff", &b"wOFF"[..]),
        ("a.usd", &b"PXR-USDC"[..]),
        ("a.avi", &b"RIFF\0\0\0\0AVI "[..]),
    ] {
        fs::write(dir.path().join(name), data).unwrap();
        let item = inspect(dir.path(), &Source::Disk(name.into()));
        assert_eq!(&*item.bytes, data);
        assert!(matches!(item.plot, plot::Plot::None));
    }
}
#[cfg(unix)]
#[test]
fn linked_target_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::write(p.join("a"), "target").unwrap();
    std::os::unix::fs::symlink(p.join("a"), p.join("b")).unwrap();
    assert!(Source::Disk("b".into()).bytes(p, 1).is_err());
}
