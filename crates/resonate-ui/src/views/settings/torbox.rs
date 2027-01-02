use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use gpui::{
    App, Context, Div, Entity, ParentElement as _, Stateful, Styled as _, Task, UpdateGlobal as _,
    Window, div,
};

use crate::{
    Notice, ResonateApp, Setting, TorboxCode, TorboxLinked, TorboxRefusal,
    icons::Icon,
    views::{
        field::Field,
        kit,
        root::RootView,
        settings::{Rows, action, note},
    },
    words,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum TorboxShown {
    #[default]
    Idle,
    Asking,
    Waiting(TorboxCode),
}

pub(crate) struct LinkingTorbox {
    pub(crate) shown: TorboxShown,
    pub(crate) by_key: bool,
    stopped: Arc<AtomicBool>,
    task: Task<()>,
}

impl Default for LinkingTorbox {
    fn default() -> Self {
        Self {
            shown: TorboxShown::Idle,
            by_key: false,
            stopped: Arc::new(AtomicBool::new(false)),
            task: Task::ready(()),
        }
    }
}

fn refused(refusal: TorboxRefusal) -> &'static str {
    match refusal {
        TorboxRefusal::Unreached => words::settings_torbox::torbox_could_not_be_reached(),
        TorboxRefusal::Refused => words::settings_torbox::torbox_refused_the_link(),
        TorboxRefusal::Lapsed => words::settings_torbox::the_code_lapsed(),
        TorboxRefusal::Failed => words::settings_torbox::torbox_answered_something_unread(),
    }
}

impl RootView {
    fn torbox_field(&self, cx: &App) -> Entity<Field> {
        self.settings_fields.read(cx).torbox.clone()
    }

    fn keep_the_torbox_key(&mut self, given: String, cx: &mut Context<Self>) {
        self.torbox_field(cx)
            .update(cx, |field, cx| field.hold(given.clone(), cx));
        ResonateApp::update_global(cx, |global, _| global.online.torbox_key = given.clone());

        self.store(&Setting::TorboxKey(given), cx);
    }

