use crate::{State, presence};
use rune::AppHandle;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    os::unix::{net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

#[derive(Default, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct Snapshot {
    pub approval_modes: bool,
    pub revision: String,
    pub unchanged: bool,
    pub projects: Option<Vec<String>>,
    pub jobs: Option<Vec<Job>>,
    pub streams: Option<Vec<StreamUpdate>>,
    pub selected: String,
    pub error: String,
}
#[derive(Deserialize, Clone)]
pub struct StreamUpdate {
    #[serde(rename = "ID")]
    id: String,
    #[serde(rename = "StreamID")]
    stream_id: String,
    #[serde(rename = "Stream")]
    stream: String,
}
#[derive(Default, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct Worker {
    pub name: String,
    pub brief: String,
    pub status: String,
}
#[derive(Default, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct Job {
    pub session_allowed: bool,
    pub approval_mode: String,
    pub workers: Option<Vec<Worker>>,
    #[serde(rename = "ID")]
    pub id: String,
    pub project: String,
    pub title: String,
    pub started: i64,
    pub status: String,
    pub update: String,
    #[serde(rename = "PromptID")]
    pub prompt: String,
    pub question: String,
    pub archived: bool,
    pub retry_model: bool,
    pub events: Vec<Event>,
    #[serde(rename = "StreamID")]
    pub stream_id: String,
    pub stream: String,
}
#[derive(Default, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct Event {
    #[serde(rename = "StreamID")]
    pub stream_id: String,
    pub who: String,
    pub delivery: String,
    pub text: String,
}
impl Job {
    pub fn busy(&self) -> bool {
        self.active() && !matches!(self.status.as_str(), "Approval" | "Needs you")
    }
    pub fn activity(&self) -> &str {
        if self.busy() && !self.stream.is_empty() {
            "Replying"
        } else {
            &self.status
        }
    }
    pub fn active(&self) -> bool {
        !matches!(
            self.status.as_str(),
            "Stopped" | "Review" | "Done" | "Failed"
        )
    }
}
fn connect(dir: &Path) -> std::io::Result<UnixStream> {
    let sock = dir.join("service.sock");
    if let Ok(s) = UnixStream::connect(&sock) {
        return Ok(s);
    }
    std::fs::create_dir_all(dir)?;
    use std::os::unix::fs::PermissionsExt;
    if std::env::var_os("AGENTRY_DATA").is_none() {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let exe = std::env::current_exe()?.with_file_name("agentry-service");
    let home = std::env::var("HOME").unwrap_or_default();
    let path = format!(
        "{home}/.local/bin:/opt/homebrew/bin:/usr/local/bin:{}",
        std::env::var("PATH").unwrap_or_default()
    );
    let mut proc = Command::new(exe)
        .arg(dir)
        .env("PATH", path)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("service.log"))?,
        ))
        .spawn()?;
    thread::spawn(move || {
        let _ = proc.wait();
    });
    for _ in 0..50 {
        thread::sleep(Duration::from_millis(60));
        if let Ok(s) = UnixStream::connect(&sock) {
            return Ok(s);
        }
    }
    UnixStream::connect(sock)
}
fn rpc(dir: &Path, r: &Value) -> std::io::Result<Snapshot> {
    let mut s = connect(dir)?;
    s.set_read_timeout(Some(Duration::from_secs(8)))?;
    s.write_all(r.to_string().as_bytes())?;
    let mut data = Vec::new();
    s.read_to_end(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
pub fn directory() -> PathBuf {
    std::env::var_os("AGENTRY_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = PathBuf::from(std::env::var_os("HOME").unwrap());
            if cfg!(target_os = "macos") {
                home.join("Library/Application Support/Agentry")
            } else {
                home.join(".local/share/agentry")
            }
        })
}

// A command may finish after the user has started another draft or moved
// to a different job. Only consume the exact draft that was accepted.
fn acknowledge(s: &mut State, request: &Value, selected: &str) {
    let origin = request["ID"].as_str().unwrap_or_default();
    let action = request["Action"].as_str().unwrap_or_default();
    let sent = |editor: &rune::TextEdit, image: &str| {
        request["Text"] == editor.text.as_str() && request["Image"] == image
    };
    match action {
        "project" => {
            s.project = request["Project"].as_str().unwrap_or_default().to_owned();
            s.picker = false;
            s.editing_bot = None;
            s.save();
        }
        "archive" if s.selected == origin => s.select(""),
        "new" | "send" | "answer" if !selected.is_empty() => {
            if s.selected != origin {
                if s.drafts
                    .get(origin)
                    .is_some_and(|(editor, image)| sent(editor, image))
                {
                    s.drafts.remove(origin);
                }
            } else if sent(&s.editor, &s.image) {
                s.editor = rune::TextEdit::default();
                s.image.clear();
                if action == "new"
                    && !s.settings
                    && !s.archive
                    && !s.picker
                    && request["Project"] == s.project
                {
                    s.select(selected);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn apply(
    s: &mut State,
    command: Option<&Value>,
    result: std::io::Result<Snapshot>,
) -> bool {
    if command.is_some() {
        s.pending = None
    }
    let reply = match result {
        Ok(reply) => reply,
        Err(e) => {
            s.connected = false;
            s.issue = format!("Local service unavailable · {e}");
            return true;
        }
    };
    let reconnected = !s.connected;
    if reconnected {
        s.issue.clear();
    }
    s.connected = true;
    if let Some(request) = command {
        s.issue = reply.error;
        if s.issue.is_empty() {
            acknowledge(s, request, &reply.selected);
        }
    }
    if reply.unchanged {
        return reconnected || command.is_some();
    }
    if let Some(streams) = reply.streams {
        for update in streams {
            if let Some(job) = s.jobs.iter_mut().find(|job| job.id == update.id) {
                job.stream_id = update.stream_id;
                job.stream = update.stream;
                s.motions.update(job);
            }
        }
    } else {
        s.legacy_service = !reply.approval_modes;
        s.jobs = reply.jobs.unwrap_or_default();
        for job in &s.jobs {
            s.motions.update(job);
        }
        s.projects = reply.projects.unwrap_or_default();
        s.bots.register(&s.projects);
        if !s.projects.contains(&s.project) {
            s.project = s.projects.first().cloned().unwrap_or_default()
        }
    }
    true
}

// Serialize commits to the UI, never the blocking watch itself. A command
// takes priority and replaces any snapshot based on an older revision.
struct Feed {
    revision: String,
    limit: f64,
    refreshed: Instant,
}

impl Feed {
    fn deliver(
        &mut self,
        h: &AppHandle<State>,
        command: Option<Value>,
        result: std::io::Result<Snapshot>,
    ) {
        self.revision = result
            .as_ref()
            .map(|r| r.revision.clone())
            .unwrap_or_default();
        if self.refreshed.elapsed().as_secs() >= 60 {
            self.limit = presence::timeout();
            self.refreshed = Instant::now();
        }
        let limit = self.limit;
        let idle = rune::system_idle_time().map_or(0., |i| i.as_secs_f64());
        h.update_if(move |s, tx| {
            let changed = apply(s, command.as_ref(), result);
            let active = s.connected && s.jobs.iter().any(Job::active);
            let full = s.desktop.full();
            s.desktop
                .tick(active, idle, if s.idle { limit } else { 0. }, tx);
            changed || full != s.desktop.full()
        });
    }
}

pub fn start(h: AppHandle<State>) {
    let (send, recv) = mpsc::channel::<Value>();
    h.update(move |s, _| s.sender = Some(send));
    thread::spawn(move || {
        let feed = Arc::new(Mutex::new(Feed {
            revision: String::new(),
            limit: presence::timeout(),
            refreshed: Instant::now(),
        }));
        let reader = Arc::clone(&feed);
        let window = h.clone();
        thread::spawn(move || {
            let dir = directory();
            let mut watch = true;
            loop {
                let base = reader.lock().unwrap().revision.clone();
                let request = json!({"Action":if watch {"watch"}else{"list"},"Revision":base});
                let response = rpc(&dir, &request);
                // A still-running service from an earlier release only supports list.
                if watch && response.as_ref().is_ok_and(|r| !r.error.is_empty()) {
                    watch = false;
                    continue;
                }
                let backoff = response.is_err() || !watch;
                {
                    let mut state = reader.lock().unwrap();
                    if state.revision != base {
                        continue;
                    }
                    state.deliver(&window, None, response);
                }
                // Coalesce token bursts while keeping commands responsive.
                thread::sleep(Duration::from_millis(if backoff { 850 } else { 32 }));
            }
        });
        let dir = directory();
        for request in recv {
            let mut state = feed.lock().unwrap();
            let result = rpc(&dir, &request);
            state.deliver(&h, Some(request), result);
        }
    });
}
