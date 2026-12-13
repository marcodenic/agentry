//! Live jobs share the board. Finished jobs keep compact, scrollable rows.
use super::{Theme, identity, label, mono, name, preview, rule, status_label};
use crate::{State, client::Job};
use rune::{Align, Cx, El, Tx, col, el, row, spacer};

pub(super) fn visible(s: &State, full: bool) -> Vec<&Job> {
    let mut jobs: Vec<_> = s
        .jobs
        .iter()
        .filter(|j| j.archived == (s.archive && !full) && (!full || j.active()))
        .collect();
    jobs.sort_by_key(|j| !j.active());
    jobs
}

pub(super) fn populate(
    mut list: El,
    jobs: &[&Job],
    s: &State,
    t: Theme,
    cx: &Cx<State>,
    clock: Option<&Cx<State>>,
    full: bool,
) -> El {
    let [width, height] = cx.layout_size("jobs").unwrap_or_default();
    let active = jobs.iter().take_while(|j| j.active()).count();
    // Leave the first result visible even when there are many older jobs.
    let results = if jobs.len() > active { 92. } else { 0. };
    let share = ((height - results) / active.max(1) as f32 - 1.).max(0.);
    for j in jobs {
        let h = if j.active() { share } else { 0. };
        let private = full && s.privacy;
        let approval = !full
            && j.status == "Approval"
            && !j.prompt.is_empty()
            && !j.question.trim().is_empty();
        let mut panel = if !approval && h >= 145. {
            live(s, j, t, cx, clock, [width, h], private)
        } else {
            compact(s, j, t, clock, private, approval).min_h(if approval { 0. } else { h })
        };
        let id = j.id.clone();
        panel = panel.key(format!("job-{id}")).w_full();
        if !full {
            panel = panel
                .role("button")
                .label(j.title.clone())
                .focusable(true)
                .hover(t.chip)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.select(&id);
                    tx.focus("draft", false)
                });
        }
        list = list.child(panel);
        if approval {
            // Keep the decision targets separate from the row that opens the job.
            list = list.child(
                col()
                    .w_full()
                    .px(15.)
                    .pb(14.)
                    .gap(10.)
                    .child(
                        col()
                            .w_full()
                            .px(12.)
                            .py(10.)
                            .radius(9.)
                            .fill(t.chip)
                            .child(
                                label(&j.question, 14., 450., t.ink)
                                    .w_full()
                                    .wrap_anywhere()
                                    .key(format!("question-{}", j.id)),
                            ),
                    )
                    .child(super::decisions(j, t, true)),
            );
        }
        list = list.child(rule(t.line));
    }
    list
}

fn project(j: &Job, private: bool) -> String {
    if private {
        format!("JOB · {:02}", identity(&j.id))
    } else {
        name(&j.project).to_uppercase()
    }
}

