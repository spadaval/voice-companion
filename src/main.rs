#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod browser;
mod codex;
mod jobs;
mod privacy;
mod t3;
mod voice;
use gpui::{prelude::*, *};
use voice::{Action, Phase, State};

const MINT: u32 = 0x8ff2cd;
const CORAL: u32 = 0xff8d81;
const INK: u32 = 0x14191e;
struct Pill {
    approval: Option<jobs::Approval>,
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

impl Pill {
    fn button(
        &self,
        cx: &Context<Self>,
        hint: &'static str,
        path: &'static str,
        action: Option<Action>,
        color: u32,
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
            .on_click(cx.listener(move |this, _, _, cx| {
                this.hint = None;
                if let Some(action) = action {
                    this.dispatch(action, cx);
                } else {
                    cx.quit();
                }
            }))
            .child(icon(path, color))
    }
    fn dispatch(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.send.try_send(action).is_err() {
            self.state.phase = Phase::Failed;
            self.state.error = Some("Voice worker stopped");
        }
        cx.notify();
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
                    "Mic off · Audio to OpenAI"
                } else {
                    "Muted · Audio to OpenAI"
                },
                MINT,
            ),
            Phase::Connecting => ("Connecting…", "Starting Live", 0xf6cd84),
            Phase::Failed => (
                "Voice unavailable",
                state.error.unwrap_or("Try again"),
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
        let buttons = div().flex().gap(px(6.)).items_center();
        let buttons = if state.connected() {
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
            buttons
                .child(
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
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.hint = None;
                            this.dispatch(Action::Start, cx)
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
                .child(self.button(cx, "Quit", X, None, 0xc7cfd6))
        };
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
        }
        layout
    }
}
fn main() {
    let (send, actions) = async_channel::unbounded();
    let (states, updates) = async_channel::unbounded();
    let (ui, approvals) = async_channel::unbounded::<jobs::Approval>();
    let worker = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("voice runtime")
            .block_on(voice::run(actions, states, ui))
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
                cx.spawn(async move |this, cx| {
                    while let Ok(state) = updates.recv().await {
                        if this
                            .update(cx, |pill, cx| {
                                if pill.state.connected() != state.connected()
                                    || pill.state.active() != state.active()
                                {
                                    pill.hint = None;
                                }
                                pill.state = state;
                                cx.notify()
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                    let _ = this.update(cx, |pill, cx| {
                        pill.state.phase = Phase::Failed;
                        pill.state.error = Some("Voice worker stopped");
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
                                window.resize(size(px(410.), px(350.)));
                                pill.approval = Some(prompt);
                                cx.notify()
                            })
                            .is_err()
                        {
                            return;
                        }
                        answer.closed().await;
                        if this
                            .update_in(cx, |pill, window, cx| {
                                window.resize(size(px(410.), px(58.)));
                                pill.approval = None;
                                cx.notify()
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                })
                .detach();
                Pill {
                    approval: None,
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
    if worker.join().is_err() {
        std::process::exit(1);
    }
}
