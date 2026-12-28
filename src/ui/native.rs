//! GPUI workstation. Classic and GPUI own the same session and audio controller.
use super::{Event, PlaybackStream, Studio, clock, timeline_page};
use crate::{
    audio, grid, instrument,
    instrument_ui::{plugin_name, write_settings},
    pipeline::{self, Source},
    sequence::Hit,
    session::{COLORS, Marker, NAMES, Session},
    sound_check::Test,
    tempo,
};
use gpui::{prelude::*, *};
use std::sync::atomic::AtomicBool;
use std::{
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, atomic::Ordering::Relaxed, mpsc},
    time::{Duration, Instant},
};

const BG: u32 = 0x101319;
const PANEL: u32 = 0x191e27;
const LINE: u32 = 0x2b3240;
const DIM: u32 = 0xa2afc1;
const MINT: u32 = 0x76edc2;
const INK: u32 = 0xe9eef6;
const GOLD: u32 = 0xf9bf69;
const RED: u32 = 0xff9189;
const PADS: [(&str, u8); 12] = [
    ("Kick", 36),
    ("Snare", 38),
    ("Rim", 40),
    ("Stick", 37),
    ("Hat", 42),
    ("Open", 46),
    ("Tom 1", 48),
    ("Tom 2", 45),
    ("Floor", 41),
    ("Crash L", 49),
    ("Crash R", 57),
    ("Ride", 51),
];
fn col() -> Div {
    div().flex().flex_col().gap_2()
}
fn row() -> Div {
    div().flex().flex_row().items_center().gap_1()
}
fn caption(t: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .text_color(rgb(DIM))
        .child(t.into())
}
fn title(t: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(t.into())
}
fn accent(i: usize) -> u32 {
    let [r, g, b] = COLORS[i];
    u32::from_be_bytes([0, r, g, b])
}
thread_local! {static CONTROL:Cell<usize>=const{Cell::new(0)};}
fn button(
    cx: &mut Context<Desk>,
    label: impl Into<SharedString>,
    on: bool,
    f: impl Fn(&mut Desk) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let id = CONTROL.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    div()
        .id(("control", id))
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .px_2()
        .py_1()
        .rounded_md()
        .bg(rgb(if on { MINT } else { LINE }))
        .text_color(rgb(if on { BG } else { INK }))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(if on { 0xa4fbdc } else { 0x404d60 })))
        .child(label)
        .on_click(cx.listener(move |d, _, _, cx| {
            f(d);
            cx.notify();
        }))
}
fn note_name(n: u8) -> String {
    PADS.iter()
        .find(|p| p.1 == n)
        .map(|p| p.0.to_owned())
        .unwrap_or_else(|| format!("Note {n}"))
}

