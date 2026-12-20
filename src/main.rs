#![windows_subsystem = "windows"]
mod input;
mod paint;
mod pty;
mod terminal;

use gpui::{prelude::*, *};
use std::time::Duration;
use terminal::Tab;

const TOP: f32 = 46.;
const FOOT: f32 = 28.;
const PAD: f32 = 16.;
const MINT: u32 = 0x69e1bd;
const MUTED: u32 = 0xa3afc3;
const BAR: u32 = 0x191c24;
const HOVER: u32 = 0x2a303c;
type Pos = (u16, u16);
type Profile = (&'static str, &'static str);
const PS: Profile = ("PowerShell", "powershell.exe");
const CMD: Profile = ("CMD", "cmd.exe");

struct Shell {
    tabs: Vec<Tab>,
    active: usize,
    serial: usize,
    focus: FocusHandle,
    logo: std::sync::Arc<Image>,
    strip: ScrollHandle,
    menu: bool,
    selection: Option<(Pos, Pos)>,
    anchor: Option<Pos>,
}

fn grid(w: &Window) -> (u16, u16) {
    let size = w.viewport_size();
    (
        ((size.height - px(TOP + FOOT + 24.)) / px(paint::LINE)).max(2.) as u16,
        ((size.width - px(PAD * 2.)) / paint::cell_width(w)).max(8.) as u16,
    )
}

fn cell(p: Point<Pixels>, w: &Window) -> Pos {
    let (r, c) = grid(w);
    (
        (((p.y - px(TOP + 12.)) / px(paint::LINE)) as u16).min(r - 1),
        (((p.x - px(PAD)) / paint::cell_width(w)) as u16).min(c - 1),
    )
}

impl Shell {
    #[cfg(debug_assertions)]
    fn smoke_test(&mut self, w: &mut Window, cx: &mut Context<Self>, started: std::time::Instant) {
        if started.elapsed() > Duration::from_secs(20) {
            std::process::exit(2);
        }
        if self
            .tabs
            .iter()
            .all(|t| t.status.is_none() && t.screen().contents().contains('>'))
        {
            if self.tabs.len() == 1 {
                self.open(CMD, w, cx);
            } else {
                self.select(0, cx);
                self.close(1, w, cx);
                cx.on_next_frame(w, |app, w, cx| app.close(0, w, cx));
                return;
            }
        }
        cx.on_next_frame(w, move |app, w, cx| app.smoke_test(w, cx, started));
    }

    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        self.active = i;
        self.tabs[i].unread = false;
        self.strip.scroll_to_item(i);
        self.selection = None;
        self.anchor = None;
        self.menu = false;
        cx.notify();
    }

    fn open(&mut self, profile: Profile, w: &Window, cx: &mut Context<Self>) {
        self.serial += 1;
        let id = self.serial;
        let (tab, rx) = Tab::new(id, profile, grid(w));
        self.tabs.push(tab);
        self.select(self.tabs.len() - 1, cx);
        let Some(rx) = rx else { return };
        cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let alive = this.update(cx, |app, cx| {
                    let Some(index) = app.tabs.iter().position(|t| t.id == id) else {
                        return false;
                    };
                    let tab = &mut app.tabs[index];
                    let was_unread = tab.unread;
                    tab.receive(first);
                    // Bound work per turn so a burst of output cannot starve the UI.
                    for _ in 0..15 {
                        let Ok(event) = rx.try_recv() else { break };
                        tab.receive(event);
                    }
                    tab.unread = index != app.active;
                    if !was_unread || tab.status.is_some() {
                        cx.notify()
                    }
                    true
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(6))
                    .await;
            }
        })
        .detach();
    }

    fn close(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() == 1 {
            w.remove_window();
            return;
        }
        self.tabs.remove(i);
        let index = if i < self.active {
            self.active - 1
        } else {
            self.active.min(self.tabs.len() - 1)
        };
        self.select(index, cx)
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = &e.keystroke;
        let m = key.modifiers;
        self.menu = false;
        cx.notify();
        let tab = &mut self.tabs[self.active];
        if m.control && !m.alt {
            match key.key.as_str() {
                "t" => return self.open(if m.shift { CMD } else { PS }, w, cx),
                "w" => return self.close(self.active, w, cx),
                "tab" => {
                    let n = self.tabs.len();
                    return self.select((self.active + if m.shift { n - 1 } else { 1 }) % n, cx);
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        self.selection = None;
                        tab.paste(text);
                    }
                    return;
                }
                "c" if self.selection.is_some() || m.shift => {
                    if let Some(((r, c), (y, x))) = self.selection.take() {
                        let text = tab.screen().contents_between(r, c, y, x + 1);
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    return;
                }
                _ => {}
            }
        }
        if let Some(bytes) = input::encode(key, tab.screen().application_cursor()) {
            self.selection = None;
            tab.send(bytes);
        }
    }
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn button(id: impl Into<ElementId>, glyph: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .size(px(28.))
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(0x394252)))
        .child(glyph)
}

