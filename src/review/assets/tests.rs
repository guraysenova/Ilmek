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
        (
            "layout.xaml",
            r#"<Window><Button Content="OK" Width="123"/></Window>"#,
            "Static layout comparison",
        ),
        (
            "page.html",
            "<p style='color:#ffaa00'>Preview</p>",
            "Static layout comparison",
        ),
        (
            "readme.md",
            "~~~mermaid\ngraph LR\nA --> B\n~~~",
            "Show first Mermaid diagram",
        ),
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
                    chrome::workspace(ui, 640., |ui, tools| {
                        player.draw(ui, tools, &sides, 640., dir.path(), &paths)
                    });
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

#[cfg(unix)]
#[test]
fn regular_to_symlink_preserves_index_and_never_opens_target() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    output(p, &["init"]).unwrap();
    fs::write(p.join("a.obj"), "v 0 0 0").unwrap();
    output(p, &["add", "a.obj"]).unwrap();
    fs::rename(p.join("a.obj"), p.join("original")).unwrap();
    std::os::unix::fs::symlink("original", p.join("a.obj")).unwrap();
    let pair = Pair::load(
        p,
        [
            Source::Blob(":0:a.obj".into()),
            Source::Disk("a.obj".into()),
        ],
    );
    assert_eq!(&*pair.sides[0].bytes, b"v 0 0 0");
    assert_eq!(&*pair.sides[1].bytes, b"original");
    assert_eq!(pair.sides[1].fields["Link target"], "original");
    std::os::unix::fs::symlink(".git", p.join("linked")).unwrap();
    for path in ["linked/config", ".git/config", "./.git/config"] {
        assert!(Source::Disk(path.into()).bytes(p, 1).is_err());
    }
}

#[test]
fn scaled_asset_states_and_long_names() {
    let dir = tempfile::tempdir().unwrap();
    let name = format!("{}-table.csv", "detail".repeat(26));
    fs::write(dir.path().join(&name), "name,value\nsample,42\n").unwrap();
    let mut custom = egui::Visuals::dark();
    custom.panel_fill = Color32::from_rgb(12, 35, 48);
    custom.override_text_color = Some(Color32::from_rgb(240, 245, 246));
    for (width, dpi, visuals) in [
        (320., 2., custom),
        (1450., 1.25, egui::Visuals::light()),
        (480., 1., egui::Visuals::dark()),
    ] {
        let ctx = egui::Context::default();
        ctx.set_visuals(visuals);
        for state in 0..5 {
            let mut sources = [Source::Absent, Source::Disk(name.clone())];
            if state == 1 {
                sources.reverse()
            }
            if state == 2 {
                sources[1] = Source::Disk("missing.csv".into())
            }
            let mut inspector = Inspector::for_sources(&sources);
            let (_tx, rx) = channel();
            inspector.pair = match state {
                3 => HistoryLoad::Ready(Err("Example failure".into())),
                4 => HistoryLoad::Reading(rx, generation()),
                _ => HistoryLoad::Ready(Ok(Pair::load(dir.path(), sources.clone()))),
            };
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 720.),
                )),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(dpi);
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(inspector.show(ui, dir.path(), &sources, 600., false, false));
                });
            });
            assert_eq!(frame.pixels_per_point, dpi);
            let labels = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((t.galley.text(), t.pos)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            for control in ["Preview", "Hex", "Revisions", "References"] {
                let (_, pos) = labels
                    .iter()
                    .find(|(text, _)| *text == control)
                    .unwrap_or_else(|| panic!("{control} at {width}"));
                assert!(pos.x >= 0. && pos.x < width && pos.y.is_finite());
            }
            if state == 3 {
                assert!(labels.iter().any(|(text, _)| *text == "Example failure"))
            }
        }
    }
}

