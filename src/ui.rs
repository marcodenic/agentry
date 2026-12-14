mod board;
mod bots;
mod header;
use super::{ApprovalMode, State, bot::Look, client::Job};
use rune::{
    Color, Cx, Cycle, DotCycle, DotCycleDot, El, FileDialogOptions, ScrollSpec, SurfaceFit,
    TextStyle, Tx, col, el, row, spacer, text, text_input,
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
// Native opacity animation runs without rebuilding the transcript. Rune
// automatically holds the three dots still with Reduce Motion enabled.
fn activity_dots(ink: Color) -> El {
    const fn dot(x: f32, phase: f32) -> DotCycleDot {
        DotCycleDot {
            x,
            y: 7.,
            size: 4.,
            radius: 1.,
            still: 0.75,
            cycle: Some(Cycle {
                period: 1.1,
                phase,
                stops: &[(0., 0.34), (0.24, 1.), (0.64, 0.34), (1., 0.34)],
                still: 0.75,
                fps: 15.,
            }),
        }
    }
    const DOTS: &[DotCycleDot] = &[dot(0., 0.76), dot(7., 0.), dot(14., 0.24)];
    el().size(18., 18.).dot_cycle(DotCycle {
        view: 18.,
        color: ink,
        fps: 15.,
        dots: DOTS,
        essential: false,
    })
}

fn status_label(j: &Job, size: f32, ink: Color) -> El {
    mono(j.activity().to_uppercase(), size, ink)
}

fn preview(j: &Job, private: bool, full: bool) -> String {
    if private {
        return "Details hidden".into();
    }
    if j.stream.is_empty() {
        return j.update.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    // Keep the newest words in view once the reply spans more than one line.
    let end = j.stream.trim_end();
    let tail = end.char_indices().rev().nth(if full { 80 } else { 42 });
    let (prefix, text) = match tail {
        Some((i, _)) => ("… ", &end[i..]),
        None => ("", end),
    };
    format!(
        "{prefix}{}",
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    )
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
        list = list.child(bots::project(s, t, i, path));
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
        let key = if event.stream_id.is_empty() {
            format!("event-{i}")
        } else {
            format!("reply-{}", event.stream_id)
        };
        let who = match event.delivery.as_str() {
            "queued" => "You · Queued",
            "sending" => "You · Sending",
            "rejected" => "You · Rejected",
            "unsent" => "You · Not sent",
            "unconfirmed" => "You · Delivery unknown",
            _ => &event.who,
        };
        list = list.child(message(s, t, &key, who, &event.text));
        if j.prompt.is_empty()
            && matches!(
                event.delivery.as_str(),
                "rejected" | "unsent" | "unconfirmed"
            )
        {
            list =
                list.child(
                    t.button(&format!("restore-{i}"), "Restore to draft", move |s, tx| {
                        s.restore_message(i);
                        tx.focus("draft", false);
                    }),
                );
        }
    }
    if j.busy() && s.connected {
        if !j.stream.is_empty() {
            list = list.child(message(
                s,
                t,
                &format!("reply-{}", j.stream_id),
                "Agent 0",
                &j.stream,
            ));
        } else {
            let caption = match j.status.as_str() {
                "Starting" => "Starting Agent 0",
                "Editing" => "Editing project files",
                "Testing" => "Running tests",
                "Running" => "Running a command",
                "Checking" => "Checking the result",
                "Searching" => "Searching",
                "Delegating" => "Waiting for workers",
                _ => "Thinking",
            };
            list = list.child(
                row()
                    .key("waiting")
                    .center_y()
                    .gap(8.)
                    .child(activity_dots(t.teal))
                    .child(label(caption, 14., 480., t.muted)),
            );
        }
    }
    list.scroll(ScrollSpec::stick_bottom())
}

fn message(s: &State, t: Theme, key: &str, who: &str, body: &str) -> El {
    rune::memo(key.to_owned(), (who, body), || {
        let ink = match who {
            "You" => t.accent,
            "Claude Code" | "Worker" | "Brief for Opus" => t.teal,
            "Error" | "You · Rejected" | "You · Not sent" | "You · Delivery unknown" => t.red,
            _ => t.muted,
        };
        let mut item = col().key(key.to_owned()).gap(4.).w_full().child(mono(
            format!(
                "{} {}",
                if who == "Worker" { "└─" } else { "·" },
                who.to_uppercase()
            ),
            11.,
            ink,
        ));
        if who == "Image" {
            if let Some(cache) = &s.cache {
                let img = cache.file(body, 320., 2.);
                item = item.child(
                    el().w_full()
                        .h(160.)
                        .pixels_fit(img.pixels(), SurfaceFit::Fit),
                );
            }
        }
        let msg = if matches!(who, "Command" | "Result" | "File") {
            mono(body, 12., t.muted)
        } else {
            label(body, 14., 425., t.ink)
        };

        item.child(
            msg.key(format!("{key}-body"))
                .wrap()
                .w_full()
                .selectable(true)
                .freeze_while_selected(true),
        )
    })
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
    // Constrain the viewport, letting Rune lay out every line and follow the caret.
    let draft = text_input(&s.editor, TextStyle::new(15., 430.).lh(20.))
        .key("draft")
        .w_full()
        .min_h(36.)
        .wrap_anywhere()
        .placeholder(hint, t.muted)
        .color(t.ink)
        .label(hint)
        .on_edit(|s: &mut State| &mut s.editor)
        .on_submit(|s: &mut State, tx: &mut Tx| s.submit(tx));
    box_ = box_.child(
        col()
            .key("draft-scroll")
            .w_full()
            .max_h(100.)
            .scroll(ScrollSpec::default())
            .child(draft),
    );
    let full_access = match j {
        Some(job) if job.active() => job.approval_mode == "full",
        _ => s.approval_mode == ApprovalMode::Full,
    };
    if full_access {
        box_ = box_.child(mono("FULL ACCESS", 11., t.amber).key("full-access-warning"));
    }
    let mut controls = row().w_full().center_y().gap(5.);
    if let Some(j) = j {
        controls = controls.child(mono(name(&j.project), 12., t.muted).shrink().truncate());
    } else {
        controls = controls.child(
            row()
                .key("projects")
                .role("button")
                .label(format!("Choose project, {}", name(&s.project)))
                .focusable(true)
                .h(32.)
                .radius(9.)
                .px(10.)
                .gap(3.)
                .center_y()
                .hover(t.line)
                .child(
                    label(name(&s.project), 14., 540., t.ink)
                        .shrink()
                        .truncate()
                        .min_w(0.)
                        .key("project-name"),
                )
                .child(header::symbol(header::DOWN, t.ink, 1.9).key("chevron"))
                .on_press(|s: &mut State, tx: &mut Tx| {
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
        controls = controls.child(t.icon(
            "image",
            "Attach image",
            header::symbol(header::PLUS, t.ink, 1.9).key("plus"),
            |_, tx| {
                tx.open_file(
                    FileDialogOptions::new().filter("Images", &["png", "jpg", "jpeg", "webp"]),
                    |s: &mut State, p, _| {
                        if let Ok(Some(path)) = p {
                            s.attach(&path)
                        }
                    },
                )
            },
        ));
    }
    controls = controls.child(spacer());
    let sending = matches!(
        s.pending.as_deref(),
        Some("send" | "answer" | "new" | "retry")
    );
    if sending {
        controls = controls.child(label("Sending", 13., 520., t.muted).key("sending"))
    }
    controls = controls.child(
        row()
            .key("send")
            .label("Send")
            .role("button")
            .focusable(true)
            .size(32., 32.)
            .center()
            .radius(16.)
            .fill(if s.editor.text.trim().is_empty() || s.pending.is_some() {
                t.muted
            } else {
                t.ink
            })
            .on_press(|s: &mut State, tx: &mut Tx| s.submit(tx))
            .child(if sending {
                activity_dots(t.bg)
            } else {
                header::symbol(header::SEND, t.bg, 2.1)
            }),
    );
    box_.child(controls)
}
fn decisions(j: &Job, t: Theme, inline: bool) -> El {
    let button = |action: &'static str, caption: &str| {
        let id = j.id.clone();
        let prompt = j.prompt.clone();
        let key = if inline {
            format!("{action}-{id}-{prompt}")
        } else {
            action.to_owned()
        };
        t.button(&key, caption, move |s, _| {
            if s.connected
                && s.jobs.iter().any(|job| {
                    job.id == id
                        && job.status == "Approval"
                        && job.prompt == prompt
                        && (action != "allow-session" || job.session_allowed)
                        && !prompt.is_empty()
                })
            {
                s.dispatch(serde_json::json!({"Action":action,"ID":id,"PromptID":prompt}));
            }
        })
    };
    let mut bar = row().w_full().center_y().gap(6.);
    if j.session_allowed {
        bar = bar.child(button("deny", "Deny")).child(spacer()).child(
            button("allow-session", "Allow for session")
                .help("Allow matching requests until this Codex turn ends"),
        );
    } else {
        bar = bar
            .child(
                label("Allow this action?", 13., 550., t.amber)
                    .shrink()
                    .truncate(),
            )
            .child(spacer())
            .child(button("deny", "Deny"));
    }
    bar.child(button("allow", "Allow once").fill(t.accent.alpha(0.22)))
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    if s.icon {
        return col().w_full().h_full().center().child(
            col()
                .size(206., 206.)
                .radius(46.)
                .gradient(c(0xf9f9fb), c(0xd2d2d9))
                .border(1.8, c(0xffffff).alpha(0.78))
                .shadow(3., 5., c(0x171125).alpha(0.22))
                .center()
                .child(super::bot::dock_icon()),
        );
    }
    let full = s.desktop.full();
    // Only the tour advances sample jobs. Screenshots keep their readable still poses.
    let clock = ((s.sender.is_some() || s.tour) && s.connected && !cx.system_reduced_motion())
        .then_some(&*cx);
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
            .child(header::face(s, cx, t, 22.))
            .child(mono("AGENTRY", 22., t.accent))
            .child(spacer())
            .child(t.button("exit-full", "Exit  ↙", |s, tx| s.desktop.fullscreen(tx)));
    } else if s.compact {
        let count = s.jobs.iter().filter(|j| j.active()).count();
        let n = s.jobs.iter().filter(|j| !j.prompt.is_empty()).count();
        return root.child(
            top.child(header::face(s, cx, t, 15.))
                .child(label(format!("{count} active"), 14., 550., t.ink))
                .child(spacer())
                .child(mono(format!("{n} waiting"), 12., t.amber))
                .child(t.button("expand", "↗", |s, tx| s.collapse(tx))),
        );
    } else if !s.settings
        && let Some((path, look)) = &s.editing_bot
    {
        top = top
            .child(t.button("back", "Cancel", |s, _| s.back()))
            .child(spacer())
            .child(label("Project bot", 15., 570., t.ink))
            .child(spacer())
            .child(
                t.button("save-bot", "Save", |s, _| s.save_bot())
                    .fill(t.accent.alpha(0.2)),
            );
        return root.child(top).child(rule(t.line)).child(bots::editor(
            s,
            t,
            path,
            *look,
            cx.window_size().1 < 540.,
            clock.filter(|_| s.tour),
        ));
    } else if selected.is_some() || s.settings || s.picker || s.archive {
        top = top
            .child(t.button("back", "‹ Board", |s, _| s.back()))
            .child(spacer());
        if s.settings {
            top = top.child(label("Settings", 14., 550., t.ink))
        } else if let Some(j) = selected {
            top = top.child(status_label(j, 11., t.status(&j.status)));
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
        top = t.toolbar(
            top.child(header::face(s, cx, t, 15.))
                .child(label("Agentry", 17., 640., t.ink).shrink().truncate())
                .child(spacer()),
            s.desktop.pinned,
        );
    }
    root = root.child(top).child(rule(t.line));
    if !full && s.settings {
        return root.child(settings(s, t, cx.window_size().1));
    }
    if !full && s.picker {
        root = root.child(picker(s, t))
    } else if let Some(j) = selected.filter(|_| !full) {
        root = root
            .child(
                row()
                    .center_y()
                    .gap(8.)
                    .px(14.)
                    .py(7.)
                    .w_full()
                    .child(
                        s.motions
                            .face(clock, Some(j), false, s.bots.get(&j.project)),
                    )
                    .child(
                        label(&j.title, 17., 620., t.ink)
                            .wrap()
                            .grow(1.)
                            .shrink()
                            .min_w(0.),
                    ),
            )
            .child(rule(t.line))
            .child(history(s, j, t));
        if let Some(workers) = &j.workers {
            let mut team = col().key("team").w_full().px(16.).py(6.).gap(4.);
            let look = s.bots.get(&j.project);
            for (i, w) in workers.iter().enumerate() {
                let active = j.active() && !matches!(w.status.as_str(), "Finished" | "Failed");
                team = team.child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(7.)
                        .child(if w.status == "Failed" {
                            look.alert(24.)
                        } else {
                            look.worker_face(clock, i, active, 24.)
                        })
                        .child(mono(&w.name, 12., t.ink))
                        .child(
                            mono(
                                &w.status,
                                11.,
                                if w.status == "Failed" { t.red } else { t.teal },
                            )
                            .truncate()
                            .shrink(),
                        )
                        .child(
                            label(&w.brief, 12., 440., t.muted)
                                .truncate()
                                .grow(1.)
                                .shrink()
                                .min_w(0.),
                        ),
                );
            }
            root = root.child(team)
        }
        if j.status == "Approval" {
            root = root.child(
                col()
                    .key("approval-controls")
                    .w_full()
                    .px(14.)
                    .py(10.)
                    .child(decisions(j, t, false)),
            )
        } else if j.status == "Failed" && j.retry_model {
            root = root.child(
                row()
                    .key("retry-controls")
                    .w_full()
                    .px(14.)
                    .center_y()
                    .child(label(
                        "Retry the last message with Agent 0",
                        13.,
                        500.,
                        t.muted,
                    ))
                    .child(spacer())
                    .child(t.button("retry", "Retry", |s, _| s.send("retry"))),
            )
        } else if j.status == "Review" {
            root = root.child(
                row()
                    .key("review-controls")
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
        let jobs = board::visible(s, full);
        if !jobs.is_empty() {
            list = board::populate(list, &jobs, s, t, cx, clock, full);
        } else {
            let mut empty = col()
                .center()
                .grow(1.)
                .gap(10.)
                .w_full()
                .child(s.motions.face(clock, None, true, Look::default()))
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
                .key("issue")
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
                .key("composer")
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
fn approval_modes(s: &State, t: Theme) -> El {
    use ApprovalMode::*;
    let mut buttons = row().w_full().gap(5.);
    for (mode, key, caption) in [
        (Ask, "mode-ask", "Ask me"),
        (Auto, "mode-auto", "Approve for me"),
        (Full, "mode-full", "Full access"),
    ] {
        let mut button = t
            .button(key, caption, move |s, _| {
                s.confirm_full = mode == Full && s.approval_mode != Full;
                if !s.confirm_full {
                    s.approval_mode = mode;
                }
            })
            .grow(1.)
            .px(7.);
        if mode == s.approval_mode {
            let ink = if mode == Full { t.amber } else { t.accent };
            button = button
                .fill(ink.alpha(0.18))
                .border(1., ink.alpha(0.7))
                .label(format!("{caption}, selected"));
        }
        buttons = buttons.child(button);
    }
    let mut section = col()
        .w_full()
        .gap(8.)
        .child(mono("APPROVAL MODE", 13., t.accent))
        .child(buttons);
    let (note, ink) = match s.approval_mode {
        _ if s.confirm_full || s.approval_mode == Full => (
            "Agent 0 can run commands, access files outside the project and use the network without asking. Applies to all projects until changed.",
            t.amber,
        ),
        Ask => (
            "Agent 0 works in the project sandbox. You review requests for more access.",
            t.muted,
        ),
        _ => (
            "Codex reviews eligible requests and may approve or deny them. The sandbox stays on. Reviews may use extra tokens.",
            t.muted,
        ),
    };
    section = section.child(label(note, 13., 440., ink).wrap().w_full());
    if s.confirm_full {
        section = section.child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(spacer())
                .child(t.button("cancel-full", "Cancel", |s, _| s.confirm_full = false))
                .child(
                    t.button("confirm-full", "Enable full access", |s, _| {
                        s.approval_mode = Full;
                        s.confirm_full = false;
                    })
                    .fill(t.amber.alpha(0.2)),
                ),
        );
    }
    if s.legacy_service {
        section = section.child(label("Older service running. Finish active jobs, quit Agentry and reopen after a minute.", 13., 440., t.amber).wrap().w_full());
    }
    section
}
fn settings(s: &State, t: Theme, height: f32) -> El {
    let prompt_height = (height - 412.).clamp(132., 500.);
    let title = row()
        .w_full()
        .center_y()
        .child(mono("AGENTRY.md", 14., t.accent))
        .child(spacer())
        .child(t.button("reset-prompt", "Reset to default", |s, _| {
            s.instructions = super::prompt_editor("");
        }));
    let editor = text_input(&s.instructions, TextStyle::new(14., 440.).lh(20.))
        .key("instructions")
        .label("Instructions for Agent 0")
        .w_full()
        .min_h(prompt_height)
        .wrap_anywhere()
        .color(t.ink)
        .placeholder("Leave blank to use the default instructions", t.muted)
        .on_edit(|s: &mut State| &mut s.instructions);
    let note = "Go back to save for future turns. Workers can edit files. Fable always asks and may cost extra.";
    let mut pane = col()
        .key("prefs")
        .w_full()
        .grow(1.)
        .scroll(ScrollSpec::default())
        .px(20.)
        .py(16.)
        .gap(11.)
        .child(approval_modes(s, t))
        .child(rule(t.line))
        .child(title)
        .child(
            col()
                .w_full()
                .px(12.)
                .py(10.)
                .radius(10.)
                .fill(t.chip)
                .child(
                    col()
                        .key("prompt-scroll")
                        .w_full()
                        .h(prompt_height)
                        .scroll(ScrollSpec::default())
                        .child(editor),
                ),
        )
        .child(label(note, 13., 420., t.muted).wrap().w_full())
        .child(rule(t.line));
    for (key, title, value) in [
        ("dock", "Show in Dock", s.show_in_dock),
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
                            "dock" => s.toggle_dock(),
                            "auto" => s.idle = !s.idle,
                            "privacy" => s.privacy = !s.privacy,
                            _ => s.relay = !s.relay,
                        },
                    )
                    .fill(if value { t.teal.alpha(0.18) } else { t.chip }),
                ),
        )
    }
    pane.child(
        label(
            "BIGAGENT receives job titles and activity details on localhost.",
            12.,
            420.,
            t.muted,
        )
        .wrap()
        .w_full(),
    )
}