impl Render for Shell {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use WindowControlArea::*;
        let dims = grid(w);
        if self.tabs[self.active].screen().size() != dims {
            self.selection = None;
            for tab in &mut self.tabs {
                tab.resize(dims)
            }
        }
        let strip = row()
            .id("tabs")
            .track_scroll(&self.strip)
            .overflow_x_scroll()
            .max_w((w.viewport_size().width - px(292.)).max(px(166.)))
            .gap(px(4.))
            .children(self.tabs.iter().enumerate().map(|(i, t)| {
                let selected = i == self.active;
                row()
                    .id(("tab", t.id))
                    .flex_none()
                    .relative()
                    .w(px(166.))
                    .h(px(32.))
                    .pl(px(12.))
                    .pr(px(4.))
                    .justify_between()
                    .rounded(px(7.))
                    .bg(rgb(if selected { HOVER } else { 0x20242d }))
                    .text_color(rgb(if selected { 0xffffff } else { MUTED }))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .on_click(cx.listener(move |app, _, _, cx| app.select(i, cx)))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |app, _, w, cx| app.close(i, w, cx)),
                    )
                    .child(format!("{} {}", t.name, t.id))
                    .when(t.unread || t.status.is_some(), |s| {
                        s.child(
                            div()
                                .size(px(6.))
                                .rounded_full()
                                .bg(rgb(if t.status.is_some() { 0xf2c579 } else { MINT })),
                        )
                    })
                    .child(button(("close", t.id), "×").on_click(cx.listener(
                        move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.close(i, w, cx)
                        },
                    )))
                    .when(selected, |s| {
                        s.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left(px(10.))
                                .right(px(10.))
                                .h(px(2.))
                                .bg(rgb(MINT)),
                        )
                    })
            }));
        let header = row()
            .flex_none()
            .h(px(TOP))
            .bg(rgb(BAR))
            .child(
                row()
                    .w(px(50.))
                    .justify_center()
                    .child(img(self.logo.clone()).size(px(30.))),
            )
            .child(strip)
            .child(
                button("plus", "+")
                    .ml(px(6.))
                    .text_size(px(20.))
                    .on_click(cx.listener(|app, _, w, cx| app.open(PS, w, cx))),
            )
            .child(
                button("menu", "\u{e70d}")
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(10.))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.menu = !app.menu;
                        cx.notify()
                    })),
            )
            .child(div().flex_1().h_full().window_control_area(Drag))
            .children(
                [
                    ("min", Min, "\u{e921}", HOVER),
                    (
                        "max",
                        Max,
                        if w.is_maximized() {
                            "\u{e923}"
                        } else {
                            "\u{e922}"
                        },
                        HOVER,
                    ),
                    ("quit", Close, "\u{e8bb}", 0xc42b1c),
                ]
                .map(|(id, area, glyph, color)| {
                    row()
                        .id(id)
                        .w(px(46.))
                        .h_full()
                        .justify_center()
                        .font_family("Segoe MDL2 Assets")
                        .text_size(px(10.))
                        .hover(move |s| s.bg(rgb(color)))
                        .window_control_area(area)
                        .child(glyph)
                }),
            );
        let view = cx.entity();
        let body = div()
            .flex_1()
            .min_h_0()
            .px(px(PAD))
            .py(px(12.))
            .cursor_text()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, e: &MouseDownEvent, w, cx| {
                    app.menu = false;
                    app.selection = None;
                    app.anchor = Some(cell(e.position, w));
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(|app, e: &MouseMoveEvent, w, cx| {
                if e.dragging()
                    && let Some(a) = app.anchor
                {
                    let b = cell(e.position, w);
                    app.selection = Some((a.min(b), a.max(b)));
                    cx.notify()
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|app, _, _, _| app.anchor = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|app, _, _, _| app.anchor = None),
            )
            .on_scroll(cx.listener(|app, e: &ScrollEvent, _, cx| {
                let lines = e.delta.pixel_delta(px(paint::LINE)).y / px(paint::LINE);
                let tab = &mut app.tabs[app.active];
                tab.scroll(
                    tab.screen()
                        .scrollback()
                        .saturating_add_signed(lines.round() as isize),
                );
                app.selection = None;
                cx.notify();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        view.update(cx, |app, cx| {
                            let tab = &app.tabs[app.active];
                            paint::draw(
                                tab.screen(),
                                bounds,
                                app.selection,
                                w.is_window_active() && tab.status.is_none(),
                                w,
                                cx,
                            )
                        })
                    },
                )
                .size_full(),
            );
        let tab = &self.tabs[self.active];
        let back = tab.screen().scrollback();
        let footer = row()
            .flex_none()
            .h(px(FOOT))
            .px(px(PAD))
            .gap(px(8.))
            .text_size(px(12.))
            .bg(rgb(0x171a22))
            .text_color(rgb(MUTED))
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .bg(rgb(if tab.status.is_some() { 0xf2c579 } else { MINT })),
            )
            .child(tab.name)
            .children(tab.status.clone())
            .child(div().flex_1())
            .when(back > 0, |s| s.child(format!("{back} Zeilen zurück")))
            .child(
                div()
                    .font_family("Consolas")
                    .child(format!("{} × {}", dims.1, dims.0)),
            );
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x101217))
            .text_color(rgb(0xdce3ee))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(header)
            .child(body)
            .child(footer)
            .when(self.menu, |s| {
                s.child(
                    div()
                        .absolute()
                        .top(px(TOP))
                        .left(
                            px((self.tabs.len() * 170) as f32 + 40.)
                                .min(w.viewport_size().width - px(224.)),
                        )
                        .w(px(210.))
                        .bg(rgb(BAR))
                        .border_1()
                        .border_color(rgb(HOVER))
                        .rounded(px(9.))
                        .p(px(5.))
                        .shadow_lg()
                        .occlude()
                        .children([(PS, "Ctrl+T"), (CMD, "Ctrl+Shift+T")].map(
                            |(profile, shortcut)| {
                                row()
                                    .id(profile.0)
                                    .justify_between()
                                    .p(px(9.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(HOVER)))
                                    .child(profile.0)
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(rgb(MUTED))
                                            .child(shortcut),
                                    )
                                    .on_click(
                                        cx.listener(move |app, _, w, cx| app.open(profile, w, cx)),
                                    )
                            },
                        )),
                )
            })
    }
}

fn main() {
    gpui_platform::application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(1080.), px(680.)), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(500.), px(250.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("PipShell".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
            |w, cx| {
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    focus.focus(w, cx);
                    let mut app = Shell {
                        tabs: vec![],
                        active: 0,
                        serial: 0,
                        focus,
                        logo: std::sync::Arc::new(Image::from_bytes(
                            ImageFormat::Png,
                            include_bytes!("../assets/logo.png").to_vec(),
                        )),
                        strip: ScrollHandle::new(),
                        menu: false,
                        selection: None,
                        anchor: None,
                    };
                    app.open(PS, w, cx);
                    #[cfg(debug_assertions)]
                    if std::env::args().any(|arg| arg == "--smoke-test") {
                        app.smoke_test(w, cx, std::time::Instant::now());
                    }
                    app
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true)
    })
}
