// Profiles store routing and display preferences only. API credentials live in Session.
use super::*;
use egui::Ui;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Write;
use url::Url;
type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Kind {
    #[default]
    Github,
    Enterprise,
    Gitlab,
    Bitbucket,
    DataCenter,
    Azure,
    Gitea,
    Forgejo,
    Codeberg,
    Generic,
}
use Kind::*;
pub mod releases;
const KINDS: [Kind; 10] = [
    Github, Enterprise, Gitlab, Bitbucket, DataCenter, Azure, Gitea, Forgejo, Codeberg, Generic,
];
impl Kind {
    fn title(self) -> &'static str {
        match self {
            Github => "GitHub",
            Enterprise => "GitHub Enterprise",
            Gitlab => "GitLab",
            Bitbucket => "Bitbucket Cloud",
            DataCenter => "Bitbucket Data Center",
            Azure => "Azure DevOps",
            Gitea => "Gitea",
            Forgejo => "Forgejo",
            Codeberg => "Codeberg",
            Generic => "Generic Git",
        }
    }
    fn default_url(self) -> &'static str {
        match self {
            Github => "https://github.com",
            Gitlab => "https://gitlab.com",
            Bitbucket => "https://bitbucket.org",
            Azure => "https://dev.azure.com/",
            Codeberg => "https://codeberg.org",
            _ => "",
        }
    }
    fn custom(self) -> bool {
        matches!(
            self,
            Enterprise | Gitlab | DataCenter | Azure | Gitea | Forgejo
        )
    }
}
#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    kind: Kind,
    label: String,
    base: String,
    user: String,
    workspace: String,
    catalog: String,
    #[serde(default)]
    ssh: bool,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    accounts: Vec<Profile>,
    active: usize,
}
#[derive(Default)]
pub struct Session {
    inspected: Option<usize>,
    keys: BTreeMap<String, String>,
    form: Option<Profile>,
    editing: Option<usize>,
    secret: String,
    error: String,
    pub review: Option<String>,
    issues: bool,
    cards: Vec<Card>,
    review_error: String,
    pub request: Option<String>,
    origin_missing: bool,
}
pub struct Card {
    description: String,
    state: String,
    branches: String,
    title: String,
    url: String,
    number: String,
    author: String,
}
pub type Catalog = BTreeMap<String, String>;
fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}
fn safe_part(s: &str) -> bool {
    !s.trim().is_empty()
        && !matches!(s, "." | "..")
        && !s.contains(['/', '\\', '?', '#'])
        && !s.chars().any(char::is_control)
}
fn valid_repo(s: &str) -> bool {
    s.split('/').all(safe_part) && library::valid_name(s.rsplit('/').next().unwrap_or_default())
}
fn https(raw: &str) -> Result<Url> {
    let u = Url::parse(raw).map_err(|_| "Enter an HTTPS server URL.")?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || raw.contains(['@', '\\'])
        || raw.chars().any(char::is_control)
    {
        return Err("Use HTTPS without credentials, query parameters or fragments.".into());
    }
    Ok(u)
}
// A remote identity includes the host, port and full path. Never keep userinfo.
pub fn identity(s: &str) -> Option<String> {
    let u = if s.contains("://") {
        Url::parse(s).ok()?
    } else {
        let (host, path) = s.split_once(':')?;
        if !host.starts_with("git@") {
            return None;
        }
        Url::parse(&format!("ssh://{host}/{path}")).ok()?
    };
    if !matches!(u.scheme(), "https" | "http" | "git" | "ssh" | "git+ssh") {
        return None;
    }
    let mut host = u.host_str()?.to_ascii_lowercase();
    if let Some(port) = u.port().filter(|p| !(u.scheme() == "ssh" && *p == 22)) {
        host.push_str(&format!(":{port}"))
    }
    let path = percent_encoding::percent_decode_str(u.path())
        .decode_utf8()
        .ok()?
        .trim_matches('/')
        .to_ascii_lowercase();
    let path = path.strip_suffix(".git").unwrap_or(&path);
    if !valid_repo(path) {
        return None;
    }
    if host == "ssh.dev.azure.com" {
        let mut parts = path.strip_prefix("v3/")?.splitn(3, '/');
        return Some(format!(
            "dev.azure.com/{}/{}/_git/{}",
            parts.next()?,
            parts.next()?,
            parts.next()?
        ));
    }
    if host == "ssh.github.com:443" || host == "ssh.github.com" {
        host = "github.com".into()
    }
    Some(format!("{host}/{path}"))
}
fn generic(raw: &str) -> Result<Catalog> {
    let mut out = Catalog::new();
    for s in raw.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let ok = if s.starts_with("https://") {
            https(s).is_ok()
        } else if s.starts_with("ssh://") {
            Url::parse(s).is_ok_and(|u| u.password().is_none())
        } else {
            s.starts_with("git@") && !s.contains("://")
        };
        if !ok || s.contains(['?', '#', '\\']) || s.chars().any(char::is_whitespace) {
            return Err(
                "Provide one HTTPS or SSH clone URL per line without passwords or tokens.".into(),
            );
        }
        let id = identity(s).ok_or("Check the host and path of each clone URL.")?;
        let (_, path) = id.split_once('/').ok_or("Missing path")?;
        let name = if s.contains("://") {
            s.split_once("://").unwrap().1.split_once('/').unwrap().1
        } else {
            s.split_once(':').unwrap().1
        };
        let name = name.trim_matches('/');
        let name = name.strip_suffix(".git").unwrap_or(name);
        if !valid_repo(name) || path.is_empty() || out.insert(name.into(), s.into()).is_some() {
            return Err("Use unique repository paths and valid folder names.".into());
        }
    }
    if out.is_empty() {
        return Err("Add a clone URL to start this collection.".into());
    }
    Ok(out)
}
impl Profile {
    fn validate(&mut self) -> Result<()> {
        self.label = self.label.trim().to_owned();
        if self.label.is_empty() || self.label.chars().any(char::is_control) {
            return Err("Give this account a name.".into());
        }
        if self.kind == Generic {
            generic(&self.catalog)?;
            return Ok(());
        }
        if !self.kind.custom() {
            self.base = self.kind.default_url().into()
        }
        let u = https(self.base.trim())?;
        if self.kind == Azure && u.path().trim_matches('/').is_empty() {
            return Err("Include the Azure organization or collection in the URL.".into());
        }
        if self.kind == Bitbucket
            && (!safe_part(&self.workspace) || self.user.is_empty() || self.user.contains(':'))
        {
            return Err("Enter your Atlassian email and workspace slug.".into());
        }
        self.base = u.to_string().trim_end_matches('/').into();
        Ok(())
    }
    fn api(&self) -> String {
        match self.kind {
            Github => "https://api.github.com".into(),
            Bitbucket => "https://api.bitbucket.org/2.0".into(),
            Enterprise if self.base.ends_with(".ghe.com") => {
                self.base.replacen("https://", "https://api.", 1)
            }
            k => format!(
                "{}{}",
                self.base,
                match k {
                    Enterprise => "/api/v3",
                    Gitlab => "/api/v4",
                    DataCenter => "/rest/api/latest",
                    Gitea | Forgejo | Codeberg => "/api/v1",
                    _ => "",
                }
            ),
        }
    }
    fn list(&self) -> String {
        match self.kind {
            Github | Enterprise => "user/repos?per_page=100".into(),
            Gitlab => "projects?membership=true&simple=true&per_page=100".into(),
            Bitbucket => format!("repositories/{}?pagelen=100", enc(&self.workspace)),
            DataCenter => "repos?limit=100".into(),
            Azure => "_apis/git/repositories?api-version=7.1".into(),
            Gitea | Forgejo | Codeberg => "user/repos?limit=50".into(),
            Generic => String::new(),
        }
    }
    fn clone_url(&self, repo: &str) -> Result<String> {
        if !valid_repo(repo) {
            return Err("Invalid repository path".into());
        }
        let path = repo.split('/').map(enc).collect::<Vec<_>>().join("/");
        let suffix = match self.kind {
            DataCenter => format!("scm/{path}.git"),
            Azure => path.replacen('/', "/_git/", 1),
            _ => format!("{path}.git"),
        };
        Ok(format!("{}/{suffix}", self.base))
    }
    fn entry(&self, v: &Value) -> Result<(String, String)> {
        let field = |path: &str| {
            v.pointer(path)
                .and_then(Value::as_str)
                .ok_or("Unexpected repository response")
        };
        let name = match self.kind {
            Gitlab => field("/path_with_namespace")?.into(),
            DataCenter => format!("{}/{}", field("/project/key")?, field("/slug")?),
            Azure => format!("{}/{}", field("/project/name")?, field("/name")?),
            _ => field("/full_name")?.into(),
        };
        let mut url = self.clone_url(&name)?;
        if self.ssh {
            let ssh = ["ssh_url", "ssh_url_to_repo", "sshUrl"]
                .iter()
                .find_map(|field| v[*field].as_str())
                .or_else(|| {
                    v["links"]["clone"]
                        .as_array()?
                        .iter()
                        .find(|link| link["name"] == "ssh")?["href"]
                        .as_str()
                });
            if let Some(ssh) = ssh.filter(|s| s.starts_with("git@") || s.starts_with("ssh://")) {
                if !ssh.chars().any(char::is_whitespace)
                    && !ssh.contains(['?', '#'])
                    && self.local_key(ssh) == Some(name.to_ascii_lowercase())
                    && !Url::parse(ssh).is_ok_and(|u| u.password().is_some())
                {
                    url = ssh.into();
                }
            }
        }
        Ok((name, url))
    }
    fn endpoint(&self, repo: &str, issues: bool) -> Result<String> {
        if !valid_repo(repo) {
            return Err("Invalid repository".into());
        }
        let (org, name) = repo.split_once('/').ok_or("Missing project")?;
        let (a, b) = (enc(org), enc(name));
        Ok(match self.kind{
 Gitlab=>format!("projects/{}/{}?state=opened&per_page=50",enc(repo),if issues{"issues"}else{"merge_requests"}),
 Bitbucket=>format!("repositories/{a}/{b}/{}?pagelen=50",if issues{"issues"}else{"pullrequests"}),
 DataCenter if issues=>return Err("This server uses an external issue tracker.".into()),
 DataCenter=>format!("projects/{a}/repos/{b}/pull-requests?state=OPEN&limit=50"),
 Azure if issues=>format!("{a}/_apis/wit/wiql?$top=50&api-version=7.1"),
 Azure=>format!("{a}/_apis/git/repositories/{b}/pullrequests?searchCriteria.status=active&api-version=7.1"),
 Generic=>return Err("Generic Git has no review API.".into()),
 _=>format!("repos/{a}/{b}/{}?state=open&{}",if issues{"issues"}else{"pulls"},if matches!(self.kind,Github|Enterprise){"per_page=50"}else{"limit=50"})
 })
    }
}
fn quoted(s: &str) -> Result<String> {
    if s.chars().any(char::is_control) {
        return Err("Remove line breaks and control characters.".into());
    }
    Ok(format!(
        "\"{}\"",
        s.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}
struct Client {
    profile: Profile,
    token: String,
    cli: bool,
}
impl Client {
    fn config(&self, endpoint: &str, post: Option<&str>) -> Result<String> {
        let p = &self.profile;
        let mut data = format!("url = {}\n", quoted(&format!("{}/{}", p.api(), endpoint))?);
        if !self.token.is_empty() {
            let auth = match p.kind {
                Azure => format!("user = {}", quoted(&format!(":{}", self.token))?),
                Bitbucket => format!("user = {}", quoted(&format!("{}:{}", p.user, self.token))?),
                _ => format!(
                    "header = {}",
                    quoted(&format!(
                        "Authorization: {} {}",
                        if matches!(p.kind, Gitea | Forgejo | Codeberg) {
                            "token"
                        } else {
                            "Bearer"
                        },
                        self.token
                    ))?
                ),
            };
            data.push_str(&auth);
            data.push('\n');
        }
        if let Some(body) = post {
            data.push_str(&format!(
                "header = \"Content-Type: application/json\"\ndata = {}\n",
                quoted(body)?
            ))
        }
        Ok(data)
    }
    fn get(&self, endpoint: &str, post: Option<&str>) -> Result<Value> {
        self.request(endpoint, if post.is_some() { "POST" } else { "GET" }, post)
    }
    fn request(&self, endpoint: &str, method: &str, post: Option<&str>) -> Result<Value> {
        if self.cli {
            let mut cmd = tools::github_cli();
            cmd.env("GH_PROMPT_DISABLED", "1");
            cmd.args(["api", "--hostname", "github.com", endpoint]);
            cmd.args(["--method", method]);
            if post.is_some() {
                cmd.args(["--input", "-"]);
            }
            let body = command(&mut cmd, post.map(str::to_owned))?;
            return if body.trim().is_empty() {
                Ok(Value::Null)
            } else {
                json_response(body)
            };
        }
        let mut cmd = Command::new("curl");
        // Windows Schannel ignores CURL_CA_BUNDLE. Trust only the test fixture's
        // temporary CA for the loopback test, without changing the system store.
        #[cfg(all(windows, test))]
        if let Some(cert) = std::env::var_os("CURL_CA_BUNDLE") {
            cmd.args(["-q", "--cacert"]).arg(cert);
        }
        cmd.args([
            "-q",
            "--silent",
            "--globoff",
            "--proto",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "40",
            "--max-filesize",
            "33554432",
            "--write-out",
            "\n%{http_code}",
            "--config",
            "-",
        ]);
        cmd.args(["--request", method]);
        let raw = command(&mut cmd, Some(self.config(endpoint, post)?))?;
        let (body, status) = raw.rsplit_once('\n').ok_or("No response from server.")?;
        match status {
            "200" | "201" | "202" | "204" if body.trim().is_empty() => Ok(Value::Null),
            "200" | "201" | "202" => json_response(body.into()),
            "401" | "403" => Err(format!(
                "Access denied ({status}). Check the token, permissions and rate limits."
            )),
            "404" => Err("Resource unavailable. Check the server URL, scope and access.".into()),
            "410" => Err("This provider has retired the requested endpoint.".into()),
            _ => Err(format!(
                "Server returned HTTP {status}. Check the instance URL."
            )),
        }
    }
    fn catalog(&self) -> Result<Catalog> {
        self.catalog_with(|path| self.get(path, None))
    }
    fn catalog_with(&self, mut read: impl FnMut(&str) -> Result<Value>) -> Result<Catalog> {
        let p = &self.profile;
        if p.kind == Generic {
            return generic(&p.catalog);
        }
        let mut result = Catalog::new();
        let base = p.list();
        let mut endpoint = base.clone();
        for page in 1..=200 {
            let data = read(&endpoint)?;
            let rows = rows(&data)?;
            let before = result.len();
            for row in rows {
                let (name, url) = p.entry(row)?;
                result.insert(name, url);
            }
            let next = match p.kind {
                Github | Enterprise | Gitlab if rows.len() < 100 => None,
                Azure => None,
                DataCenter if data["isLastPage"] == false => Some(format!(
                    "{base}&start={}",
                    data["nextPageStart"]
                        .as_u64()
                        .ok_or("Missing page cursor")?
                )),
                DataCenter => None,
                Bitbucket if data["next"].is_null() => None,
                _ if rows.is_empty() => None,
                _ => Some(format!("{base}&page={}", page + 1)),
            };
            let Some(n) = next else { return Ok(result) };
            if before == result.len() {
                return Err("Server repeated a repository page.".into());
            }
            endpoint = n;
        }
        Err("Repository limit reached. Narrow the account scope.".into())
    }
}
fn rows(v: &Value) -> Result<&Vec<Value>> {
    v.as_array()
        .or_else(|| v["values"].as_array())
        .or_else(|| v["value"].as_array())
        .ok_or("Unexpected API response. Check the provider and server URL.".into())
}
fn json_response(s: String) -> Result<Value> {
    serde_json::from_str(&s).map_err(|_| "Expected JSON. Check the instance URL or sign-in.".into())
}
fn command(cmd: &mut Command, input: Option<String>) -> Result<String> {
    use std::process::Stdio;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|_| "Install curl or GitHub CLI to use this account.")?;
    if let Some(data) = input {
        if child
            .stdin
            .take()
            .unwrap()
            .write_all(data.as_bytes())
            .is_err()
        {
            let _ = child.wait_with_output();
            return Err("Could not send request.".into());
        }
    }
    let output = child
        .wait_with_output()
        .map_err(|_| "Provider request failed.")?;
    if !output.status.success() {
        return Err("Request failed. Check connectivity, certificate trust and sign-in.".into());
    }
    String::from_utf8(output.stdout).map_err(|_| "Invalid response encoding.".into())
}

impl Client {
    fn reviews(&self, repo: &str, issues: bool) -> Result<Vec<Card>> {
        self.reviews_with(repo, issues, |path, body| self.get(path, body))
    }
    fn reviews_with(
        &self,
        repo: &str,
        issues: bool,
        mut read: impl FnMut(&str, Option<&str>) -> Result<Value>,
    ) -> Result<Vec<Card>> {
        let p = &self.profile;
        let endpoint = p.endpoint(repo, issues)?;
        let data = if p.kind == Azure && issues {
            let query = serde_json::json!({"query":"SELECT [System.Id] FROM WorkItems WHERE [System.TeamProject] = @project AND [System.State] NOT IN ('Closed','Done','Removed') ORDER BY [System.ChangedDate] DESC"});
            let found = read(&endpoint, Some(&query.to_string()))?;
            let ids = found["workItems"]
                .as_array()
                .ok_or("Unexpected work item response")?
                .iter()
                .filter_map(|w| w["id"].as_u64())
                .take(50)
                .map(|n| n.to_string())
                .collect::<Vec<_>>();
            if ids.is_empty() {
                return Ok(vec![]);
            }
            read(
                &format!("_apis/wit/workitems?ids={}&api-version=7.1", ids.join(",")),
                None,
            )?
        } else {
            read(&endpoint, None)?
        };
        Ok(rows(&data)?
            .iter()
            .filter_map(|row| p.card(row, repo, issues))
            .collect())
    }
}
impl Profile {
    fn card(&self, v: &Value, repo: &str, issues: bool) -> Option<Card> {
        if issues && (!v["pull_request"].is_null() || !v["pull_request_meta"].is_null()) {
            return None;
        }
        let field = |paths: &[&str]| {
            paths
                .iter()
                .find_map(|path| v.pointer(path)?.as_str())
                .unwrap_or("")
                .to_owned()
        };
        let title = field(&["/title", "/fields/System.Title"]);
        if title.is_empty() {
            return None;
        }
        let number = ["iid", "number", "pullRequestId", "id"]
            .iter()
            .find_map(|k| v[*k].as_u64())?
            .to_string();
        let author = field(&[
            "/user/login",
            "/author/username",
            "/author/display_name",
            "/author/user/displayName",
            "/createdBy/displayName",
            "/fields/System.CreatedBy/displayName",
        ]);
        let mut url = field(&[
            "/html_url",
            "/web_url",
            "/links/html/href",
            "/links/self/0/href",
            "/_links/html/href",
        ]);
        if self.kind == Azure {
            let (a, b) = repo.split_once('/')?;
            url = if issues {
                format!("{}/{}/_workitems/edit/{number}", self.base, enc(a))
            } else {
                format!(
                    "{}/{}/_git/{}/pullrequest/{number}",
                    self.base,
                    enc(a),
                    enc(b)
                )
            };
        }
        if !https(&url)
            .ok()
            .zip(https(&self.base).ok())
            .is_some_and(|(a, b)| a.origin() == b.origin())
        {
            url.clear()
        }
        let source = field(&[
            "/head/ref",
            "/source_branch",
            "/source/branch/name",
            "/fromRef/displayId",
            "/sourceRefName",
        ]);
        let target = field(&[
            "/base/ref",
            "/target_branch",
            "/destination/branch/name",
            "/toRef/displayId",
            "/targetRefName",
        ]);
        let branches = if source.is_empty() || target.is_empty() {
            String::new()
        } else {
            format!(
                "{} → {}",
                source.trim_start_matches("refs/heads/"),
                target.trim_start_matches("refs/heads/")
            )
        };
        let body = field(&[
            "/body",
            "/description",
            "/content/raw",
            "/fields/System.ReproSteps",
        ]);
        let mut description = body.chars().take(6000).collect::<String>();
        if description.len() < body.len() {
            description.push_str("…")
        }
        Some(Card {
            description,
            branches,
            state: field(&["/state", "/status", "/fields/System.State"]),
            title,
            url,
            number,
            author,
        })
    }
    pub fn local_key(&self, remote: &str) -> Option<String> {
        let id = identity(remote)?;
        if self.kind == Generic {
            return self.catalog.lines().map(str::trim).find_map(|url| {
                if identity(url).as_ref() != Some(&id) {
                    return None;
                }
                generic(url)
                    .ok()?
                    .into_keys()
                    .next()
                    .map(|k| k.to_ascii_lowercase())
            });
        }
        let base = https(&self.base).ok()?;
        let prefix = format!(
            "{}{}",
            &base[url::Position::BeforeHost..url::Position::AfterPort],
            percent_encoding::percent_decode_str(base.path())
                .decode_utf8()
                .ok()?
                .trim_end_matches('/')
        )
        .to_ascii_lowercase();
        let value = id.strip_prefix(&prefix).and_then(|s| s.strip_prefix('/'));
        match self.kind {
            DataCenter => {
                let raw = value.or_else(|| {
                    let u = Url::parse(remote).ok()?;
                    if u.scheme() != "ssh" || u.host_str() != base.host_str() {
                        return None;
                    }
                    id.split_once('/').map(|(_, path)| path)
                })?;
                Some(raw.strip_prefix("scm/").unwrap_or(raw).into())
            }
            Azure => Some(value?.replace("/_git/", "/")),
            _ => Some(value?.into()),
        }
    }
}
impl Profiles {
    pub fn current(&self) -> Option<&Profile> {
        self.active
            .checked_sub(1)
            .and_then(|i| self.accounts.get(i))
    }
    fn name(&self) -> String {
        self.current()
            .map(|a| format!("{} · {}", a.kind.title(), a.label))
            .unwrap_or_else(|| "GitHub · CLI".into())
    }
    pub fn destination_key(&self, owner: &str) -> String {
        self.current().map_or_else(
            || owner.into(),
            |p| format!("{}|{}|{}|{owner}", p.base, p.label, p.workspace),
        )
    }
}
fn account_row(
    ui: &mut Ui,
    name: &str,
    host: &str,
    active: bool,
    selected: bool,
) -> egui::Response {
    let size = egui::vec2(ui.available_width(), 48.);
    let response = ui.add_sized(size, egui::SelectableLabel::new(selected, ""));
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, name)
    });
    let rect = response.rect;
    let avatar = egui::Rect::from_center_size(
        rect.left_center() + egui::vec2(24., 0.),
        egui::vec2(32., 32.),
    );
    let accent = interface::accent(ui);
    ui.painter()
        .rect_filled(avatar, 7, accent.linear_multiply(0.14));
    let initials = if host == "github.com" {
        "GH".to_owned()
    } else {
        name.chars().take(1).collect()
    };
    ui.painter().text(
        avatar.center(),
        egui::Align2::CENTER_CENTER,
        initials,
        egui::FontId::proportional(14.),
        accent,
    );
    let mut text = rect.shrink2(egui::vec2(8., 4.));
    text.min.x = avatar.right() + 10.;
    let painter = ui.painter().with_clip_rect(text);
    painter.text(
        text.left_center() - egui::vec2(0., 9.),
        egui::Align2::LEFT_CENTER,
        name,
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().strong_text_color(),
    );
    let subtitle = if active {
        format!("{host}  ·  Active")
    } else {
        host.to_owned()
    };
    painter.text(
        text.left_center() + egui::vec2(0., 9.),
        egui::Align2::LEFT_CENTER,
        subtitle,
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    response.on_hover_text(name)
}

