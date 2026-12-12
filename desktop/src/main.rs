mod bot;
mod client;
mod presence;
mod ui;
use client::Job;
use presence::Presence;
use rune::{
    App, AppSpec, FileDialogOptions, ImageCache, Key, KeyEvent, TextEdit, Tray, TrayEvent,
    TrayIcon, TrayItem, TraySpec, Tx, WindowOptions,
};
use serde_json::{Value, json};
use std::{path::Path, sync::mpsc::Sender};
use ui::view;

#[derive(Default)]
struct State {
    icon: bool,
    settings: bool,
    lead: TextEdit,
    worker: TextEdit,
    relay: bool,
    privacy: bool,
    desktop: Presence,
    sender: Option<Sender<Value>>,
    cache: Option<ImageCache>,
    editor: TextEdit,
    project: String,
    image: String,
    issue: String,
    selected: String,
    projects: Vec<String>,
    jobs: Vec<Job>,
    tick: usize,
    archive: bool,
    compact: bool,
    picker: bool,
    connected: bool,
    sending: bool,
    idle: bool,
    size: Option<(f32, f32)>,
    drafts: std::collections::HashMap<String, (TextEdit, String)>,
}
impl State {
    fn init() -> Self {
        let mut s = Self {
            idle: true,
            privacy: false,
            ..Self::default()
        };
        if let Ok(buf) = std::fs::read(client::directory().join("preferences.json"))
            && let Ok(p) = serde_json::from_slice::<Value>(&buf)
        {
            s.project = p["project"].as_str().unwrap_or_default().to_owned();
            s.lead = TextEdit::new(p["lead"].as_str().unwrap_or_default());
            s.worker = TextEdit::new(p["worker"].as_str().unwrap_or_default());
            s.idle = p["idle"].as_bool().unwrap_or(true);
            s.relay = p["relay"].as_bool().unwrap_or(false);
            s.privacy = p["privacy"].as_bool().unwrap_or(false);
        }
        s
    }
    fn save(&mut self) {
        let dir = client::directory();
        let p = json!({"lead":self.lead.text.trim(),"worker":self.worker.text.trim(),"idle":self.idle,"project":self.project,"relay":self.relay,"privacy":self.privacy});
        if let Err(e) = std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(dir.join("preferences.json"), p.to_string()))
        {
            self.issue = e.to_string()
        }
    }
    fn current(&self) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == self.selected)
    }
    fn select(&mut self, id: &str) {
        self.drafts.insert(
            self.selected.clone(),
            (
                std::mem::take(&mut self.editor),
                std::mem::take(&mut self.image),
            ),
        );
        (self.editor, self.image) = self.drafts.remove(id).unwrap_or_default();
        self.selected = id.to_owned();
        self.issue.clear();
    }
    fn back(&mut self) {
        if self.settings {
            self.settings = false;
            self.save();
            return;
        }
        if !self.selected.is_empty() {
            self.select("")
        } else {
            self.archive = false;
            self.picker = false
        }
    }
    fn collapse(&mut self, tx: &mut Tx) {
        if !self.compact {
            self.size = self
                .desktop
                .window
                .as_ref()
                .and_then(|w| w.placement())
                .map(|p| {
                    (
                        p.content_size.0 as f32 / p.scale as f32,
                        p.content_size.1 as f32 / p.scale as f32,
                    )
                })
        }
        self.compact = !self.compact;
        tx.set_window_size_limits(
            Some(if self.compact {
                (330., 60.)
            } else {
                (360., 420.)
            }),
            None,
        );
        tx.resize_window(if self.compact {
            (350., 60.)
        } else {
            self.size.unwrap_or((470., 565.))
        })
    }
    fn add_project(&mut self, tx: &mut Tx) {
        tx.open_folder(
            FileDialogOptions::new().confirm_label("Add project"),
            |s: &mut State, path, _| match path {
                Ok(Some(p)) => s.dispatch(json!({"Action":"project","Project":p})),
                Err(e) => s.issue = e.to_string(),
                _ => {}
            },
        );
    }
    fn attach(&mut self, p: &Path) {
        if p.is_dir() && self.selected.is_empty() {
            self.dispatch(json!({"Action":"project","Project":p}));
            return;
        }
        if !matches!(
            p.extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_lowercase()
                .as_str(),
            "png" | "webp" | "jpg" | "jpeg"
        ) || !p.metadata().is_ok_and(|v| v.len() <= 20 * 1024 * 1024)
        {
            self.issue = "Choose a PNG, JPEG or WebP image under 20 MB".into();
            return;
        }
        self.image = p.to_string_lossy().to_string()
    }
    fn dispatch(&mut self, v: Value) {
        if self.sending {
            return;
        }
        if let Some(tx) = &self.sender
            && tx.send(v).is_ok()
        {
            self.sending = true
        } else {
            self.issue = "Service is offline".into()
        }
    }
    fn send(&mut self, action: &str) {
        self.dispatch(json!({"Action":action,"Lead":self.lead.text.trim(),"WorkerModel":self.worker.text.trim(),"Relay":self.relay,"ID":self.selected,"PromptID":self.current().map(|j|j.prompt.as_str()).unwrap_or(""),"Project":self.project,"Text":self.editor.text,"Image":self.image}))
    }
    fn submit(&mut self, tx: &mut Tx) {
        if self.editor.text.trim().is_empty() {
            return;
        }
        if self.picker {
            self.issue = "Choose the destination project first".into();
            return;
        }
        if self.selected.is_empty() && self.project.is_empty() {
            self.add_project(tx);
            return;
        }
        let action = match self.current() {
            None => "new",
            Some(j) if !j.prompt.is_empty() => "answer",
            _ => "send",
        };
        self.send(action)
    }
}

