#![windows_subsystem = "windows"]
mod workspace;
use workspace::{SavedTab, Workspace};
mod history;
mod input;
mod links;
mod paint;
mod pty;
mod terminal;

use gpui::{prelude::*, *};
use std::time::Duration;
use terminal::Tab;

const TOP: f32 = 46.;
const TAB_HEIGHT: f32 = 38.;
const SHOULDER: f32 = 8.;
const TAB_WIDTH: f32 = 156. + 2. * SHOULDER;
const PLUS_SIZE: f32 = 28.;
const BG: u32 = 0x101217;
const PAD: f32 = 16.;
const MINT: u32 = 0x69e1bd;
const MUTED: u32 = 0xa3afc3;
const BAR: u32 = 0x191c24;
const HOVER: u32 = 0x2a303c;
type Pos = (u16, u16);

#[derive(Clone)]
struct DragTab {
    id: usize,
    name: String,
}
impl Render for DragTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .bg(rgb(HOVER))
            .text_color(rgb(0xffffff))
            .rounded(px(9.))
            .px(px(12.))
            .h(px(36.))
            .shadow_md()
            .child(self.name.clone())
    }
}
struct Rename {
    text: String,
    cursor: usize,
    all: bool,
}
impl Rename {
    fn field(&self, visible: bool, w: &Window, cx: &Context<Shell>) -> Div {
        let line = w.text_system().shape_line(
            self.text.clone().into(),
            px(13.),
            &[TextRun {
                len: self.text.len(),
                font: font("Segoe UI"),
                color: rgb(0xffffff).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        );
        let caret = line.x_for_index(self.cursor);
        let all = self.all;
        let origin = std::rc::Rc::new(std::cell::Cell::new(px(0.)));
        let hit_origin = origin.clone();
        let hit_line = line.clone();
        div()
            .flex_1()
            .min_w_0()
            .h(px(26.))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(MINT))
            .bg(rgb(0x1e2630))
            .px(px(5.))
            .cursor_text()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    if let Some(edit) = &mut app.rename {
                        edit.cursor = hit_line
                            .closest_index_for_x(e.position.x - hit_origin.get())
                            .min(edit.text.len());
                        edit.all = e.click_count == 2;
                        app.caret_visible = true;
                        cx.notify();
                    }
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        let offset = (caret - bounds.size.width + px(2.)).max(px(0.));
                        let start = bounds.origin - point(offset, px(0.));
                        origin.set(start.x);
                        let y = start.y + (bounds.size.height - px(16.)) * 0.5;
                        if all {
                            w.paint_quad(fill(
                                Bounds::new(point(start.x, y), size(line.width, px(16.))),
                                rgb(0x305764),
                            ));
                        }
                        let _ = line.paint(start, bounds.size.height, TextAlign::Left, None, w, cx);
                        if visible {
                            w.paint_quad(fill(
                                Bounds::new(point(start.x + caret, y), size(px(1.5), px(16.))),
                                rgb(MINT),
                            ));
                        }
                    },
                )
                .size_full(),
            )
    }

    fn handle(&mut self, key: &Keystroke, cx: &mut App) {
        let ctrl = key.modifiers.control && !key.modifiers.alt;
        let left = self.text[..self.cursor]
            .char_indices()
            .last()
            .map_or(0, |(i, _)| i);
        let right = self.text[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |c| self.cursor + c.len_utf8());
        let insert = match key.key.as_str() {
            "a" if ctrl => {
                self.all = true;
                return;
            }
            "c" if ctrl && self.all => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.text.clone()));
                return;
            }
            "v" if ctrl => cx.read_from_clipboard().and_then(|v| v.text()),
            "home" => {
                self.cursor = 0;
                None
            }
            "end" => {
                self.cursor = self.text.len();
                None
            }
            "left" => {
                self.cursor = if self.all { 0 } else { left };
                None
            }
            "right" => {
                self.cursor = if self.all { self.text.len() } else { right };
                None
            }
            "backspace" | "delete" if self.all => Some(String::new()),
            "backspace" => {
                self.text.replace_range(left..self.cursor, "");
                self.cursor = left;
                None
            }
            "delete" => {
                self.text.replace_range(self.cursor..right, "");
                None
            }
            "space" => Some(" ".into()),
            _ if !ctrl => key.key_char.clone(),
            _ => return,
        };
        if let Some(value) = insert {
            if self.all {
                self.text.clear();
                self.cursor = 0;
            }
            let value: String = value
                .chars()
                .filter(|c| !c.is_control())
                .take(40usize.saturating_sub(self.text.chars().count()))
                .collect();
            self.text.insert_str(self.cursor, &value);
            self.cursor += value.len();
        }
        self.all = false;
    }
}
struct Shell {
    history: history::History,
    tabs: Vec<Tab>,
    active: usize,
    serial: usize,
    focus: FocusHandle,
    logo: std::sync::Arc<Image>,
    strip: ScrollHandle,
    rename: Option<Rename>,
    caret_visible: bool,
    blink: Option<Task<()>>,
    pressed_link: Option<links::Link>,
    hovered_link: Option<links::Link>,
    storage: Option<std::path::PathBuf>,
    selection: Option<(Pos, Pos)>,
    anchor: Option<Pos>,
}