impl Dashboard {
    fn client(&self) -> Result<Client> {
        if let Some(p) = self.settings.prefs.providers.current() {
            let mut profile = p.clone();
            profile.validate()?;
            let token = self
                .providers
                .keys
                .get(&profile.label)
                .cloned()
                .unwrap_or_default();
            if profile.kind != Generic && token.is_empty() {
                return Err("Unlock this account in Sign-in & accounts to browse.".into());
            }
            Ok(Client {
                profile,
                token,
                cli: false,
            })
        } else {
            Ok(Client {
                profile: Profile {
                    base: Github.default_url().into(),
                    ..Default::default()
                },
                token: String::new(),
                cli: true,
            })
        }
    }
    pub fn account_picker(&mut self, ui: &mut Ui) -> bool {
        let profiles = &mut self.settings.prefs.providers;
        let old = profiles.active;
        egui::ComboBox::from_id_salt("active-account")
            .width(214.)
            .selected_text(profiles.name())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut profiles.active, 0, "GitHub · CLI");
                for (i, p) in profiles.accounts.iter().enumerate() {
                    ui.selectable_value(
                        &mut profiles.active,
                        i + 1,
                        format!("{} · {}", p.kind.title(), p.label),
                    );
                }
            });
        if old != profiles.active {
            self.providers.inspected = None;
            self.providers.clear_review();
            if self.desk.paths.is_empty() {
                self.open_desk(vec![], "GitHub browser");
            }
            self.persist();
            true
        } else {
            false
        }
    }
    pub fn unlock_active(&mut self) {
        let profiles = &self.settings.prefs.providers;
        if let Some(p) = profiles.current() {
            self.providers.form = Some(p.clone());
            self.providers.editing = Some(profiles.active - 1);
            self.providers.secret.clear();
            self.providers.error.clear();
            self.open_desk(vec![], "Accounts");
        }
    }
    pub fn provider_accounts(&mut self, ui: &mut Ui) {
        if self.providers.form.is_some() {
            self.profile_form(ui);
            return;
        }
        let profiles = &self.settings.prefs.providers;
        let mut selected = self.providers.inspected.unwrap_or(profiles.active);
        if selected > profiles.accounts.len() {
            selected = 0;
        }
        let mut browse = None;
        let mut remove = None;
        ui.horizontal(|ui| {
            ui.heading("Accounts");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if interface::primary(ui, "+ Add account").clicked() {
                    self.providers.editing = None;
                    self.providers.form = Some(Profile {
                        base: Github.default_url().into(),
                        ..Default::default()
                    });
                    self.providers.error.clear();
                    self.providers.secret.clear();
                }
            });
        });
        ui.add_space(8.);
        let width = ui.available_width();
        let wide = width >= 690.;
        let list_width = if wide {
            (width * 0.32).min(310.)
        } else {
            width
        };
        let layout = if wide {
            egui::Layout::left_to_right(egui::Align::Min)
        } else {
            egui::Layout::top_down(egui::Align::Min)
        };
        ui.with_layout(layout, |ui| {
            let profiles = &self.settings.prefs.providers;
            ui.vertical(|ui| {
                ui.set_width(list_width);
                egui::Frame::group(ui.style())
                    .fill(ui.visuals().faint_bg_color)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .max_height(if wide { 384. } else { 164. })
                            .show(ui, |ui| {
                                for index in 0..=profiles.accounts.len() {
                                    let (name, host) = if index == 0 {
                                        ("GitHub CLI", "github.com")
                                    } else {
                                        let p = &profiles.accounts[index - 1];
                                        (p.label.as_str(), p.kind.title())
                                    };
                                    if account_row(
                                        ui,
                                        name,
                                        host,
                                        index == profiles.active,
                                        selected == index,
                                    )
                                    .clicked()
                                    {
                                        selected = index;
                                        self.providers.inspected = Some(index);
                                    }
                                }
                            });
                    });
            });
            let profile = selected
                .checked_sub(1)
                .map(|i| profiles.accounts[i].clone());
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                egui::Frame::group(ui.style())
                    .fill(ui.visuals().faint_bg_color)
                    .inner_margin(14)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let Some(p) = profile else {
                            ui.horizontal_wrapped(|ui| {
                                ui.heading("GitHub CLI");
                                if interface::primary(ui, "Browse").clicked() {
                                    browse = Some(0);
                                }
                            });
                            self.accounts(ui);
                            return;
                        };
                        let i = selected - 1;
                        let unlocked = self.providers.keys.contains_key(&p.label);
                        let generic = p.kind == Generic;
                        ui.horizontal_wrapped(|ui| {
                            ui.heading(&p.label);
                            if generic {
                                ui.weak("Git only");
                            } else if unlocked {
                                ui.colored_label(interface::accent(ui), "Unlocked");
                            } else {
                                ui.label("Locked");
                            }
                            if (generic || unlocked) && interface::primary(ui, "Browse").clicked() {
                                browse = Some(selected);
                            }
                        });
                        ui.weak(p.kind.title());
                        for value in [&p.base, &p.workspace, &p.user] {
                            if !value.is_empty() {
                                ui.label(value);
                            }
                        }
                        ui.add_space(6.);
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            if (!generic
                                && !unlocked
                                && interface::primary(ui, "Unlock…").clicked())
                                || ui.button("Edit account").clicked()
                            {
                                self.providers.form = Some(p.clone());
                                self.providers.editing = Some(i);
                                self.providers.secret.clear();
                                self.providers.error.clear();
                            }
                            if unlocked && !generic && ui.button("Lock account").clicked() {
                                self.providers.keys.remove(&p.label);
                                self.providers.clear_review();
                            }
                            ui.menu_button("Remove…", |ui| {
                                if ui.button("Remove account and keep local files").clicked() {
                                    remove = Some(i);
                                    ui.close_menu();
                                }
                            });
                        });
                        ui.add_space(8.);
                        if !generic {
                            ui.weak(
                                "API tokens stay in memory until you lock the account or quit.",
                            );
                        }
                        ui.weak("Git uses your SSH keys or credential helper.");
                    });
            });
        });
        if let Some(i) = remove {
            let profiles = &mut self.settings.prefs.providers;
            let p = profiles.accounts.remove(i);
            self.providers.inspected = None;
            self.providers.keys.remove(&p.label);
            if profiles.active == i + 1 {
                profiles.active = 0
            } else if profiles.active > i + 1 {
                profiles.active -= 1
            }
            self.providers.clear_review();
            self.persist()
        }
        if let Some(i) = browse {
            self.settings.prefs.providers.active = i;
            self.persist();
            self.open_desk(vec![], "GitHub browser")
        }
    }
    fn profile_fields(
        ui: &mut Ui,
        p: &mut Profile,
        old: Kind,
        secret: &mut String,
        error: &mut String,
    ) {
        if p.kind != old {
            *p = Profile {
                kind: p.kind,
                base: p.kind.default_url().into(),
                label: p.label.clone(),
                ..Default::default()
            };
            secret.clear();
            error.clear();
        }
        let field = |ui: &mut Ui, label: &str, value: &mut String, hint: &str| {
            ui.label(label);
            ui.add(
                egui::TextEdit::singleline(value)
                    .desired_width(f32::INFINITY)
                    .hint_text(hint),
            );
        };
        field(ui, "Account name", &mut p.label, "Work or personal");
        if p.kind.custom() {
            field(
                ui,
                if p.kind == Azure {
                    "Organization or collection URL"
                } else {
                    "Server URL"
                },
                &mut p.base,
                if p.kind == Azure {
                    "https://dev.azure.com/my-org"
                } else {
                    "https://git.example.org"
                },
            );
        }
        if p.kind == Generic {
            ui.label("Clone URLs · one per line");
            ui.add(
                egui::TextEdit::multiline(&mut p.catalog)
                    .desired_rows(6)
                    .desired_width(f32::INFINITY)
                    .hint_text("git@git.example.org:team/project.git"),
            );
            ui.weak("Generic servers use this list for discovery. Reviews require a hosting API.");
        } else {
            if p.kind == Bitbucket {
                field(ui, "Workspace slug", &mut p.workspace, "my-team");
                field(ui, "Atlassian email", &mut p.user, "user@example.org");
            }
            ui.checkbox(&mut p.ssh, "Prefer SSH for matching clone URLs")
                .on_hover_text("Use HTTPS when the server does not supply a matching SSH URL.");
            ui.label(if p.kind == Bitbucket {
                "Bitbucket API token · Session only"
            } else {
                "Personal access token · Session only"
            });
            ui.add(
                egui::TextEdit::singleline(secret)
                    .password(true)
                    .desired_width(f32::INFINITY)
                    .hint_text("Enter token"),
            );
            ui.weak("Use a token with read access to repositories, reviews and issues. Verify the server address before connecting.");
        }
        if !error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &*error);
        }
    }
    fn profile_form(&mut self, ui: &mut Ui) {
        let s = &mut self.providers;
        let p = s.form.as_mut().unwrap();
        ui.heading(if s.editing.is_some() {
            "Account settings"
        } else {
            "Add account"
        });
        let mut save = false;
        let mut cancel = false;
        let wide = ui.available_width() >= 675.;
        let layout = if wide {
            egui::Layout::left_to_right(egui::Align::Min)
        } else {
            egui::Layout::top_down(egui::Align::Min)
        };
        ui.add_space(5.);
        ui.with_layout(layout, |ui| {
            let old = p.kind;
            if wide {
                ui.vertical(|ui| {
                    ui.set_width(212.);
                    egui::Frame::group(ui.style())
                        .fill(ui.visuals().faint_bg_color)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for kind in KINDS {
                                if ui
                                    .add_sized(
                                        [ui.available_width(), 29.],
                                        egui::SelectableLabel::new(kind == p.kind, kind.title()),
                                    )
                                    .clicked()
                                {
                                    p.kind = kind;
                                }
                            }
                        });
                });
            } else {
                egui::ComboBox::from_id_salt("provider-kind")
                    .selected_text(p.kind.title())
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for k in KINDS {
                            ui.selectable_value(&mut p.kind, k, k.title());
                        }
                    });
            }
            ui.vertical(|ui| {
                ui.set_width(ui.available_width().min(730.));
                egui::Frame::group(ui.style())
                    .fill(ui.visuals().faint_bg_color)
                    .inner_margin(16)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 7.;
                        ui.heading(p.kind.title());
                        Self::profile_fields(ui, p, old, &mut s.secret, &mut s.error);
                        ui.separator();
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), 28.),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                save = interface::primary(ui, "Save & browse").clicked();
                                cancel = ui.button("Cancel").clicked();
                            },
                        );
                    });
            });
        });
        if save {
            if let Err(e) = p.validate() {
                s.error = e;
                return;
            }
            if p.kind != Generic
                && (s.secret.trim().is_empty() || s.secret.chars().any(char::is_control))
            {
                s.error = "Enter a valid API token.".into();
                return;
            }
            let profiles = &mut self.settings.prefs.providers;
            if profiles
                .accounts
                .iter()
                .enumerate()
                .any(|(i, a)| Some(i) != s.editing && a.label.eq_ignore_ascii_case(&p.label))
            {
                s.error = "Choose a unique account name.".into();
                return;
            }
            let i = s.editing.unwrap_or(profiles.accounts.len());
            if let Some(prev) = profiles.accounts.get_mut(i) {
                s.keys.remove(&prev.label);
                *prev = p.clone()
            } else {
                profiles.accounts.push(p.clone())
            }
            profiles.active = i + 1;
            s.inspected = None;
            if p.kind != Generic {
                s.keys.insert(p.label.clone(), s.secret.trim().into());
            }
        }
        if cancel || save {
            s.form = None;
            s.secret.clear();
            s.editing = None;
            s.error.clear();
        }
        if save {
            self.persist();
            self.open_desk(vec![], "GitHub browser");
        }
    }
}