pub fn run(open: Option<Source>, demo: bool, low: bool) -> anyhow::Result<()> {
    gpui_platform::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1250.), px(760.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(960.), px(610.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Drumroom GPUI".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |w, cx| {
                cx.new(move |cx| {
                    let focus = cx.focus_handle();
                    w.focus(&focus, cx);
                    let bridge = Arc::new(AtomicBool::new(false));
                    let core = Studio::controller(bridge.clone(), open, demo, low);
                    let bench = core.bench.is_some();
                    cx.spawn(async move |weak, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(65))
                                .await;
                            if weak
                                .update(cx, |d: &mut Desk, cx| {
                                    let t = &d.core.state;
                                    if !t.playing.load(Relaxed)
                                        && (d.bridge.swap(false, Relaxed)
                                            || d.core.busy
                                            || d.core.drums.kit.is_some()
                                            || d.tab == 4
                                            || !d.held.is_empty()
                                            || t.live.input_hits.load(Relaxed) != d.hits
                                            || d.learn.is_some()
                                            || t.sound_check.load().is_some()
                                            || Instant::now() >= d.core.next_autosave)
                                    {
                                        cx.notify();
                                    }
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                    Desk {
                        core,
                        bridge,
                        focus,
                        tab: 0,
                        page: 0,
                        side: 228.,
                        side_drag: false,
                        height: 196.,
                        resize: false,
                        field: 0,
                        text: String::new(),
                        filter: String::new(),
                        learn: None,
                        input: 36,
                        drivers: if bench { vec![] } else { crate::pro::drivers() },
                        velocity: 100,
                        step: 0,
                        held: vec![],
                        pulse: None,
                        hits: 0,
                        plot: Rc::new(Cell::new(Bounds::default())),
                        drag: None,
                        history: vec![],
                        redo: vec![],
                        previous: 0,
                    }
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    Ok(())
}
struct Desk {
    core: Studio,
    bridge: Arc<AtomicBool>,
    focus: FocusHandle,
    tab: usize,
    page: usize,
    side: f32,
    side_drag: bool,
    height: f32,
    resize: bool,
    field: u8,
    text: String,
    filter: String,
    learn: Option<u32>,
    input: u8,
    drivers: Vec<String>,
    velocity: u8,
    step: usize,
    held: Vec<(Instant, u8)>,
    pulse: Option<(Instant, u8)>,
    hits: u32,
    plot: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<(usize, f32, f32)>,
    history: Vec<Vec<Hit>>,
    redo: Vec<Vec<Hit>>,
    previous: u64,
}
impl Studio {
    pub(super) fn asio(&mut self, ctx: &impl super::Wake, name: String) {
        self.state.playing.store(false, Relaxed);
        self.state.stop_sound_check();
        self.disconnect_second_output();
        let old = self.device.clone();
        self.stream = None;
        let (tx, rx) = mpsc::channel();
        let opened = crate::pro::Asio::open(name.clone(), self.format, self.state.clone(), tx)
            .and_then(|s| {
                self.drums.set_rate(self.format.rate)?;
                Ok(s)
            });
        match opened {
            Ok((stream, frames)) => {
                self.stream = Some(PlaybackStream::Asio { _stream: stream });
                self.audio_events = rx;
                self.audio_error = None;
                self.state.live.main_rate.store(self.format.rate, Relaxed);
                self.channels = 2;
                self.device = format!("ASIO · {name}");
                self.notice = format!("{frames} frames");
                let _ = write_settings("asio.json", &Some(name));
            }
            Err(err) => {
                self.state.live.main_rate.store(0, Relaxed);
                if let Err(e) = audio::requested_output(Some(&old))
                    .or_else(|_| audio::requested_output(None))
                    .and_then(|d| self.switch_output(ctx, d))
                {
                    self.audio_error = Some(e.to_string());
                }
                let _ = write_settings("asio.json", &None::<String>);
                self.notice = format!("ASIO unavailable · {err:#}");
            }
        }
    }
}
impl Desk {
    fn input_file(&mut self, p: PathBuf) {
        if self.core.busy {
            return;
        }
        if p.extension().is_some_and(|s| s.eq_ignore_ascii_case("iem")) {
            self.core.open_path(&self.bridge, p);
        } else {
            self.core.load(&self.bridge, Source::File(p));
        }
    }
    fn toggle(&mut self) {
        if let Some(s) = self.core.state.session.load_full() {
            self.core.play(&s);
        }
    }
    fn hit(&mut self, n: u8) {
        self.core.state.live.push_midi(&[0x99, n, self.velocity]);
        self.held
            .push((Instant::now() + Duration::from_millis(90), n));
    }
    fn key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if self.field != 0 {
            let txt = if self.field == 1 {
                &mut self.filter
            } else {
                &mut self.text
            };
            match k.key.as_str() {
                "escape" | "enter" => self.field = 0,
                "backspace" => {
                    txt.pop();
                }
                "v" if k.modifiers.control => {
                    if let Some(v) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        txt.push_str(v.trim());
                    }
                }
                "space" => txt.push(' '),
                _ => {
                    if let Some(c) = &k.key_char {
                        txt.push_str(c);
                    }
                }
            }
        } else {
            let t = &self.core.state;
            match k.key.as_str() {
                "space" if !ev.is_held => self.toggle(),
                "left" | "right" => {
                    if let Some(s) = t.session.load_full() {
                        self.core.seek(
                            &s,
                            self.core.time(&s) + if k.key == "left" { -2. } else { 2. },
                        );
                    }
                }
                "m" | "s" if !ev.is_held => {
                    if k.key == "m" {
                        &t.mute_mask
                    } else {
                        &t.solo_mask
                    }
                    .fetch_xor(1 << self.core.track, Relaxed);
                }
                "escape" => {
                    t.stop_sound_check();
                    self.learn = None;
                    self.tab = 0;
                }
                _ => {}
            }
        }
        cx.notify();
    }
    fn tick(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.core.receive(&self.bridge);
        self.core.drums.service();
        let t = &self.core.state;
        if let Some(b) = &mut self.core.bench
            && b.frame()
        {
            cx.quit();
            return;
        }
        let now = Instant::now();
        self.held.retain(|&(end, n)| {
            if now >= end {
                t.live.push_midi(&[0x89, n, 0]);
                false
            } else {
                true
            }
        });
        let hits = t.live.input_hits.load(Relaxed);
        if hits != self.hits {
            self.hits = hits;
            self.pulse = Some((now, (t.live.last_note.load(Relaxed) >> 8) as u8));
        }
        if let Some(start) = self.learn
            && start != t.live.pad_hits.load(std::sync::atomic::Ordering::Acquire)
        {
            self.input = t.live.last_pad.load(Relaxed) as u8;
            self.learn = None;
        }
        if self.core.show_songs {
            self.page = 1;
            self.core.show_songs = false;
        }
        if self.core.show_setlist {
            self.page = 2;
            self.core.show_setlist = false;
        }
        if t.playing.load(Relaxed)
            && let Some(s) = t.session.load_full()
        {
            self.core.offset = timeline_page(
                self.core.offset,
                s.duration() / self.core.zoom,
                s.duration(),
                self.core.time(&s),
            );
        }
        let current = self.core.generation;
        if self.previous != current {
            self.previous = current;
            self.history.clear();
            self.redo.clear();
            self.step = 0;
        }
        if t.playing.load(Relaxed)
            || self
                .pulse
                .is_some_and(|(at, _)| at.elapsed().as_millis() < 280)
            || self.core.bench.is_some()
        {
            win.request_animation_frame();
        }
        if now >= self.core.next_autosave {
            self.core.save_progress();
            self.core.next_autosave = now + super::AUTOSAVE_INTERVAL;
        }
    }
}

impl Render for Desk {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        CONTROL.with(|n| n.set(0));
        self.tick(w, cx);
        let height = f32::from(w.viewport_size().height);
        let width = f32::from(w.viewport_size().width);
        self.side = self.side.min(width * 0.31);
        self.height = self.height.min(height * 0.44);
        let t = &self.core.state;
        let song = t.session.load_full();
        let name = song
            .as_ref()
            .map_or("New session", |s| s.title.as_str())
            .to_owned();
        let mut top = row()
            .px_3()
            .h(px(54.))
            .flex_none()
            .bg(rgb(PANEL))
            .child(
                div()
                    .text_color(rgb(MINT))
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child("◩  Drumroom"),
            )
            .child(div().w(px(14.)));
        for (i, label) in [
            "Arrange",
            "Drums",
            "Piano roll",
            "Edit grid",
            "Output",
            "Settings",
        ]
        .iter()
        .enumerate()
        {
            top = top.child(button(cx, *label, self.tab == i, move |d| {
                d.field = 0;
                d.tab = i;
                if i == 4 {
                    d.core.scan_outputs(&d.bridge);
                }
            }));
        }
        top = top
            .child(div().flex_1())
            .child(button(cx, "Save", false, |d| d.save(false)))
            .child(button(cx, "Save as", false, |d| d.save(true)))
            .child(button(cx, "REAPER", false, |d| {
                if !d.core.busy
                    && let Some(s) = d.core.state.session.load_full()
                {
                    d.core.export(&d.bridge, s);
                }
            }));
        let mut stage = col().flex_1().min_w_0().p_3().child(
            row()
                .child(title(name).truncate().flex_1())
                .child(caption("SESSION"))
                .child(button(cx, "+ Audio", false, |d| d.browse())),
        );
        if let Some(s) = &song {
            stage = stage.child(self.transport(s, cx));
        }
        let main = match self.tab {
            1 => self.kit(cx),
            2 => self.roll(cx),
            3 => self.edit(cx),
            4 => self.output(cx),
            5 => self.options(cx),
            _ => self.arrange(cx),
        };
        stage = stage.child(main.flex_1().min_h_0());
        if self.tab == 0 && song.is_some() {
            stage = stage
                .child(
                    div()
                        .h(px(5.))
                        .flex_none()
                        .bg(rgb(LINE))
                        .hover(|s| s.bg(rgb(MINT)))
                        .cursor_ns_resize()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|d, _, _, _| d.resize = true),
                        ),
                )
                .child(self.mixer(cx));
        }
        let stat = &t.stats;
        let rate = t.live.main_rate.load(Relaxed);
        let frames = stat.frames.load(Relaxed);
        let device = format!(
            "{}   /   {} Hz   ·   {} fr   ·   {:.2} ms buffer",
            self.core.device,
            rate,
            frames,
            frames as f64 * 1000. / rate.max(1) as f64
        );
        let msg = self
            .core
            .audio_error
            .as_ref()
            .or(self.core.error.as_ref())
            .or(self.core.library_error.as_ref());
        let status = if self.core.busy {
            self.core
                .progress
                .as_ref()
                .map_or("Preparing…".into(), |p| {
                    format!("{}  {}", p.stage, p.line)
                })
        } else {
            msg.unwrap_or(&self.core.notice).clone()
        };
        let bottom = row()
            .gap_3()
            .h(px(32.))
            .px_3()
            .flex_none()
            .bg(rgb(PANEL))
            .child(caption(device))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(rgb(if msg.is_some() { RED } else { MINT }))
                    .child(status),
            )
            .child(caption(format!(
                "MAIN {:.1} dB   ·   AUX {:.1} dB",
                audio::db(
                    t.output_peaks
                        .iter()
                        .map(|p| f32::from_bits(p.load(Relaxed)))
                        .fold(0f32, f32::max)
                ),
                audio::db(f32::from_bits(t.second_peak.load(Relaxed)))
            )))
            .child(button(cx, "Activity", false, |d| {
                d.tab = 5;
                d.field = 0;
            }));
        col()
            .gap_0()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(INK))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|d, e: &KeyDownEvent, _, cx| d.key(e, cx)))
            .on_drop(cx.listener(|d, paths: &ExternalPaths, _, cx| {
                if let Some(p) = paths.paths().first() {
                    d.input_file(p.clone());
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|d, _, _, _| {
                    d.side_drag = false;
                    d.resize = false;
                    d.drag = None;
                    if let Some((index, at)) = d.core.drag.take()
                        && !d.core.busy
                        && let Some(song) = d.core.state.session.load_full()
                        && let Some(m) = song.markers.get(index)
                        && (at - m.time).abs() > 0.001
                    {
                        let mut markers = song.markers.clone();
                        markers[index].time = at;
                        d.core.update_markers(&d.bridge, song, markers);
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |d, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    d.side_drag = false;
                    d.resize = false;
                    d.drag = None;
                    return;
                }
                if d.side_drag {
                    d.side = f32::from(e.position.x).clamp(180., 360.);
                } else if d.resize {
                    d.height = (height - f32::from(e.position.y) - 46.).clamp(140., 310.);
                } else if let Some((i, y, db)) = d.drag {
                    d.gain(i, db + (y - f32::from(e.position.y)) * 0.35);
                } else {
                    return;
                }
                cx.notify();
            }))
            .child(top)
            .child(
                row()
                    .gap_0()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(self.library(cx).h_full())
                    .child(
                        div()
                            .h_full()
                            .w(px(4.))
                            .flex_none()
                            .cursor_ew_resize()
                            .bg(rgb(LINE))
                            .hover(|s| s.bg(rgb(MINT)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|d, _, _, _| d.side_drag = true),
                            ),
                    )
                    .child(stage.h_full()),
            )
            .child(bottom)
    }
}
impl Desk {
    fn save(&mut self, as_new: bool) {
        if !self.core.busy
            && let Some(s) = self.core.state.session.load_full()
        {
            self.core.save_project(&self.bridge, s, as_new);
        }
    }
    fn browse(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Audio or session", &["wav", "flac", "mp3", "m4a", "iem"])
            .pick_file()
        {
            self.input_file(p);
        }
    }
    fn library(&self, cx: &mut Context<Self>) -> Div {
        let lib = &self.core.library.data;
        let list = match self.page {
            1 => &lib.songs,
            2 => &lib.setlist,
            _ => &lib.recent,
        };
        let mut menu = col()
            .w(px(self.side))
            .flex_none()
            .p_2()
            .bg(rgb(PANEL))
            .child(caption("LIBRARY"))
            .child(button(cx, "Open session…", false, |d| {
                if !d.core.busy {
                    d.core.open_project(&d.bridge)
                }
            }))
            .child(button(cx, "Pocket Study   ·   Demo", false, |d| {
                if !d.core.busy {
                    d.core.open_demo();
                    d.tab = 0;
                }
            }));
        let mut tabs = row().flex_wrap();
        for (i, l) in ["Recent", "Songs", "Setlist"].into_iter().enumerate() {
            tabs = tabs.child(button(cx, l, self.page == i, move |d| d.page = i));
        }
        menu = menu.child(tabs);
        if self.page == 2 {
            menu = menu.child(
                row()
                    .child(button(cx, "+ Set", false, |d| {
                        if !d.core.busy {
                            d.core.add_to_setlist(&d.bridge)
                        }
                    }))
                    .child(button(cx, "Next", false, |d| {
                        if let Some(n) = d.core.library.data.next(d.core.project.as_ref()) {
                            d.input_file(n.path.clone());
                        }
                    })),
            );
        }
        let mut items = col().id("songs").flex_1().overflow_y_scroll();
        if list.is_empty() {
            items = items.child(caption("Drop audio or a saved session here."));
        }
        for (i, s) in list.iter().enumerate() {
            let path = s.path.clone();
            let item = s.clone();
            let mut entry = col()
                .p_2()
                .rounded_md()
                .bg(rgb(BG))
                .gap_1()
                .child(
                    div()
                        .truncate()
                        .child(s.title.clone())
                        .cursor_pointer()
                        .hover(|v| v.text_color(rgb(MINT)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |d, _, _, _| d.input_file(path.clone())),
                        ),
                )
                .child(caption(format!(
                    "{:.0} BPM   ·   {}",
                    s.bpm,
                    &clock(s.duration)[..5]
                )));
            if let Some(progress) = lib.progress(s) {
                entry = entry.child(caption(format!(
                    "{}   {}",
                    if progress.follow_tempo {
                        "Follow song"
                    } else {
                        "Fixed BPM"
                    },
                    if progress.looping { "Loop" } else { "" }
                )));
            }
            if self.page == 2 {
                entry = entry.child(
                    row()
                        .child(button(cx, "↑", false, move |d| d.reorder(i, -1)))
                        .child(button(cx, "↓", false, move |d| d.reorder(i, 1)))
                        .child(button(cx, "Remove", false, move |d| d.reorder(i, 0))),
                );
            } else {
                entry = entry.child(button(cx, "+ Setlist", false, move |d| {
                    d.core.library.data.add(item.clone());
                    d.core.library.persist();
                    d.page = 2;
                }));
            }
            items = items.child(entry);
        }
        menu.child(items)
            .child(caption("DRUMROOM    /    GPUI    0.5"))
    }
    fn reorder(&mut self, i: usize, dir: i32) {
        let set = &mut self.core.library.data.setlist;
        if i >= set.len() {
            return;
        }
        let j = i.saturating_add_signed(dir as isize);
        if dir == 0 {
            set.remove(i);
        } else if j < set.len() {
            set.swap(i, j);
        }
        self.core.library.persist();
    }
}

