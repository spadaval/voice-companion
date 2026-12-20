#![cfg_attr(all(not(test), target_os = "windows"), windows_subsystem = "windows")]
mod browser;
mod codex;
mod jobs;
mod privacy;
mod project;
mod project_call;
mod t3;
mod voice;
use gpui::{prelude::*, *};
use std::sync::Arc;
use voice::{Action, Phase, State};

const MINT: u32 = 0x8ff2cd;
const CORAL: u32 = 0xff8d81;
const INK: u32 = 0x14191e;
struct Pill {
    approval: Option<jobs::Approval>,
    sources: Option<SourceCard>,
    source_error: bool,
    projects: bool,
    state: State,
    send: async_channel::Sender<Action>,
    hint: Option<&'static str>,
}

struct SourceCard {
    id: Arc<()>,
    sources: project_call::Sources,
    pending: bool,
    status: Option<&'static str>,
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
            .on_click(cx.listener(move |this, _, window, cx| {
                this.hint = None;
                if let Some(action) = action {
                    this.dispatch(action, window, cx);
                } else {
                    cx.quit();
                }
            }))
            .child(icon(path, color))
    }
    fn dispatch(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(action, Action::Start | Action::StartProject) && self.state.active() {
            return;
        }
        if matches!(action, Action::StartProject) && !self.projects {
            return;
        }
        let dispatched = self.send.try_send(action);
        if matches!(
            action,
            Action::Start | Action::StartProject | Action::Reset | Action::End
        ) {
            self.clear_sources();
            self.source_error = false;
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
            self.clear_sources();
            if let Some(prompt) = self.approval.take() {
                prompt.answer.close();
            }
        }
        self.resize(window);
        cx.notify();
    }

    fn clear_sources(&mut self) {
        if let Some(card) = self.sources.take() {
            card.sources.open.close();
            card.sources.opened.close();
        }
    }

    fn sources_live(&self) -> bool {
        self.state.project
            && self.state.connected()
            && self.approval.is_none()
            && self.sources.as_ref().is_some_and(|card| {
                !card.sources.open.is_closed() && !card.sources.opened.is_closed()
            })
    }

    fn resize(&self, window: &mut Window) {
        let width = if self.projects && !self.state.active() {
            584.
        } else {
            410.
        };
        let height = if self.approval.is_some() {
            350.
        } else if self.sources_live() {
            if self.sources.as_ref().unwrap().sources.receipt.is_some() {
                186.
            } else {
                320.
            }
        } else {
            58.
        };
        let bounds = size(px(width), px(height));
        if window.bounds().size != bounds {
            window.resize(bounds);
        }
    }

    fn open_source(
        &mut self,
        id: &Arc<()>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sources_live() {
            self.clear_sources();
            self.resize(window);
            cx.notify();
            return;
        }
        let card = self.sources.as_mut().unwrap();
        if !Arc::ptr_eq(&card.id, id)
            || card.sources.receipt.is_some()
            || card.pending
            || index >= card.sources.entries.len()
        {
            return;
        }
        if card.sources.open.try_send(index).is_err() {
            self.clear_sources();
            self.resize(window);
        } else {
            card.pending = true;
            card.status = Some("Checking source…");
            self.source_error = false;
        }
        cx.notify();
    }

    fn show_sources(
        &mut self,
        sources: project_call::Sources,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .approval
            .as_ref()
            .is_some_and(|prompt| prompt.answer.is_closed())
        {
            self.approval = None;
        }
        if !self.state.project
            || !self.state.connected()
            || self.approval.is_some()
            || sources.open.is_closed()
            || sources.opened.is_closed()
        {
            sources.open.close();
            sources.opened.close();
            return;
        }
        self.clear_sources();
        let id = Arc::new(());
        let open = sources.open.clone();
        let opened = sources.opened.clone();
        self.sources = Some(SourceCard {
            id: id.clone(),
            sources,
            pending: false,
            status: None,
        });
        self.source_error = false;
        self.resize(window);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let response = {
                    let closed = open.closed();
                    let response = opened.recv();
                    futures_util::pin_mut!(closed, response);
                    match futures_util::future::select(closed, response).await {
                        futures_util::future::Either::Left(_) => opened.try_recv().ok(),
                        futures_util::future::Either::Right((result, _)) => result.ok(),
                    }
                };
                let keep = this.update_in(cx, |pill, window, cx| {
                    // An older answer cannot open a URL or clear its replacement.
                    if !pill
                        .sources
                        .as_ref()
                        .is_some_and(|card| Arc::ptr_eq(&card.id, &id))
                    {
                        return false;
                    }
                    if response.is_none() || !pill.sources_live() {
                        let failed = matches!(response, Some(Err(())))
                            && pill.sources.as_ref().is_some_and(|card| card.pending);
                        pill.clear_sources();
                        pill.source_error |= failed;
                        pill.resize(window);
                        cx.notify();
                        return false;
                    }
                    let card = pill.sources.as_mut().unwrap();
                    if card.pending {
                        card.pending = false;
                        match response {
                            Some(Ok(url)) => {
                                card.status = None;
                                pill.source_error = false;
                                cx.open_url(&url);
                            }
                            Some(Err(())) => {
                                card.status = Some("Source unavailable · Try again");
                                pill.source_error = true;
                            }
                            None => unreachable!(),
                        }
                        cx.notify();
                    }
                    true
                });
                if !matches!(keep, Ok(true)) {
                    open.close();
                    opened.close();
                    return;
                }
            }
        })
        .detach();
    }
}

