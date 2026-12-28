//! Explicit direct downloads only. No server or credentials from the checkout.
use super::*;
use std::{
    collections::VecDeque,
    io::{Read, Write},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Object {
    pub id: String,
    pub size: u64,
    pub root: PathBuf,
}
impl Object {
    fn verify(&self, bytes: &[u8]) -> bool {
        self.size == bytes.len() as u64
            && self
                .id
                .eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(bytes)))
    }
}
type Store = VecDeque<(Object, Arc<[u8]>)>;
static STORE: Mutex<Store> = Mutex::new(VecDeque::new());
static BUSY: AtomicBool = AtomicBool::new(false);
pub(super) fn cached(root: &Path, id: &str, size: u64) -> Option<Vec<u8>> {
    let (key, bytes) = STORE
        .lock()
        .ok()?
        .iter()
        .find(|(key, _)| key.root == root && key.id == id && key.size == size)?
        .clone();
    if !key.verify(&bytes) {
        STORE
            .lock()
            .ok()?
            .retain(|(_, stored)| !Arc::ptr_eq(stored, &bytes));
        return None;
    }
    Some(bytes.to_vec())
}
fn remember(store: &mut Store, key: Object, bytes: Arc<[u8]>) {
    store.retain(|(old, _)| old != &key);
    let mut used = store.iter().map(|(_, b)| b.len()).sum::<usize>() + bytes.len();
    while used > 64 * 1024 * 1024 || store.len() >= 32 {
        let Some((_, old)) = store.pop_front() else {
            return;
        };
        used -= old.len();
    }
    store.push_back((key, bytes));
}
pub(in crate::review) fn settings(ui: &mut Ui) {
    if let Ok(mut store) = STORE.lock() {
        if !store.is_empty() {
            let bytes = store.iter().map(|(_, b)| b.len()).sum::<usize>();
            if ui.button(format!("Clear downloaded LFS objects ({bytes} B)")).on_hover_text("Removes the session download cache. Open previews and Git's own store are unaffected.").clicked(){
                store.clear();
            }
        }
    }
}
fn endpoint(s: &str) -> Option<url::Url> {
    if s.len() > 8192 || s.chars().any(|c| c.is_control() || matches!(c, '"' | '\\')) {
        return None;
    }
    let url = url::Url::parse(s).ok()?;
    (url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none())
    .then_some(url)
}
struct Transfer {
    cancel: Arc<AtomicBool>,
    received: Arc<AtomicU64>,
    result: Receiver<Result<(), &'static str>>,
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release)
    }
}
fn download(
    key: Object,
    url: url::Url,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU64>,
) -> Result<(), &'static str> {
    use Ordering::*;
    let failure = "Download failed. Check the direct HTTPS link and curl installation.";
    let mut cmd = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--globoff",
            "--proto",
            "=https",
            "--max-time",
            "60",
            "--connect-timeout",
            "10",
            "--config",
            "-",
        ])
        .env_remove("SSLKEYLOGFILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failure)?;
    let config = format!("url = \"{}\"\n", url.as_str());
    if child
        .stdin
        .take()
        .unwrap()
        .write_all(config.as_bytes())
        .is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(failure);
    }
    let mut input = child.stdout.take().unwrap();
    let size = key.size;
    let reader = thread::Builder::new()
        .name("LFS stream".into())
        .spawn(move || {
            let mut data = Vec::new();
            let mut buf = [0; 16384];
            loop {
                let n = input.read(&mut buf).map_err(|_| failure)?;
                if n == 0 {
                    break;
                }
                if (data.len() + n) as u64 > size {
                    return Err("Download exceeds the declared object size.");
                }
                data.extend_from_slice(&buf[..n]);
                progress.store(data.len() as u64, Release);
            }
            Ok(data)
        })
        .map_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
            failure
        })?;
    loop {
        if cancel.load(Acquire) || reader.is_finished() {
            break;
        }
        thread::sleep(Duration::from_millis(40));
    }
    if cancel.load(Acquire) {
        let _ = child.kill();
    }
    let result = reader.join();
    if !matches!(result, Ok(Ok(_))) {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| failure)?;
    if cancel.load(Acquire) {
        return Err("Cancelled");
    }
    let data = result.map_err(|_| failure)??;
    if !status.success() {
        return Err(failure);
    }
    if !key.verify(&data) {
        return Err("Object size or SHA-256 mismatch. Download discarded.");
    }
    if cancel.load(Acquire) {
        return Err("Cancelled");
    }
    remember(&mut *STORE.lock().map_err(|_| failure)?, key, data.into());
    Ok(())
}
#[derive(Default)]
pub(super) struct Panel {
    url: String,
    active: Option<Transfer>,
    error: Option<&'static str>,
}
impl Panel {
    pub fn show(&mut self, ui: &mut Ui, key: &Object) -> bool {
        if let Some(task) = &self.active {
            let n = task.received.load(Ordering::Acquire);
            ui.add(
                egui::ProgressBar::new(n as f32 / key.size.max(1) as f32)
                    .text(format!("{n} / {} B", key.size)),
            );
            let result = task.result.try_recv();
            if ui.button("Cancel download").clicked() {
                self.active = None;
                self.error = Some("Download cancelled");
            } else {
                match result {
                    Ok(Ok(())) => {
                        self.active = None;
                        return true;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        ui.ctx().request_repaint_after(Duration::from_millis(120))
                    }
                    other => {
                        self.active = None;
                        self.error = Some(
                            other
                                .ok()
                                .and_then(Result::err)
                                .unwrap_or("Download interrupted"),
                        );
                    }
                }
            }
        } else if !settings::current().pointer_only
            && key.size <= settings::current().input_limit() * 1024 * 1024
        {
            ui.collapsing("Download LFS object",|ui|{
                ui.label("Paste a trusted direct HTTPS link. Only this object is cached for this session. No redirects or Git credentials.");
                ui.add(chrome::field(&mut self.url).password(true).hint_text("Direct HTTPS URL").char_limit(8192)).named("Private LFS download URL");
                if let Some(message)=self.error{ui.weak(message);}
                if let Some(url)=endpoint(&self.url){
                    ui.label(format!("Host · {} · {} B",url.host_str().unwrap_or_default(),key.size));
                    if ui.button(if self.error.is_some(){"Retry download"}else{"Download and verify"}).clicked(){
                        if BUSY.swap(true,Ordering::AcqRel){self.error=Some("Another LFS download is running.");return}
                        self.url.clear();
                        let cancel=Arc::new(AtomicBool::new(false));
                        let received=Arc::new(AtomicU64::new(0));
                        let (tx,result)=channel();
                        self.active=Some(Transfer{cancel:cancel.clone(),received:received.clone(),result});
                        let key=key.clone();
                        let permit=Permit;
                        if thread::Builder::new().name("LFS download".into()).spawn(move||{let _permit=permit;let _=tx.send(download(key,url,cancel,received));}).is_err(){
                            self.active=None;
                            self.error=Some("Could not start download");
                        }
                        ui.ctx().request_repaint();
                    }
                }
            });
        }
        false
    }
}
#[test]
fn verified_objects_and_private_links() {
    for s in [
        "file:///tmp/foo",
        "http://example.org",
        "https://user:secret@example.org",
        "https://example.org/\noutput=foo",
    ] {
        assert!(endpoint(s).is_none());
    }
    assert!(endpoint("https://example.org/object?sig=dummy").is_some());
    let key = Object {
        root: PathBuf::from("repo"),
        id: format!("{:x}", Sha256::digest(b"abc")),
        size: 3,
    };
    assert!(key.verify(b"abc"));
    assert!(!key.verify(b"abd"));
    let mut store = Store::new();
    for i in 0..45 {
        remember(
            &mut store,
            Object {
                root: PathBuf::from(i.to_string()),
                ..key.clone()
            },
            Arc::from(&b"abc"[..]),
        );
    }
    assert_eq!(store.len(), 32);
}