fn fixture(s: &mut State) {
    s.connected = true;
    s.privacy = false;
    for (i, (project, title, status, update)) in [
        (
            "BIGAGENT",
            "Add quiet hours",
            "Needs you",
            "Should the board still go fullscreen overnight?",
        ),
        (
            "muse",
            "Remember the pinned width",
            "Testing",
            "Checking the panel after a display change",
        ),
        (
            "agentry",
            "Review the delegation loop",
            "Delegating",
            "Opus · Inspecting the worker handoff",
        ),
        (
            "rovvv",
            "Improve reconnect behaviour",
            "Review",
            "Regression checks passed · 3 files changed",
        ),
    ]
    .iter()
    .enumerate()
    {
        let path = format!("/Projects/{project}");
        s.projects.push(path.clone());
        s.jobs.push(Job {
            id: i.to_string(),
            project: path,
            title: title.to_string(),
            status: status.to_string(),
            update: update.to_string(),
            workers: if i == 2 {
                Some(vec![
                    client::Worker {
                        name: "Claude 1".into(),
                        status: "Read delegation.go".into(),
                        brief: "Trace task completion".into(),
                    },
                    client::Worker {
                        name: "Claude 2".into(),
                        status: "Grep".into(),
                        brief: "Check the verification path".into(),
                    },
                ])
            } else {
                None
            },
            events: vec![client::Event {
                who: "Agent 0".into(),
                text: update.to_string(),
            }],
            ..Job::default()
        });
    }
    s.project = s.projects[0].clone()
}
fn key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Command('n') => {
            if s.settings {
                s.back()
            }
            s.select("");
            s.archive = false;
            s.picker = false;
            tx.focus("draft", false)
        }
        Key::Command(',') => {
            if s.settings {
                s.back()
            } else {
                s.settings = true
            }
        }
        Key::Command('q') => tx.quit(),
        Key::Command('w') => s.desktop.hide(),
        Key::Escape
            if !s.desktop.full()
                && (!s.selected.is_empty() || s.archive || s.settings || s.picker) =>
        {
            s.back()
        }
        Key::Escape => s.desktop.escape(tx),
        _ => return false,
    }
    true
}