#[test]
#[ignore = "local release profiling with synthetic files, no timing assertions"]
fn profile_viewer_workloads() {
    use std::time::Instant;
    fn timed<T>(label: &str, run: impl FnOnce() -> T) -> T {
        let now = Instant::now();
        let result = std::hint::black_box(run());
        eprintln!("{label} elapsed_us={}", now.elapsed().as_micros());
        result
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    timed("dashboard defaults", Dashboard::default);
    timed("1000 idle inspectors", || {
        for _ in 0..1000 {
            std::hint::black_box(Inspector::default());
        }
    });
    let src = Source::Disk("large.wav".into());
    let data = vec![0; 8 * 1024 * 1024];
    fs::write(root.join(src.name()), aiff::pcm16(&data, 2, 48000).unwrap()).unwrap();
    drop(data);
    let first_open = Instant::now();
    let first = timed("audio cold", || inspect(root, &src));
    assert!(matches!(first.plot, plot::Plot::Audio(..)));
    eprintln!(
        "first_preview_ready_us={}",
        first_open.elapsed().as_micros()
    );
    let next = timed("audio warm", || inspect(root, &src));
    eprintln!(
        "shared_source={} source_bytes={}",
        std::sync::Arc::ptr_eq(&first.bytes, &next.bytes),
        next.bytes.len()
    );
    timed("thumbnail", || thumb::thumbnail(root, src.clone()).unwrap());
    let large = Source::Disk("limit.bin".into());
    fs::File::create(root.join(large.name()))
        .unwrap()
        .set_len(32 * 1024 * 1024)
        .unwrap();
    let at_limit = timed("32 MiB pair", || Pair::load(root, [Source::Absent, large]));
    assert_eq!(at_limit.changed_bytes, 32 * 1024 * 1024);
    drop(at_limit);
    timed("8 superseded after first side", || {
        for _ in 0..8 {
            let stop = std::cell::Cell::new(false);
            let result =
                Pair::load_reporting(root, [src.clone(), src.clone()], &|| stop.get(), |_, _| {
                    stop.set(true)
                });
            assert!(result.is_err());
        }
    });
    timed("superseded selections", || {
        for _ in 0..128 {
            assert!(Pair::try_load(root, [Source::Absent, src.clone()], &|| true).is_err())
        }
    });
    let a = egui::ColorImage::new([896, 896], Color32::GRAY);
    let mut b = a.clone();
    b[(120, 100)] = Color32::RED;
    let cold = timed("RGBA difference cold", || {
        images::difference(&a, &b, 0, 1, false).unwrap()
    });
    let warm = timed("RGBA difference warm", || {
        images::difference(&a, &b, 0, 1, false).unwrap()
    });
    assert_eq!(cold, warm);
    eprintln!("difference_rgba_bytes={}", cold.0.pixels.len() * 4);
    let ctx = egui::Context::default();
    let sources = [Source::Absent, src];
    let mut inspector = Inspector::for_sources(&sources);
    inspector.pair = HistoryLoad::Ready(Ok(Pair::load(root, sources.clone())));
    let mut draw = || {
        ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                inspector.show(ui, root, &sources, 500., false, false);
            });
        })
    };
    let frame = timed("first UI frame", &mut draw);
    let bytes = |f: &egui::FullOutput| {
        f.textures_delta
            .set
            .iter()
            .map(|(_, d)| d.image.width() * d.image.height() * d.image.bytes_per_pixel())
            .sum::<usize>()
    };
    eprintln!("first_upload_bytes_including_fonts={}", bytes(&frame));
    let updates = timed("100 unchanged redraws", || {
        (0..100).map(|_| bytes(&draw())).sum::<usize>()
    });
    eprintln!("subsequent_upload_bytes={updates}");
}