fn elapsed(cx: &Cx<State>, started: i64) -> String {
    if started <= 0 {
        return String::new();
    }
    let now = cx.unix_ms().div_euclid(1000);
    cx.wake_at_unix((now + 1) * 1000);
    let seconds = (now - started).max(0);
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn live(
    s: &State,
    j: &Job,
    t: Theme,
    cx: &Cx<State>,
    clock: Option<&Cx<State>>,
    [width, height]: [f32; 2],
    private: bool,
) -> El {
    let look = s.bots.get(&j.project);
    let ink = t.status(&j.status);
    let tall = height >= 325. && height > width * 0.67;
    let pad = (height * 0.06).clamp(12., 32.).min(width * 0.055);
    let gap = (height * 0.023).clamp(5., 16.);
    let wide = width >= 780. && !tall;
    let small = (height * if wide { 0.082 } else { 0.04 })
        .clamp(12., 22.)
        .min(width * 0.032)
        .max(12.);
    let head = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(el().size(8., 8.).radius(4.).fill(ink))
        .child(
            mono(project(j, private), small, t.ink)
                .shrink()
                .min_w(0.)
                .truncate(),
        )
        .child(spacer())
        .child(mono(elapsed(cx, j.started), small, t.muted));
    let workers = j
        .workers
        .iter()
        .flatten()
        .enumerate()
        .filter(|(_, w)| !matches!(w.status.as_str(), "Finished" | "Failed"));
    let mut details = col().w_full().gap(gap * 0.6);
    let headline = (height * if wide { 0.115 } else { 0.067 })
        .clamp(16., 36.)
        .min(width * 0.052)
        .max(16.);
    let title = if private { "Agent 0" } else { &j.title };
    let lines = if wide && height < 300. {
        1
    } else if height >= 560. {
        3
    } else if height >= 235. {
        2
    } else {
        1
    };
    details = details.child(
        label(title, headline, 610., t.ink)
            .w_full()
            .wrap_anywhere()
            .max_lines(lines),
    );
    let update = preview(j, private, true);
    if !update.is_empty() && update != title {
        details = details.child(
            label(update, (headline * 0.74).max(13.), 440., t.muted)
                .w_full()
                .wrap_anywhere()
                .max_lines(if height >= 480. {
                    3
                } else if height >= 275. {
                    2
                } else {
                    1
                }),
        );
    }
    let mut team = row().w_full().center_y().gap(6.);
    let mut has_workers = false;
    for (i, w) in workers {
        has_workers = true;
        team = team.child(look.worker_face(clock, i, true, (height * 0.09).clamp(22., 48.)));
        if !private {
            team = team.child(
                mono(
                    if wide || tall && width >= 460. {
                        format!("{} · {}", w.name, w.status)
                    } else {
                        w.status.clone()
                    },
                    small.min(15.),
                    t.muted,
                )
                .shrink()
                .truncate()
                .min_w(0.),
            );
        }
    }
    if has_workers {
        details = details.child(team);
    }
    let status_size = (height * if wide { 0.205 } else { 0.135 })
        .min(width * if tall { 0.098 } else { 0.077 })
        .clamp(20., 96.);
    let status = label(j.activity().to_uppercase(), status_size, 670., ink)
        .w_full()
        .truncate();
    let frame = col().gap(gap).min_h(height);
    if tall {
        let stage = format!("stage-{}", j.id);
        let size = cx
            .layout_size(&stage)
            .map_or(80., |[w, h]| w.min(h).clamp(64., 490.));
        frame
            .px(pad)
            .py(pad)
            .h(height)
            .child(head)
            .child(
                col()
                    .key(stage)
                    .w_full()
                    .grow(1.)
                    .min_h(64.)
                    .center()
                    .child(s.motions.board_face(clock, j, look, size)),
            )
            .child(status.align(Align::Center))
            .child(rule(t.line))
            .child(details)
    } else {
        let size = (height - 2. * pad).min(width * 0.27).min(440.);
        row()
            .min_h(height)
            .center_y()
            .px(pad)
            .gap(pad)
            .child(s.motions.board_face(clock, j, look, size))
            .child(
                frame
                    .py(gap)
                    .grow(1.)
                    .min_w(0.)
                    .center()
                    .child(head)
                    .child(status)
                    .child(details),
            )
    }
}

fn compact(
    s: &State,
    j: &Job,
    t: Theme,
    clock: Option<&Cx<State>>,
    private: bool,
    inline: bool,
) -> El {
    let look = s.bots.get(&j.project);
    let mut inner = col()
        .gap(3.)
        .grow(1.)
        .shrink()
        .min_w(0.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(mono(project(j, private), 11., t.muted).truncate().shrink())
                .child(spacer())
                .child(status_label(j, 11., t.status(&j.status))),
        )
        .child(
            label(if private { "Agent 0" } else { &j.title }, 16., 610., t.ink)
                .w_full()
                .truncate(),
        );
    if !inline {
        inner = inner.child(
            label(preview(j, private, false), 13., 440., t.muted)
                .truncate()
                .w_full(),
        );
    }
    if j.active() && !private && !inline {
        for (i, w) in j
            .workers
            .iter()
            .flatten()
            .enumerate()
            .filter(|(_, w)| !matches!(w.status.as_str(), "Finished" | "Failed"))
        {
            inner = inner.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.)
                    .child(look.worker_face(clock, i, true, 21.))
                    .child(
                        mono(format!("{}  ·  {}", w.name, w.status), 11., t.muted)
                            .truncate()
                            .shrink()
                            .min_w(0.),
                    ),
            );
        }
    }
    row()
        .center_y()
        .px(15.)
        .py(if inline { 12. } else { 17. })
        .gap(12.)
        .child(s.motions.face(clock, Some(j), false, look))
        .child(inner)
}
