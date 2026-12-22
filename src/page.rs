//! The settings page under the pill. Every change is saved as it is made and
//! applies to the next call.
use crate::{
    CORAL, INK, MINT, Pill,
    settings::{Settings, server_address},
    setup::{Report, Status, Task},
};
use gpui::{prelude::*, *};

const QUIET: u32 = 0xb0bcc6;
const FAINT: u32 = 0x252c33;

pub struct Page {
    pub settings: Settings,
    pub report: Report,
    /// A sign-in is waiting in the browser.
    pub waiting: bool,
    pub notice: Option<&'static str>,
}

impl Page {
    pub fn open() -> Self {
        // An unreadable file is shown, never replaced: it may be a typing mistake.
        let (settings, notice) = match Settings::load() {
            Ok(settings) => (Some(settings), None),
            Err(_) => (
                None,
                Some("The settings file can't be read. Open it to fix it."),
            ),
        };
        Self {
            settings: settings.unwrap_or_default(),
            report: Report::default(),
            waiting: false,
            notice,
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Settings)) {
        // Start from the file, so an edit made in it since is kept.
        let saved = Settings::load().and_then(|mut settings| {
            change(&mut settings);
            settings.save()?;
            Ok(settings)
        });
        match saved {
            Ok(settings) => {
                self.settings = settings;
                self.notice = None;
            }
            Err(_) => self.notice = Some("Couldn't save. Open the settings file to check it."),
        }
    }
}

/// The next choice after `current`: each device in turn, then the system default.
fn next_device(current: Option<&str>, devices: &[String]) -> Option<String> {
    let after = match current {
        None => 0,
        Some(name) => devices.iter().position(|d| d == name)? + 1,
    };
    devices.get(after).cloned()
}

fn row(name: &'static str, value: String, color: u32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .h(px(30.))
        .child(
            div()
                .w(px(92.))
                .flex_none()
                .text_color(rgb(QUIET))
                .child(name),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(rgb(color))
                .child(value),
        )
}