impl Session {
    pub fn clear_review(&mut self) {
        self.origin_missing = false;
        self.review = None;
        self.request = None;
        self.cards.clear();
        self.review_error.clear();
        self.issues = false
    }
    pub fn reviewed(&mut self, result: Result<Vec<Card>>) {
        self.cards.clear();
        self.review_error.clear();
        match result {
            Ok(cards) => self.cards = cards,
            Err(e) => self.review_error = e,
        }
    }
}
impl Dashboard {
    pub fn fetch_catalog(&self, tx: std::sync::mpsc::Sender<Event>) {
        let client = self.client();
        thread::spawn(move || {
            let _ = tx.send(Event::Catalog(client.and_then(|c| c.catalog())));
        });
    }
    pub fn provider_reviews(&mut self, ui: &mut Ui, local: bool) {
        if local {
            self.account_picker(ui);
            if self.providers.origin_missing {
                interface::state_panel(ui,"Reviews unavailable","Choose an account that supports reviews and matches the origin URL. Check More → Remotes if origin is missing.");
                if ui.small_button("Recheck origin").clicked() {
                    self.providers.origin_missing = false;
                }
                return;
            }
        }
        let profile = self.settings.prefs.providers.current();
        if local && self.providers.review.is_none() && self.providers.request.is_none() {
            let origin =
                output(&self.desk.paths[0], &["remote", "get-url", "origin"]).unwrap_or_default();
            let key =
                profile.map_or_else(|| library::github_key(&origin), |p| p.local_key(&origin));
            if key.is_none() || profile.is_some_and(|p| p.kind == Generic) {
                interface::state_panel(ui,"Reviews unavailable","Choose an account that supports reviews and matches the origin URL. Check More → Remotes if origin is missing.");
                self.providers.origin_missing = true;
                return;
            }
            self.providers.request = key;
        }
        let kind = profile.map_or(Github, |p| p.kind);
        let s = &mut self.providers;
        let mut load = false;
        if let Some(repo) = s.request.take() {
            s.clear_review();
            s.review = Some(repo);
            load = true;
        }
        let Some(repo) = s.review.clone() else { return };
        let mut back = false;
        ui.horizontal_wrapped(|ui| {
            if !local {
                back = ui.button("‹ Repositories").clicked();
            }
            ui.strong(&repo);
            if !local {
                ui.weak(self.settings.prefs.providers.name());
            }
        });
        if back {
            s.clear_review();
            return;
        }
        ui.horizontal_wrapped(|ui| {
            load |= ui
                .selectable_value(
                    &mut s.issues,
                    false,
                    if kind == Gitlab {
                        "Merge requests"
                    } else {
                        "Pull requests"
                    },
                )
                .changed();
            if kind != DataCenter {
                load |= ui
                    .selectable_value(
                        &mut s.issues,
                        true,
                        if kind == Azure {
                            "Project work items"
                        } else {
                            "Issues"
                        },
                    )
                    .changed();
            }
            load |= ui.small_button("Refresh").clicked();
        });
        if load && self.rx.is_none() {
            s.cards.clear();
            s.review_error.clear();
            let issues = s.issues;
            let client = self.client();
            self.status = "Loading reviews…".into();
            let (tx, rx) = channel();
            self.rx = Some(rx);
            thread::spawn(move || {
                let _ = tx.send(Event::ProviderReviews(
                    client.and_then(|c| c.reviews(&repo, issues)),
                ));
            });
            return;
        }
        if self.rx.is_some() {
            ui.spinner();
            return;
        }
        if !s.review_error.is_empty() {
            interface::state_panel(ui, "Could not load reviews", &s.review_error);
            return;
        }
        if s.cards.is_empty() {
            let title = match (s.issues, kind) {
                (true, Azure) => "No work items returned",
                (true, _) => "No issues returned",
                (false, Gitlab) => "No merge requests returned",
                _ => "No pull requests returned",
            };
            interface::state_panel(
                ui,
                title,
                "Refresh to check for new items or switch accounts to review another project.",
            );
            return;
        }
        ui.small("Recent items · expand a title to preview details");
        for c in &s.cards {
            ui.separator();
            egui::CollapsingHeader::new(format!("#{}   {}", c.number, c.title))
                .id_salt((
                    "provider-item",
                    self.settings.prefs.providers.active,
                    &repo,
                    s.issues,
                    &c.number,
                ))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if !c.state.is_empty() {
                            ui.strong(&c.state);
                        }
                        if !c.author.is_empty() {
                            ui.weak(&c.author);
                        }
                        if !c.branches.is_empty() {
                            ui.monospace(&c.branches);
                        }
                    });
                    if !c.description.is_empty() {
                        ui.label(&c.description);
                    }
                    if !c.url.is_empty() {
                        ui.hyperlink_to(format!("Open on {}", kind.title()), &c.url);
                    }
                });
        }
    }
}
impl Profile {
    pub fn supports_reviews(&self) -> bool {
        self.kind != Generic
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn layouts_account_fields_follow_provider() {
        let ctx = egui::Context::default();
        for width in [460., 920.] {
            for (kind, label) in [
                (Gitlab, "Server URL"),
                (Generic, "Clone URLs · one per line"),
                (Bitbucket, "Workspace slug"),
            ] {
                let mut app = Dashboard::default();
                app.providers.form = Some(Profile {
                    kind,
                    ..Default::default()
                });
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 800.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| app.profile_form(ui));
                    },
                );
                assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==label && t.pos.x+t.galley.size().x<=width)));
            }
        }
    }
    #[test]
    fn account_inspection_keeps_active_profile() {
        for (width, light) in [(460., true), (940., false)] {
            let ctx = egui::Context::default();
            if light {
                ctx.set_visuals(egui::Visuals::light());
            }
            let mut app = Dashboard::default();
            app.settings.prefs.providers.accounts.push(profile(Gitlab));
            let mut render = |events| {
                let frame = ctx.run(
                    egui::RawInput {
                        events,
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 700.),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| app.provider_accounts(ui));
                    },
                );
                frame
                    .shapes
                    .into_iter()
                    .filter_map(|s| match s.shape {
                        egui::Shape::Text(t) => {
                            Some((t.galley.text().to_string(), t.pos + t.galley.size() * 0.5))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            render(vec![]);
            for (name, expected) in [("Personal", "Locked"), ("GitHub CLI", "Check accounts")] {
                let rows = render(vec![]);
                let pos = rows.iter().find(|(text, _)| text == name).unwrap().1;
                let click = |pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                render(vec![egui::Event::PointerMoved(pos), click(true)]);
                render(vec![click(false)]);
                let result = render(vec![]);
                assert!(
                    result
                        .iter()
                        .any(|(text, pos)| text == expected && pos.x < width),
                    "{result:?}"
                );
            }
            assert_eq!(app.settings.prefs.providers.active, 0);
        }
    }
    fn profile(k: Kind) -> Profile {
        let mut p = Profile {
            kind: k,
            label: "Personal".into(),
            base: match k {
                Azure => "https://dev.azure.com/team",
                Enterprise | DataCenter | Gitlab | Gitea | Forgejo => {
                    "https://git.example.org:8443/host/"
                }
                _ => k.default_url(),
            }
            .into(),
            user: "u@example.org".into(),
            workspace: "team".into(),
            catalog: "git@git.example.org:tools/group/project.git".into(),
            ssh: false,
        };
        p.validate().unwrap();
        p
    }
    fn client(k: Kind) -> Client {
        Client {
            profile: profile(k),
            token: "dummy-test-value".into(),
            cli: false,
        }
    }
    #[test]
    fn provider_routes_and_clone_roundtrips() {
        for (kind, api, path, name, json) in [
            (
                Github,
                "https://api.github.com",
                "user/repos",
                "Team/Repo",
                json!({"full_name":"Team/Repo"}),
            ),
            (
                Enterprise,
                "https://git.example.org:8443/host/api/v3",
                "user/repos",
                "Team/Repo",
                json!({"full_name":"Team/Repo"}),
            ),
            (
                Gitlab,
                "https://git.example.org:8443/host/api/v4",
                "projects",
                "Group/Tools/web",
                json!({"path_with_namespace":"Group/Tools/web"}),
            ),
            (
                Bitbucket,
                "https://api.bitbucket.org/2.0",
                "repositories/team",
                "team/app",
                json!({"full_name":"team/app"}),
            ),
            (
                DataCenter,
                "https://git.example.org:8443/host/rest/api/latest",
                "repos",
                "APP/client",
                json!({"project":{"key":"APP"},"slug":"client"}),
            ),
            (
                Azure,
                "https://dev.azure.com/team",
                "_apis/git/repositories",
                "My Project/Test Repo",
                json!({"project":{"name":"My Project"},"name":"Test Repo"}),
            ),
            (
                Gitea,
                "https://git.example.org:8443/host/api/v1",
                "user/repos",
                "team/app",
                json!({"full_name":"team/app"}),
            ),
            (
                Forgejo,
                "https://git.example.org:8443/host/api/v1",
                "user/repos",
                "team/app",
                json!({"full_name":"team/app"}),
            ),
            (
                Codeberg,
                "https://codeberg.org/api/v1",
                "user/repos",
                "team/app",
                json!({"full_name":"team/app"}),
            ),
        ] {
            let p = profile(kind);
            assert_eq!(p.api(), api);
            assert_eq!(p.list().split('?').next().unwrap(), path);
            let (n, url) = p.entry(&json).unwrap();
            assert_eq!(n, name);
            assert_eq!(
                p.local_key(&url),
                Some(name.to_ascii_lowercase()),
                "{kind:?} {url}"
            );
            assert!(p.local_key("https://elsewhere.example/team/app").is_none());
            assert!(!url.contains('@'));
        }
    }
    #[test]
    fn ssh_preference_stays_on_matching_repository() {
        let mut p = profile(Github);
        p.ssh = true;
        for (remote, want) in [
            (
                "git@github.com:team/repo.git",
                "git@github.com:team/repo.git",
            ),
            (
                "git@github.com:team/other.git",
                "https://github.com/team/repo.git",
            ),
            (
                "git@unrelated.example:team/repo.git",
                "https://github.com/team/repo.git",
            ),
            (
                "ssh://name:secret@github.com/team/repo.git",
                "https://github.com/team/repo.git",
            ),
        ] {
            assert_eq!(
                p.entry(&json!({"full_name":"team/repo","ssh_url":remote}))
                    .unwrap()
                    .1,
                want
            )
        }
        assert_eq!(
            profile(Azure).local_key("git@ssh.dev.azure.com:v3/team/project/client"),
            Some("project/client".into())
        );
        assert_eq!(
            profile(DataCenter).local_key("ssh://git@git.example.org:7999/APP/client.git"),
            Some("app/client".into())
        );
    }
    #[test]
    fn generic_url_lists_are_offline_and_validated() {
        let c = client(Generic);
        let out = c
            .catalog_with(|_| panic!("Generic Git should never call an API"))
            .unwrap();
        assert_eq!(out["tools/group/project"], c.profile.catalog);
        assert_eq!(
            c.profile
                .local_key("https://git.example.org/tools/group/project"),
            Some("tools/group/project".into())
        );
        for bad in [
            "",
            "https://user:key@git.example.org/org/app",
            "ssh://git:secret@git.example.org/repo",
            "file:///tmp/a",
            "git@bad",
            "https://example.org/a/../b",
            "git@host:group/repo\ngit@host:group/repo",
            "https://example.org/org/repo?access_token=x",
        ] {
            assert!(generic(bad).is_err(), "{bad}")
        }
    }
    #[test]
    fn account_secrets_are_separate_from_settings_and_scoped() {
        let mut a = Dashboard::default();
        let first = profile(Gitlab);
        let mut second = first.clone();
        second.label = "Work".into();
        a.settings.prefs.providers = Profiles {
            accounts: vec![first, second],
            active: 1,
        };
        a.providers
            .keys
            .insert("Personal".into(), "dummy-session-key".into());
        assert_eq!(a.client().unwrap().token, "dummy-session-key");
        let one = a.settings.prefs.providers.destination_key("tools");
        a.settings.prefs.providers.active = 2;
        assert_ne!(a.settings.prefs.providers.destination_key("tools"), one);
        assert!(a.client().is_err());
        let serialized = serde_json::to_string(&a.settings).unwrap();
        assert!(!serialized.contains("dummy-session-key"));
        let loaded: Settings = serde_json::from_str(&serialized).unwrap();
        assert_eq!(loaded.prefs.providers.current().unwrap().label, "Work");
        assert!(serde_json::from_str::<Settings>("{}")
            .unwrap()
            .prefs
            .providers
            .current()
            .is_none());
    }
    #[test]
    fn request_credentials_and_invalid_inputs() {
        for k in KINDS.into_iter().filter(|k| *k != Generic) {
            let c = client(k);
            let data = c.config(&c.profile.list(), None).unwrap();
            let (line, auth) = data.split_once('\n').unwrap();
            assert!(!line.contains(&c.token));
            assert!(auth.contains(&c.token));
            assert!(auth.contains(match k {
                Azure => "user = \":",
                Bitbucket => "user = \"u@example.org:",
                Gitea | Codeberg | Forgejo => "Authorization: token",
                _ => "Authorization: Bearer",
            }));
        }
        for url in [
            "http://example.org",
            "https://a:b@example.org",
            "https://host/#fragment",
            "https://host/?key=secret",
            "https://bad\nheader",
        ] {
            assert!(https(url).is_err())
        }
        assert!(quoted("line\nnext").is_err());
        assert!(profile(Gitlab)
            .entry(&json!({"path_with_namespace":"team/../x"}))
            .is_err());
        assert!(json_response("bad-secret".into())
            .unwrap_err()
            .find("bad-secret")
            .is_none());
    }
    #[test]
    fn pagination_is_bounded_and_uses_local_api_base() {
        let c = client(DataCenter);
        let mut calls = 0;
        let out=c.catalog_with(|path|{
 calls+=1;
 if calls==1{Ok(json!({"isLastPage":false,"nextPageStart":5,"values":[{"project":{"key":"P"},"slug":"app"}]}))}
 else{assert!(path.ends_with("start=5"));Ok(json!({"isLastPage":true,"values":[{"project":{"key":"P"},"slug":"other"}]}))}
 }).unwrap();
        assert_eq!(out.len(), 2);
        let b=client(Bitbucket).catalog_with(|path|{
 if path.contains("page=2"){Ok(json!({"values":[{"full_name":"team/b"}]}))}
 else{assert!(path.starts_with("repositories/team?"));Ok(json!({"next":"https://elsewhere.invalid","values":[{"full_name":"team/a"}]}))}
 }).unwrap();
        assert_eq!(b.len(), 2);
        assert!(client(Forgejo)
            .catalog_with(|_| Ok(json!([{"full_name":"org/same"}])))
            .is_err());
        assert!(client(Gitlab)
            .catalog_with(|_| Ok(json!({"message":"denied"})))
            .is_err());
    }
    #[test]
    fn issue_and_review_fixtures() {
        for kind in [Github, Enterprise, Gitea, Forgejo, Codeberg] {
            let c = client(kind);
            let cards=c.reviews_with("team/app",true,|path,_|{
 assert!(path.contains("repos/team/app/issues"));
 Ok(json!([{"number":14,"title":"Fix","html_url":format!("{}/team/app/issues/14",c.profile.base),"user":{"login":"alex"}},{"number":13,"title":"PR","pull_request":{}}]))
 }).unwrap();
            assert_eq!(cards.len(), 1);
            assert_eq!(cards[0].author, "alex");
            assert!(!cards[0].url.is_empty());
        }
        let gitlab=client(Gitlab).reviews_with("one/nested/project",false,|path,_|{
 assert!(path.starts_with("projects/one%2Fnested%2Fproject/merge_requests"));
 Ok(json!([{"id":3,"iid":1,"title":"Review","source_branch":"feature","target_branch":"main","description":"Details","web_url":"https://other.invalid/merge/1"}]))
 }).unwrap();
        assert_eq!(gitlab[0].number, "1");
        assert_eq!(gitlab[0].branches, "feature → main");
        assert_eq!(gitlab[0].description, "Details");
        assert!(gitlab[0].url.is_empty());
        let dc = client(DataCenter);
        assert!(dc.profile.endpoint("ABC/app", true).is_err());
        for kind in [DataCenter, Bitbucket] {
            let cards = client(kind)
                .reviews_with("ABC/app", false, |path, _| {
                    assert!(path.contains("pull"));
                    Ok(json!({"values":[{"id":1,"title":"Update"}]}))
                })
                .unwrap();
            assert_eq!(cards[0].title, "Update");
        }
    }
    #[test]
    fn azure_work_items_use_project_query_and_typed_ids() {
        let c = client(Azure);
        let items = c
            .reviews_with("My Project/app", true, |path, body| {
                if let Some(body) = body {
                    assert!(path.starts_with("My%20Project/_apis/wit/wiql"));
                    assert!(body.contains("@project"));
                    Ok(json!({"workItems":[{"id":9},{"id":"ignored"}]}))
                } else {
                    assert!(path.contains("ids=9&"));
                    Ok(json!({"value":[{"id":9,"fields":{"System.Title":"Task"}}]}))
                }
            })
            .unwrap();
        assert_eq!(
            items[0].url,
            "https://dev.azure.com/team/My%20Project/_workitems/edit/9"
        );
        assert!(c
            .profile
            .endpoint("My Project/app", false)
            .unwrap()
            .contains("pullrequests"));
    }
    #[test]
    fn browser_uses_exact_namespace_and_handles_nested_groups() {
        let mut b = library::Browser {
            owner: "parent/group".into(),
            ..Default::default()
        };
        b.catalog.insert("parent/group/repo".into(), "url".into());
        b.catalog.insert("parent/group2/repo".into(), "url".into());
        let mut remote = BTreeMap::new();
        b.filter_catalog(&mut remote);
        assert_eq!(
            remote,
            BTreeMap::from([("parent/group/repo".into(), false)])
        );
        assert_eq!(library::folder_name("parent/group/repo"), Some("repo"));
    }
}

// scripts/test-provider-http.py supplies a short-lived loopback TLS service.
#[cfg(test)]
#[test]
#[ignore = "requires the loopback provider fixture"]
fn local_https_transport() {
    let base = std::env::var("DASHBOARD_TEST_ORIGIN").unwrap();
    let u = https(&base).unwrap();
    assert_eq!(u.host_str(), Some("127.0.0.1"));
    let mut c = Client {
        profile: Profile {
            kind: Gitlab,
            base: base.clone(),
            label: "Test".into(),
            ..Default::default()
        },
        token: "example-only".into(),
        cli: false,
    };
    c.profile.validate().unwrap();
    assert_eq!(
        c.catalog().unwrap()["studio/app"],
        format!("{base}/studio/app.git")
    );
    assert_eq!(c.reviews("studio/app", false).unwrap()[0].title, "Example");
    releases::local_release_transport(&base);
    c.profile.kind = Azure;
    c.profile.base = format!("{base}/team");
    assert_eq!(c.reviews("Project/app", true).unwrap()[0].title, "Task");
    c.token = "incorrect".into();
    let error = c.catalog().unwrap_err();
    assert!(error.contains("401") && !error.contains("incorrect"));
}
