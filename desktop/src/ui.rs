use super::{State, bot, client::Job};
use rune::{
    Color, Cx, El, FileDialogOptions, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, row, spacer,
    text, text_input,
};
use std::path::Path;

fn c(v: u32) -> Color {
    let f = |i: u32| rune::color::srgb_decode(((v >> i) & 255) as f32 / 255.);
    Color {
        r: f(16),
        g: f(8),
        b: f(0),
        a: 1.,
    }
}
fn name(s: &str) -> String {
    Path::new(s)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Choose project".into())
}
fn label(txt: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(txt.into())
        .font(TextStyle::new(size, weight))
        .color(ink)
}
fn mono(txt: impl Into<String>, size: f32, ink: Color) -> El {
    text(txt.into())
        .font(TextStyle::new(size, 550.).mono())
        .color(ink)
}
fn rule(color: Color) -> El {
    el().h(1.).w_full().fill(color)
}
#[derive(Clone, Copy)]
struct Theme {
    bg: Color,
    ink: Color,
    muted: Color,
    line: Color,
    chip: Color,
    accent: Color,
    amber: Color,
    teal: Color,
    red: Color,
}
impl Theme {
    fn new(dark: bool) -> Self {
        let pick = |a, b| if dark { c(b) } else { c(a) };
        Self {
            bg: pick(0xfafafa, 0x18191c),
            ink: pick(0x222329, 0xeeeeef),
            muted: pick(0x676973, 0xa1a2ae),
            line: pick(0xe5e5e8, 0x303136),
            chip: pick(0xefeff2, 0x25262c),
            accent: pick(0x7653ca, 0xb49af9),
            amber: pick(0xb15b07, 0xffb669),
            teal: pick(0x078071, 0x68d8ba),
            red: pick(0xc03943, 0xff7a80),
        }
    }
    fn status(self, s: &str) -> Color {
        match s {
            "Needs you" | "Approval" => self.amber,
            "Failed" => self.red,
            "Done" | "Stopped" => self.muted,
            "Review" => self.accent,
            _ => self.teal,
        }
    }
    fn button(
        self,
        key: &str,
        txt: impl Into<String>,
        f: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        let txt = txt.into();
        row()
            .key(key.to_owned())
            .role("button")
            .label(txt.clone())
            .focusable(true)
            .center()
            .px(10.)
            .h(30.)
            .radius(9.)
            .fill(self.chip)
            .hover(self.line)
            .on_press(f)
            .child(label(txt, 13., 540., self.ink).truncate())
    }
}
fn identity(id: &str) -> usize {
    id.bytes().fold(0, |x, b| (x * 7 + usize::from(b)) % 67)
}
fn job_row(j: &Job, t: Theme, tick: usize, full: bool, private: bool) -> El {
    let id = j.id.clone();
    let status = t.status(&j.status);
    let mut inner = col()
        .gap(if full { 8. } else { 3. })
        .grow(1.)
        .shrink()
        .min_w(0.);
    let head = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(
            mono(
                if private {
                    format!("JOB · {:02}", identity(&j.id))
                } else {
                    name(&j.project).to_uppercase()
                },
                if full { 20. } else { 11. },
                t.muted,
            )
            .truncate()
            .shrink(),
        )
        .child(spacer())
        .child(mono(
            j.status.to_uppercase(),
            if full { 22. } else { 11. },
            status,
        ));
    inner = inner
        .child(head)
        .child(
            label(
                if private { "Agent 0" } else { &j.title },
                if full { 36. } else { 16. },
                610.,
                t.ink,
            )
            .w_full()
            .truncate(),
        )
        .child(
            label(
                if private {
                    "Details hidden".to_string()
                } else {
                    j.update.split_whitespace().collect::<Vec<_>>().join(" ")
                },
                if full { 20. } else { 13. },
                440.,
                t.muted,
            )
            .truncate()
            .w_full(),
        );
    if !full
        && j.active()
        && let Some(workers) = &j.workers
    {
        for (i, w) in workers
            .iter()
            .enumerate()
            .filter(|(_, w)| !matches!(w.status.as_str(), "Finished" | "Failed"))
        {
            inner = inner.child(
                mono(
                    format!(
                        "{} {}  ·  {}",
                        if i + 1 == workers.len() {
                            "└─"
                        } else {
                            "├─"
                        },
                        w.name,
                        w.status
                    ),
                    11.,
                    t.muted,
                )
                .w_full()
                .truncate(),
            )
        }
    }
    let mut r = row()
        .key(format!("job-{id}"))
        .w_full()
        .center_y()
        .px(if full { 44. } else { 15. })
        .py(if full { 22. } else { 17. })
        .gap(if full { 32. } else { 12. })
        .child(bot::face(identity(&j.id), tick, &j.status, full, status))
        .child(inner);
    if !full {
        r = r
            .role("button")
            .label(j.title.clone())
            .focusable(true)
            .hover(t.chip)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.select(&id);
                tx.focus("draft", false)
            })
    }
    r
}
fn picker(s: &State, t: Theme) -> El {
    let mut list = col().w_full().gap(6.).px(16.).py(14.);
    list = list.child(
        row()
            .center_y()
            .child(label("Projects", 16., 600., t.ink))
            .child(spacer())
            .child(t.button("add", "Add folder…", |s, tx| s.add_project(tx))),
    );
    for (i, path) in s.projects.iter().enumerate() {
        let p = path.clone();
        list = list.child(
            col()
                .key(format!("project-{i}"))
                .w_full()
                .py(10.)
                .px(10.)
                .radius(10.)
                .gap(2.)
                .fill(if *path == s.project { t.chip } else { t.bg })
                .hover(t.chip)
                .role("button")
                .label(p.clone())
                .focusable(true)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.project = p.clone();
                    s.save();
                    s.picker = false;
                    tx.focus("draft", false)
                })
                .child(label(name(path), 15., 550., t.ink))
                .child(mono(path, 11., t.muted).truncate().w_full()),
        );
    }
    list.scroll(ScrollSpec::default())
        .grow(1.)
        .shrink()
        .min_h(0.)
}
fn history(s: &State, j: &Job, t: Theme) -> El {
    let mut list = col()
        .key(format!("log-{}", j.id))
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .px(18.)
        .py(12.)
        .gap(15.);
    for (i, event) in j.events.iter().enumerate() {
        let ink = match event.who.as_str() {
            "You" => t.accent,
            "Claude Code" | "Worker" | "Brief for Opus" => t.teal,
            "Error" => t.red,
            _ => t.muted,
        };
        let mut item = col().key(format!("event-{i}")).gap(4.).w_full().child(mono(
            format!(
                "{} {}",
                if event.who == "Worker" {
                    "└─"
                } else {
                    "·"
                },
                event.who.to_uppercase()
            ),
            11.,
            ink,
        ));
        if event.who == "Image" {
            if let Some(cache) = &s.cache {
                let img = cache.file(&event.text, 320., 2.);
                item = item.child(
                    el().w_full()
                        .h(160.)
                        .pixels_fit(img.pixels(), SurfaceFit::Fit),
                );
            }
        }
        let msg = if matches!(event.who.as_str(), "Command" | "Result" | "File") {
            mono(&event.text, 12., t.muted)
        } else {
            label(&event.text, 14., 425., t.ink)
        };
        list = list.child(item.child(msg.wrap().w_full().selectable(true)));
    }
    list.scroll(ScrollSpec::stick_bottom())
}
fn composer(s: &State, j: Option<&Job>, t: Theme) -> El {
    let hint = match j {
        None => "Give Agent 0 a job…",
        Some(j) if !j.prompt.is_empty() => "Answer Agent 0…",
        Some(j) if j.active() => "Steer this job…",
        _ => "Continue this job…",
    };
    let mut box_ = col()
        .w_full()
        .radius(14.)
        .fill(t.chip)
        .px(11.)
        .py(10.)
        .gap(8.);
    if !s.image.is_empty() {
        let mut att = row().center_y().w_full().gap(8.);
        if let Some(cache) = &s.cache {
            let image = cache.file(&s.image, 80., 2.);
            att = att.child(
                el().size(50., 44.)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit),
            )
        }
        box_ = box_.child(
            att.child(
                label(name(&s.image), 12., 500., t.muted)
                    .truncate()
                    .shrink(),
            )
            .child(spacer())
            .child(t.button("remove-image", "Remove", |s, _| s.image.clear())),
        );
    }
    box_ = box_.child(
        text_input(&s.editor, TextStyle::new(15., 430.))
            .key("draft")
            .w_full()
            .min_h(36.)
            .max_h(100.)
            .placeholder(hint, t.muted)
            .color(t.ink)
            .label(hint)
            .on_edit(|s: &mut State| &mut s.editor)
            .on_submit(|s: &mut State, tx: &mut Tx| s.submit(tx)),
    );
    let mut controls = row().w_full().center_y().gap(5.);
    if let Some(j) = j {
        controls = controls.child(mono(name(&j.project), 12., t.muted).shrink().truncate());
    } else {
        controls = controls.child(
            t.button("projects", format!("{}  ⌄", name(&s.project)), |s, tx| {
                if s.projects.is_empty() {
                    s.add_project(tx)
                } else {
                    s.picker = !s.picker;
                    s.archive = false
                }
            })
            .shrink()
            .fill(t.bg),
        );
    }
    if j.is_none_or(|x| x.prompt.is_empty()) {
        controls = controls.child(
            t.button("image", "＋", |_, tx| {
                tx.open_file(
                    FileDialogOptions::new().filter("Images", &["png", "jpg", "jpeg", "webp"]),
                    |s: &mut State, p, _| {
                        if let Ok(Some(path)) = p {
                            s.attach(&path)
                        }
                    },
                )
            })
            .label("Attach image"),
        );
    }
    controls = controls.child(spacer()).child(
        row()
            .key("send")
            .label("Send")
            .role("button")
            .focusable(true)
            .size(31., 31.)
            .center()
            .radius(16.)
            .fill(if s.editor.text.trim().is_empty() || s.sending {
                t.muted
            } else {
                t.ink
            })
            .on_press(|s: &mut State, tx: &mut Tx| s.submit(tx))
            .child(label(if s.sending { "…" } else { "↑" }, 20., 600., t.bg)),
    );
    box_.child(controls)
}
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    if s.icon {
        return col()
            .w_full()
            .h_full()
            .radius(56.)
            .center()
            .fill(c(0x211d31))
            .child(bot::face(1, 0, "Review", true, c(0xb69aff)));
    }
    let full = s.desktop.full();
    let tick = if cx.system_reduced_motion() {
        0
    } else {
        s.tick
    };
    let t = Theme::new(full || cx.system_dark());
    let mut root = col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .radius(if full { 0. } else { 18. })
        .border(1., t.line);
    let selected = s.current();
    let mut top = row()
        .w_full()
        .center_y()
        .window_drag()
        .gap(6.)
        .px(if full { 40. } else { 14. })
        .h(if full { 86. } else { 55. });
    if full {
        top = top
            .child(mono("[●‿●]  AGENTRY", 22., t.accent))
            .child(spacer())
            .child(t.button("exit-full", "Exit  ↙", |s, tx| s.desktop.fullscreen(tx)));
    } else if s.compact {
        let count = s.jobs.iter().filter(|j| j.active()).count();
        let n = s.jobs.iter().filter(|j| !j.prompt.is_empty()).count();
        return root.child(
            top.child(mono("[●‿●]", 15., t.accent))
                .child(label(format!("{count} active"), 14., 550., t.ink))
                .child(spacer())
                .child(mono(format!("{n} waiting"), 12., t.amber))
                .child(t.button("expand", "↗", |s, tx| s.collapse(tx))),
        );
    } else if selected.is_some() || s.settings || s.picker || s.archive {
        top = top
            .child(t.button("back", "‹ Board", |s, _| s.back()))
            .child(spacer());
        if s.settings {
            top = top.child(label("Settings", 14., 550., t.ink))
        } else if let Some(j) = selected {
            top = top.child(mono(j.status.to_uppercase(), 11., t.status(&j.status)));
            if j.active() {
                top = top.child(t.button("stop", "Stop", |s, _| s.send("stop")))
            } else {
                top = top.child(t.button(
                    "archive",
                    if j.archived { "Restore" } else { "Archive" },
                    |s, _| s.send("archive"),
                ))
            }
        } else if s.archive {
            top = top.child(label("Archive", 14., 550., t.ink))
        }
    } else {
        top = top
            .child(mono("[●‿●]", 15., t.accent))
            .child(label("Agentry", 17., 640., t.ink).shrink().truncate())
            .child(spacer())
            .child(
                t.button("settings", "⚙", |s, _| s.settings = true)
                    .label("Settings"),
            )
            .child(
                t.button("history", "◷", |s, _| s.archive = true)
                    .label("Archive"),
            )
            .child(t.button(
                "pin",
                if s.desktop.unpinned { "Pin" } else { "Pinned" },
                |s, _| {
                    s.desktop.unpinned = !s.desktop.unpinned;
                    if let Some(w) = &s.desktop.window {
                        w.set_always_on_top(!s.desktop.unpinned)
                    }
                },
            ))
            .child(
                t.button("mini", "−", |s, tx| s.collapse(tx))
                    .label("Collapse"),
            )
            .child(
                t.button("full", "↗", |s, tx| s.desktop.fullscreen(tx))
                    .label("Ambient display"),
            );
    }
    root = root.child(top).child(rule(t.line));
    if !full && s.settings {
        return root.child(settings(s, t));
    }
    if !full && s.picker {
        root = root.child(picker(s, t))
    } else if let Some(j) = selected.filter(|_| !full) {
        root = root
            .child(
                col()
                    .px(18.)
                    .py(12.)
                    .w_full()
                    .child(label(&j.title, 17., 620., t.ink).wrap().w_full()),
            )
            .child(rule(t.line))
            .child(history(s, j, t));
        if let Some(workers) = &j.workers {
            let mut team = col().w_full().px(16.).py(6.).gap(4.);
            for w in workers {
                team = team.child(
                    mono(
                        format!("└─ {} · {}  {}", w.name, w.status, w.brief),
                        12.,
                        t.teal,
                    )
                    .truncate()
                    .w_full(),
                )
            }
            root = root.child(team)
        }
        if j.status == "Approval" {
            root = root.child(
                row()
                    .w_full()
                    .px(14.)
                    .py(10.)
                    .gap(8.)
                    .child(label("Allow this action?", 13., 550., t.amber))
                    .child(spacer())
                    .child(t.button("deny", "Deny", |s, _| s.send("deny")))
                    .child(t.button("allow", "Allow once", |s, _| s.send("allow"))),
            )
        } else if j.status == "Review" {
            root = root.child(
                row()
                    .w_full()
                    .px(14.)
                    .center_y()
                    .child(label("Ready for your review", 13., 530., t.accent))
                    .child(spacer())
                    .child(t.button("done", "Mark done", |s, _| s.send("done"))),
            )
        }
    } else {
        let mut list = col().key("jobs").w_full().grow(1.).shrink().min_h(0.);
        let mut count = 0;
        for j in &s.jobs {
            if j.archived != (s.archive && !full) || full && !j.active() {
                continue;
            }
            count += 1;
            list = list
                .child(job_row(j, t, tick, full, full && s.privacy))
                .child(rule(t.line));
        }
        if count == 0 {
            let mut empty = col()
                .center()
                .grow(1.)
                .gap(10.)
                .w_full()
                .child(bot::face(1, tick, "Review", true, t.accent))
                .child(label(
                    if s.archive && !full {
                        "Archive is empty"
                    } else if !s.connected {
                        "Connecting to Agentry…"
                    } else if full {
                        "All quiet"
                    } else {
                        "What shall we work on?"
                    },
                    19.,
                    580.,
                    t.ink,
                ));
            if !full && !s.archive {
                empty = empty.child(if s.projects.is_empty() {
                    t.button("first", "Choose a project folder…", |s, tx| {
                        s.add_project(tx)
                    })
                } else {
                    mono("⌘ ⇧ SPACE    SHOW OR HIDE", 11., t.muted)
                })
            }
            list = list.child(empty)
        }
        root = root.child(list.scroll(ScrollSpec::default()));
    }
    if full {
        return root;
    }
    if !s.issue.is_empty() {
        root = root.child(
            row()
                .px(14.)
                .w_full()
                .center_y()
                .child(label(&s.issue, 12., 500., t.red).wrap().grow(1.).shrink())
                .child(t.button("dismiss", "×", |s, _| s.issue.clear())),
        )
    }
    if (!s.archive || selected.is_some()) && selected.is_none_or(|j| j.status != "Approval") {
        root = root.child(
            col()
                .w_full()
                .px(12.)
                .py(12.)
                .child(composer(s, selected, t)),
        );
    }
    root.on_drop_files(|s: &mut State, files, _| {
        if let Some(f) = files.first() {
            s.attach(f)
        }
    })
}
fn settings(s: &State, t: Theme) -> El {
    let mut pane = col()
        .key("prefs")
        .w_full()
        .grow(1.)
        .scroll(ScrollSpec::default())
        .px(20.)
        .py(16.)
        .gap(11.)
        .child(mono("MODELS  /  NEW JOBS", 11., t.accent));
    for (is_lead, title, hint, field) in [
        (true, "Agent 0 · Codex", "Use Codex default", &s.lead),
        (false, "Worker · Claude Code", "opus", &s.worker),
    ] {
        pane = pane.child(label(title, 14., 550., t.ink)).child(
            row()
                .w_full()
                .h(38.)
                .px(11.)
                .center_y()
                .fill(t.chip)
                .radius(9.)
                .child(
                    text_input(field, TextStyle::new(14., 450.))
                        .key(if is_lead { "lead" } else { "worker" })
                        .label(title)
                        .single_line()
                        .placeholder(hint, t.muted)
                        .color(t.ink)
                        .w_full()
                        .on_edit(
                            move |s: &mut State| if is_lead { &mut s.lead } else { &mut s.worker },
                        ),
                ),
        );
    }
    pane=pane.child(label("Enter a model ID accepted by your signed-in CLI. Workers may edit files. Agent 0 runs commands and checks the result.",13.,420.,t.muted).wrap().w_full()).child(rule(t.line));
    for (key, title, value) in [
        ("auto", "Fullscreen when idle", s.idle),
        ("privacy", "Hide details in fullscreen", s.privacy),
        ("relay", "Send new jobs to BIGAGENT", s.relay),
    ] {
        pane = pane.child(
            row()
                .w_full()
                .center_y()
                .gap(6.)
                .child(label(title, 14., 500., t.ink).shrink().truncate())
                .child(spacer())
                .child(
                    t.button(
                        key,
                        if value { "On" } else { "Off" },
                        move |s, _| match key {
                            "auto" => s.idle = !s.idle,
                            "privacy" => s.privacy = !s.privacy,
                            _ => s.relay = !s.relay,
                        },
                    )
                    .fill(if value { t.teal.alpha(0.18) } else { t.chip }),
                ),
        )
    }
    pane.child(label("BIGAGENT receives job titles and activity details on localhost. Settings save when you go back.",12.,420.,t.muted).wrap().w_full())
}
