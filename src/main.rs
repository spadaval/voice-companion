#![cfg_attr(all(not(test), target_os = "windows"), windows_subsystem = "windows")]
mod browser;
mod codex;
mod jobs;
mod lor;
mod page;
mod privacy;
mod project;
mod settings;
mod setup;
mod t3;
mod voice;
use gpui::{prelude::*, *};
use voice::{Action, Phase, State};

const MINT: u32 = 0x8ff2cd;
const CORAL: u32 = 0xff8d81;
const INK: u32 = 0x14191e;
struct Pill {
    approval: Option<jobs::Approval>,
    /// What LoRA read for the last answer. Clicking one opens it.
    links: Vec<jobs::Link>,
    page: Option<page::Page>,
    setup: async_channel::Sender<(u64, setup::Task)>,
    /// The number of the last task sent to `setup`.
    asked: u64,
    report: setup::Report,
    /// A sign-in is waiting in the browser.
    waiting: bool,
    state: State,
    send: async_channel::Sender<Action>,
    hint: Option<&'static str>,
}

fn icon(path: &'static str, color: u32) -> Svg {
    let svg_text = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"#
    );
    svg()
        .data(svg_text.as_bytes())
        .size(px(18.))
        .text_color(rgb(color))
}
const MIC: &str = "M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0z M5 11a7 7 0 0 0 14 0 M12 18v3";
const MUTED: &str = "M3 3l18 18 M9 5a3 3 0 0 1 6 1v4 M9 10v2a3 3 0 0 0 4 3 M5 11a7 7 0 0 0 11 6 M19 11l-.4 2 M12 18v3";
const VOLUME: &str = "M3 9h4l5-4v14l-5-4H3z M16 9q3 3 0 6 M19 6q6 6 0 12";
const SILENT: &str = "M3 9h4l5-4v14l-5-4H3z M16 10l5 5 M21 10l-5 5";
const PLAY: &str = "M6 4L19 12L6 20Z";
const INTERRUPT: &str = "M8 5v14 M9 5v14 M15 5v14 M16 5v14";
const RESET: &str = "M4 5v5h5 M4.5 10a8 8 0 1 1 .8 6";
const STOP: &str = "M6 6H18V18H6Z M8 8H16V16H8Z M10 10H14V14H10Z M12 11v2";
const X: &str = "M6 6l12 12 M18 6L6 18";
const SLIDERS: &str = "M4 7h9 M17 7h3 M15 5v4 M4 17h3 M11 17h9 M9 15v4";

impl Pill {
    fn button(
        &self,
        cx: &Context<Self>,
        hint: &'static str,
        path: &'static str,
        action: Option<Action>,
        color: u32,
    ) -> impl IntoElement {
        self.round(cx, hint, path, color, move |pill, window, cx| {
            pill.hint = None;
            if let Some(action) = action {
                pill.dispatch(action, window, cx);
            } else {
                cx.quit();
            }
        })
    }