impl Desk {
    fn speed(&mut self, delta: i16) {
        if self.core.busy {
            return;
        }
        let t = &self.core.state;
        let v = (t.practice_audio.load().as_ref().map_or(100, |a| a.percent) as i16 + delta)
            .clamp(50, 100) as u8;
        if v == 100 {
            t.practice_audio.store(None);
        } else if let Some(s) = t.session.load_full() {
            self.core.task(&self.bridge, move |report| {
                Event::Tempo(tempo::render(s, v, report))
            });
        }
    }
    fn transport(&self, s: &Session, cx: &mut Context<Self>) -> Div {
        let t = &self.core.state;
        let play = t.playing.load(Relaxed);
        let now = self.core.time(s);
        let follow = t.follow_tempo.load(Relaxed);
        let pct = t.practice_audio.load().as_ref().map_or(100, |a| a.percent);
        let bpm = if follow && s.beats.len() > 1 {
            s.bpm_at(now)
        } else {
            t.fixed_click.load().as_ref().map_or(0., |c| c.bpm)
        };
        let bar = s
            .beat_at(now)
            .map_or(String::new(), |b| format!("{}.{}", b.bar, b.count));
        row()
            .flex_none()
            .flex_wrap()
            .p_2()
            .rounded_lg()
            .bg(rgb(PANEL))
            .child(button(
                cx,
                if play { "Ⅱ  Pause" } else { "▶  Play" },
                true,
                Self::toggle,
            ))
            .child(button(cx, "■", false, |d| {
                d.core.state.stop();
                d.core.offset = 0.;
            }))
            .child(
                div()
                    .px_2()
                    .font_family("Consolas")
                    .text_size(px(19.))
                    .child(clock(now)),
            )
            .child(caption(format!(
                "{bar}   {:.1} BPM",
                bpm * pct as f64 / 100.
            )))
            .child(div().flex_1())
            .child(button(cx, "−", false, |d| d.speed(-5)))
            .child(caption(format!("{pct}%")))
            .child(button(cx, "+", false, |d| d.speed(5)))
            .child(button(
                cx,
                if follow { "Follow song" } else { "Fixed BPM" },
                false,
                |d| {
                    d.core.state.follow_tempo.fetch_xor(true, Relaxed);
                },
            ))
            .child(button(cx, "A", false, |d| {
                let t = &d.core.state;
                t.loop_a.store(
                    t.cursor
                        .load(Relaxed)
                        .min(t.loop_b.load(Relaxed).saturating_sub(1)),
                    Relaxed,
                );
            }))
            .child(button(cx, "B", false, |d| {
                let t = &d.core.state;
                t.loop_b.store(
                    t.cursor.load(Relaxed).max(t.loop_a.load(Relaxed) + 1),
                    Relaxed,
                );
            }))
            .child(button(cx, "Loop", t.looping.load(Relaxed), |d| {
                d.core.state.looping.fetch_xor(true, Relaxed);
            }))
    }
    fn zoom(&mut self, z: f64) {
        if let Some(s) = self.core.state.session.load_full() {
            self.core.zoom = z;
            let span = s.duration() / z;
            self.core.offset = (self.core.time(&s) - span * 0.35).clamp(0., s.duration() - span);
        }
    }
    fn arrange(&self, cx: &mut Context<Self>) -> Div {
        let t = &self.core.state;
        let Some(s) = t.session.load_full() else {
            return col()
                .items_center()
                .justify_center()
                .bg(rgb(PANEL))
                .rounded_lg()
                .child(
                    div()
                        .text_size(px(29.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("What are you rehearsing?"),
                )
                .child(caption(
                    "Drop WAV, FLAC, MP3 or .iem here   /   Open Drums for a live kit",
                ))
                .child(
                    row()
                        .child(button(cx, "Choose audio", true, |d| d.browse()))
                        .child(button(cx, "Try Pocket Study", false, |d| {
                            d.core.open_demo()
                        })),
                )
                .child(button(cx, "Paste YouTube link…", false, |d| {
                    d.tab = 5;
                    d.field = 2;
                }));
        };
        let expanded = t.expanded.load(Relaxed);
        let tracks = super::visible_tracks(expanded);
        let now = self.core.time(&s);
        let span = s.duration() / self.core.zoom;
        let start = self.core.offset;
        let mut ruler = row().child(button(cx, "Stems", expanded, |d| {
            d.core.state.expanded.fetch_xor(true, Relaxed);
        }));
        for z in [1., 2., 4., 8., 16.] {
            ruler = ruler.child(button(
                cx,
                format!("{z}×"),
                self.core.zoom == z,
                move |d| d.zoom(z),
            ));
        }
        ruler = ruler
            .child(button(cx, "‹", false, move |d| {
                d.core.offset = (start - span / 2.).max(0.)
            }))
            .child(caption(format!(
                "{}  —  {}",
                clock(start),
                clock(start + span)
            )))
            .child(button(cx, "›", false, move |d| {
                d.core.offset = (start + span / 2.).min(span * (d.core.zoom - 1.))
            }));
        let mut markers = row().id("markers").overflow_x_scroll().flex_none();
        for m in &s.markers {
            let at = m.time;
            markers = markers.child(button(
                cx,
                m.label.clone(),
                at <= now && now < at + 1.,
                move |d| {
                    if let Some(s) = d.core.state.session.load_full() {
                        d.core.seek(&s, at);
                    }
                },
            ));
        }
        let mut labels = col().gap_0().w(px(115.)).flex_none().h_full();
        for &i in tracks {
            labels = labels.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .text_color(rgb(accent(i)))
                    .child(NAMES[i])
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |d, _, _, cx| {
                            d.core.track = i;
                            cx.notify();
                        }),
                    ),
            );
        }
        let bounds = self.plot.clone();
        let paint = s.clone();
        let dragged = self.core.drag;
        let a = t.loop_a.load(Relaxed) as f64 / s.rate as f64;
        let b = t.loop_b.load(Relaxed) as f64 / s.rate as f64;
        let chart = canvas(
            move |rect, _, _| bounds.set(rect),
            move |rect, _, w, _| {
                let width = f32::from(rect.size.width);
                let height = f32::from(rect.size.height);
                let h = height / tracks.len() as f32;
                let mut draw = |x: f32, y: f32, ww: f32, hh: f32, c: u32| {
                    w.paint_quad(fill(
                        Bounds::new(rect.origin + point(px(x), px(y)), size(px(ww), px(hh))),
                        rgb(c),
                    ))
                };
                let pos = |t: f64| ((t - start) / span) as f32 * width;
                for (line, &i) in tracks.iter().enumerate() {
                    let mid = h * (line as f32 + 0.5);
                    draw(0., mid, width, 1., LINE);
                    let data = &paint.waves[i];
                    if data.is_empty() {
                        continue;
                    }
                    let scale = data.len() as f64 / paint.duration();
                    for x in (0..width as usize).step_by(2) {
                        let ix =
                            |v: usize| ((start + span * v as f64 / width as f64) * scale) as usize;
                        let l = ix(x).min(data.len() - 1);
                        let r = ix(x + 2).max(l + 1).min(data.len());
                        let (lo, hi) = data[l..r]
                            .iter()
                            .fold((0f32, 0f32), |(a, b), v| (a.min(v[0]), b.max(v[1])));
                        if hi > lo {
                            draw(
                                x as f32,
                                mid - hi.min(1.) * h * 0.46,
                                1.6,
                                ((hi.min(1.) - lo.max(-1.)) * h * 0.46).max(1.),
                                accent(i),
                            );
                        }
                    }
                }
                for (index, marker) in paint.markers.iter().enumerate() {
                    let x = pos(dragged
                        .filter(|p| p.0 == index)
                        .map_or(marker.time, |p| p.1));
                    if x >= 0. && x < width {
                        draw(x, 0., 2., 12., MINT);
                        draw(x, 0., 7., 5., MINT);
                    }
                }
                for beat in &paint.beats {
                    let x = pos(beat.time);
                    if beat.count == 1 && x >= 0. && x < width {
                        draw(x, 0., 1., height, 0x384657);
                    }
                }
                for time in [a, b] {
                    let x = pos(time);
                    if x >= 0. && x <= width {
                        draw(x, 0., 2., height, GOLD);
                    }
                }
                let x = pos(now);
                if x >= 0. && x <= width {
                    draw(x, 0., 2., height, 0xffffff);
                    draw(x - 3., 0., 8., 6., MINT);
                }
            },
        )
        .size_full();
        let area = div()
            .h_full()
            .flex_1()
            .overflow_hidden()
            .bg(rgb(0x0d1116))
            .child(chart)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |d, e: &MouseDownEvent, _, cx| {
                    let r = d.plot.get();
                    let f = f32::from(e.position.x - r.origin.x) / f32::from(r.size.width).max(1.);
                    let time = start + span * f as f64;
                    if f32::from(e.position.y - r.origin.y) < 16.
                        && !d.core.busy
                        && let Some(index) = s.markers.iter().position(|m| {
                            (m.time - time).abs() * f64::from(r.size.width) / span < 9.
                        })
                    {
                        d.core.drag = Some((index, s.markers[index].time));
                    } else {
                        d.core.seek(&s, time);
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |d, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left)
                    && d.drag.is_none()
                    && !d.resize
                    && !d.side_drag
                    && let Some(song) = d.core.state.session.load_full()
                {
                    let r = d.plot.get();
                    let ratio =
                        f32::from(e.position.x - r.origin.x) / f32::from(r.size.width).max(1.);
                    let time = start + span * ratio as f64;
                    if let Some((_, at)) = &mut d.core.drag {
                        *at = time.clamp(0., song.duration());
                    } else {
                        d.core.seek(&song, time);
                    }
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(|d, e: &ScrollEvent, _, cx| {
                let y = f32::from(e.delta.pixel_delta(px(18.)).y);
                if y != 0. {
                    d.zoom((d.core.zoom * if y > 0. { 2. } else { 0.5 }).clamp(1., 16.));
                    cx.notify();
                }
            }));
        col()
            .gap_1()
            .child(ruler)
            .child(markers)
            .child(row().min_h_0().flex_1().child(labels).child(area))
    }
    fn gain(&self, i: usize, db: f32) {
        let g = if i == 7 {
            &self.core.state.live.gain
        } else {
            &self.core.state.gain[i]
        };
        g.store(
            if db <= -60. {
                0.
            } else {
                10f32.powf(db.min(if i == 7 { 30. } else { 6. }) / 20.)
            }
            .to_bits(),
            Relaxed,
        );
    }
    fn mixer(&self, cx: &mut Context<Self>) -> Div {
        let t = &self.core.state;
        let mut strips = row().h(px(self.height)).flex_none().items_start();
        for &i in super::visible_tracks(t.expanded.load(Relaxed)) {
            let bit = 1 << i;
            let db = audio::db(f32::from_bits(t.gain[i].load(Relaxed))).max(-60.);
            let level = f32::from_bits(t.peaks[i].load(Relaxed))
                .clamp(0., 1.)
                .sqrt();
            let mut controls = row()
                .flex_wrap()
                .gap_1()
                .child(button(
                    cx,
                    "M",
                    t.mute_mask.load(Relaxed) & bit != 0,
                    move |d| {
                        d.core.state.mute_mask.fetch_xor(bit, Relaxed);
                    },
                ))
                .child(button(
                    cx,
                    "S",
                    t.solo_mask.load(Relaxed) & bit != 0,
                    move |d| {
                        d.core.state.solo_mask.fetch_xor(bit, Relaxed);
                    },
                ));
            for j in 0..2 {
                controls = controls.child(button(
                    cx,
                    if j == 0 { "1" } else { "2" },
                    t.routes[j].load(Relaxed) & bit != 0,
                    move |d| {
                        d.core.state.routes[j].fetch_xor(bit, Relaxed);
                    },
                ));
            }
            let slider = div()
                .relative()
                .h_full()
                .w(px(40.))
                .cursor_ns_resize()
                .child(
                    div()
                        .absolute()
                        .left(px(18.))
                        .h_full()
                        .w(px(4.))
                        .bg(rgb(BG))
                        .rounded_md(),
                )
                .children((0..7).map(|j| {
                    div()
                        .absolute()
                        .bottom(relative(j as f32 * 0.15))
                        .left(px(1.))
                        .h(px(1.))
                        .w(px(9.))
                        .bg(rgb(0x546070))
                }))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom(relative((db + 60.) / 66. * 0.88))
                        .w_full()
                        .h(px(9.))
                        .rounded_sm()
                        .bg(rgb(accent(i))),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |d, e: &MouseDownEvent, _, cx| {
                        d.drag = Some((i, e.position.y.into(), db));
                        d.core.track = i;
                        cx.notify();
                    }),
                );
            strips = strips.child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap_1()
                    .bg(rgb(if i == self.core.track {
                        0x21313a
                    } else {
                        PANEL
                    }))
                    .rounded_md()
                    .p_2()
                    .child(div().truncate().text_color(rgb(accent(i))).child(NAMES[i]))
                    .child(
                        row()
                            .justify_center()
                            .gap_3()
                            .flex_1()
                            .child(slider)
                            .child(
                                div()
                                    .h_full()
                                    .w(px(9.))
                                    .flex()
                                    .items_end()
                                    .bg(rgb(BG))
                                    .child(
                                        div()
                                            .bg(rgb(if level > 0.97 { RED } else { MINT }))
                                            .w_full()
                                            .h(relative(level)),
                                    ),
                            )
                            .child(
                                col()
                                    .justify_between()
                                    .h_full()
                                    .child(caption("+6"))
                                    .child(caption("−24"))
                                    .child(caption("−60")),
                            ),
                    )
                    .child(caption(format!("{db:+.1} dB")))
                    .child(controls),
            );
        }
        strips
    }
}