#[test]
fn preview_progress_belongs_to_one_request() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.csv"), "a,b\n1,2").unwrap();
    fs::write(dir.path().join("b.csv"), "a,b\n1,22").unwrap();
    let files = [Source::Disk("a.csv".into()), Source::Disk("b.csv".into())];
    let mut progress = vec![];
    let pair = Pair::load_reporting(dir.path(), files.clone(), &|| false, |i, a| {
        progress.push(SideSummary::new(i, a))
    })
    .unwrap();
    assert_eq!(
        progress
            .iter()
            .map(|s| (s.index, s.bytes))
            .collect::<Vec<_>>(),
        [(0, 7), (1, 8)]
    );
    assert!(pair.changed_bytes > 0);
    let stop = std::cell::Cell::new(false);
    let mut seen = vec![];
    let result = Pair::load_reporting(dir.path(), files, &|| stop.get(), |i, _| {
        seen.push(i);
        stop.set(true);
    });
    assert!(result.is_err());
    assert_eq!(seen, [0]);
}

#[test]
fn large_json_does_not_hide_mesh_roles_or_read_arbitrary_extras() {
    let mut doc = serde_json::json!({"asset":{"version":"2.0"},"extras":{"uri":"secret.txt"},"meshes":[{"name":"UCX_Body"}],"images":[{"uri":"missing.png"}]});
    doc["accessors"] = serde_json::json!(vec![0; 5000]);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("secret.txt"), "unrelated").unwrap();
    fs::write(dir.path().join("model.gltf"), doc.to_string()).unwrap();
    let a = inspect(dir.path(), &Source::Disk("model.gltf".into()));
    assert!(!a.fields.contains_key("Resource · secret.txt"));
    assert!(a.fields["Resource · missing.png"].starts_with("Missing"));
    assert!(a.fields["Named mesh · UCX_Body · 1"].contains("collision"));
    assert!(a.fields.len() <= 4096);
}
#[test]
fn protected_reference_components() {
    let owner = Source::Disk("main.gltf".into());
    for path in [
        "GIT~1/config",
        ".git./config",
        ".GiT /index",
        "line\nbreak.png",
    ] {
        assert!(owner.related(path).is_none());
    }
    #[cfg(windows)]
    for path in ["NUL.txt", "com1.png", "AUX", "file:stream", "lpt¹.txt"] {
        assert!(Source::checked_path(Path::new("."), path).is_err());
    }
}

#[test]
fn parser_failure_discards_partial_state_and_allows_next_request() {
    let mut asset = Asset::default();
    formats::field(&mut asset.fields, "Bytes", "20");
    assert!(!guard_parser(&mut asset, |a| {
        a.plot = plot::Plot::Palette(vec![Color32::RED]);
        formats::field(&mut a.fields, "Partial", "discard");
        panic!("simulated reader failure")
    }));
    assert_eq!(asset.fields["Bytes"], "20");
    assert!(!asset.fields.contains_key("Partial"));
    assert!(asset.fields["Preview issue"].contains("Hex"));
    assert!(matches!(asset.plot, plot::Plot::None));
    assert!(guard_parser(&mut Asset::default(), |a| a.plot =
        plot::Plot::Palette(vec![])));
}

#[test]
fn one_sided_visuals_use_the_available_canvas() {
    assert_eq!(only_present([false, true]), Some(1));
    assert_eq!(only_present([true, false]), Some(0));
    assert_eq!(only_present([true, true]), None);
    assert_eq!(only_present([false, false]), None);
}