    fn round(
        &self,
        cx: &Context<Self>,
        hint: &'static str,
        path: &'static str,
        color: u32,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        div()
            .id(hint)
            .size(px(36.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(if color == CORAL { 0x402728 } else { 0x252c33 }))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0x414952)))
            .on_hover(cx.listener(move |this, over, _, cx| {
                if *over {
                    this.hint = Some(hint)
                } else if this.hint == Some(hint) {
                    this.hint = None
                }
                cx.notify()
            }))
            .on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)))
            .child(icon(path, color))
    }

    fn dispatch(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(action, Action::Start) && self.state.active() {
            return;
        }
        let dispatched = self.send.try_send(action);
        if matches!(action, Action::Start | Action::Reset | Action::End) {
            self.links.clear();
            self.page = None;
            if let Some(prompt) = self.approval.take() {
                prompt.answer.close();
            }
            self.state.phase = if matches!(action, Action::End) {
                Phase::Ready
            } else {
                Phase::Connecting
            };
        }
        if dispatched.is_err() {
            self.state.phase = Phase::Failed;
            self.state.error = Some("Voice worker stopped");
            self.links.clear();
            if let Some(prompt) = self.approval.take() {
                prompt.answer.close();
            }
        }
        self.resize(window);
        cx.notify();
    }

    fn toggle_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hint = None;
        if self.page.take().is_none() {
            self.open_page();
        }
        self.resize(window);
        cx.notify();
    }

    fn resize(&self, window: &mut Window) {
        let height = if self.approval.is_some() {
            350.
        } else if self.page.is_some() {
            340.
        } else if !self.links.is_empty() {
            // The heading, then up to four rows before the list scrolls.
            58. + 50. + 44. * self.links.len().min(4) as f32
        } else {
            58.
        };
        let bounds = size(px(410.), px(height));
        if window.bounds().size != bounds {
            window.resize(bounds);
        }
    }

    fn render_links(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .rounded_xl()
            .bg(rgb(INK))
            .p_3()
            .gap_2()
            .text_color(rgb(0xf4f6fb))
            .text_size(px(12.))
            .line_height(px(16.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("What LoRA read"),
                    )
                    .child(
                        div()
                            .id("dismiss-links")
                            .px_2()
                            .rounded_md()
                            .bg(rgb(0x252c33))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0x414952)))
                            .child("Dismiss")
                            .on_click(cx.listener(|pill, _, window, cx| {
                                pill.links.clear();
                                pill.resize(window);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id("links")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .children(self.links.iter().enumerate().map(|(index, link)| {
                        let url = link.url.clone();
                        div()
                            .id(("link", index))
                            .flex_none()
                            .rounded_md()
                            .px_2()
                            .py(px(4.))
                            .bg(rgb(0x252c33))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(0x414952)))
                            .on_click(move |_, _, cx| cx.open_url(&url))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(MINT))
                                    .child(link.label.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_color(rgb(0xb0bcc6))
                                    .child(link.detail.clone()),
                            )
                    })),
            )
    }
}