    pub(crate) fn torbox_key_given(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let given = self.torbox_field(cx).read(cx).text().trim().to_owned();
        let said = if given.is_empty() {
            words::settings_torbox::key_removed()
        } else {
            words::settings_torbox::key_kept()
        };

        self.keep_the_torbox_key(given, cx);
        self.report(Notice::Done(said.to_owned()), cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn give_what_is_typed_of_the_torbox_key(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let field = self.torbox_field(cx);
        let field = field.read(cx);
        let typed_apart = field.is_focused(window)
            && field.text().trim() != cx.global::<ResonateApp>().online.torbox_key;

        if typed_apart {
            self.torbox_key_given(window, cx);
        }
        typed_apart
    }

    pub(super) fn put_back_the_torbox_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stored = cx.global::<ResonateApp>().online.torbox_key.clone();
        let field = self.torbox_field(cx);

        if field.read(cx).is_focused(window) {
            field.update(cx, |field, cx| field.hold(stored, cx));
        }
    }

    pub(crate) fn forget_the_torbox_key(&mut self, cx: &mut Context<Self>) {
        self.stop_linking_torbox(cx);
        self.keep_the_torbox_key(String::new(), cx);
    }

    fn torbox_can_be_linked(cx: &App) -> bool {
        let app = cx.global::<ResonateApp>();
        app.signs_in_to_torbox.is_some() && app.online.enabled
    }

    fn link_torbox(&mut self, cx: &mut Context<Self>) {
        let app = cx.global::<ResonateApp>();
        let Some(signs_in) = app
            .signs_in_to_torbox
            .clone()
            .filter(|_| app.online.enabled)
        else {
            self.report(
                Notice::Trouble(words::settings_torbox::offline().to_owned()),
                cx,
            );
            return;
        };

        let stopped = Arc::new(AtomicBool::new(false));

        self.settings_pane.update(cx, |pane, _| {
            let linking = &mut pane.accounts.torbox;

            linking.stopped.store(true, Ordering::SeqCst);
            linking.stopped = Arc::clone(&stopped);
            linking.shown = TorboxShown::Asking;
        });
        cx.notify();

        let task = cx.spawn(async move |this, cx| {
            let asking = Arc::clone(&signs_in);
            let begun = cx
                .background_executor()
                .spawn(async move { asking.begun() })
                .await;
            let code = match begun {
                Ok(code) => code,

                Err(refusal) => {
                    let told = this.update(cx, |this, cx| {
                        this.torbox_linked(TorboxLinked::Refused(refusal), cx);
                    });
                    let _ = told;

                    return;
                }
            };

            let page = code.page.clone();
            let awaited = code.code.clone();
            let waiting = this.update(cx, |this, cx| {
                this.settings_pane.update(cx, |pane, _| {
                    pane.accounts.torbox.shown = TorboxShown::Waiting(code);
                });
                cx.open_url(&page);
                cx.notify();
            });

            if waiting.is_err() {
                return;
            }

            let answered = cx
                .background_executor()
                .spawn(async move { signs_in.linked(&awaited, &stopped) })
                .await;
            let told = this.update(cx, |this, cx| this.torbox_linked(answered, cx));
            let _ = told;
        });

        self.settings_pane
            .update(cx, |pane, _| pane.accounts.torbox.task = task);
    }

    fn torbox_linked(&mut self, answered: TorboxLinked, cx: &mut Context<Self>) {
        self.settings_pane.update(cx, |pane, _| {
            pane.accounts.torbox.shown = TorboxShown::Idle;
        });

        match answered {
            TorboxLinked::Linked { key } => {
                self.settings_pane
                    .update(cx, |pane, _| pane.accounts.torbox.by_key = false);
                self.keep_the_torbox_key(key, cx);
                self.report(
                    Notice::Done(words::settings_torbox::torbox_linked().to_owned()),
                    cx,
                );
            }

            TorboxLinked::Stopped => {}

            TorboxLinked::Refused(refusal) => {
                self.report(Notice::Trouble(refused(refusal).to_owned()), cx);
            }
        }

        cx.notify();
    }

    fn stop_linking_torbox(&mut self, cx: &mut Context<Self>) {
        self.settings_pane.update(cx, |pane, _| {
            let linking = &mut pane.accounts.torbox;

            linking.stopped.store(true, Ordering::SeqCst);
            linking.shown = TorboxShown::Idle;
            linking.task = Task::ready(());
        });
        cx.notify();
    }

    fn use_a_torbox_key(&mut self, by_key: bool, cx: &mut Context<Self>) {
        if by_key {
            self.stop_linking_torbox(cx);
        }
        self.settings_pane
            .update(cx, |pane, _| pane.accounts.torbox.by_key = by_key);
        cx.notify();
    }

    fn torbox_key_row(&mut self, cx: &mut Context<Self>) -> Div {
        let linkable = cx.global::<ResonateApp>().signs_in_to_torbox.is_some();
        let key = kit::field(
            words::settings_torbox::api_key(),
            self.text_field(
                "torbox-key",
                &self.torbox_field(cx),
                |this, window, cx| this.leave_the_account(window, cx),
                cx,
            ),
        );
        let body = div().flex().flex_col().gap_2().child(key);

        if !linkable {
            return body;
        }
        body.child(kit::action_row().child(action(
            "torbox-link-instead",
            words::settings_torbox::link_through_the_website_instead(),
            Icon::Link,
            false,
            |this, _, cx| this.use_a_torbox_key(false, cx),
            self,
            cx,
        )))
    }

    fn torbox_link_row(&self, cx: &mut Context<Self>) -> Div {
        let linked = !cx.global::<ResonateApp>().online.torbox_key.is_empty();
        let shown = self.settings_pane.read(cx).accounts.torbox.shown.clone();

        match shown {
            TorboxShown::Idle => {
                let label = if linked {
                    words::settings_torbox::link_again()
                } else {
                    words::settings_torbox::link_torbox()
                };
                let said = if linked {
                    words::settings_torbox::torbox_is_linked()
                } else {
                    words::settings_torbox::link_note()
                };

                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        kit::action_row()
                            .child(action(
                                "torbox-link",
                                label,
                                Icon::Link,
                                !Self::torbox_can_be_linked(cx),
                                |this, _, cx| this.link_torbox(cx),
                                self,
                                cx,
                            ))
                            .child(self.torbox_by_key_button(cx)),
                    )
                    .child(note(said))
            }

            TorboxShown::Asking => kit::action_row()
                .child(action(
                    "torbox-link",
                    words::settings_torbox::asking_torbox(),
                    Icon::Link,
                    true,
                    |_, _, _| {},
                    self,
                    cx,
                ))
                .child(self.stop_linking_button(cx)),

            TorboxShown::Waiting(code) => {
                let page = code.page.clone();

                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(kit::field(
                        words::settings_torbox::code(),
                        kit::figure(code.code.clone()),
                    ))
                    .child(
                        kit::action_row()
                            .child(action(
                                "torbox-open-page",
                                words::settings_torbox::open_torbox_again(),
                                Icon::Globe,
                                false,
                                move |_, _, cx| cx.open_url(&page),
                                self,
                                cx,
                            ))
                            .child(self.stop_linking_button(cx)),
                    )
                    .child(note(
                        words::settings_torbox::ApproveTheCode {
                            address: code.address.clone(),
                            code: code.code.clone(),
                            minutes: code.lasts.as_secs().div_ceil(60),
                        }
                        .said(),
                    ))
            }
        }
    }

    fn torbox_by_key_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        action(
            "torbox-by-key",
            words::settings_torbox::or_use_an_api_key(),
            Icon::Keyboard,
            false,
            |this, _, cx| this.use_a_torbox_key(true, cx),
            self,
            cx,
        )
    }

    fn stop_linking_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        action(
            "torbox-stop-link",
            words::settings_torbox::stop(),
            Icon::Stop,
            false,
            |this, _, cx| this.stop_linking_torbox(cx),
            self,
            cx,
        )
    }

    pub(super) fn torbox_group(&mut self, cx: &mut Context<Self>) -> Rows {
        let linkable = cx.global::<ResonateApp>().signs_in_to_torbox.is_some();
        let by_key = !linkable || self.settings_pane.read(cx).accounts.torbox.by_key;
        let body = if by_key {
            self.torbox_key_row(cx)
        } else {
            self.torbox_link_row(cx)
        };

        kit::rows()
            .child(body)
            .note(words::settings_torbox::torbox_note())
    }
}