impl Desk {
    fn text_box(&self, cx: &mut Context<Self>, id: u8, hint: &str) -> Div {
        let s = if id == 1 { &self.filter } else { &self.text };
        div()
            .px_3()
            .py_2()
            .bg(rgb(BG))
            .rounded_md()
            .border_1()
            .border_color(rgb(if self.field == id { MINT } else { LINE }))
            .cursor_text()
            .truncate()
            .child(if s.is_empty() {
                hint.to_owned()
            } else {
                s.clone()
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |d, _, _, cx| {
                    d.field = id;
                    cx.notify();
                }),
            )
    }
    fn map(&self, target: u8) {
        let t = &self.core.state.live;
        let mut map = **t.mapping.load();
        map[self.input as usize] = target;
        self.store_map(map);
    }
    fn store_map(&self, map: [u8; 128]) {
        self.core.state.live.mapping.store(Arc::new(map));
        let _ = write_settings("pads.json", &serde_json::json!({"targets":map.as_slice()}));
    }
    fn kit(&self, cx: &mut Context<Self>) -> Div {
        let drums = &self.core.drums;
        let live = &self.core.state.live;
        let active = drums.kit.as_ref();
        let mut list = col()
            .w(px(256.))
            .h_full()
            .flex_none()
            .bg(rgb(PANEL))
            .rounded_lg()
            .p_3()
            .child(title("Instruments"))
            .child(self.text_box(cx, 1, "Search VST3…"))
            .child(
                row()
                    .child(button(cx, "Rescan", false, |d| {
                        d.core.drums.plugins = instrument::scan()
                    }))
                    .child(button(cx, "File", false, |d| {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("VST3", &["vst3"])
                            .pick_file()
                        {
                            d.core.drums.switch(Some(p), true);
                        }
                    }))
                    .child(button(cx, "Bundle", false, |d| {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            d.core.drums.switch(Some(p), true);
                        }
                    })),
            )
            .child(button(cx, "Studio kit", active.is_none(), |d| {
                d.core.drums.switch(None, false)
            }));
        let mut plugins = col().id("plugins").overflow_y_scroll().flex_1();
        for path in &drums.plugins {
            let p = path.clone();
            let name = plugin_name(path);
            if name.to_lowercase().contains(&self.filter.to_lowercase()) {
                plugins = plugins.child(button(
                    cx,
                    name,
                    active.is_some_and(|k| k.path == p),
                    move |d| d.core.drums.switch(Some(p.clone()), true),
                ));
            }
        }
        list = list
            .child(plugins)
            .child(
                div()
                    .text_color(rgb(MINT))
                    .cursor_pointer()
                    .child("SSD 5.5 Free setup ↗")
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.open_url(crate::instrument_ui::SLATE_GUIDE)
                    }),
            )
            .child(caption("MIDI INPUT"))
            .child(button(cx, "Refresh MIDI", false, |d| {
                d.core.drums.scan_ports()
            }));
        for (i, p) in drums.ports.iter().enumerate() {
            list = list.child(button(
                cx,
                p.name.clone(),
                drums.port.as_ref().is_some_and(|v| v.0 == p.name),
                move |d| d.core.drums.select_port(i),
            ));
        }
        list = list.child(button(cx, "Disconnect", false, |d| {
            d.core.drums.port = None;
            let _ = std::fs::remove_file(pipeline::root().join("midi-input.txt"));
        }));
        let gain = audio::db(f32::from_bits(live.gain.load(Relaxed))).max(-60.);
        let mut rack = col()
            .p_3()
            .rounded_lg()
            .bg(rgb(PANEL))
            .flex_1()
            .min_w_0()
            .child(
                row()
                    .flex_wrap()
                    .child(
                        title(active.map_or("Studio kit".into(), |k| plugin_name(&k.path)))
                            .flex_1(),
                    )
                    .child(button(cx, "Editor", false, |d| {
                        if let Some(k) = &mut d.core.drums.kit
                            && let Err(e) = k.open_editor()
                        {
                            d.core.notice = e.to_string();
                        }
                    }))
                    .child(button(cx, "Save kit", false, |d| {
                        if let Some(k) = &d.core.drums.kit {
                            d.core.notice = k
                                .save()
                                .map_or_else(|e| e.to_string(), |_| "Kit saved".into());
                        }
                    })),
            )
            .child(caption(format!(
                "{} hits    /    {}    /    velocity {}    /    peak {:.1} dBFS",
                self.hits,
                note_name((live.last_note.load(Relaxed) >> 8) as u8),
                live.last_note.load(Relaxed) & 127,
                audio::db(f32::from_bits(live.peak.load(Relaxed)))
            )))
            .child(
                row()
                    .flex_wrap()
                    .child(button(cx, "−", false, move |d| d.gain(7, gain - 1.)))
                    .child(caption(format!("Kit {gain:+.1} dB")))
                    .child(button(cx, "+", false, move |d| d.gain(7, gain + 1.)))
                    .child(button(cx, "Mute", live.muted.load(Relaxed), |d| {
                        d.core.state.live.muted.fetch_xor(true, Relaxed);
                    }))
                    .child(button(cx, "Main", live.route[0].load(Relaxed), |d| {
                        d.core.state.live.route[0].fetch_xor(true, Relaxed);
                    }))
                    .child(button(cx, "Second", live.route[1].load(Relaxed), |d| {
                        d.core.state.live.route[1].fetch_xor(true, Relaxed);
                        d.core.state.live.clear_second();
                    })),
            );
        if gain > 6. {
            rack = rack.child(caption("High gain · check monitor level").text_color(rgb(GOLD)));
        }
        let mut pads = col().gap_1();
        for group in [[9, 4, 5, 11], [6, 7, 8, 10], [3, 1, 2, 0]] {
            let mut lane = row();
            for i in group {
                let (label, n) = PADS[i];
                let flash = self.pulse.filter(|(_, v)| *v == n).map_or(0., |(time, _)| {
                    (1. - time.elapsed().as_secs_f32() * 4.).max(0.)
                });
                lane = lane.child(
                    div()
                        .flex_1()
                        .h(px(52.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .rounded_lg()
                        .border_b_2()
                        .border_color(rgb(if flash > 0. {
                            MINT
                        } else if i >= 9 || (4..6).contains(&i) {
                            GOLD
                        } else {
                            0x627893
                        }))
                        .bg(rgb(if flash > 0. { 0x225947 } else { LINE }))
                        .cursor_pointer()
                        .hover(|v| v.bg(rgb(0x384758)))
                        .child(label)
                        .child(div().bg(rgb(MINT)).h(px(3.)).w(relative(flash)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |d, _, _, cx| {
                                d.hit(n);
                                cx.notify();
                            }),
                        ),
                );
            }
            pads = pads.child(lane);
        }
        let dest = live.mapping.load()[self.input as usize];
        let mut targets = row().flex_wrap();
        for (l, n) in PADS.into_iter().chain([
            ("Pedal", 44),
            ("Bell", 53),
            ("Edge", 59),
            ("Choke L", 128),
            ("Choke ride", 129),
        ]) {
            targets = targets.child(button(cx, l, dest == n, move |d| d.map(n)));
        }
        rack = rack
            .child(pads)
            .child(caption("PAD MAPPING   /   Select input, then destination"))
            .child(
                row()
                    .flex_wrap()
                    .child(button(
                        cx,
                        if self.learn.is_some() {
                            "Hit pad…"
                        } else {
                            "Learn"
                        },
                        self.learn.is_some(),
                        |d| {
                            d.learn = if d.learn.is_some() {
                                None
                            } else {
                                Some(d.core.state.live.pad_hits.load(Relaxed))
                            }
                        },
                    ))
                    .child(button(cx, "−", false, |d| {
                        d.input = d.input.saturating_sub(1)
                    }))
                    .child(caption(format!("In {}", self.input)))
                    .child(button(cx, "+", false, |d| d.input = (d.input + 1).min(127)))
                    .child(button(cx, "−", false, move |d| {
                        d.map(dest.saturating_sub(1).min(127))
                    }))
                    .child(caption(format!("Out {dest}")))
                    .child(button(cx, "+", false, move |d| d.map((dest + 1).min(127))))
                    .child(button(cx, "Reset pad", false, |d| d.map(d.input))),
            )
            .child(targets)
            .child(
                row()
                    .flex_wrap()
                    .child(button(cx, "DDRUM / TDX-18", false, |d| {
                        d.store_map(instrument::tdx18())
                    }))
                    .child(button(cx, "Reset all", false, |d| {
                        d.store_map(instrument::identity())
                    }))
                    .child(caption(format!(
                        "Last choke · {}",
                        live.last_choke.load(Relaxed)
                    ))),
            )
            .child(caption(if live.render_failed.load(Relaxed) {
                "Plug-in stopped. Reload the kit.".into()
            } else {
                drums.message.clone()
            }));
        row().items_start().child(list).child(
            div()
                .id("rack")
                .h_full()
                .flex_1()
                .overflow_y_scroll()
                .child(rack),
        )
    }
}

