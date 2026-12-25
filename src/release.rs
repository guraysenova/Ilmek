//! One release per workspace. Background jobs share the dashboard busy gate with Git operations.
use super::*;
use providers::releases::{Board, Host};
use semver::Version;
use std::time::{Duration, Instant};
mod project;
mod ui;
type R<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Default)]
pub struct State {
    poll: Option<Receiver<Board>>,
    root: PathBuf,
    head: String,
    branch: String,
    origin: String,
    dirty: bool,
    tags: Vec<String>,
    projects: Vec<project::Project>,
    index: usize,
    custom: String,
    field: String,
    version: String,
    notes: String,
    generated: String,
    commit: String,
    log: bool,
    push: bool,
    separate: bool,
    locks: Vec<String>,
    search: bool,
    edits: Vec<project::Edit>,
    view: View,
    tab: usize,
    board: Board,
    account: String,
    error: String,
    info: String,
    confirm: Option<Task>,
    verified: bool,
    monitor: bool,
    next: Option<Instant>,
    pushed: bool,
    start: bool,
}
#[derive(Clone, Copy, PartialEq, Default)]
enum View {
    #[default]
    List,
    Edit,
    Review,
    Pending,
    Monitor,
}
#[derive(Clone, PartialEq)]
enum Task {
    Load,
    Preview,
    Prepare,
    Ship,
    Push,
    Refresh,
    Publish,
    Save,
    Retry(usize, bool),
    Verify(Option<PathBuf>),
    Resume(String),
}