impl Render for Pill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.sources.is_some() && !self.sources_live() {
            self.resize(window);
        }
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
                    "Audio to OpenAI · Mic off"
                } else {
                    "Audio to OpenAI · Muted"
                },
                MINT,
            ),
            Phase::Connecting => ("Connecting…", "Starting Live", 0xf6cd84),
            Phase::Failed => (
                state.error.unwrap_or("Voice unavailable"),
                if state.project {
                    "Retry with Projects voice"
                } else {
                    "Audio to OpenAI · Retry"
                },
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
        } else if self.source_error && state.connected() {
            "Source unavailable · Ask again"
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
                            .child(if state.active() {
                                self.hint.unwrap_or(subtitle)
                            } else {
                                subtitle
                            }),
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
                    .child(if state.phase == Phase::Failed && !state.project {
                        "Retry"
                    } else if !mic {
                        "Start muted"
                    } else {
                        "Start voice"
                    }),
            )
        };
        if !state.active() {
            if self.projects {
                buttons = buttons.child(
                    div()
                        .id("start-project-voice")
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .px(px(10.))
                        .h(px(36.))
                        .rounded_full()
                        .bg(rgb(0x252c33))
                        .hover(|s| s.bg(rgb(0x414952)))
                        .text_color(rgb(0xf4f6fb))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.hint = None;
                            this.dispatch(Action::StartProject, window, cx)
                        }))
                        .child(icon(if mic { MIC } else { MUTED }, MINT))
                        .child("Projects voice"),
                );
            }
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
        } else if let Some(card) = self
            .sources
            .as_ref()
            .filter(|card| self.sources_live() && card.sources.receipt.is_some())
        {
            let outcome = card.sources.receipt.unwrap();
            let id = card.id.clone();
            layout = layout.child(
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
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(card.sources.name.clone()),
                            )
                            .child(
                                div()
                                    .id("dismiss-project-receipt")
                                    .flex_none()
                                    .px_2()
                                    .py(px(2.))
                                    .rounded_md()
                                    .bg(rgb(0x252c33))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0x414952)))
                                    .child("Dismiss")
                                    .on_click(cx.listener(move |pill, _, window, cx| {
                                        if pill
                                            .sources
                                            .as_ref()
                                            .is_some_and(|card| Arc::ptr_eq(&card.id, &id))
                                        {
                                            pill.clear_sources();
                                            pill.resize(window);
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(MINT))
                            .child(outcome.heading()),
                    )
                    .child(div().text_color(rgb(0xb0bcc6)).child(outcome.detail())),
            );
        } else if let Some(card) = self.sources.as_ref().filter(|_| self.sources_live()) {
            let revision = card
                .sources
                .entries
                .first()
                .map(|entry| entry.commit.chars().take(8).collect::<String>())
                .unwrap_or_default();
            layout = layout.child(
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
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{} · {}", card.sources.name, revision)),
                    )
                    .child(
                        div()
                            .id("project-sources")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .children(card.sources.entries.iter().enumerate().map(
                                |(index, entry)| {
                                    let id = card.id.clone();
                                    let label = match entry.kind.as_str() {
                                        "standing" => "Standing",
                                        "decision" => "Decision",
                                        "evidence" => "Evidence",
                                        "next" => "Next step",
                                        _ => "Source",
                                    };
                                    div()
                                        .id(("project-source", index))
                                        .flex_none()
                                        .rounded_md()
                                        .px_2()
                                        .py(px(2.))
                                        .bg(rgb(0x252c33))
                                        .text_color(rgb(if card.pending { 0xb0bcc6 } else { MINT }))
                                        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                                        .child(
                                            div()
                                                .id(("project-source-path", index))
                                                .overflow_x_scroll()
                                                .whitespace_nowrap()
                                                .text_color(rgb(0xb0bcc6))
                                                .child(format!("{}:{}", entry.path, entry.line)),
                                        )
                                        .when(!card.pending, |row| {
                                            row.cursor_pointer()
                                                .hover(|s| s.bg(rgb(0x414952)))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.open_source(&id, index, window, cx);
                                                    },
                                                ))
                                        })
                                },
                            )),
                    )
                    .child(
                        div()
                            .text_color(rgb(0xb0bcc6))
                            .child(card.status.unwrap_or("Click a source to open it")),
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
    let (sources, citations) = async_channel::unbounded::<project_call::Sources>();
    let projects = std::env::var_os("COMPANION_PROJECTS").is_some();
    let worker = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("voice runtime")
            .block_on(voice::run(actions, states, ui, sources))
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
        let width = if projects { 584. } else { 410. };
        let mut bounds = Bounds::centered(None, size(px(width), px(58.)), cx);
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
                                    pill.source_error = false;
                                    if let Some(prompt) = pill.approval.take() {
                                        prompt.answer.close();
                                    }
                                }
                                if !state.project || !state.connected() {
                                    pill.clear_sources();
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
                        pill.clear_sources();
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
                                pill.clear_sources();
                                pill.source_error = false;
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
                    while let Ok(sources) = citations.recv().await {
                        if this
                            .update_in(cx, |pill, window, cx| {
                                pill.show_sources(sources, window, cx);
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                    let _ = this.update_in(cx, |pill, window, cx| {
                        pill.clear_sources();
                        pill.resize(window);
                        cx.notify();
                    });
                })
                .detach();
                Pill {
                    approval: None,
                    sources: None,
                    source_error: false,
                    projects,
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