impl Desk {
    fn windows(&mut self, device: Option<audio::OutputDevice>) {
        let preferred = device.as_ref().map(|v| v.name.clone());
        let out = device.map_or_else(|| audio::requested_output(None), Ok);
        let c = &mut self.core;
        if let Ok(o) = out {
            c.stream = None;
            c.state.live.main_rate.store(0, Relaxed);
            if let Err(e) = c.switch_output(&self.bridge, o) {
                c.audio_error = Some(e.to_string());
                c.state.playing.store(false, Relaxed);
                return;
            }
            let _ = write_settings("asio.json", &None::<String>);
            let _ = write_settings("output-device.json", &preferred);
        } else {
            c.notice = "Windows default unavailable".into();
        }
    }
    fn reconfigure(&mut self) {
        let _ = write_settings("audio-format.json", &self.core.format);
        if let Some(name) = self.core.device.strip_prefix("ASIO · ") {
            self.core.asio(&self.bridge, name.to_owned());
        } else {
            let dev = audio::requested_output(Some(&self.core.device)).ok();
            let second = self.core.second_output.as_ref().map(|o| o.0.clone());
            self.core.disconnect_second_output();
            self.windows(dev);
            if let Some(s) = second
                && s != self.core.device
                && let Ok(d) = audio::requested_output(Some(&s))
                && let Err(e) = self.core.switch_second_output(&self.bridge, d)
            {
                self.core.notice = e.to_string();
            }
        }
    }
    fn output(&self, cx: &mut Context<Self>) -> Div {
        use crate::wasapi_output::Format;
        let c = &self.core;
        let t = &c.state;
        let st = &t.stats;
        let mut panel = col()
            .child(title("Audio engine"))
            .child(caption(c.device.clone()));
        let mut modes = row().flex_wrap();
        for (label, exclusive) in [("WASAPI · Auto exclusive", true), ("Windows shared", false)] {
            modes = modes.child(button(
                cx,
                label,
                if exclusive {
                    matches!(c.stream, Some(PlaybackStream::Exclusive { .. }))
                } else {
                    matches!(c.stream, Some(PlaybackStream::Shared { .. }))
                },
                move |d| {
                    d.core.low_latency = exclusive;
                    let path = pipeline::root().join("shared-output");
                    if exclusive {
                        let _ = std::fs::remove_file(path);
                    } else {
                        let _ = write_settings("shared-output", &true);
                    }
                    let dev = audio::requested_output(Some(&d.core.device)).ok();
                    d.windows(dev);
                },
            ));
        }
        modes = modes
            .child(button(cx, "Windows default", false, |d| d.windows(None)))
            .child(button(cx, "Rescan", false, |d| {
                d.drivers = crate::pro::drivers();
                d.core.scan_outputs(&d.bridge);
            }));
        panel = panel.child(modes);
        let mut drivers = row().flex_wrap().child(caption("ASIO"));
        for name in &self.drivers {
            let s = name.clone();
            drivers = drivers.child(button(
                cx,
                name.clone(),
                c.device == format!("ASIO · {name}"),
                move |d| d.core.asio(&d.bridge, s.clone()),
            ));
        }
        let mut rates = row().flex_wrap().child(caption("TARGET RATE"));
        for rate in Format::RATES {
            rates = rates.child(button(
                cx,
                format!("{} Hz", rate),
                rate == c.format.rate,
                move |d| {
                    d.core.format.rate = rate;
                    d.reconfigure();
                },
            ));
        }
        let mut frames = row().flex_wrap().child(caption("BUFFER"));
        for n in Format::BUFFERS {
            frames = frames.child(button(
                cx,
                if n == 0 { "Auto".into() } else { n.to_string() },
                n == c.format.frames,
                move |d| {
                    d.core.format.frames = n;
                    d.reconfigure();
                },
            ));
        }
        let scheduler = if matches!(c.stream, Some(PlaybackStream::Exclusive { .. }))
            && st.mmcss.load(Relaxed)
        {
            "Pro Audio"
        } else {
            "driver"
        };
        let stats = format!(
            "{} callbacks    /    {} µs render    /    {} late    /    {} overruns    /    {} ASIO alerts    /    MMCSS {}",
            st.callbacks.load(Relaxed),
            st.process_us.load(Relaxed),
            st.late.load(Relaxed),
            st.overload.load(Relaxed),
            st.driver_alerts.load(Relaxed),
            scheduler
        );
        let out = st.latency.load(Relaxed);
        let detail = if matches!(c.stream, Some(PlaybackStream::Asio { .. })) && out > 0 {
            format!(
                "Estimated ASIO output · {:.2} ms ({} samples)",
                out as f64 * 1000. / c.format.rate as f64,
                out
            )
        } else {
            "Shared mode uses the Windows format. The status bar shows the actual buffer."
                .to_string()
        };
        panel = panel
            .child(drivers)
            .child(rates)
            .child(frames)
            .child(caption(detail))
            .child(row().flex_wrap().child(caption(stats)).child(button(
                cx,
                "Reset counters",
                false,
                |d| {
                    let s = &d.core.state.stats;
                    s.late.store(0, Relaxed);
                    s.overload.store(0, Relaxed);
                    s.driver_alerts.store(0, Relaxed);
                },
            )))
            .child(title("Windows outputs"));
        if let Some(Ok(devices)) = &c.outputs {
            for device in devices {
                let first = device.clone();
                let second = device.clone();
                let mut entry = row()
                    .child(div().flex_1().truncate().child(device.name.clone()))
                    .child(button(cx, "Main", device.name == c.device, move |d| {
                        d.windows(Some(first.clone()))
                    }));
                if device.name != c.device {
                    entry = entry.child(button(
                        cx,
                        "Second",
                        c.second_output.as_ref().is_some_and(|o| o.0 == device.name),
                        move |d| {
                            if let Err(e) = d.core.switch_second_output(&d.bridge, second.clone()) {
                                d.core.notice = e.to_string();
                            }
                        },
                    ));
                }
                panel = panel.child(entry);
            }
        }
        let gain = audio::db(f32::from_bits(t.second_gain.load(Relaxed)));
        panel = panel.child(
            row()
                .flex_wrap()
                .child(button(cx, "Disconnect second", false, |d| {
                    d.core.disconnect_second_output()
                }))
                .child(button(cx, "−", false, move |d| {
                    d.core
                        .state
                        .second_gain
                        .store(10f32.powf((gain - 1.).max(-24.) / 20.).to_bits(), Relaxed)
                }))
                .child(caption(format!("Second {gain:+.1} dB")))
                .child(button(cx, "+", false, move |d| {
                    d.core
                        .state
                        .second_gain
                        .store(10f32.powf((gain + 1.).min(12.) / 20.).to_bits(), Relaxed)
                }))
                .child(button(
                    cx,
                    "Live split · FOH L / IEM R",
                    t.split.load(Relaxed),
                    |d| {
                        if d.core.channels >= 2 {
                            d.core.disconnect_second_output();
                            let t = &d.core.state;
                            t.set_split(!t.split.load(Relaxed));
                        }
                    },
                )),
        );
        if let Some(Ok(devices)) = &c.outputs
            && c.device.contains("Realtek")
            && let Some(pair) = devices
                .iter()
                .find(|v| v.name != c.device && v.name.contains("Realtek"))
        {
            let pair = pair.clone();
            panel = panel.child(button(
                cx,
                "Realtek speakers + headphones",
                false,
                move |d| {
                    if let Err(e) = d.core.switch_second_output(&d.bridge, pair.clone()) {
                        d.core.notice = e.to_string();
                    }
                },
            ));
        }
        let mut check = row().flex_wrap().child(caption("SOUND CHECK  −30 dBFS"));
        for v in [Test::Backing, Test::Click, Test::Cue, Test::Foh, Test::Iem] {
            if v.supported(c.channels, t.split.load(Relaxed)) {
                check = check.child(button(cx, v.label(), false, move |d| {
                    d.core.state.start_sound_check(v, d.core.channels)
                }));
            }
        }
        scroll(
            "out",
            panel.child(check.child(button(cx, "Stop", false, |d| {
                d.core.state.stop_sound_check()
            }))),
        )
    }
    fn options(&self, cx: &mut Context<Self>) -> Div {
        let c = &self.core;
        let s = c.settings;
        let mut panel = col()
            .child(title("Import audio"))
            .child(self.text_box(cx, 2, "Type or paste a YouTube link"))
            .child(
                row()
                    .flex_wrap()
                    .child(button(cx, "Prepare song", true, |d| {
                        if !d.core.busy {
                            match pipeline::parse_source(d.text.trim()) {
                                Ok(src) => {
                                    d.core.load(&d.bridge, src);
                                    d.field = 0;
                                    d.text.clear();
                                }
                                Err(e) => d.core.error = Some(e.to_string()),
                            }
                        }
                    }))
                    .child(button(cx, "Clear", false, |d| d.text.clear()))
                    .child(button(cx, "Local file", false, |d| d.browse()))
                    .child(button(cx, "Retry", false, |d| {
                        if !d.core.busy
                            && let Some(src) = d.core.source.clone()
                        {
                            d.core.load(&d.bridge, src);
                        }
                    })),
            )
            .child(title("Next import"));
        for (i, (l, a, b, v)) in [
            ("Format", "WAV", "FLAC", s.flac),
            ("Sample rate", "44.1 kHz", "48 kHz", s.rate == 48000),
            ("Bit depth", "16 bit", "24 bit", s.bits == 24),
            ("Count-in", "1 bar", "2 bars", s.bars == 2),
            ("Beat grid", "Detected", "Double time", s.double_time),
            ("Separation", "HTDemucs", "Fine-tuned", s.fine_tuned),
        ]
        .into_iter()
        .enumerate()
        {
            let mut r = row().child(caption(l).w(px(124.)));
            for (label, on) in [(a, false), (b, true)] {
                r = r.child(button(cx, label, v == on, move |d| {
                    let s = &mut d.core.settings;
                    match i {
                        0 => s.flac = on,
                        1 => s.rate = if on { 48000 } else { 44100 },
                        2 => s.bits = if on { 24 } else { 16 },
                        3 => s.bars = if on { 2 } else { 1 },
                        4 => s.double_time = on,
                        _ => s.fine_tuned = on,
                    }
                    if let Err(e) = write_settings("settings.json", s) {
                        d.core.error = Some(e.to_string());
                    }
                }));
            }
            panel = panel.child(r);
        }
        panel = panel.child(title("Activity"));
        if let Some(e) = &c.error {
            panel = panel.child(caption(e.clone()).text_color(rgb(RED)));
        }
        if let Some(p) = &c.export_path {
            panel = panel.child(caption(p.display().to_string()));
        }
        for line in c.log.iter().rev() {
            panel = panel.child(caption(line.clone()));
        }
        scroll("prefs", panel)
    }
}
fn scroll(id: &'static str, inner: Div) -> Div {
    div().min_h_0().child(
        div()
            .id(id)
            .h_full()
            .overflow_y_scroll()
            .child(inner.bg(rgb(PANEL)).p_3().rounded_lg()),
    )
}