impl Pill {
    fn choice(
        &self,
        cx: &Context<Self>,
        id: &'static str,
        label: &'static str,
        act: impl Fn(&mut Pill, &mut Context<Pill>) + 'static,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .flex_none()
            .px_2()
            .py(px(3.))
            .rounded_md()
            .bg(rgb(FAINT))
            .text_color(rgb(0xf4f6fb))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0x414952)))
            .child(label)
            .on_click(cx.listener(move |pill, _, _, cx| {
                act(pill, cx);
                cx.notify();
            }))
    }

    fn set_up(&mut self, task: Task) {
        if let Some(page) = &mut self.page {
            page.waiting = task != Task::Check;
        }
        let _ = self.setup.try_send(task);
    }

    pub fn render_page(&self, page: &Page, cx: &Context<Self>) -> impl IntoElement {
        let settings = &page.settings;
        let report = &page.report;
        let device = |name: &Option<String>, known: &[String]| match name {
            None => ("System default".to_owned(), 0xf4f6fb),
            Some(name) if known.is_empty() || known.contains(name) => (name.clone(), 0xf4f6fb),
            Some(name) => (format!("Unplugged: {name}"), CORAL),
        };
        let microphone = device(&settings.microphone, &report.microphones);
        let speaker = device(&settings.speaker, &report.speakers);
        let status = |status: Status, missing: &'static str| match status {
            Status::Checking => ("Checking…", QUIET),
            Status::Connected => ("Connected", MINT),
            Status::SignedOut => ("Signed out", CORAL),
            Status::Missing => (missing, CORAL),
        };
        let codex = status(report.codex, "Codex CLI not found");
        let t3 = status(report.t3, "Not connected");
        let lor = status(report.lor, "No answer");
        let home = settings.server.clone();
        let (home_text, home_color) = match &home {
            Some(server) => (server.clone(), 0xf4f6fb),
            None => ("Copy T3 Code's address first".into(), QUIET),
        };
        let footer = if page.waiting {
            "Finish signing in in your browser."
        } else {
            page.notice.unwrap_or("Changes apply to your next call.")
        };
        div()
            .id("settings")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .rounded_xl()
            .bg(rgb(INK))
            .p_3()
            .text_color(rgb(0xf4f6fb))
            .text_size(px(12.))
            .line_height(px(16.))
            .child(
                row("Microphone", microphone.0, microphone.1).child(self.choice(
                    cx,
                    "microphone",
                    "Change",
                    |pill, _| {
                        if let Some(page) = &mut pill.page {
                            let next = next_device(
                                page.settings.microphone.as_deref(),
                                &page.report.microphones,
                            );
                            page.change(|s| s.microphone = next);
                        }
                    },
                )),
            )
            .child(row("Speaker", speaker.0, speaker.1).child(self.choice(
                cx,
                "speaker",
                "Change",
                |pill, _| {
                    if let Some(page) = &mut pill.page {
                        let next =
                            next_device(page.settings.speaker.as_deref(), &page.report.speakers);
                        page.change(|s| s.speaker = next);
                    }
                },
            )))
            .child(
                row(
                    "Browser",
                    if settings.browser {
                        format!("On, through port {}", settings.browser_port)
                    } else {
                        "Off".into()
                    },
                    if settings.browser { MINT } else { QUIET },
                )
                .child(self.choice(
                    cx,
                    "browser",
                    if settings.browser {
                        "Turn off"
                    } else {
                        "Turn on"
                    },
                    |pill, _| {
                        if let Some(page) = &mut pill.page {
                            page.change(|s| s.browser = !s.browser);
                        }
                    },
                )),
            )
            .child(row("ChatGPT", codex.0.into(), codex.1).when(
                report.codex == Status::SignedOut,
                |row| {
                    row.child(self.choice(cx, "sign-in", "Sign in", |pill, _| {
                        pill.set_up(Task::SignIn);
                    }))
                },
            ))
            .child(row("Home server", home_text, home_color).child(self.choice(
                cx,
                "paste",
                "Paste",
                |pill, cx| {
                    let pasted = cx.read_from_clipboard().and_then(|item| item.text());
                    let Some(page) = &mut pill.page else { return };
                    match server_address(&pasted.unwrap_or_default()) {
                        Ok(address) => {
                            page.change(|s| s.server = Some(address));
                            page.report.t3 = Status::Checking;
                            page.report.lor = Status::Checking;
                            pill.set_up(Task::Check);
                        }
                        Err(_) => page.notice = Some("The clipboard doesn't hold an address."),
                    }
                },
            )))
            .child(row("T3 Code", t3.0.into(), t3.1).when(
                home.is_some() && matches!(report.t3, Status::SignedOut | Status::Missing),
                |row| {
                    row.child(self.choice(cx, "connect", "Connect", |pill, _| {
                        pill.set_up(Task::ConnectT3);
                    }))
                },
            ))
            .child(row("Life on Rails", lor.0.into(), lor.1))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .pt_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(rgb(QUIET))
                            .child(footer),
                    )
                    .child(self.choice(cx, "check-again", "Check again", |pill, _| {
                        pill.set_up(Task::Check);
                    }))
                    .child(self.choice(cx, "file", "Open file", |pill, cx| {
                        let Some(page) = &mut pill.page else { return };
                        let ready = Settings::path()
                            .ok()
                            .filter(|path| path.exists() || page.settings.save().is_ok());
                        match ready {
                            Some(path) => cx.open_with_system(&path),
                            None => page.notice = Some("There is no settings folder."),
                        }
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: gpui has a `test` attribute of its own.
    use super::next_device;

    #[test]
    fn device_choices_cycle_and_come_back_to_the_default() {
        let devices = ["Desk".to_owned(), "Headset".to_owned()];
        let first = next_device(None, &devices);
        assert_eq!(first.as_deref(), Some("Desk"));
        let second = next_device(first.as_deref(), &devices);
        assert_eq!(second.as_deref(), Some("Headset"));
        assert_eq!(next_device(second.as_deref(), &devices), None);
        // A device that was unplugged returns to the default.
        assert_eq!(next_device(Some("Gone"), &devices), None);
        assert_eq!(next_device(None, &[]), None);
    }
}