fn grid(w: &Window) -> (u16, u16) {
    let size = w.viewport_size();
    (
        ((size.height - px(TOP + 24.)) / px(paint::LINE)).max(2.) as u16,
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
    fn link_at(&self, p: Point<Pixels>, w: &Window) -> Option<links::Link> {
        let screen = self.tabs[self.active].screen();
        let (rows, cols) = screen.size();
        let bounds = Bounds::new(
            point(px(PAD), px(TOP + 12.)),
            size(
                paint::cell_width(w) * f32::from(cols),
                px(paint::LINE * f32::from(rows)),
            ),
        );
        if !bounds.contains(&p) {
            return None;
        }
        links::at(screen, cell(p, w))
    }

    fn start_rename(&mut self, cx: &mut Context<Self>) {
        let text = self.tabs[self.active].name.clone();
        self.rename = Some(Rename {
            cursor: text.len(),
            text,
            all: true,
        });
        self.caret_visible = true;
        self.blink = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(530))
                    .await;
                if view
                    .update(cx, |app, cx| {
                        app.caret_visible = !app.caret_visible;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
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
                self.open(Default::default(), w, cx);
            } else if self.rename.is_none() {
                self.start_rename(cx);
                cx.notify();
            } else {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("layout.json");
                self.storage = Some(path.clone());
                let mut key = Keystroke::parse("b").unwrap();
                key.key_char = Some("Build".into());
                self.rename.as_mut().unwrap().handle(&key, cx);
                self.swap_tabs(1, 0, cx);
                self.save(false);
                let layout = Workspace::load(&path);
                assert_eq!(layout.active, 0);
                assert_eq!(layout.tabs[0].name, "Build");
                assert_eq!(layout.tabs[1].name, "PowerShell 1");
                assert!(layout.tabs.iter().all(|t| t.cwd.is_some()));
                self.storage = None;
                self.select(0, cx);
                self.close(1, w, cx);
                cx.on_next_frame(w, |app, w, cx| app.close(0, w, cx));
                return;
            }
        }
        cx.on_next_frame(w, move |app, w, cx| app.smoke_test(w, cx, started));
    }

    fn swap_tabs(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        self.commit_name();
        self.tabs.swap(from, to);
        self.select(to, cx);
    }

    fn commit_name(&mut self) {
        self.blink = None;
        if let Some(edit) = self.rename.take()
            && !edit.text.trim().is_empty()
        {
            self.tabs[self.active].name = edit.text.trim().to_owned()
        }
    }
    fn save(&mut self, empty: bool) {
        self.commit_name();
        if let Some(path) = &self.storage {
            let state = if empty {
                Workspace::default()
            } else {
                Workspace {
                    active: self.active,
                    tabs: self.tabs.iter().map(Tab::snapshot).collect(),
                }
            };
            if let Err(e) = state.save(path) {
                eprintln!("Saving tabs failed: {e}")
            }
        }
    }
    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        self.commit_name();
        self.active = i;
        self.pressed_link = None;
        self.hovered_link = None;
        self.strip.scroll_to_item(i);
        self.selection = None;
        self.anchor = None;

        cx.notify();
    }

    fn open(&mut self, saved: SavedTab, w: &Window, cx: &mut Context<Self>) {
        self.serial += 1;
        while saved.name.is_empty()
            && self
                .tabs
                .iter()
                .any(|t| t.name == format!("PowerShell {}", self.serial))
        {
            self.serial += 1;
        }
        let id = self.serial;
        let (tab, rx) = Tab::new(id, saved, grid(w));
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
                    tab.receive(first);
                    // Bound work per turn so a burst of output cannot starve the UI.
                    for _ in 0..15 {
                        let Ok(event) = rx.try_recv() else { break };
                        tab.receive(event);
                    }
                    if index == app.active || tab.status.is_some() {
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
        self.commit_name();
        if self.tabs.len() == 1 {
            self.save(true);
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
        if let Some(edit) = &mut self.rename {
            match key.key.as_str() {
                "enter" => self.commit_name(),
                "escape" => {
                    self.rename = None;
                    self.blink = None;
                }
                _ => edit.handle(key, cx),
            }
            self.caret_visible = true;
            cx.notify();
            return;
        }
        let m = key.modifiers;

        cx.notify();
        let tab = &mut self.tabs[self.active];
        if m.control && !m.alt {
            match key.key.as_str() {
                "t" => return self.open(Default::default(), w, cx),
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
            self.history.handle(tab, bytes);
        }
    }
}

// A rounded header-colored cutout joins each side of the active tab to the terminal.
fn shoulder(active: bool, left: bool) -> Div {
    div().size(px(SHOULDER)).flex_none().when(active, |s| {
        s.bg(rgb(BG)).child(
            div()
                .size_full()
                .bg(rgb(BAR))
                .when(left, |s| s.rounded_br(px(SHOULDER)))
                .when(!left, |s| s.rounded_bl(px(SHOULDER))),
        )
    })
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
            .max_w((w.viewport_size().width - px(254.)).max(px(TAB_WIDTH)))
            .h_full()
            .items_end()
            .children(self.tabs.iter().enumerate().map(|(i, t)| {
                let selected = i == self.active;
                let editing = selected && self.rename.is_some();
                let drag = DragTab {
                    id: t.id,
                    name: t.name.clone(),
                };
                let label = if let Some(edit) = self.rename.as_ref().filter(|_| selected) {
                    edit.field(self.caret_visible, w, cx)
                } else {
                    div().flex_1().min_w_0().truncate().child(t.name.clone())
                };
                row()
                    .id(("tab", t.id))
                    .flex_none()
                    .h(px(TAB_HEIGHT))
                    .w(px(TAB_WIDTH))
                    // Adjacent tabs share the space for the active tab's curved edge.
                    .when(i > 0, |s| s.ml(px(-SHOULDER)))
                    .items_end()
                    .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                        if !editing {
                            app.select(i, cx);
                            if e.click_count() == 2 {
                                app.start_rename(cx);
                            }
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |app, _, w, cx| app.close(i, w, cx)),
                    )
                    .when(!editing, |s| {
                        s.on_drag(drag, |item, _, _, cx| cx.new(|_| item.clone()))
                    })
                    .on_drop(cx.listener(move |app, drag: &DragTab, _, cx| {
                        if let Some(from) = app.tabs.iter().position(|tab| tab.id == drag.id) {
                            app.swap_tabs(from, i, cx);
                        }
                    }))
                    .child(shoulder(selected, true))
                    .child(
                        row()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .pl(px(12.))
                            .pr(px(4.))
                            .gap(px(4.))
                            .rounded_t(px(10.))
                            .bg(rgb(if selected { BG } else { BAR }))
                            .text_color(rgb(if selected { 0xffffff } else { MUTED }))
                            .when(!selected, |s| s.hover(|s| s.bg(rgb(HOVER))))
                            .drag_over::<DragTab>(|s, _, _, _| s.bg(rgb(0x30414a)))
                            .when(editing, |s| s.cursor_text())
                            .when(!editing, |s| s.cursor_pointer())
                            .child(label)
                            .when(t.status.is_some(), |s| {
                                s.child(div().size(px(6.)).rounded_full().bg(rgb(0xf2c579)))
                            })
                            .child(button(("close", t.id), "×").on_click(cx.listener(
                                move |app, _, w, cx| {
                                    cx.stop_propagation();
                                    app.close(i, w, cx)
                                },
                            ))),
                    )
                    .child(shoulder(selected, false))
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
                button("plus", "\u{e710}")
                    .size(px(PLUS_SIZE))
                    .mt(px(TOP - TAB_HEIGHT))
                    .ml(px((TAB_HEIGHT - PLUS_SIZE) * 0.5 - SHOULDER))
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(12.))
                    .on_click(cx.listener(|app, _, w, cx| app.open(Default::default(), w, cx))),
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
        self.hovered_link = if self.anchor.is_none() || self.selection.is_none() {
            self.link_at(w.mouse_position(), w)
        } else {
            None
        };
        let body = div()
            .id("terminal")
            .flex_1()
            .min_h_0()
            .px(px(PAD))
            .py(px(12.))
            .when(self.hovered_link.is_some(), |s| s.cursor_pointer())
            .when(self.hovered_link.is_none(), |s| s.cursor_text())
            .on_hover(cx.listener(|_, _, _, cx| cx.notify()))
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, e: &MouseDownEvent, w, cx| {
                    app.commit_name();
                    app.selection = None;
                    app.pressed_link = app.link_at(e.position, w);
                    app.anchor = Some(cell(e.position, w));
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(|app, e: &MouseMoveEvent, w, cx| {
                if e.dragging()
                    && let Some(a) = app.anchor
                {
                    let b = cell(e.position, w);
                    if a != b {
                        app.pressed_link = None;
                        app.selection = Some((a.min(b), a.max(b)));
                        cx.notify()
                    }
                } else if app.hovered_link != app.link_at(e.position, w) {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|app, e: &MouseUpEvent, w, cx| {
                    app.anchor = None;
                    cx.notify();
                    if let Some(link) = app.pressed_link.take()
                        && app.selection.is_none()
                        && app.link_at(e.position, w).as_ref() == Some(&link)
                    {
                        cx.open_url(&link.url);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|app, _, _, _| {
                    app.anchor = None;
                    app.pressed_link = None;
                }),
            )
            .on_scroll(cx.listener(|app, e: &ScrollEvent, _, cx| {
                app.pressed_link = None;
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
                                (tab.screen(), app.history.suggest(tab)),
                                bounds,
                                app.selection,
                                app.hovered_link.as_ref(),
                                w.is_window_active()
                                    && tab.status.is_none()
                                    && app.rename.is_none(),
                                w,
                                cx,
                            )
                        })
                    },
                )
                .size_full(),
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
                        history: history::History::load(),
                        active: 0,
                        serial: 0,
                        focus,
                        logo: std::sync::Arc::new(Image::from_bytes(
                            ImageFormat::Png,
                            include_bytes!("../assets/logo.png").to_vec(),
                        )),
                        strip: ScrollHandle::new(),
                        rename: None,
                        caret_visible: true,
                        blink: None,
                        pressed_link: None,
                        hovered_link: None,
                        storage: if cfg!(debug_assertions)
                            && std::env::args().any(|a| a == "--smoke-test")
                        {
                            None
                        } else {
                            workspace::file()
                        },
                        selection: None,
                        anchor: None,
                    };
                    let state = app
                        .storage
                        .as_deref()
                        .map(Workspace::load)
                        .unwrap_or_default();
                    for saved in state.tabs {
                        app.open(saved, w, cx);
                    }
                    if app.tabs.is_empty() {
                        app.open(Default::default(), w, cx);
                    }
                    app.select(state.active, cx);
                    let handle = cx.weak_entity();
                    w.on_window_should_close(cx, move |_, cx| {
                        let _ = handle.update(cx, |app, _| app.save(false));
                        true
                    });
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