impl Desk {
    fn change_grid(&mut self, op: impl FnOnce(&mut grid::GridEdit)) {
        if let Some(s) = self.core.state.session.load_full() {
            let draft = self.core.grid_edit.get_or_insert_with(|| {
                s.grid_correction
                    .as_ref()
                    .map(|g| g.edit.clone())
                    .unwrap_or_default()
            });
            op(draft);
        }
    }
    fn edit(&self, cx: &mut Context<Self>) -> Div {
        let Some(s) = self.core.state.session.load_full() else {
            return col().child(title("Open a session to edit timing"));
        };
        let now = self.core.time(&s);
        let refs = grid::reference(&s);
        let draft = self
            .core
            .grid_edit
            .clone()
            .or_else(|| s.grid_correction.as_ref().map(|g| g.edit.clone()))
            .unwrap_or_default();
        let closest = refs
            .iter()
            .enumerate()
            .filter(|(_, b)| b.bar >= 0)
            .min_by(|(i, _), (j, _)| {
                (draft.time(refs, *i) - now)
                    .abs()
                    .total_cmp(&(draft.time(refs, *j) - now).abs())
            })
            .map(|(i, _)| i);
        let anchors = draft.anchors.clone();
        let mut panel = col()
            .child(title("Beat grid"))
            .child(caption(
                "Seek in Arrange or use ← / →. Anchor the nearest beat to the playhead.",
            ))
            .child(
                row()
                    .flex_wrap()
                    .child(button(cx, "−10 ms", false, |d| {
                        d.change_grid(|g| g.shift_ms -= 10.)
                    }))
                    .child(button(cx, "−1", false, |d| {
                        d.change_grid(|g| g.shift_ms -= 1.)
                    }))
                    .child(caption(format!("{:+.0} ms", draft.shift_ms)))
                    .child(button(cx, "+1", false, |d| {
                        d.change_grid(|g| g.shift_ms += 1.)
                    }))
                    .child(button(cx, "+10 ms", false, |d| {
                        d.change_grid(|g| g.shift_ms += 10.)
                    }))
                    .child(button(cx, "Reset grid", false, |d| {
                        d.core.grid_edit = Some(Default::default())
                    }))
                    .child(button(cx, "Apply", true, move |d| {
                        if !d.core.busy
                            && let Some(s) = d.core.state.session.load_full()
                        {
                            let edit = draft.clone();
                            d.core.state.playing.store(false, Relaxed);
                            d.core
                                .task(&d.bridge, move |r| Event::Grid(grid::render(&s, edit, r)));
                        }
                    })),
            );
        for (idx, time) in anchors {
            panel = panel.child(
                row()
                    .child(button(
                        cx,
                        format!("Anchor {}   ·   {}", idx + 1, clock(time)),
                        false,
                        move |d| {
                            if let Some(s) = d.core.state.session.load_full() {
                                d.core.seek(&s, time);
                            }
                        },
                    ))
                    .child(button(cx, "Remove", false, move |d| {
                        d.change_grid(|g| {
                            g.anchors.remove(&idx);
                            if g.first_beat == Some(idx) {
                                g.first_beat = None;
                            }
                        })
                    })),
            );
        }
        if let Some(i) = closest {
            panel = panel.child(
                row()
                    .flex_wrap()
                    .child(caption(format!("Beat {}   {}", i + 1, clock(refs[i].time))))
                    .child(button(cx, "Anchor here", false, move |d| {
                        d.change_grid(|g| g.anchor(i, now))
                    }))
                    .child(button(cx, "First beat", false, move |d| {
                        d.change_grid(|g| g.first_beat = Some(i))
                    }))
                    .child(button(cx, "Remove anchor", false, move |d| {
                        d.change_grid(|g| {
                            g.anchors.remove(&i);
                            if g.first_beat == Some(i) {
                                g.first_beat = None;
                            }
                        })
                    })),
            );
        }
        panel = panel
            .child(title("Markers and voice cues"))
            .child(self.text_box(cx, 3, "Marker label…"))
            .child(
                row()
                    .child(button(cx, "Add at playhead", true, |d| d.marker(None, 0)))
                    .child(button(cx, "Clear", false, |d| d.text.clear())),
            );
        for (i, m) in s.markers.iter().enumerate() {
            let at = m.time;
            panel = panel.child(
                row()
                    .flex_wrap()
                    .child(button(cx, clock(at), false, move |d| {
                        if let Some(s) = d.core.state.session.load_full() {
                            d.core.seek(&s, at);
                        }
                    }))
                    .child(div().flex_1().child(m.label.clone()))
                    .child(button(cx, "Cue", m.cue, move |d| d.marker(Some(i), 1)))
                    .child(button(cx, "Rename", false, move |d| d.marker(Some(i), 2)))
                    .child(button(cx, "Move here", false, move |d| {
                        d.marker(Some(i), 3)
                    }))
                    .child(button(cx, "Delete", false, move |d| d.marker(Some(i), 4))),
            );
        }
        scroll("grid", panel)
    }
    fn marker(&mut self, index: Option<usize>, op: u8) {
        if self.core.busy {
            return;
        }
        let Some(s) = self.core.state.session.load_full() else {
            return;
        };
        let mut ms = s.markers.clone();
        let time = self.core.time(&s);
        if (op == 0 || op == 2) && self.text.trim().is_empty() {
            self.core.notice = "Enter a marker label first".into();
            return;
        }
        if let Some(i) = index {
            match op {
                1 => ms[i].cue = !ms[i].cue,
                2 => ms[i].label = std::mem::take(&mut self.text),
                3 => ms[i].time = time,
                _ => {
                    ms.remove(i);
                }
            }
        } else {
            ms.push(Marker {
                time,
                label: std::mem::take(&mut self.text),
                cue: false,
                drum_event: false,
            });
        }
        self.field = 0;
        self.core.update_markers(&self.bridge, s, ms);
    }
    fn notes(&self) -> Vec<Hit> {
        self.core
            .state
            .sequence
            .load()
            .as_deref()
            .cloned()
            .unwrap_or_default()
    }
    fn set_notes(&mut self, mut notes: Vec<Hit>) {
        self.history.push(self.notes());
        if self.history.len() > 64 {
            self.history.remove(0);
        }
        self.redo.clear();
        notes.sort_by_key(|h| h.at);
        self.core.state.sequence.store(Some(Arc::new(notes)));
    }
    fn roll(&self, cx: &mut Context<Self>) -> Div {
        let Some(s) = self.core.state.session.load_full() else {
            return col().child(title("Open a session or demo to edit MIDI"));
        };
        let beat_count = s.beats.len();
        if beat_count < 2 {
            return col().child(caption("No beat grid"));
        }
        let steps = beat_count * 4;
        let step = self.step.min((steps - 1) / 16);
        let at = |idx: usize| {
            if idx >= steps {
                return s.frames as u64;
            }
            let b = (idx / 4).min(beat_count - 1);
            let start = s.beats[b].time;
            let duration = s
                .beats
                .get(b + 1)
                .map_or_else(|| start - s.beats[b - 1].time, |v| v.time - start);
            ((start + duration * (idx % 4) as f64 * 0.25) * s.rate as f64).round() as u64
        };
        let cursor = self.core.state.cursor.load(Relaxed);
        let mut panel = col()
            .child(row().flex_wrap().child(title("Piano roll")).child(caption(
                "1/16   ·   Click to add or remove, right-click to apply velocity",
            )))
            .child(
                row()
                    .flex_wrap()
                    .child(button(cx, "‹", false, |d| {
                        d.step = d.step.saturating_sub(1)
                    }))
                    .child(caption(format!(
                        "Page {} / {}",
                        step + 1,
                        steps.div_ceil(16)
                    )))
                    .child(button(cx, "›", false, move |d| {
                        d.step = (step + 1).min((steps - 1) / 16)
                    }))
                    .child(button(cx, "Follow cursor", false, move |d| {
                        if let Some(s) = d.core.state.session.load_full() {
                            d.step = s
                                .beats
                                .partition_point(|b| b.time <= d.core.time(&s))
                                .saturating_sub(1)
                                / 4;
                        }
                    }))
                    .child(button(cx, "−", false, |d| {
                        d.velocity = d.velocity.saturating_sub(5).max(1)
                    }))
                    .child(caption(format!("Velocity {}", self.velocity)))
                    .child(button(cx, "+", false, |d| {
                        d.velocity = (d.velocity + 5).min(127)
                    }))
                    .child(button(cx, "Undo", false, |d| {
                        if let Some(n) = d.history.pop() {
                            d.redo.push(d.notes());
                            d.core.state.sequence.store(Some(Arc::new(n)));
                        }
                    }))
                    .child(button(cx, "Redo", false, |d| {
                        if let Some(n) = d.redo.pop() {
                            d.history.push(d.notes());
                            d.core.state.sequence.store(Some(Arc::new(n)));
                        }
                    })),
            );
        let notes = self.core.state.sequence.load();
        for (label, n) in PADS.into_iter().rev() {
            let mut lane = row().child(button(cx, label, false, move |d| d.hit(n)).w(px(80.)));
            for i in 0..16 {
                let idx = step * 16 + i;
                let pos = at(idx);
                let next = at(idx + 1);
                if idx >= steps || pos >= s.frames as u64 {
                    lane = lane.child(div().flex_1());
                    continue;
                }
                let hit = notes
                    .as_ref()
                    .and_then(|v| v.iter().find(|h| h.note == n && h.at == pos));
                let color = if hit.is_some() {
                    MINT
                } else if pos <= cursor && cursor < next {
                    0x47546b
                } else if i % 4 == 0 {
                    0x333f51
                } else {
                    LINE
                };
                lane = lane.child(
                    div()
                        .flex_1()
                        .bg(rgb(color))
                        .h(px(24.))
                        .rounded_sm()
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(GOLD)))
                        .text_size(px(10.))
                        .text_color(rgb(BG))
                        .child(hit.map_or(String::new(), |v| v.velocity.to_string()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |d, _, _, cx| {
                                d.step_note(pos, n, false);
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |d, _, _, cx| {
                                d.step_note(pos, n, true);
                                cx.notify();
                            }),
                        ),
                );
            }
            panel = panel.child(lane);
        }
        scroll(
            "roll",
            panel.child(
                row()
                    .flex_wrap()
                    .child(button(cx, "Save pattern", false, |d| {
                        if let Some(p) = rfd::FileDialog::new()
                            .set_file_name("Drums.json")
                            .save_file()
                        {
                            match std::fs::write(p, serde_json::to_vec(&d.notes()).unwrap()) {
                                Ok(()) => d.core.notice = "Pattern saved".into(),
                                Err(e) => d.core.error = Some(e.to_string()),
                            }
                        }
                    }))
                    .child(button(cx, "Open pattern", false, |d| {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Pattern", &["json"])
                            .pick_file()
                        {
                            let result = std::fs::read(p)
                                .ok()
                                .and_then(|b| serde_json::from_slice::<Vec<Hit>>(&b).ok());
                            if let Some(v) = result
                                && crate::sequence::valid(
                                    &v,
                                    d.core
                                        .state
                                        .session
                                        .load()
                                        .as_ref()
                                        .map_or(0, |s| s.frames as u64),
                                )
                            {
                                d.set_notes(v);
                            } else {
                                d.core.error = Some("Invalid pattern".into());
                            }
                        }
                    }))
                    .child(button(cx, "Clear", false, |d| d.set_notes(vec![])))
                    .child(caption("Included in saved .iem sessions")),
            ),
        )
    }
    fn step_note(&mut self, at: u64, note: u8, replace: bool) {
        let mut notes = self.notes();
        let len = notes.len();
        notes.retain(|h| h.note != note || h.at != at);
        if len == notes.len() || replace {
            notes.push(Hit {
                at,
                note,
                velocity: self.velocity,
            });
        }
        self.set_notes(notes);
    }
}