impl Render for Pill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !window.is_window_hovered() {
            self.hint = None;
        }
        let state = self.state;
        let mic = state.controls.mic;
        let speaker = state.controls.speaker;
        let (title, subtitle, accent) = match state.phase {
            Phase::Ready => (
                "LoRA",
                if speaker {
                    "Audio goes to OpenAI"
                } else {
                    "Speaker muted"
                },
                MINT,
            ),
            Phase::Connecting => ("Connecting…", "Starting Live", 0xf6cd84),
            Phase::Failed => (
                state.error.unwrap_or("Voice unavailable"),
                "Audio goes to OpenAI",
                CORAL,
            ),
            Phase::LocalStopOnly => (
                "Local stop only",
                if mic { "Play to resume" } else { "Mic muted" },
                CORAL,
            ),
            Phase::Interrupted => (
                "Interrupted",
                if mic { "Listening" } else { "Mic muted" },
                MINT,
            ),
            Phase::Speaking if speaker => (
                "Speaking",
                if mic { "Mic on" } else { "Mic muted" },
                0xbab0ff,
            ),
            _ if !mic => (
                "Muted",
                if speaker { "Mic off" } else { "Both muted" },
                CORAL,
            ),
            Phase::Hearing => (
                "Hearing you",
                if speaker { "Live" } else { "Speaker off" },
                MINT,
            ),
            _ => (
                "Listening",
                if speaker { "Live" } else { "Speaker off" },
                MINT,
            ),
        };
        let subtitle = if self.approval.is_some() {
            "Review below"
        } else {
            subtitle
        };
        let status = if state.phase == Phase::Ready {
            "Ready"
        } else {
            title
        };
        let caption = format!("LoRA · {status} · {subtitle}");
        if window.window_title() != caption {
            window.set_window_title(&caption);
        }
        let shape = match state.phase {
            Phase::Speaking if speaker => [12, 22, 15, 26, 10],
            Phase::Hearing if mic => [14, 20, 28, 12, 18],
            Phase::Connecting => [5, 9, 14, 19, 24],
            _ if state.connected() && !mic => [4; 5],
            _ => [7, 16, 25, 15, 8],
        };
        let label = div()
            .flex()
            .gap(px(13.))
            .items_center()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .h_full()
            .cursor(CursorStyle::OpenHand)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .children(shape.map(|height| {
                        div()
                            .w(px(3.))
                            .h(px(height as f32))
                            .bg(rgb(accent))
                            .rounded_full()
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xf5f8fa))
                            .child(title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(rgb(if self.hint.is_some() { MINT } else { 0xb0bcc6 }))
                            .child(self.hint.unwrap_or(subtitle)),
                    ),
            );
        let buttons = div().flex().flex_none().gap(px(6.)).items_center();
        let mut buttons = if state.connected() {
            buttons
                .child(self.button(
                    cx,
                    if mic { "Mute mic" } else { "Unmute mic" },
                    if mic { MIC } else { MUTED },
                    Some(Action::Mic),
                    if mic { 0xf4f6fb } else { CORAL },
                ))
                .child(self.button(
                    cx,
                    if speaker {
                        "Mute speaker"
                    } else {
                        "Enable speaker"
                    },
                    if speaker { VOLUME } else { SILENT },
                    Some(Action::Speaker),
                    if speaker { 0xf4f6fb } else { CORAL },
                ))
                .child(if state.phase == Phase::LocalStopOnly {
                    self.button(cx, "Resume audio", PLAY, Some(Action::Resume), MINT)
                } else {
                    self.button(cx, "Interrupt", INTERRUPT, Some(Action::Interrupt), MINT)
                })
                .child(self.button(cx, "Reset · new chat", RESET, Some(Action::Reset), 0xf4f6fb))
                .child(self.button(cx, "End call", STOP, Some(Action::End), CORAL))
        } else if state.active() {
            buttons.child(self.button(cx, "Cancel call", X, Some(Action::End), CORAL))
        } else {
            buttons.child(
                div()
                    .id("start")
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .px(px(13.))
                    .h(px(36.))
                    .rounded_full()
                    .bg(rgb(MINT))
                    .hover(|s| s.bg(rgb(0xb3ffde)))
                    .text_color(rgb(INK))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.hint = None;
                        this.dispatch(Action::Start, window, cx)
                    }))
                    .child(icon(if mic { MIC } else { MUTED }, INK))
                    .child(if state.phase == Phase::Failed {
                        "Retry"
                    } else if !mic {
                        "Start muted"
                    } else {
                        "Start voice"
                    }),
            )
        };
        if !state.active() {
            buttons = buttons.child(self.round(
                cx,
                "Settings",
                SLIDERS,
                if self.page.is_some() { MINT } else { 0xf4f6fb },
                |pill, window, cx| pill.toggle_page(window, cx),
            ));
            buttons = buttons.child(self.button(cx, "Quit", X, None, 0xc7cfd6));
        }
        let bar = div()
            .w_full()
            .h(px(58.))
            .flex_none()
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(rgb(0x3a444c))
            .bg(rgb(INK))
            .pl(px(20.))
            .pr(px(10.))
            .child(label)
            .child(buttons);
        let mut layout = div().size_full().flex().flex_col().child(bar);
        if let Some(prompt) = &self.approval {
            let decision = |label: &'static str, allow: bool| {
                let answer = prompt.answer.clone();
                div()
                    .id(label)
                    .rounded_md()
                    .px_3()
                    .py_2()
                    .bg(rgb(if allow { MINT } else { CORAL }))
                    .text_color(rgb(INK))
                    .cursor_pointer()
                    .child(label)
                    .on_click(move |_, _, _| {
                        let _ = answer.try_send(allow);
                    })
            };
            layout = layout.child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .bg(rgb(INK))
                    .rounded_xl()
                    .p_3()
                    .gap_2()
                    .text_color(rgb(0xf4f6fb))
                    .text_sm()
                    .child("Allow this action once?")
                    .child(
                        div()
                            .id("details")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .text_size(px(13.))
                            .child(prompt.details.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(decision("Deny", false))
                            .child(decision("Allow once", true)),
                    ),
            );
        } else if let Some(page) = &self.page {
            layout = layout.child(self.render_page(page, cx));
        } else if !self.links.is_empty() {
            layout = layout.child(self.render_links(cx));
        }
        layout
    }
}
fn main() {
    let (send, actions) = async_channel::unbounded();
    let (states, updates) = async_channel::unbounded();
    let (ui, approvals) = async_channel::unbounded::<jobs::Approval>();
    let (links, read) = async_channel::unbounded::<Vec<jobs::Link>>();
    let (setup, tasks) = async_channel::unbounded();
    let (reports, checked) = async_channel::unbounded();
    let (found, devices) = async_channel::unbounded();
    let stop_setup = setup.clone();
    let worker = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("voice runtime")
            .block_on(voice::run(actions, states, ui, links, found))
    });
    // Signing in can take minutes. It must not hold up a call.
    let helper = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("setup runtime")
            .block_on(setup::run(tasks, reports))
    });
    let shutdown = send.clone();
    gpui_platform::application().run(move |cx| {
        let on_quit = send.clone();
        cx.on_app_quit(move |_| {
            on_quit.close();
            async {}
        })
        .detach();
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let mut bounds = Bounds::centered(None, size(px(410.), px(58.)), cx);
        if let Some(screen) = cx.active_display().or_else(|| cx.primary_display()) {
            let area = screen.visible_bounds();
            bounds.origin = point(
                area.center().x - bounds.size.width / 2.,
                area.origin.y + px(18.),
            );
        }
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            kind: WindowKind::PopUp,
            titlebar: None,
            focus: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            app_id: Some("dev.voice.companion".into()),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(move |cx: &mut Context<Pill>| {
                cx.spawn_in(window, async move |this, cx| {
                    while let Ok(state) = updates.recv().await {
                        if this
                            .update_in(cx, |pill, window, cx| {
                                if pill.state.connected() != state.connected()
                                    || pill.state.active() != state.active()
                                {
                                    pill.hint = None;
                                }
                                pill.state = state;
                                if !state.connected() {
                                    pill.links.clear();
                                    if let Some(prompt) = pill.approval.take() {
                                        prompt.answer.close();
                                    }
                                }
                                pill.resize(window);
                                cx.notify()
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                    let _ = this.update_in(cx, |pill, window, cx| {
                        pill.state.phase = Phase::Failed;
                        pill.state.error = Some("Voice worker stopped");
                        pill.links.clear();
                        if let Some(prompt) = pill.approval.take() {
                            prompt.answer.close();
                        }
                        pill.resize(window);
                        cx.notify();
                    });
                })
                .detach();
                cx.spawn_in(window, async move |this, cx| {
                    while let Ok(prompt) = approvals.recv().await {
                        let answer = prompt.answer.clone();
                        if answer.is_closed() {
                            continue;
                        }
                        if this
                            .update_in(cx, |pill, window, cx| {
                                if !pill.state.connected() || answer.is_closed() {
                                    prompt.answer.close();
                                    return;
                                }
                                pill.approval = Some(prompt);
                                pill.resize(window);
                                cx.notify()
                            })
                            .is_err()
                        {
                            return;
                        }
                        answer.closed().await;
                        if this
                            .update_in(cx, |pill, window, cx| {
                                if pill
                                    .approval
                                    .as_ref()
                                    .is_some_and(|prompt| prompt.answer.same_channel(&answer))
                                {
                                    pill.approval = None;
                                }
                                pill.resize(window);
                                cx.notify()
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                })
                .detach();
                cx.spawn_in(window, async move |this, cx| {
                    while let Ok(links) = read.recv().await {
                        let shown = this.update_in(cx, |pill, window, cx| {
                            if pill.state.connected() {
                                pill.links = links;
                                pill.resize(window);
                                cx.notify();
                            }
                        });
                        if shown.is_err() {
                            return;
                        }
                    }
                })
                .detach();
                cx.spawn_in(window, async move |this, cx| {
                    while let Ok((number, report)) = checked.recv().await {
                        let shown = this.update_in(cx, |pill, _, cx| {
                            pill.show_report(number, report);
                            cx.notify();
                        });
                        if shown.is_err() {
                            return;
                        }
                    }
                })
                .detach();
                cx.spawn_in(window, async move |this, cx| {
                    while let Ok(devices) = devices.recv().await {
                        let shown = this.update_in(cx, |pill, _, cx| {
                            if let Some(page) = &mut pill.page {
                                page.devices = Some(devices);
                                cx.notify();
                            }
                        });
                        if shown.is_err() {
                            return;
                        }
                    }
                })
                .detach();
                Pill {
                    approval: None,
                    links: vec![],
                    page: None,
                    setup,
                    asked: 0,
                    report: setup::Report::default(),
                    waiting: false,
                    send,
                    state: State::default(),
                    hint: None,
                }
            })
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                eprintln!("Cannot open the voice window: {error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    shutdown.close();
    // Ends a sign-in that is still waiting, which holds a local port.
    stop_setup.close();
    let _ = helper.join();
    if worker.join().is_err() {
        std::process::exit(1);
    }
}