#[test]
fn viewer_notices_follow_locked_dependency_versions() {
    let lock = include_str!("../../../Cargo.lock")
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let notices = include_str!("../../../VIEWER-NOTICES.md");
    let packages = lock["package"].as_array_of_tables().unwrap();
    // Some adapter dependencies coexist with other major or minor versions.
    for (name, line) in [
        ("accesskit", "0.17."),
        ("unicode-width", "0.2."),
        ("accesskit_atspi_common", "0.10."),
        ("accesskit_consumer", "0.26."),
        ("accesskit_macos", "0.18."),
        ("accesskit_unix", "0.13."),
        ("accesskit_windows", "0.24."),
        ("accesskit_winit", "0.23."),
        ("atspi", "0.22."),
        ("atspi-common", "0.6."),
        ("atspi-connection", "0.6."),
        ("atspi-proxies", "0.6."),
        ("futures-sink", "0.3."),
        ("getrandom", "0.2."),
        ("immutable-chunkmap", "2.1."),
        ("nix", "0.29."),
        ("quick-xml", "0.30."),
        ("rand", "0.8."),
        ("rand_chacha", "0.3."),
        ("rand_core", "0.6."),
        ("sha1", "0.10."),
        ("xdg-home", "1.3."),
        ("zbus", "4.4."),
        ("zbus-lockstep", "0.4."),
        ("zbus-lockstep-macros", "0.4."),
        ("zbus_macros", "4.4."),
        ("zbus_names", "3.0."),
        ("zbus_xml", "4.0."),
        ("zvariant", "4.2."),
        ("zvariant_derive", "4.2."),
        ("zvariant_utils", "2.1."),
    ] {
        let version = packages
            .iter()
            .filter(|p| p["name"].as_str() == Some(name))
            .filter_map(|p| p["version"].as_str())
            .find(|v| v.starts_with(line))
            .unwrap_or_else(|| panic!("Review accessibility dependency {name}"));
        assert!(
            notices.contains(&format!("{name} {version}]")),
            "Update accessibility notices for {name} {version}"
        );
    }
    for name in [
        "annotate-snippets",
        "anstyle",
        "encoding_rs_io",
        "granit-parser",
        "serde-saphyr",
        "alloc-no-stdlib",
        "alloc-stdlib",
        "brotli-decompressor",
        "csv",
        "csv-core",
        "laz",
        "lz4_flex",
        "mpeg2",
        "opus-decoder",
        "theora-rs",
        "unicode-bidi",
        "rustix",
    ] {
        let versions = packages
            .iter()
            .filter(|p| p["name"].as_str() == Some(name))
            .map(|p| p["version"].as_str().unwrap())
            .filter(|v| name != "rustix" || v.starts_with("1."))
            .collect::<Vec<_>>();
        assert!(!versions.is_empty(), "{name} missing from lockfile");
        for version in versions {
            assert!(
                notices.contains(&format!("{name} {version}")),
                "Update viewer notices for {name} {version}"
            );
        }
    }
}

#[test]
fn cache_charges_retained_allocations_even_for_short_samples() {
    let mut a = Asset::default();
    let base = a.cache_size().unwrap();
    a.layers.insert("track".into(), Vec::with_capacity(4096));
    a.plot = plot::Plot::Audio(
        Vec::with_capacity(2048),
        None,
        plot::Envelope {
            bands: vec![Vec::with_capacity(2048)],
            seconds: 0.,
        },
    );
    let audio = a.cache_size().unwrap();
    assert!(audio >= base + 4096 * size_of::<usize>() + 4096 * size_of::<f32>());
    #[cfg(feature = "audio-output")]
    {
        a.prepared = Some(vec![0; 65536].into());
        assert!(a.cache_size().unwrap() >= audio + 65536);
    }
    a.blocks.push(Default::default());
    assert!(a.cache_size().is_none());
}

#[test]
fn hex_revision_buttons_keep_one_line_in_both_themes() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("after.bin"), vec![0; 4096]).unwrap();
    let pair = Pair::load(
        dir.path(),
        [Source::Absent, Source::Disk("after.bin".into())],
    );
    for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
        let ctx = egui::Context::default();
        ctx.set_visuals(visuals);
        for width in [192., 212., 258., 281., 308.] {
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(width);
                    chrome::configure(ui);
                    Inspector::default().binary.draw(ui, &pair, &mut 0, 8);
                });
            });
            let labels = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if matches!(t.galley.text(), "Before" | "After") => {
                        Some(t)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(labels.len(), 2);
            for label in &labels {
                assert_eq!(label.galley.rows.len(), 1);
                assert!(!label.galley.elided);
                assert!(label.pos.x + label.galley.size().x <= width + 8.);
            }
            assert!(labels[0].pos.x + labels[0].galley.size().x < labels[1].pos.x);
        }
    }
}

