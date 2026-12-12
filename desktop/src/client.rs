use crate::{State, presence};
use rune::AppHandle;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    os::unix::{net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[derive(Default, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct Snapshot {
    pub revision: String,
    pub unchanged: bool,
    pub projects: Option<Vec<String>>,
    pub jobs: Option<Vec<Job>>,
    pub selected: String,
    pub error: String,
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
    pub workers: Option<Vec<Worker>>,
    #[serde(rename = "ID")]
    pub id: String,
    pub project: String,
    pub title: String,
    pub status: String,
    pub update: String,
    #[serde(rename = "PromptID")]
    pub prompt: String,
    pub question: String,
    pub archived: bool,
    pub events: Vec<Event>,
}
#[derive(Default, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct Event {
    pub who: String,
    pub text: String,
}
impl Job {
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
pub fn start(h: AppHandle<State>) {
    let (send, recv) = mpsc::channel::<Value>();
    h.update(move |s, _| s.sender = Some(send));
    thread::spawn(move || {
        let dir = directory();
        let mut limit = presence::timeout();
        let mut refreshed = Instant::now();
        let mut revision = String::new();
        let mut request = json!({"Action":"list"});
        loop {
            let response = rpc(&dir, &request);
            if let Ok(reply) = &response {
                revision = reply.revision.clone();
            }
            let action = request["Action"].as_str().unwrap_or_default().to_string();
            let added = request["Project"].as_str().unwrap_or_default().to_string();
            if refreshed.elapsed().as_secs() >= 60 {
                limit = presence::timeout();
                refreshed = Instant::now()
            }
            let idle = rune::system_idle_time().map_or(0., |i| i.as_secs_f64());
            h.update(move |s, tx| {
                if action != "list" {
                    s.sending = false
                }
                match response {
                    Ok(reply) => {
                        if !s.connected {
                            s.issue.clear()
                        }
                        s.connected = true;
                        if action != "list" {
                            s.issue = reply.error.clone()
                        }
                        if reply.error.is_empty() {
                            if action == "project" {
                                s.project = added;
                                s.picker = false;
                                s.save();
                            }
                            if !reply.selected.is_empty() {
                                if matches!(action.as_str(), "new" | "answer" | "send") {
                                    if action != "new" {
                                        s.selected = reply.selected.clone();
                                    }
                                    s.editor = rune::TextEdit::default();
                                    s.image.clear();
                                    s.picker = false;
                                }
                            }
                            if action == "archive" {
                                s.select("")
                            }
                        }
                        if !reply.unchanged {
                            s.jobs = reply.jobs.unwrap_or_default();
                            s.projects = reply.projects.unwrap_or_default();
                        }
                        if !s.projects.contains(&s.project) {
                            s.project = s.projects.first().cloned().unwrap_or_default()
                        }
                    }
                    Err(e) => {
                        s.connected = false;
                        s.issue = format!("Local service unavailable · {e}")
                    }
                }
                s.tick = s.tick.wrapping_add(1);
                let active = s.connected && s.jobs.iter().any(Job::active);
                s.desktop
                    .tick(active, idle, if s.idle { limit } else { 0. }, tx);
            });
            match recv.recv_timeout(Duration::from_millis(850)) {
                Ok(r) => request = r,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    request = json!({"Action":"list","Revision":revision})
                }
                Err(_) => break,
            }
        }
    });
}