#[test]
fn corrupt_entry_is_evicted() {
    let tmp = tempfile::tempdir().unwrap();
    let id = format!("{:x}", Sha256::digest(b"abc"));
    let key = Object {
        root: tmp.path().into(),
        id: id.clone(),
        size: 3,
    };
    remember(
        &mut STORE.lock().unwrap(),
        key.clone(),
        Arc::from(&b"bad"[..]),
    );
    assert!(cached(tmp.path(), &id, 3).is_none());
    assert!(!STORE.lock().unwrap().iter().any(|(k, _)| *k == key));
}

#[test]
fn credentials_are_absent_from_painted_download_controls() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    ctx.style_mut(|s| s.animation_time = 0.);
    let mut panel = Panel {
        url: "https://example.invalid/private-object?token=hidden-secret".into(),
        ..Default::default()
    };
    let key = Object {
        id: "a".repeat(64),
        size: 1024,
        root: PathBuf::new(),
    };
    let mut visible = false;
    for _ in 0..2 {
        let frame = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ctx.memory_mut(|m| m.set_everything_is_visible(true));
                assert!(!panel.show(ui, &key));
            });
        });
        let tree = frame.platform_output.accesskit_update.unwrap();
        for (_, node) in tree.nodes {
            for text in [node.label(), node.value(), node.description()]
                .into_iter()
                .flatten()
            {
                assert!(
                    !text.contains("hidden-secret")
                        && !text.contains("private-object")
                        && !text.contains("token=")
                );
            }
        }
        for shape in frame.shapes {
            if let egui::Shape::Text(text) = shape.shape {
                let s = text.galley.text();
                visible |= s.contains("example.invalid");
                assert!(
                    !s.contains("private-object")
                        && !s.contains("hidden-secret")
                        && !s.contains("token=")
                );
            }
        }
    }
    assert!(visible);
}
