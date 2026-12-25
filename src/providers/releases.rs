use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};

pub struct Host(Result<Client>);
#[derive(Default, Clone)]
pub struct Board {
    pub service: String,
    pub issues: Vec<String>,
    pub releases: Vec<Release>,
    pub runs: Vec<Run>,
    pub assets: Vec<String>,
    pub asset_key: String,
    pub publish: bool,
    pub draft: bool,
    pub current: Option<Release>,
    pub cli: bool,
    pub retry: bool,
    pub link: String,
}
#[derive(Clone, Default)]
pub struct Release {
    pub tag: String,
    pub draft: bool,
    pub notes: String,
    id: u64,
    assets: Vec<String>,
    asset_key: String,
    pub link: String,
}
#[derive(Clone)]
pub struct Run {
    pub id: u64,
    pub name: String,
    pub status: String,
    pub reference: String,
    pub link: String,
    pub failed_only: bool,
    sha: String,
    definition: u64,
    target: Value,
}
impl Run {
    pub fn retryable(&self) -> bool {
        matches!(
            self.status.as_str(),
            "failed"
                | "failure"
                | "error"
                | "cancelled"
                | "canceled"
                | "timed_out"
                | "stopped"
                | "aborted"
                | "action_required"
                | "startup_failure"
                | "partiallysucceeded"
        )
    }
    pub fn passed(&self) -> bool {
        matches!(
            self.status.as_str(),
            "success" | "succeeded" | "successful" | "skipped" | "neutral"
        )
    }
}
impl Dashboard {
    pub fn release_host(&self) -> Host {
        Host(self.client())
    }
    pub fn release_account(&self) -> String {
        self.settings.prefs.providers.name()
    }
}
fn text(v: &Value, paths: &[&str]) -> String {
    paths
        .iter()
        .find_map(|k| {
            v.pointer(k)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default()
        .to_owned()
}
fn link(v: &Value, paths: &[&str]) -> String {
    let u = text(v, paths);
    if Url::parse(&u)
        .is_ok_and(|x| x.scheme() == "https" && x.username().is_empty() && x.password().is_none())
    {
        u
    } else {
        String::new()
    }
}
fn list(data: &Value) -> Result<&Vec<Value>> {
    for field in ["workflow_runs", "runs", "value", "values", "data"] {
        if let Some(a) = data[field].as_array() {
            return Ok(a);
        }
    }
    data.as_array()
        .ok_or_else(|| "Unexpected list response.".into())
}
fn route(k: Kind, key: &str) -> String {
    let path = key.split('/').map(enc).collect::<Vec<_>>().join("/");
    match k {
        Gitlab => format!("projects/{}", enc(key)),
        Bitbucket => format!("repositories/{path}"),
        Azure => format!("{}/_apis/build", path.split('/').next().unwrap_or("")),
        DataCenter => format!(
            "projects/{}/repos/{}",
            path.split('/').next().unwrap_or(""),
            path.rsplit('/').next().unwrap_or("")
        ),
        _ => format!("repos/{path}"),
    }
}
fn runs_url(k: Kind, base: &str, sha: &str, tag: &str) -> String {
    match k {
        Gitlab => format!(
            "{base}/pipelines?per_page=50{}",
            if tag.is_empty() {
                String::new()
            } else {
                format!("&sha={sha}&ref={}", enc(tag))
            }
        ),
        Azure => format!("{base}/builds?api-version=7.1&$top=100"),
        Bitbucket => format!("{base}/pipelines/?sort=-created_on&pagelen=50"),
        DataCenter => format!("{base}/commits/{sha}/builds"),
        _ => format!(
            "{base}/actions/runs?per_page=60{}",
            if tag.is_empty() || !matches!(k, Github | Enterprise) {
                String::new()
            } else {
                format!("&head_sha={sha}")
            }
        ),
    }
}
fn run(k: Kind, v: &Value) -> Run {
    let status = text(
        v,
        &[
            "/conclusion",
            "/result",
            "/state/result/name",
            "/state/name",
            "/status",
            "/state",
        ],
    )
    .to_lowercase();
    let id = v["id"]
        .as_u64()
        .or_else(|| v["build_number"].as_u64())
        .unwrap_or_default();
    let reference = text(
        v,
        &[
            "/head_branch",
            "/ref",
            "/sourceBranch",
            "/target/ref_name",
            "/branch",
        ],
    );
    Run {
        id,
        status: status.clone(),
        reference: reference
            .trim_start_matches("refs/tags/")
            .trim_start_matches("refs/heads/")
            .into(),
        name: text(
            v,
            &[
                "/name",
                "/workflow_name",
                "/display_title",
                "/definition/name",
                "/target/selector/pattern",
                "/source",
                "/key",
            ],
        ),
        sha: text(
            v,
            &[
                "/head_sha",
                "/sha",
                "/sourceVersion",
                "/target/commit/hash",
                "/commit/id",
            ],
        ),
        link: link(
            v,
            &[
                "/html_url",
                "/web_url",
                "/_links/web/href",
                "/links/html/href",
                "/url",
            ],
        ),
        definition: v["definition"]["id"].as_u64().unwrap_or_default(),
        target: if k == Azure {
            v["sourceBranch"].clone()
        } else {
            v["target"].clone()
        },
        failed_only: matches!(k, Github | Enterprise) && status == "failure",
    }
}
fn releases(c: &Client, base: &str) -> Result<Vec<Release>> {
    let raw = c.get(&format!("{base}/releases"), None)?;
    Ok(list(&raw)?
        .iter()
        .map(|v| Release {
            tag: text(v, &["/tag_name"]),
            draft: v["draft"] == true,
            id: v["id"].as_u64().unwrap_or_default(),
            notes: text(v, &["/body", "/description"]),
            link: link(v, &["/html_url", "/_links/self"]),
            asset_key: v["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| {
                    format!(
                        "{}:{}:{}:{};",
                        a["id"], a["size"], a["updated_at"], a["digest"]
                    )
                })
                .collect(),
            assets: v["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| a["name"].as_str().map(str::to_owned))
                .collect(),
        })
        .collect())
}
impl Host {
    fn context(&self, origin: &str) -> Result<(&Client, String)> {
        let c = self.0.as_ref().map_err(Clone::clone)?;
        let key=c.profile.local_key(origin).filter(|s|valid_repo(s)).ok_or("Select a matching account to load hosted runs and releases. Git tags work independently.")?;
        Ok((c, key))
    }
    pub fn board(&self, origin: &str, sha: &str, tag: String) -> Board {
        let mut b = Board::default();
        if origin.is_empty() {
            return b;
        }
        let (c, key) = match self.context(origin) {
            Ok(x) => x,
            Err(e) => {
                b.issues.push(e);
                return b;
            }
        };
        let k = c.profile.kind;
        b.service = k.title().into();
        if k == Generic {
            return b;
        }
        b.cli = c.cli;
        b.link = c
            .profile
            .clone_url(&key)
            .unwrap_or_default()
            .trim_end_matches(".git")
            .into();
        let base = route(k, &key);
        if matches!(k, Github | Enterprise | Gitlab | Forgejo | Gitea | Codeberg) {
            match releases(c, &base) {
                Ok(items) => {
                    b.current = items.iter().find(|r| r.tag == tag).cloned();
                    b.assets = b
                        .current
                        .as_ref()
                        .map(|r| r.assets.clone())
                        .unwrap_or_default();
                    b.asset_key = b
                        .current
                        .as_ref()
                        .map(|r| r.asset_key.clone())
                        .unwrap_or_default();
                    b.releases = items;
                    b.publish = true;
                    b.draft = k != Gitlab;
                }
                Err(e) => b.issues.push(format!("Releases · {e}")),
            }
        }
        let result = c.get(&runs_url(k, &base, sha, &tag), None).and_then(|raw| {
            let mut runs = vec![];
            for row in list(&raw)? {
                if k == Azure
                    && !text(row, &["/repository/name"])
                        .eq_ignore_ascii_case(key.rsplit('/').next().unwrap_or(""))
                {
                    continue;
                }
                let r = run(k, row);
                if !tag.is_empty()
                    && k != DataCenter
                    && (r.sha != sha || (!r.reference.is_empty() && r.reference != tag))
                {
                    continue;
                }
                runs.push(r)
            }
            Ok(runs)
        });
        match result {
            Ok(runs) => {
                b.runs = runs;
                b.retry = k != DataCenter
            }
            Err(e) => b.issues.push(format!("Workflow runs · {e}")),
        }
        b
    }
    pub fn retry(&self, origin: &str, r: &Run, failed: bool) -> Result<()> {
        let (c, key) = self.context(origin)?;
        if !r.retryable() || r.id == 0 || failed && !r.failed_only {
            return Err("Run cannot be retried.".into());
        }
        let k = c.profile.kind;
        let base = route(k, &key);
        let (endpoint, body) = match k {
            Gitlab => (format!("{base}/pipelines/{}/retry", r.id), None),
            Azure if r.definition > 0 && !r.sha.is_empty() => (
                format!("{base}/builds?api-version=7.1"),
                Some(
                    json!({"definition":{"id":r.definition},"sourceBranch":r.target,"sourceVersion":r.sha}),
                ),
            ),
            Bitbucket if r.target.is_object() && !r.sha.is_empty() => {
                (format!("{base}/pipelines/"), Some(bitbucket_retry(r)?))
            }
            Github | Enterprise | Forgejo | Gitea | Codeberg => (
                format!(
                    "{base}/actions/runs/{}/{}",
                    r.id,
                    if failed { "rerun-failed-jobs" } else { "rerun" }
                ),
                None,
            ),
            _ => return Err("Retry this build from its CI provider.".into()),
        };
        c.request(&endpoint, "POST", body.map(|v| v.to_string()).as_deref())?;
        Ok(())
    }
    pub fn publish(
        &self,
        origin: &str,
        board: &Board,
        tag: &str,
        notes: &str,
        publish: bool,
    ) -> Result<()> {
        let (c, key) = self.context(origin)?;
        let k = c.profile.kind;
        if !board.publish || !publish && !board.draft || notes.trim().is_empty() {
            return Err("Release action unavailable.".into());
        }
        let base = route(k, &key);
        let current = releases(c, &base)?.into_iter().find(|r| r.tag == tag);
        if current.as_ref().is_some_and(|r| !r.draft)
            || current
                .as_ref()
                .map(|r| (&r.notes, r.id, &r.assets, &r.asset_key))
                != board
                    .current
                    .as_ref()
                    .map(|r| (&r.notes, r.id, &r.assets, &r.asset_key))
        {
            return Err("Release changed. Refresh before publishing.".into());
        }
        let mut endpoint = format!("{base}/releases");
        let mut method = "POST";
        let body = if k == Gitlab {
            json!({"tag_name":tag,"name":tag,"description":notes})
        } else {
            if let Some(r) = current {
                if r.id == 0 {
                    return Err("Invalid release ID.".into());
                }
                method = "PATCH";
                endpoint.push_str(&format!("/{}", r.id));
            }
            let mut payload = json!({"tag_name":tag,"body":notes,"draft":!publish,"prerelease":semver::Version::parse(tag.trim_start_matches('v')).is_ok_and(|v|!v.pre.is_empty())});
            if method == "POST" {
                payload["name"] = format!("{} {tag}", key.rsplit('/').next().unwrap_or("")).into()
            }
            payload
        };
        c.request(&endpoint, method, Some(&body.to_string()))?;
        Ok(())
    }
    pub fn verify(&self, origin: &str, b: &Board, tag: &str, folder: Option<&Path>) -> Result<()> {
        if let Some(dir) = folder {
            return verify_files(dir, &b.assets);
        }
        let (c, key) = self.context(origin)?;
        if !c.cli {
            return Err("Choose a folder of downloaded assets.".into());
        }
        let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut cmd = tools::github_cli();
        cmd.args([
            "release",
            "download",
            tag,
            "--repo",
            &format!("github.com/{key}"),
            "--dir",
        ])
        .arg(temp.path());
        command(&mut cmd, None)?;
        verify_files(temp.path(), &b.assets)
    }
}
fn bitbucket_retry(run: &Run) -> Result<Value> {
    // Pipeline responses include links and other read-only fields. Submit just
    // the original selector, ref and pinned commit for a replacement run.
    let source = &run.target;
    let mut target =
        json!({"type":"pipeline_commit_target","commit":{"type":"commit","hash":run.sha}});
    if matches!(source["ref_type"].as_str(), Some("branch" | "tag")) {
        target["type"] = "pipeline_ref_target".into();
        target["ref_type"] = source["ref_type"].clone();
        target["ref_name"] = source["ref_name"].clone();
    } else if source["type"] != "pipeline_commit_target" {
        return Err("Retry this pipeline target in Bitbucket.".into());
    }
    if let Some(selector) = source.get("selector").filter(|s| s.is_object()) {
        target["selector"] = json!({"type":selector["type"],"pattern":selector["pattern"]});
    }
    Ok(json!({"target":target}))
}
fn verify_files(dir: &Path, names: &[String]) -> Result<()> {
    let manifest = fs::read_to_string(dir.join("SHA256SUMS")).map_err(|_| "Missing SHA256SUMS.")?;
    let mut seen = BTreeSet::new();
    for line in manifest.lines() {
        let (hash, name) = line.split_once(' ').ok_or("Invalid SHA256SUMS.")?;
        let name = name.trim_start().trim_start_matches('*');
        if !safe_part(name)
            || name.contains(':')
            || !names.iter().any(|n| n == name)
            || !seen.insert(name)
        {
            return Err("Unexpected checksum entry.".into());
        }
        let p = dir.join(name);
        if p.is_symlink() {
            return Err("Expected regular packages.".into());
        }
        let mut file = fs::File::open(p).map_err(|_| format!("Missing {name}"))?;
        let mut digest = Sha256::new();
        std::io::copy(&mut file, &mut digest).map_err(|e| e.to_string())?;
        if !format!("{:x}", digest.finalize()).eq_ignore_ascii_case(hash) {
            return Err(format!("Checksum mismatch for {name}"));
        }
    }
    if seen.is_empty()
        || !names
            .iter()
            .all(|n| n == "SHA256SUMS" || seen.contains(n.as_str()))
    {
        return Err("Incomplete checksums.".into());
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn local_release_transport(base: &str) {
    let make = |kind| {
        Host(Ok(Client {
            profile: Profile {
                kind,
                base: base.into(),
                ..Default::default()
            },
            token: "example-only".into(),
            cli: false,
        }))
    };
    let host = make(Enterprise);
    let origin = format!("{base}/studio/app.git");
    for kind in [Gitlab, Gitea, Forgejo, Codeberg, Azure, DataCenter] {
        let provider = make(kind);
        let url = match kind {
            Azure => format!("{base}/studio/_git/app"),
            DataCenter => format!("{base}/scm/studio/app.git"),
            _ => origin.clone(),
        };
        let b = provider.board(&url, "abc", "v1.2.3".into());
        assert!(b.issues.is_empty(), "{kind:?}: {:?}", b.issues);
        assert_eq!(b.runs.len(), 1, "{kind:?}");
        if kind == DataCenter {
            assert!(!b.retry)
        } else {
            provider.retry(&url, &b.runs[0], false).unwrap();
        }
        if kind == Gitlab {
            assert!(!b.draft);
            provider
                .publish(&url, &b, "v1.2.3", "Release", true)
                .unwrap();
        }
    }
    let board = host.board(&origin, "abc", "v1.2.3".into());
    assert!(board.issues.is_empty(), "{:?}", board.issues);
    assert_eq!(board.runs.len(), 2);
    assert!(board.current.as_ref().unwrap().draft);
    assert!(host.retry(&origin, &board.runs[0], true).is_err());
    host.retry(&origin, &board.runs[0], false).unwrap();
    host.retry(&origin, &board.runs[1], true).unwrap();
    host.publish(&origin, &board, "v1.2.3", "Reviewed\nnotes", true)
        .unwrap();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_bitbucket_run_keeps_the_original_revision() {
        let r = run(
            Bitbucket,
            &json!({"build_number":17,"state":{"result":{"name":"STOPPED"}},"target":{"ref_type":"tag","ref_name":"v1.0.0","commit":{"hash":"abc","links":{}}}}),
        );
        assert!(r.retryable());
        let payload = bitbucket_retry(&r).unwrap();
        assert_eq!(payload["target"]["ref_name"], "v1.0.0");
        assert_eq!(
            payload["target"]["commit"],
            json!({"type":"commit","hash":"abc"})
        );
    }
    #[test]
    fn release_routes_and_terminal_states() {
        for k in KINDS {
            let key = "studio/app";
            let base = route(k, key);
            match k {
                Generic => continue,
                Gitlab => assert_eq!(base, "projects/studio%2Fapp"),
                Azure => assert_eq!(base, "studio/_apis/build"),
                Bitbucket => assert_eq!(base, "repositories/studio/app"),
                DataCenter => assert_eq!(base, "projects/studio/repos/app"),
                _ => assert_eq!(base, "repos/studio/app"),
            }
            for state in ["cancelled", "canceled", "failure", "stopped", "timed_out"] {
                let r = run(k, &json!({"id":20,"status":state}));
                assert!(r.retryable());
                assert_eq!(
                    r.failed_only,
                    matches!(k, Github | Enterprise) && state == "failure"
                )
            }
            assert!(!run(k, &json!({"status":"in_progress"})).retryable())
        }
    }
    #[test]
    fn checksum_manifest_requires_every_package() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let assets = vec!["demo.zip".into(), "SHA256SUMS".into()];
        fs::write(p.join("demo.zip"), b"abc").unwrap();
        fs::write(
            p.join("SHA256SUMS"),
            format!("{:x}  demo.zip\n", Sha256::digest(b"abc")),
        )
        .unwrap();
        verify_files(p, &assets).unwrap();
        fs::write(p.join("demo.zip"), b"changed").unwrap();
        assert!(verify_files(p, &assets).is_err());
        fs::write(p.join("SHA256SUMS"), "").unwrap();
        assert!(verify_files(p, &assets).is_err());
    }
}