fn run(p: &Path, args: &[&str]) -> R<String> {
    let mut cmd = git(p);
    cmd.env("GIT_LITERAL_PATHSPECS", "1");
    if args[0] == "push" {
        cmd.args([
            "-c",
            "http.postBuffer=52428800",
            "-c",
            "push.followTags=false",
        ]);
    }
    if matches!(args[0], "push" | "ls-remote") {
        askpass::configure_git(&mut cmd)
    }
    let o = cmd.args(args).output().map_err(err)?;
    if !o.status.success() {
        if matches!(args[0], "push" | "ls-remote") {
            askpass::observe(&o.stderr);
            return Err("Remote refused the request or could not be reached. Check sign-in, branch permissions and atomic push support.".into());
        }
        return Err(format!(
            "git {} failed. Inspect repository status and Git configuration.",
            args[0]
        ));
    }
    Ok(String::from_utf8(o.stdout).map_err(err)?.trim_end().into())
}
fn origin(p: &Path) -> String {
    run(p, &["remote", "get-url", "--push", "--all", "origin"]).unwrap_or_default()
}
fn clean(p: &Path) -> R<bool> {
    Ok(run(p, &["status", "--porcelain", "--untracked-files=all"])?.is_empty())
}
fn branch(p: &Path) -> String {
    run(p, &["symbolic-ref", "--short", "HEAD"]).unwrap_or_default()
}
fn head(p: &Path) -> R<String> {
    run(p, &["rev-parse", "--verify", "HEAD"])
}
fn bump(current: &Version, n: usize) -> String {
    let mut v = current.clone();
    if n == 0 && !v.pre.is_empty() {
        v.pre = semver::Prerelease::EMPTY
    } else {
        match n {
            2 => {
                v.major = v.major.saturating_add(1);
                v.minor = 0;
                v.patch = 0
            }
            1 => {
                v.minor = v.minor.saturating_add(1);
                v.patch = 0
            }
            _ => v.patch = v.patch.saturating_add(1),
        }
    }
    v.build = semver::BuildMetadata::EMPTY;
    v.pre = semver::Prerelease::EMPTY;
    v.to_string()
}
impl State {
    fn tag(&self) -> String {
        format!("v{}", self.version)
    }
    fn title(&self) -> String {
        if self.commit.trim().is_empty() {
            format!("Release {}", self.tag())
        } else {
            self.commit.trim().into()
        }
    }
    fn current(&self) -> Version {
        self.projects
            .get(self.index)
            .map(|p| p.version.clone())
            .or_else(|| {
                self.tags
                    .iter()
                    .filter_map(|t| Version::parse(t.trim_start_matches('v')).ok())
                    .max()
            })
            .unwrap_or(Version::new(0, 0, 0))
    }
    fn load(&mut self) -> R<()> {
        let p = &self.root;
        checkout(p).map_err(err)?;
        self.head = head(p).map_err(|_| "Create the first commit before releasing.")?;
        self.branch = branch(p);
        self.origin = origin(p);
        self.dirty = !clean(p)?;
        self.tags = run(p, &["tag", "--sort=-creatordate"])?
            .lines()
            .map(str::to_owned)
            .collect();
        self.projects = project::detect(p);
        self.locks = ["Cargo.lock", "package-lock.json"]
            .into_iter()
            .filter(|name| p.join(name).is_file())
            .map(str::to_owned)
            .collect();
        let last = run(
            p,
            &[
                "describe",
                "--tags",
                "--abbrev=0",
                "--match",
                "v[0-9]*",
                "HEAD",
            ],
        )
        .ok();
        let range = last
            .map(|t| format!("refs/tags/{t}..HEAD"))
            .unwrap_or("HEAD".into());
        self.generated = run(
            p,
            &["log", "-100", "--no-merges", "--format=- %s", &range, "--"],
        )?;
        self.generated = desk::clean(&self.generated);
        self.notes = self.generated.clone();
        self.version = bump(&self.current(), 0);
        self.log = !self.projects.is_empty();
        self.push = !self.origin.is_empty() && !self.origin.contains('\n');
        if self.start {
            self.view = View::Edit;
            self.start = false
        }
        Ok(())
    }
    fn check(&self, local_tag: bool) -> R<()> {
        let p = &self.root;
        if self.branch.is_empty() || branch(p) != self.branch || head(p)? != self.head || !clean(p)?
        {
            return Err(
                "Branch, HEAD or working tree changed. Start from a clean branch and reload."
                    .into(),
            );
        }
        let tag = format!("refs/tags/{}", self.tag());
        if local_tag {
            if run(p, &["rev-parse", "--verify", &format!("{tag}^{{commit}}")])? != self.head {
                return Err("The local release tag moved.".into());
            }
        } else if !run(p, &["tag", "--list", &self.tag()])?.is_empty() {
            return Err("Tag already exists. Choose a new version.".into());
        }
        if self.push {
            if self.origin.is_empty()
                || self.origin.contains('\n')
                || origin(p) != self.origin
                || run(p, &["remote", "get-url", "origin"])? != self.origin
            {
                return Err("Choose a single stable origin push destination.".into());
            }
            let remote = run(
                p,
                &[
                    "ls-remote",
                    "--refs",
                    "origin",
                    &tag,
                    &format!("refs/heads/{}", self.branch),
                ],
            )?;
            for row in remote.lines() {
                let (hash, name) = row.split_once('\t').ok_or("Invalid remote response.")?;
                if name == tag {
                    return Err("Remote tag already exists. Inspect it before proceeding.".into());
                }
                if run(p, &["merge-base", "--is-ancestor", hash, "HEAD"]).is_err() {
                    return Err(
                        "Remote branch is ahead or diverged. Fetch and integrate first.".into(),
                    );
                }
            }
        }
        Ok(())
    }
    fn prepare(&mut self) -> R<()> {
        Version::parse(&self.version).map_err(err)?;
        if self.notes.trim().is_empty() || self.notes.contains('\0') || self.commit.contains('\0') {
            return Err("Enter valid release notes.".into());
        }
        self.check(false)?;
        self.edits = project::prepare(self)?;
        for edit in &self.edits {
            if edit.before.is_some() {
                run(
                    &self.root,
                    &["ls-files", "--error-unmatch", "--", &edit.file],
                )
                .map_err(|_| format!("{} must be tracked before releasing.", edit.file))?;
            }
        }
        self.view = View::Review;
        self.tab = 0;
        Ok(())
    }
    fn ship(&mut self) -> R<()> {
        self.check(false)?;
        project::verify(self)?;
        let p = &self.root;
        if !self.edits.is_empty() {
            let paths: Vec<_> = self.edits.iter().map(|e| e.file.as_str()).collect();
            // Use new inodes so a hardlinked manifest cannot change another checkout.
            for e in &self.edits {
                let dest = p.join(&e.file);
                let mut tmp =
                    tempfile::NamedTempFile::new_in(dest.parent().unwrap()).map_err(err)?;
                if let Ok(meta) = dest.metadata() {
                    tmp.as_file()
                        .set_permissions(meta.permissions())
                        .map_err(err)?
                }
                std::io::Write::write_all(&mut tmp, e.after.as_bytes()).map_err(err)?;
                tmp.persist(&dest).map_err(err)?;
            }
            run(p, &[&["add", "--"][..], &paths].concat())?;
            let title = self.title();
            run(
                p,
                &[&["commit", "--only", "-m", &title, "--"][..], &paths].concat(),
            )
            .map_err(|e| format!("{e} Review the staged release files before retrying."))?;
            let old = self.head.clone();
            self.head = head(p)?;
            if run(p, &["rev-parse", "HEAD^"])? != old || branch(p) != self.branch || !clean(p)? {
                return Err(
                    "Commit created, but the repository changed. No tag was created.".into(),
                );
            }
        }
        run(
            p,
            &["tag", "-a", "-m", &self.title(), &self.tag(), &self.head],
        )?;
        self.tags.insert(0, self.tag());
        self.view = View::Pending;
        if self.push {
            self.send()?
        } else {
            self.info = "Annotated tag created locally. No network push.".into()
        }
        Ok(())
    }
    fn send(&mut self) -> R<()> {
        self.check(true)?;
        let tag = format!("refs/tags/{}", self.tag());
        let oid = run(&self.root, &["rev-parse", "--verify", &tag])?;
        let branch_ref = format!("{}:refs/heads/{}", self.head, self.branch);
        let tag_ref = format!("{oid}:{tag}");
        if self.separate {
            run(&self.root, &["push", "origin", &branch_ref])?;
            run(&self.root, &["push", "origin", &tag_ref])
                .map_err(|e| format!("Branch pushed, tag not confirmed. {e}"))?;
        } else {
            run(
                &self.root,
                &["push", "--atomic", "origin", &branch_ref, &tag_ref],
            )?;
        }
        self.pushed = true;
        self.view = View::Monitor;
        self.monitor = true;
        self.info = format!("Pushed {} and {}.", self.branch, self.tag());
        Ok(())
    }
    fn refresh(&mut self, host: &Host) {
        let board = host.board(
            &self.origin,
            &self.head,
            if self.view == View::Monitor {
                self.tag()
            } else {
                String::new()
            },
        );
        self.accept(board);
    }
    fn accept(&mut self, board: Board) {
        if self.board.assets != board.assets || self.board.asset_key != board.asset_key {
            self.verified = false
        }
        self.board = board;
        if !self.board.retry || self.board.current.as_ref().is_some_and(|r| !r.draft) {
            self.monitor = false;
        }
        self.next = Some(Instant::now() + Duration::from_secs(18));
    }
    fn work(&mut self, task: Task, host: &Host) -> R<()> {
        self.error.clear();
        self.info.clear();
        self.confirm = None;
        match task {
            Task::Load => {
                self.load()?;
                if self.view == View::Edit {
                    return Ok(());
                }
            }
            Task::Preview => {
                Version::parse(&self.version).map_err(err)?;
                self.edits = project::prepare(self)?;
                return Ok(());
            }
            Task::Prepare => return self.prepare(),
            Task::Ship => self.ship()?,
            Task::Push => {
                self.push = true;
                self.send()?
            }
            Task::Refresh => (),
            Task::Retry(i, failed) => {
                if origin(&self.root) != self.origin {
                    return Err("Origin changed. Reload workflow runs.".into());
                }
                let selected = &self.board.runs[i];
                let current = host.board(
                    &self.origin,
                    &self.head,
                    if self.view == View::Monitor {
                        self.tag()
                    } else {
                        String::new()
                    },
                );
                let latest = current
                    .runs
                    .iter()
                    .find(|r| {
                        r.id == selected.id
                            && r.reference == selected.reference
                            && r.status == selected.status
                    })
                    .ok_or("Run changed or unavailable. Refresh before retrying.")?;
                host.retry(&self.origin, latest, failed)?;
                self.info = "Retry requested. Waiting for the provider to update.".into();
                self.monitor = true
            }
            Task::Publish | Task::Save => {
                if origin(&self.root) != self.origin
                    || run(&self.root, &["remote", "get-url", "origin"])? != self.origin
                {
                    return Err("Origin changed. Reload releases.".into());
                }
                let reference = format!("refs/tags/{}", self.tag());
                let remote = run(
                    &self.root,
                    &[
                        "ls-remote",
                        "origin",
                        &reference,
                        &format!("{reference}^{{}}"),
                    ],
                )?;
                if !remote
                    .lines()
                    .any(|l| l.split_once('\t').is_some_and(|(sha, _)| sha == self.head))
                {
                    return Err(
                        "Remote tag is missing or changed. Refresh before publishing.".into(),
                    );
                }
                if task == Task::Publish {
                    let current = host.board(&self.origin, &self.head, self.tag());
                    if !current.runs.iter().all(|r| r.passed())
                        || self.board.retry && !current.retry
                        || current.assets != self.board.assets
                        || current.asset_key != self.board.asset_key
                        || current.assets.iter().any(|n| n == "SHA256SUMS") && !self.verified
                    {
                        return Err("Build status or packages changed. Refresh and review before publishing.".into());
                    }
                }
                host.publish(
                    &self.origin,
                    &self.board,
                    &self.tag(),
                    &self.notes,
                    task == Task::Publish,
                )?;
                self.info = if task == Task::Save {
                    "Draft saved."
                } else {
                    self.monitor = false;
                    "Published release."
                }
                .into();
            }
            Task::Resume(tag) => {
                let version = tag
                    .strip_prefix('v')
                    .ok_or("Use a v-prefixed version tag.")?;
                Version::parse(version).map_err(err)?;
                self.head = run(
                    &self.root,
                    &[
                        "rev-parse",
                        "--verify",
                        &format!("refs/tags/{tag}^{{commit}}"),
                    ],
                )?;
                self.version = version.into();
                self.notes = self
                    .board
                    .releases
                    .iter()
                    .find(|r| r.tag == tag)
                    .map(|r| r.notes.clone())
                    .unwrap_or_default();
                self.view = View::Monitor;
                self.monitor = true;
                self.verified = false;
            }
            Task::Verify(dir) => {
                host.verify(&self.origin, &self.board, &self.tag(), dir.as_deref())?;
                self.verified = true;
                self.info = "Package checksums verified.".into();
                return Ok(());
            }
        }
        if self.view != View::Pending {
            self.refresh(host)
        }
        Ok(())
    }
}
impl Dashboard {
    fn release_task(&mut self, task: Task) {
        if self.rx.is_some() {
            return;
        }
        let mut state = std::mem::take(&mut self.release);
        state.poll = None;
        let host = self.release_host();
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.status = "Checking release…".into();
        thread::spawn(move || {
            let changed = matches!(task, Task::Ship | Task::Push);
            if let Err(e) = state.work(task, &host) {
                state.error = e;
                state.monitor = false
            }
            if changed {
                let _ = tx.send(Event::Status(
                    state.root.clone(),
                    inspect(&state.root, false),
                ));
            }
            let _ = tx.send(Event::Release(Box::new(state)));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn fixture() -> (tempfile::TempDir, State) {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("repo");
        fs::create_dir(&p).unwrap();
        let git = |args: &[&str]| run(&p, args).unwrap();
        git(&["init", "-b", "main"]);
        for (k, v) in [
            ("user.email", "test@example.org"),
            ("user.name", "Example"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git(&["config", k, v]);
        }
        fs::write(
            p.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"1.2.3\" # preserve\n",
        )
        .unwrap();
        fs::write(
            p.join("Cargo.lock"),
            "version = 4\n[[package]]\nname = \"demo\"\nversion = \"1.2.3\"\n",
        )
        .unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-m", "Improve sprites"]);
        let bare = t.path().join("origin.git");
        git(&["init", "--bare", bare.to_str().unwrap()]);
        git(&["remote", "add", "origin", bare.to_str().unwrap()]);
        let mut s = State {
            root: p,
            ..Default::default()
        };
        s.load().unwrap();
        (t, s)
    }
    #[test]
    fn release_uses_only_reviewed_files_and_atomic_refs() {
        let (_t, mut s) = fixture();
        assert_eq!(s.version, "1.2.4");
        s.prepare().unwrap();
        assert_eq!(s.edits.len(), 3);
        assert!(clean(&s.root).unwrap());
        s.ship().unwrap();
        assert!(s.pushed && clean(&s.root).unwrap());
        assert_eq!(
            run(&s.root, &["cat-file", "-t", "refs/tags/v1.2.4"]).unwrap(),
            "tag"
        );
        let refs = run(&s.root, &["ls-remote", "origin"]).unwrap();
        for r in ["refs/heads/main", "refs/tags/v1.2.4^{}"] {
            assert!(refs.contains(&format!("{}\t{r}", s.head)))
        }
        assert!(run(&s.root, &["show", "HEAD:Cargo.toml"])
            .unwrap()
            .contains("\"1.2.4\" # preserve"));
        assert!(run(&s.root, &["show", "HEAD:Cargo.lock"])
            .unwrap()
            .contains("1.2.4"));
        assert!(s.check(false).is_err());
    }
    #[test]
    fn changed_tree_and_diverged_origin_stop_before_writes() {
        let (t, mut s) = fixture();
        s.prepare().unwrap();
        fs::write(s.root.join("local"), "untouched").unwrap();
        assert!(s.ship().is_err());
        fs::remove_file(s.root.join("local")).unwrap();
        let p = &s.root;
        run(p, &["branch", "old"]).unwrap();
        run(p, &["commit", "--allow-empty", "-m", "remote"]).unwrap();
        run(p, &["push", "origin", "main"]).unwrap();
        run(p, &["switch", "old"]).unwrap();
        run(p, &["branch", "-D", "main"]).unwrap();
        run(p, &["branch", "-m", "main"]).unwrap();
        run(p, &["commit", "--allow-empty", "-m", "local"]).unwrap();
        s.head = head(p).unwrap();
        assert!(s.ship().is_err());
        assert!(!t.path().join("repo/CHANGELOG.md").exists());
        assert!(clean(&s.root).unwrap());
    }
    #[test]
    fn local_tag_only_does_not_create_commit() {
        let (_t, mut s) = fixture();
        s.index = s.projects.len();
        s.log = false;
        s.push = false;
        let before = s.head.clone();
        s.prepare().unwrap();
        s.ship().unwrap();
        assert_eq!(before, s.head);
        assert!(run(&s.root, &["ls-remote", "origin"]).unwrap().is_empty());
    }
    #[test]
    fn formats_preserve_unrelated_versions() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        for (file, text) in [
            ("pyproject.toml", "[tool.poetry]\nversion = '1.2.3'\n"),
            (
                "package.json",
                r#"{"unrelated":{"version":"1.2.3"},"version":"1.2.3"}"#,
            ),
            (
                "package-lock.json",
                r#"{"version":"1.2.3","packages":{"":{"version":"1.2.3"},"node_modules/lib":{"version":"1.2.3"}}}"#,
            ),
            ("project.godot", "[application]\nconfig/version=\"1.2.3\"\n"),
            (
                "ProjectSettings/ProjectSettings.asset",
                "PlayerSettings:\n  bundleVersion: 1.2.3\n",
            ),
            ("VERSION", "1.2.3\n"),
            ("custom.cfg", "release=1.2.3\n"),
        ] {
            let f = p.join(file);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, text).unwrap()
        }
        let mut s = State {
            root: p.into(),
            projects: project::detect(p),
            custom: "custom.cfg".into(),
            field: "release".into(),
            version: "1.2.4".into(),
            ..Default::default()
        };
        assert_eq!(s.projects.len(), 5);
        for i in [0, 1, 2, 3, 4, 6] {
            s.index = i;
            for e in project::prepare(&s).unwrap() {
                assert!(e.after.contains("1.2.4"));
                if e.file.ends_with(".json") {
                    assert!(e.after.contains("1.2.3"))
                }
            }
        }
        s.custom = "../VERSION".into();
        assert!(project::prepare(&s).is_err());
    }
}

#[cfg(test)]
mod recovery {
    use super::*;
    #[test]
    fn failed_atomic_push_reuses_reviewed_commit_and_tag() {
        let (t, mut s) = super::tests::fixture();
        let remote = t.path().join("origin.git");
        run(&remote, &["config", "receive.advertiseAtomic", "false"]).unwrap();
        s.prepare().unwrap();
        assert!(s.ship().is_err());
        assert!(s.view == View::Pending);
        let commit = head(&s.root).unwrap();
        assert_eq!(run(&s.root, &["ls-remote", "origin"]).unwrap(), "");
        s.separate = true;
        s.send().unwrap();
        assert_eq!(commit, head(&s.root).unwrap());
        assert_eq!(
            commit,
            run(&remote, &["rev-parse", "refs/tags/v1.2.4^{}"]).unwrap()
        );
    }
    #[test]
    fn duplicate_tag_and_custom_path_are_refused() {
        let (_t, mut s) = super::tests::fixture();
        run(&s.root, &["push", "origin", "HEAD:refs/tags/v1.2.4"]).unwrap();
        assert!(s.prepare().unwrap_err().contains("Remote tag"));
        s.push = false;
        s.index = s.projects.len() + 1;
        s.custom = ".git/config".into();
        assert!(s.prepare().is_err());
    }
}
