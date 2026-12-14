//! Project bot controls. All changes stay local to the preview until Save.
use super::{Theme, c, label, mono, name};
use crate::{
    State,
    bot::{Colour, Look, Shape},
};
use rune::{Cx, El, ScrollSpec, Tx, col, el, row};

pub(super) fn project(s: &State, t: Theme, i: usize, path: &str) -> El {
    let route = path.to_owned();
    let edit = route.clone();
    let chosen = path == s.project;
    row()
        .w_full()
        .center_y()
        .gap(6.)
        .radius(10.)
        .fill(if chosen { t.chip } else { t.bg })
        .child(
            row()
                .key(format!("project-{i}"))
                .grow(1.)
                .shrink()
                .min_w(0.)
                .center_y()
                .py(7.)
                .px(8.)
                .gap(10.)
                .radius(10.)
                .hover(t.chip)
                .role("button")
                .label(path.to_owned())
                .focusable(true)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.project = route.clone();
                    s.save();
                    s.picker = false;
                    tx.focus("draft", false)
                })
                .child(s.bots.get(path).preview(40.))
                .child(
                    col()
                        .min_w(0.)
                        .grow(1.)
                        .shrink()
                        .gap(2.)
                        .child(label(name(path), 15., 550., t.ink).truncate().w_full())
                        .child(mono(path, 11., t.muted).truncate().w_full()),
                ),
        )
        .child(
            t.button(&format!("edit-bot-{i}"), "Bot…", move |s, _| {
                s.edit_bot(&edit)
            })
            .fill(if chosen { t.bg } else { t.chip })
            .label(format!("Edit bot for {}", name(path))),
        )
        .child(el().w(2.))
}

fn choice(
    t: Theme,
    key: String,
    caption: String,
    chosen: bool,
    height: f32,
    update: impl Fn(&mut Look) + 'static,
) -> El {
    let option = el()
        .key(key)
        .role("button")
        .focusable(true)
        .label(if chosen {
            format!("{caption}, selected")
        } else {
            caption.clone()
        })
        .help(caption)
        .w(0.)
        .grow(1.)
        .h(height)
        .center()
        .radius(10.)
        .on_press(move |s: &mut State, _: &mut Tx| {
            if let Some((_, look)) = &mut s.editing_bot {
                update(look)
            }
        });
    if chosen {
        option.fill(t.accent.alpha(0.13)).border(1.5, t.accent)
    } else {
        option.fill(t.chip).hover(t.line)
    }
}

pub(super) fn editor(
    s: &State,
    t: Theme,
    path: &str,
    look: Look,
    short: bool,
    clock: Option<&Cx<State>>,
) -> El {
    let (gap, preview, shape_height, swatch_height) = if short {
        (5., 66., 34., 30.)
    } else {
        (10., 100., 48., 36.)
    };
    let mut family = row()
        .center_y()
        .gap(4.)
        .child(label("Workers", 12., 460., t.muted));
    for i in 0..3 {
        family = family.child(look.worker_face(clock, i, true, if short { 20. } else { 24. }));
    }
    let automatic = s.bots.automatic(path);
    let mut panel = col()
        .key("bot-editor")
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .px(18.)
        .py(if short { 7. } else { 14. })
        .gap(gap)
        .child(
            row()
                .center_y()
                .w_full()
                .gap(12.)
                .child(look.portrait(clock, 3, preview))
                .child(
                    col()
                        .grow(1.)
                        .shrink()
                        .min_w(0.)
                        .gap(if short { 2. } else { 5. })
                        .child(
                            label(name(path), 18., 600., t.ink)
                                .truncate()
                                .w_full()
                                .help(path.to_owned()),
                        )
                        .child(
                            label(
                                format!("{:?} · {}", look.shape, look.colour.name()),
                                13.,
                                450.,
                                t.muted,
                            )
                            .truncate()
                            .w_full(),
                        )
                        .child(family),
                )
                .child(
                    t.button("bot-auto", "Reset", move |s, _| {
                        if let Some((_, look)) = &mut s.editing_bot {
                            *look = automatic;
                        }
                    })
                    .help("Restore the automatic shape and colour"),
                ),
        )
        .child(mono("SHAPE", 11., t.muted));
    let mut grid = col().gap(5.).w_full();
    for shapes in Shape::ALL.chunks(5) {
        let mut line = row().gap(5.).w_full();
        for &shape in shapes {
            let button = choice(
                t,
                format!("shape-{shape:?}"),
                format!("{shape:?}"),
                look.shape == shape,
                shape_height,
                move |b| b.shape = shape,
            );
            line = line.child(button.child(Look { shape, ..look }.preview(shape_height - 6.)));
        }
        for _ in shapes.len()..5 {
            line = line.child(el().w(0.).grow(1.));
        }
        grid = grid.child(line);
    }
    panel = panel.child(grid).child(mono("COLOUR", 11., t.muted));
    let mut swatches = col().gap(5.).w_full();
    for colours in Colour::NAMED.chunks(6) {
        let mut line = row().gap(5.).w_full();
        for &colour in colours {
            let button = choice(
                t,
                format!("colour-{colour:?}"),
                colour.name(),
                look.colour == colour,
                swatch_height,
                move |b| b.colour = colour,
            );
            line = line.child(
                button.child(
                    el().size(21., 21.)
                        .radius(11.)
                        .fill(c(colour.rgb()))
                        .border(1., t.ink.alpha(0.14)),
                ),
            );
        }
        swatches = swatches.child(line);
    }
    panel.child(swatches).scroll(ScrollSpec::default())
}
