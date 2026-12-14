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

const DEFAULT_PROMPT: &str = include_str!("../engine/AGENTRY.md");

fn prompt_editor(text: &str) -> TextEdit {
    let mut editor = TextEdit::new(if text.trim().is_empty() {
        DEFAULT_PROMPT.trim()
    } else {
        text
    })
    .with_return_inserts_newline(true);
    editor.set_caret(0);
    editor
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum ApprovalMode {
    Ask,
    #[default]
    Auto,
    Full,
}

#[derive(Default)]
struct State {
    approval_mode: ApprovalMode,
    confirm_full: bool,
    legacy_service: bool,
    icon: bool,
    tour: bool,
    settings: bool,
    instructions: TextEdit,
    relay: bool,
    privacy: bool,
    show_in_dock: bool,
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
    motions: bot::Motions,
    bots: bot::Roster,
    editing_bot: Option<(String, bot::Look)>,
    archive: bool,
    compact: bool,
    picker: bool,
    connected: bool,
    pending: Option<String>,
    idle: bool,
    size: Option<(f32, f32)>,
    drafts: std::collections::HashMap<String, (TextEdit, String)>,
}
impl State {
    fn init() -> Self {
        let prefs = std::fs::read(client::directory().join("preferences.json"))
            .ok()
            .and_then(|buf| serde_json::from_slice::<Value>(&buf).ok())
            .unwrap_or_default();
        Self::from_preferences(&prefs)
    }
    fn from_preferences(p: &Value) -> Self {
        let mut s = Self {
            approval_mode: serde_json::from_value(p["approval_mode"].clone()).unwrap_or_default(),
            instructions: prompt_editor(p["instructions"].as_str().unwrap_or_default()),
            project: p["project"].as_str().unwrap_or_default().to_owned(),
            show_in_dock: p["show_in_dock"].as_bool().unwrap_or(true),
            idle: p["idle"].as_bool().unwrap_or(true),
            relay: p["relay"].as_bool().unwrap_or(false),
            privacy: p["privacy"].as_bool().unwrap_or(false),
            ..Self::default()
        };
        s.bots.custom = serde_json::from_value(p["bots"].clone()).unwrap_or_default();
        s
    }
    fn preferences(&self) -> Value {
        let custom = self.instructions.text.trim();
        json!({
            "instructions": (!custom.is_empty() && custom!=DEFAULT_PROMPT.trim()).then_some(&self.instructions.text),
            "approval_mode": self.approval_mode,
            "show_in_dock": self.show_in_dock,
            "idle": self.idle,
            "project": self.project,
            "relay": self.relay,
            "privacy": self.privacy,
            "bots": self.bots.custom,
        })
    }
    fn toggle_dock(&mut self) {
        self.show_in_dock = !self.show_in_dock;
        if let Some(app) = &self.desktop.app {
            app.set_dock_icon(self.show_in_dock);
        }
    }
    fn save(&mut self) {
        let dir = client::directory();
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| {
            std::fs::write(dir.join("preferences.json"), self.preferences().to_string())
        }) {
            self.issue = e.to_string()
        }
    }
    fn edit_bot(&mut self, path: &str) {
        self.editing_bot = Some((path.to_owned(), self.bots.get(path)));
    }
    fn save_bot(&mut self) {
        if let Some((path, look)) = self.editing_bot.take() {
            self.bots.set(path, look);
            self.save();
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
            self.confirm_full = false;
            if self.instructions.text.trim().is_empty() {
                self.instructions = prompt_editor("");
            }
            self.save();
            return;
        }
        if self.editing_bot.take().is_some() {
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
        if self.pending.is_some() {
            return;
        }
        let action = v["Action"].as_str().unwrap_or_default().to_owned();
        if let Some(tx) = &self.sender
            && tx.send(v).is_ok()
        {
            self.pending = Some(action)
        } else {
            self.issue = "Service is offline".into()
        }
    }
    fn send(&mut self, action: &str) {
        let mut request = json!({"Action": action, "ID": self.selected});
        if action == "answer" {
            request["PromptID"] = json!(self.current().map(|j| j.prompt.as_str()).unwrap_or(""));
        }
        if matches!(action, "new" | "send" | "answer") {
            request["Text"] = json!(self.editor.text);
            request["Image"] = json!(self.image);
        }
        if matches!(action, "new" | "send" | "retry")
            && !(action == "send" && self.current().is_some_and(Job::active))
        {
            if self.legacy_service {
                self.issue = "Older service running. Finish active jobs, quit Agentry, wait a minute and reopen it to use approval modes.".into();
                return;
            }
            request["ApprovalMode"] = json!(self.approval_mode);
            request["Instructions"] = json!(self.instructions.text.trim());
        }
        if action == "new" {
            request["Relay"] = json!(self.relay);
            request["Project"] = json!(self.project);
        }
        self.dispatch(request)
    }
    fn restore_message(&mut self, index: usize) {
        if !self.editor.text.is_empty() || !self.image.is_empty() {
            self.issue = "Clear the current draft before restoring a message.".into();
            return;
        }
        let Some(job) = self.current() else { return };
        let Some(event) = job.events.get(index) else {
            return;
        };
        if !job.prompt.is_empty()
            || !matches!(
                event.delivery.as_str(),
                "rejected" | "unconfirmed" | "unsent"
            )
        {
            return;
        }
        let image = job
            .events
            .get(index + 1)
            .filter(|e| e.who == "Image")
            .map(|e| e.text.clone())
            .unwrap_or_default();
        self.editor = TextEdit::new(&event.text);
        self.image = image;
        self.issue.clear();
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
            started: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64
                - (734 + 60 * i as i64),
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
                ..Default::default()
            }],
            ..Job::default()
        });
    }
    s.bots.register(&s.projects);
    let demo = s.projects[2].clone();
    s.bots.set(
        demo.clone(),
        bot::Look {
            colour: bot::Colour::Blue,
            ..s.bots.get(&demo)
        },
    );
    s.project = s.projects[0].clone()
}
fn live_fixture(s: &mut State, writing: bool) {
    fixture(s);
    let job = &mut s.jobs[1];
    job.status = "Working".into();
    job.events = vec![client::Event {
        who: "You".into(),
        text: "Can you make the panel remember its width when I switch displays?".into(),
        ..Default::default()
    }];
    if writing {
        job.stream_id = "sample".into();
        job.stream="I found where the window resets its width. I’ll save the last size and check it against the space available on the new display.".into();
    }
    s.selected = job.id.clone();
}
fn key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Command('n') => {
            if s.settings {
                s.back()
            }
            s.select("");
            s.editing_bot = None;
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
            ("tour", |s| {
                fixture(s);
                s.tour = true;
                for job in &s.jobs {
                    s.motions.update(job);
                }
            }),
            ("approval", |s| {
                fixture(s);
                s.jobs.truncate(1);
                s.project = "/Projects/test".into();
                let j = &mut s.jobs[0];
                j.project = s.project.clone();
                j.title = "Check the video export".into();
                j.status = "Approval".into();
                j.prompt = "preview".into();
                j.session_allowed = true;
                j.question = "swift test --filter VideoExportTests\nAllow the test runner to write to the local build cache?".into();
                j.update = j.question.clone();
            }),
            ("solo", |s| {
                fixture(s);
                s.jobs.truncate(1);
                let j = &mut s.jobs[0];
                j.status = "Searching".into();
                j.title = "Trace the project history and find the original release".into();
                j.update =
                    "Looking through tags and release notes for the first public build.".into();
            }),
            ("pair", |s| {
                fixture(s);
                s.jobs.remove(1);
                s.jobs.truncate(2);
            }),
            ("settings", |s| s.settings = true),
            ("job", |s| {
                fixture(s);
                s.selected = "2".into()
            }),
            ("thinking", |s| live_fixture(s, false)),
            ("replying", |s| live_fixture(s, true)),
            ("welcome", |s| s.connected = true),
            ("mini", |s| {
                fixture(s);
                s.compact = true
            }),
            ("ambient", |s| {
                fixture(s);
                s.desktop.manual = true
            }),
            ("bot-editor", |s| {
                fixture(s);
                s.picker = true;
                s.edit_bot("/Projects/rovvv");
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
            .always_on_top(false)
            .min_size((360., 420.))
            .macos(|m| m.shadow(true)),
    )
    .keep_running()
    // Start as an accessory so a hidden Dock icon never flashes at launch.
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
            a.set_dock_icon(s.show_in_dock);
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
    fn full_access_requires_confirmation_even_on_a_narrow_panel() {
        for prefs in [json!({}), json!({"approval_mode":"invalid"})] {
            assert_eq!(
                State::from_preferences(&prefs).approval_mode,
                ApprovalMode::Auto
            );
        }
        let mut rt = panel();
        rt.set_viewport((360., 420.), 2.);
        rt.frame(0.05);
        press(&mut rt, "settings");
        press(&mut rt, "mode-full");
        assert_eq!(rt.state.preferences()["approval_mode"], "auto");
        press(&mut rt, "cancel-full");
        assert!(rt.find("confirm-full").is_none());
        press(&mut rt, "mode-full");
        press(&mut rt, "confirm-full");
        assert_eq!(
            State::from_preferences(&rt.state.preferences()).approval_mode,
            ApprovalMode::Full
        );
        press(&mut rt, "mode-ask");
        assert_eq!(rt.state.preferences()["approval_mode"], "ask");
        press(&mut rt, "mode-auto");
        assert_eq!(rt.state.preferences()["approval_mode"], "auto");
    }

    #[test]
    fn mode_applies_to_fresh_turns_and_never_changes_a_running_turn() {
        let mut rt = panel();
        let (send, rx) = std::sync::mpsc::channel();
        rt.state.sender = Some(send);
        rt.update(|s, _| s.approval_mode = ApprovalMode::Full);
        rt.frame(0.05);
        assert!(rt.find("full-access-warning").is_some());
        for action in ["new", "send", "retry"] {
            rt.state.send(action);
            assert_eq!(rx.try_recv().unwrap()["ApprovalMode"], "full");
            rt.state.pending = None;
        }
        press(&mut rt, "job-1");
        assert!(rt.find("full-access-warning").is_none());
        rt.state.send("send");
        let steer = rx.try_recv().unwrap();
        assert!(steer.get("ApprovalMode").is_none() && steer.get("Instructions").is_none());
        rt.state.pending = None;
        rt.update(|s, _| {
            s.approval_mode = ApprovalMode::Ask;
            s.jobs[1].approval_mode = "full".into();
        });
        rt.frame(0.05);
        assert!(rt.find("full-access-warning").is_some());
    }

    #[test]
    fn old_service_cannot_silently_ignore_mode() {
        let mut s = State::default();
        let (send, rx) = std::sync::mpsc::channel();
        s.sender = Some(send);
        client::apply(&mut s, None, Ok(client::Snapshot::default()));
        s.send("new");
        assert!(s.issue.contains("Older service") && rx.try_recv().is_err());
        client::apply(
            &mut s,
            None,
            Ok(client::Snapshot {
                approval_modes: true,
                ..Default::default()
            }),
        );
        s.send("new");
        assert_eq!(rx.try_recv().unwrap()["ApprovalMode"], "auto");
    }

    #[test]
    fn dock_defaults_on_and_remembers_both_choices() {
        let s = State::from_preferences(&json!({"privacy":true}));
        assert!(s.show_in_dock);
        let mut rt = render_panel(s);
        press(&mut rt, "settings");
        for expected in [false, true] {
            press(&mut rt, "dock");
            let saved = State::from_preferences(&rt.state.preferences());
            assert_eq!(saved.show_in_dock, expected);
            assert!(saved.privacy);
        }
    }

    #[test]
    fn pin_is_opt_in_and_independent_of_fullscreen() {
        let mut rt = panel();
        assert!(!rt.state.desktop.pinned);
        press(&mut rt, "pin");
        assert!(rt.state.desktop.pinned);
        press(&mut rt, "full");
        press(&mut rt, "exit-full");
        assert!(rt.state.desktop.pinned);
        press(&mut rt, "pin");
        assert!(!rt.state.desktop.pinned);
    }

    #[test]
    fn live_jobs_share_the_board_as_the_composer_and_window_resize() {
        let mut rt = panel();
        rt.update(|s, _| s.jobs.truncate(1));
        let rect = |rt: &Runtime<State>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap()
                .rect
        };
        for size in [(555., 1070.), (470., 565.), (360., 420.)] {
            rt.set_viewport(size, 2.);
            for _ in 0..60 {
                rt.frame(1. / 60.);
            }
            let board = rect(&rt, "jobs");
            let single = rect(&rt, "job-0");

            assert!((board[3] - single[3]).abs() <= 1.5);
            assert!(single[1] + single[3] <= rect(&rt, "composer")[1]);
        }
        rt.set_viewport((555., 1070.), 2.);
        rt.update(|s, _| {
            let mut second = s.jobs[0].clone();
            second.id = "other".into();
            s.jobs.push(second);
            s.editor = TextEdit::new("line\n".repeat(20));
        });
        for _ in 0..60 {
            rt.frame(1. / 60.);
        }
        let a = rect(&rt, "job-0");
        let b = rect(&rt, "job-other");
        assert!((a[3] - b[3]).abs() <= 1.);
        assert!((b[1] + b[3] - rect(&rt, "composer")[1]).abs() <= 1.5);
        press(&mut rt, "job-other");
        assert_eq!(rt.state.selected, "other");
    }

    #[test]
    fn fullscreen_privacy_hides_project_details_and_worker_text() {
        let mut rt = panel();
        rt.state.privacy = true;
        rt.set_viewport((1280., 800.), 2.);
        rt.frame(0.05);
        press(&mut rt, "full");
        let text: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();

        assert!(text.iter().any(|t| t == "DELEGATING"));
        assert!(!text.iter().any(|t| t.contains("BIGAGENT")
            || t.contains("quiet hours")
            || t.contains("delegation.go")
            || t.contains("handoff")));
        assert!(rt.find("job-3").is_none());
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

    fn reply(rt: &mut Runtime<State>, request: Option<&Value>, data: Value) {
        let mut snapshot: client::Snapshot = serde_json::from_value(data).unwrap();
        snapshot.approval_modes = true;
        rt.update(|s, _| {
            client::apply(s, request, Ok(snapshot));
        });
        rt.frame(0.05);
    }

    #[test]
    fn send_opens_a_job_and_streams_one_reply_until_review() {
        let mut rt = panel();
        let (send, rx) = std::sync::mpsc::channel();
        rt.state.sender = Some(send);
        rt.state.editor = TextEdit::new("Hello");
        press(&mut rt, "send");
        let request = rx.try_recv().unwrap();
        assert!(rt.find("sending").is_some());
        let mut job = json!({"ID":"new-id","Status":"Starting","Title":"Hello","Project":request["Project"],"Events":[{"Who":"You","Text":"Hello"}]});
        reply(
            &mut rt,
            Some(&request),
            json!({"Selected":"new-id","Projects":[request["Project"]],"Jobs":[job]}),
        );
        assert_eq!(rt.state.selected, "new-id");
        assert!(rt.state.editor.text.is_empty());
        assert!(rt.find("sending").is_none());
        assert!(rt.find("waiting").is_some());
        let displayed = |rt: &Runtime<State>| {
            rt.elements()
                .into_iter()
                .filter(|e| e.key.as_deref() == Some("reply-m1-body"))
                .filter_map(|e| e.text)
                .collect::<Vec<_>>()
        };
        for text in ["Hello", "Hello, 🌍"] {
            reply(
                &mut rt,
                None,
                json!({"Streams":[{"ID":"new-id","StreamID":"m1","Stream":text}]}),
            );
            assert_eq!(rt.state.jobs.len(), 1);
            assert_eq!(rt.state.jobs[0].activity(), "Replying");
            assert!(rt.find("waiting").is_none());
            assert_eq!(displayed(&rt), [text]);
        }
        job["Status"] = json!("Review");
        job["Events"]
            .as_array_mut()
            .unwrap()
            .push(json!({"Who":"Agent 0","StreamID":"m1","Text":"Hello, 🌍!"}));
        reply(&mut rt, None, json!({"Jobs":[job]}));
        assert_eq!(displayed(&rt), ["Hello, 🌍!"]);
        assert_eq!(rt.state.jobs[0].activity(), "Review");
        assert!(rt.find("done").is_some());
        assert!(rt.find("waiting").is_none());
    }

    #[test]
    fn long_draft_stays_above_controls_and_scrolls_to_the_caret() {
        let text = format!(
            "Wrapped lines and blank lines.\n\nhttps://example.com/{}\n\n{}end",
            "abc".repeat(40),
            "Another line of text.\n".repeat(20)
        );
        for size in [(470., 565.), (360., 420.)] {
            let mut rt = panel();
            let (send, rx) = std::sync::mpsc::channel();
            rt.state.sender = Some(send);
            rt.set_viewport(size, 2.);
            rt.frame(0.);
            let send_position = rt.find("send").unwrap();
            press(&mut rt, "draft");
            rt.paste(text.clone());
            rt.frame(0.05);

            let elements = rt.elements();
            let element = |key: &str| {
                elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key))
                    .unwrap()
            };
            let viewport = element("draft-scroll");
            let [_, top, _, height] = viewport.rect;
            assert!(viewport.clips && height <= 100.);
            let caret = element("draft").caret.unwrap();
            assert!(caret[1] >= top - 1. && caret[1] + caret[3] <= top + height + 1.);
            for control in ["projects", "image", "send"] {
                assert!(top + height < element(control).rect[1]);
            }
            let offset = rt.scroll_offset_f64("draft-scroll").unwrap().1;
            assert!(offset > 0.);
            let (x, y) = rt.find("draft-scroll").unwrap();
            rt.wheel(x, y, 120.);
            for _ in 0..20 {
                rt.frame(1. / 60.);
            }
            assert!(rt.scroll_offset_f64("draft-scroll").unwrap().1 < offset);
            assert_eq!(rt.find("send").unwrap(), send_position);
            press(&mut rt, "send");
            assert_eq!(rx.try_recv().unwrap()["Text"], text);
        }
    }

    #[test]
    fn stream_follows_until_the_reader_scrolls_up() {
        let mut s = State::default();
        live_fixture(&mut s, true);
        let mut rt = render_panel(s);
        let grow = |rt: &mut Runtime<State>| {
            rt.update(|s, _| {
                s.jobs[1]
                    .stream
                    .push_str(&"More text arriving here.\n".repeat(40))
            });
            for _ in 0..30 {
                rt.frame(1. / 60.);
            }
        };
        grow(&mut rt);
        assert_eq!(rt.scroll_at_bottom("log-1"), Some(true));
        let (x, y) = rt.find("log-1").unwrap();
        rt.wheel(x, y, 190.);
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        assert_eq!(rt.scroll_pinned("log-1"), Some(false));
        let position = rt.scroll_offset_f64("log-1").unwrap().1;
        grow(&mut rt);
        assert_eq!(rt.scroll_at_bottom("log-1"), Some(false));
        assert!((rt.scroll_offset_f64("log-1").unwrap().1 - position).abs() < 1.);
    }

    #[test]
    fn late_send_ack_keeps_the_current_draft_and_view() {
        let mut rt = panel();
        let (send, rx) = std::sync::mpsc::channel();
        rt.state.sender = Some(send);
        rt.state.editor = TextEdit::new("Original");
        press(&mut rt, "send");
        let request = rx.try_recv().unwrap();
        press(&mut rt, "job-2");
        rt.state.editor = TextEdit::new("My other draft");
        reply(
            &mut rt,
            Some(&request),
            json!({"Selected":"new","Jobs":[{"ID":"2","Status":"Working"}]}),
        );
        assert_eq!(rt.state.selected, "2");
        assert_eq!(rt.state.editor.text, "My other draft");
        assert!(!rt.state.drafts.contains_key(""));
    }

    #[test]
    fn rejected_send_keeps_the_input_and_clears_the_indicator() {
        let mut rt = panel();
        let (send, rx) = std::sync::mpsc::channel();
        rt.state.sender = Some(send);
        rt.state.editor = TextEdit::new("Keep this");
        press(&mut rt, "send");
        reply(
            &mut rt,
            Some(&rx.try_recv().unwrap()),
            json!({"Error":"Busy"}),
        );
        assert_eq!(rt.state.issue, "Busy");
        assert_eq!(rt.state.editor.text, "Keep this");
        assert!(rt.find("sending").is_none());
        assert!(rt.state.selected.is_empty());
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
    fn editing_another_projects_bot_does_not_redirect_a_draft() {
        let mut rt = panel();
        rt.state.editor = TextEdit::new("Keep typing here");
        let chosen = rt.state.project.clone();
        let other = rt.state.projects[1].clone();
        let old = rt.state.bots.get(&other);
        press(&mut rt, "projects");
        press(&mut rt, "edit-bot-1");
        press(&mut rt, "shape-Leaf");
        press(&mut rt, "colour-Brown");
        let (path, look) = rt.state.editing_bot.as_ref().unwrap();
        assert_eq!(path, &other);
        assert_eq!(look.shape, bot::Shape::Leaf);
        assert_eq!(look.colour, bot::Colour::Brown);
        press(&mut rt, "bot-auto");
        assert_eq!(rt.state.editing_bot.as_ref().unwrap().1, old);
        press(&mut rt, "shape-Gem");
        press(&mut rt, "back");
        assert!(rt.state.editing_bot.is_none());
        assert_eq!(rt.state.bots.get(&other), old);
        assert!(rt.state.picker);
        assert_eq!(rt.state.project, chosen);
        assert_eq!(rt.state.editor.text, "Keep typing here");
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
    fn retry_preserves_unsent_draft() {
        let mut rt = panel();
        rt.state.jobs[0].status = "Failed".into();
        rt.state.jobs[0].retry_model = true;
        let (send, rx) = std::sync::mpsc::channel();
        rt.state.sender = Some(send);
        press(&mut rt, "job-0");
        rt.state.editor = TextEdit::new("not sent yet");
        press(&mut rt, "retry");
        let req = rx.try_recv().unwrap();
        assert_eq!(req["Action"], "retry");
        assert_eq!(req["ID"], "0");
        assert!(req.get("Text").is_none());
        assert_eq!(rt.state.editor.text, "not sent yet");
    }
    #[test]
    fn decisions_are_bound_to_the_request_and_never_include_a_draft() {
        for action in ["allow", "allow-session", "deny"] {
            let mut rt = panel();
            rt.state.jobs[0].status = "Approval".into();
            rt.state.jobs[0].prompt = "once".into();
            rt.state.jobs[0].session_allowed = action == "allow-session";
            let (send, rx) = std::sync::mpsc::channel();
            rt.state.sender = Some(send);
            press(&mut rt, "job-0");
            assert_eq!(
                rt.find("allow-session").is_some(),
                action == "allow-session"
            );
            rt.state.editor = TextEdit::new("private draft");
            rt.state.image = "private.png".into();
            press(&mut rt, action);
            let v = rx.try_recv().unwrap();
            assert_eq!(v, json!({"Action":action,"ID":"0","PromptID":"once"}));
            reply(
                &mut rt,
                Some(&v),
                json!({"Selected":"0","Jobs":[{"ID":"0","Status":"Working"}]}),
            );
            assert_eq!(rt.state.editor.text, "private draft");
            assert_eq!(rt.state.image, "private.png");
        }
    }

    #[test]
    fn restore_undelivered_message_is_explicit_and_preserves_drafts() {
        let mut rt = panel();
        let (send, rx) = std::sync::mpsc::channel();
        rt.state.sender = Some(send);
        press(&mut rt, "job-0");
        reply(
            &mut rt,
            None,
            json!({"Jobs":[{"ID":"0","Status":"Review","Events":[
                {"Who":"You","Text":"try again","Delivery":"unconfirmed"},
                {"Who":"Image","Text":"old.png"}
            ]}]}),
        );
        rt.state.editor = TextEdit::new("another draft");
        press(&mut rt, "restore-0");
        assert_eq!(rt.state.editor.text, "another draft");
        rt.state.editor = TextEdit::default();
        press(&mut rt, "restore-0");
        assert_eq!(rt.state.editor.text, "try again");
        assert_eq!(rt.state.image, "old.png");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn prompt_editor_accepts_newlines_resets_and_travels_separately_from_the_draft() {
        let mut s = State::from_preferences(&json!({"lead":"old","worker":"old","privacy":true}));
        fixture(&mut s);
        s.editor = TextEdit::new("Fix pinning");
        let (send, rx) = std::sync::mpsc::channel();
        s.sender = Some(send);
        let mut rt = render_panel(s);
        press(&mut rt, "settings");
        assert!(rt.find("lead").is_none() && rt.find("worker").is_none());
        assert_eq!(rt.state.instructions.text, DEFAULT_PROMPT.trim());
        press(&mut rt, "instructions");
        rt.key(KeyEvent::from(Key::Command('a')));
        rt.paste("First line");
        rt.key(KeyEvent::from(Key::Enter));
        rt.paste("Second line");
        rt.frame(0.05);
        let custom = "First line\nSecond line";
        assert_eq!(rt.state.instructions.text, custom);
        assert_eq!(
            State::from_preferences(&rt.state.preferences())
                .instructions
                .text,
            custom
        );
        assert!(rx.try_recv().is_err());
        for action in ["new", "send", "retry"] {
            rt.state.send(action);
            let request = rx.try_recv().unwrap();
            assert_eq!(request["Instructions"], custom);
            assert!(request.get("Lead").is_none() && request.get("WorkerModel").is_none());
            rt.state.pending = None;
        }
        press(&mut rt, "reset-prompt");
        assert_eq!(rt.state.instructions.text, DEFAULT_PROMPT.trim());
        assert!(rt.state.preferences()["instructions"].is_null());
        assert_eq!(rt.state.editor.text, "Fix pinning");
    }

    #[test]
    fn approval_on_board_is_bound_to_one_request_and_keeps_the_board_draft() {
        for action in ["allow", "allow-session", "deny"] {
            let mut s = State::default();
            fixture(&mut s);
            s.jobs.truncate(2);
            for job in &mut s.jobs {
                job.status = "Approval".into();
                job.prompt = format!("pending{}", job.id);
                job.session_allowed = action == "allow-session";
                job.question =
                    "Run checks?\nThis explanation should wrap even in a very narrow panel.".into();
            }
            let (send, rx) = std::sync::mpsc::channel();
            s.sender = Some(send);
            s.editor = TextEdit::new("Keep me");
            s.image = "private.png".into();
            let mut rt = render_panel(s);
            rt.set_viewport((555., 1070.), 2.);
            rt.frame(0.05);
            let key = format!("{action}-1-pending1");
            assert_eq!(
                rt.find("allow-session-1-pending1").is_some(),
                action == "allow-session"
            );
            assert!(rt.find("question-1").is_some());
            press(&mut rt, &key);
            let got = rx.try_recv().unwrap();
            assert_eq!(got, json!({"ID":"1","PromptID":"pending1","Action":action}));
            press(&mut rt, &key);
            assert!(rx.try_recv().is_err());
            reply(
                &mut rt,
                Some(&got),
                json!({"Selected":"1","Jobs":[{"ID":"1","Status":"Working"}]}),
            );
            assert!(rt.state.selected.is_empty());
            assert_eq!(rt.state.editor.text, "Keep me");
            assert_eq!(rt.state.image, "private.png");
            assert!(rt.find(&key).is_none());
        }
    }

    #[test]
    fn fullscreen_has_no_approval_controls_or_private_request() {
        let mut s = State::default();
        fixture(&mut s);
        s.jobs.truncate(1);
        s.jobs[0].status = "Approval".into();
        s.jobs[0].prompt = "once".into();
        s.jobs[0].question = "Private command".into();
        s.jobs[0].update = "Private command".into();
        s.privacy = true;
        let mut rt = render_panel(s);
        assert!(rt.find("allow-0-once").is_some());
        press(&mut rt, "full");
        assert!(rt.find("allow-0-once").is_none());
        assert!(rt.find("deny-0-once").is_none());
        assert!(
            rt.elements()
                .into_iter()
                .filter_map(|e| e.text)
                .all(|t| !t.contains("Private command"))
        );
    }

    #[test]
    fn composer_and_toolbar_are_centered_across_window_sizes() {
        let mut rt = panel();
        rt.state.project = "/Projects/test".into();
        for size in [(360., 420.), (470., 565.), (555., 1070.)] {
            rt.set_viewport(size, 2.);
            rt.frame(0.05);
            let rect = |k: &str| {
                rt.elements()
                    .into_iter()
                    .find(|el| el.key.as_deref() == Some(k))
                    .unwrap()
                    .rect
            };
            let center = |k: &str| {
                let [_, y, _, h] = rect(k);
                y + h * 0.5
            };
            for key in [
                "projects",
                "project-name",
                "chevron",
                "image",
                "plus",
                "send",
            ] {
                assert!(
                    (center(key) - center("send")).abs() < 0.6,
                    "{key} {:?}",
                    rect(key)
                );
            }
            for key in ["settings", "pin", "history", "mini", "full"] {
                let [x, _, w, h] = rect(key);
                assert!(w == 32. && h == 32. && x + w <= size.0);
                assert!((center(key) - center("header-face")).abs() < 0.6);
            }
        }
    }
}