fn main() {
    let smoke = std::env::var_os("AGENTRY_DESKTOP_TEST").is_some();
    let headless = cfg!(debug_assertions)
        && std::env::args().any(|v| {
            matches!(
                v.as_str(),
                "--tree" | "--snap" | "--script" | "--list-scenes" | "--help"
            )
        });
    let mut app = App::new(AppSpec {
        on_key: Some(key),
        setup: Some(|s, w| s.cache = Some(ImageCache::new(w))),
        scenes: &[
            ("icon", |s| s.icon = true),
            ("board", fixture),
            ("settings", |s| s.settings = true),
            ("job", |s| {
                fixture(s);
                s.selected = "2".into()
            }),
            ("welcome", |s| s.connected = true),
            ("mini", |s| {
                fixture(s);
                s.compact = true
            }),
            ("ambient", |s| {
                fixture(s);
                s.desktop.manual = true
            }),
            ("picker", |s| {
                fixture(s);
                s.picker = true
            }),
        ],
        ..AppSpec::new("Agentry", (470., 565.), State::init, view)
    })
    .window_options(
        WindowOptions::default()
            .borderless(true)
            .transparent(true)
            .always_on_top(true)
            .min_size((360., 420.))
            .macos(|m| m.shadow(true)),
    )
    .keep_running()
    .accessory()
    .global_shortcut("cmd+shift+space", |s, tx| {
        if s.compact {
            if let Some(a) = &s.desktop.app {
                a.open()
            }
            s.collapse(tx)
        } else {
            s.desktop.toggle()
        }
        tx.focus("draft", false)
    })
    .on_power(|s, event, tx| s.desktop.power(event, tx));
    if headless {
        app.run();
        return;
    }
    let h = app.handle();
    let hw = h.clone();
    app = app.on_window(move |w| {
        let w = w.clone();
        let a = hw.clone();
        hw.update(move |s, _| {
            s.desktop.window = Some(w);
            s.desktop.app = Some(a)
        });
    });
    let menu = h.clone();
    let mut pixels = vec![0; 32 * 32 * 4];
    for y in 6..26 {
        for x in 1..31 {
            if (x < 4 || x >= 28 || y < 9 || y >= 23)
                || ((9..=11).contains(&x) || (20..=22).contains(&x)) && (12..=17).contains(&y)
            {
                pixels[(y * 32 + x) * 4 + 3] = 255;
            }
        }
    }
    let spec = TraySpec::new(
        "app.agentry.desktop",
        "Agentry",
        TrayIcon::rgba(32, 32, pixels).template(true),
    )
    .tooltip("Agentry")
    .menu(vec![
        TrayItem::action("show", "Show Agentry"),
        TrayItem::action("hide", "Hide"),
        TrayItem::action("ambient", "Toggle automatic fullscreen"),
        TrayItem::action("quit", "Quit Agentry"),
    ]);
    let _tray = Tray::new(spec, move |event| match event {
        TrayEvent::Menu(id) if id == "quit" => menu.quit(),
        TrayEvent::Menu(id) if id == "hide" => menu.hide(),
        TrayEvent::Menu(id) if id == "ambient" => menu.update(|s, _| {
            s.idle = !s.idle;
            s.save()
        }),
        _ => menu.open(),
    })
    .inspect_err(|e| eprintln!("Tray: {e:?}"));
    if smoke {
        eprintln!("Tray installed: {}", _tray.is_ok());
        presence::probe(h.clone());
    } else {
        client::start(h.clone());
    }
    app.run();
}
#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    fn panel() -> Runtime<State> {
        let mut s = State::default();
        fixture(&mut s);
        render_panel(s)
    }
    fn render_panel(s: State) -> Runtime<State> {
        let mut rt = Runtime::new(
            s,
            view,
            (470., 565.),
            Env {
                system_dark: true,
                scale: 2.,
            },
        );
        rt.frame(0.);
        rt
    }
    fn press(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("can't find {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
    }
    #[test]
    fn first_project_click_opens_a_native_folder_dialog() {
        // A scripted dialog alone would pass even if the macOS backend was omitted.
        let _native = rune::FileDialogs::native();
        let mut rt = render_panel(State {
            connected: true,
            ..State::default()
        });
        let (send, rx) = std::sync::mpsc::channel();
        rt.state.sender = Some(send);
        rt.frame(0.05);
        press(&mut rt, "first");
        assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.05);
        assert!(rt.state.issue.is_empty());
        assert!(rx.try_recv().is_err());

        press(&mut rt, "projects");
        rt.resolve_file_dialog(Some("/Projects/muse".into()))
            .unwrap();
        rt.frame(0.05);
        assert_eq!(
            rx.try_recv().unwrap(),
            json!({"Action":"project","Project":"/Projects/muse"})
        );
    }

    #[test]
    fn attachment_picker_accepts_cancellation() {
        let mut rt = panel();
        press(&mut rt, "image");
        assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Open);
        rt.resolve_file_dialog(None).unwrap();
        assert!(rt.state.image.is_empty());
        assert!(rt.state.issue.is_empty());
    }

    #[test]
    fn distinct_board_and_job_drafts() {
        let mut rt = panel();
        rt.state.editor = TextEdit::new("new job");
        press(&mut rt, "job-2");
        assert_eq!(rt.state.selected, "2");
        assert!(rt.state.editor.text.is_empty());
        rt.state.editor = TextEdit::new("please verify");
        press(&mut rt, "back");
        assert_eq!(rt.state.editor.text, "new job");
        press(&mut rt, "job-2");
        assert_eq!(rt.state.editor.text, "please verify");
    }
    #[test]
    fn new_job_routes_to_selected_project() {
        let mut rt = panel();
        let (send, rx) = std::sync::mpsc::channel();
        rt.state.sender = Some(send);
        rt.state.project = "/Projects/muse".into();
        rt.state.editor = TextEdit::new("Fix pinning");
        press(&mut rt, "send");
        let v = rx.try_recv().unwrap();
        assert_eq!(v["Action"], "new");
        assert_eq!(v["Project"], "/Projects/muse");
        assert_eq!(v["Text"], "Fix pinning");
    }
    #[test]
    fn decision_is_bound_to_its_request() {
        let mut rt = panel();
        rt.state.jobs[0].status = "Approval".into();
        rt.state.jobs[0].prompt = "once".into();
        let (send, rx) = std::sync::mpsc::channel();
        rt.state.sender = Some(send);
        press(&mut rt, "job-0");
        press(&mut rt, "deny");
        let v = rx.try_recv().unwrap();
        assert_eq!(v["PromptID"], "once");
        assert_eq!(v["Action"], "deny")
    }
}