#[test]
fn hex_resize_preserves_visible_rows_and_region_jumps() {
    let dir = tempfile::tempdir().unwrap();
    let sources = [
        Source::Disk("before.bin".into()),
        Source::Disk("after.bin".into()),
    ];
    let mut bytes = vec![0; 4096];
    fs::write(dir.path().join(sources[0].name()), &bytes).unwrap();
    for index in [0, 80, 240] {
        bytes[index] = 1;
    }
    fs::write(dir.path().join(sources[1].name()), bytes).unwrap();
    let mut inspector = Inspector {
        active: Some(true),
        hex: true,
        pair: HistoryLoad::Ready(Ok(Pair::load(dir.path(), sources.clone()))),
        ..Default::default()
    };
    let ctx = egui::Context::default();
    for (width, key, offset) in [
        (376., None, 0),
        (820., Some(egui::Key::F8), 80),
        (376., Some(egui::Key::F7), 0),
        (376., Some(egui::Key::F7), 240),
    ] {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 800.),
            )),
            ..Default::default()
        };
        if let Some(key) = key {
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key,
                    pressed,
                    physical_key: None,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
        }
        let frame = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                inspector.show(ui, dir.path(), &sources, 420., false, true);
            });
        });
        assert_eq!(inspector.offset, offset);
        let rows = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.text().starts_with("− ")
                        && s.clip_rect.contains(t.pos + egui::vec2(1., 1.)) =>
                {
                    Some((t.galley.text(), t.pos.y))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(rows.len() >= 3, "{width} {rows:?}");
        assert!(rows[0].0.starts_with(&format!("− {offset:08X}")));
        assert!(rows[1].1 > rows[0].1);
    }
}

#[test]
fn accessibility_tree_identifies_revision_field_and_changed_values() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let sides = ["item,count\nPear,2\n", "item,count\nPear,7\n"].map(|text| {
        let mut asset = Asset::default();
        asset.plot =
            plot::Plot::Table(data::table(text.as_bytes(), b',', &mut asset.fields).unwrap());
        asset
    });
    let mut grid = grid::Grid::default();
    let frame = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            chrome::workspace(ui, 480., |ui, tools| grid.draw(ui, tools, &sides, 480.));
        });
    });
    let tree = frame.platform_output.accesskit_update.unwrap();
    for label in [
        "Find table cell",
        "Copy Before row 1",
        "After row 1, count, changed, 7",
        "Before row 1, item, unchanged, Pear",
    ] {
        assert!(
            tree.nodes.iter().any(|(_, n)| n.label() == Some(label)),
            "Missing {label}"
        );
    }
}

#[test]
fn single_model_exposes_keyboard_help_and_no_empty_comparison() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut asset = Asset::default();
    asset.plot = plot::Plot::Mesh(vec![[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]]);
    let sides = [Asset::default(), asset];
    let mut camera = plot::Camera::default();
    let frame = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            chrome::workspace(ui, 430., |ui, tools| {
                let start = ui.cursor().top();
                let used = plot::show(ui, tools, &sides, &mut camera, 430.);
                assert!((ui.cursor().top() - start - used).abs() < 0.1);
            });
        });
    });
    let tree = frame.platform_output.accesskit_update.unwrap();
    assert!(tree
        .nodes
        .iter()
        .any(|(_, n)| n.role() == egui::accesskit::Role::Image
            && n.label() == Some("After model")
            && n.description().is_some_and(|s| s.contains("Arrow keys"))));
    assert!(!tree
        .nodes
        .iter()
        .any(|(_, n)| matches!(n.label(), Some("Compare views" | "Before model"))));
}
