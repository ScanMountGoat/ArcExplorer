use std::sync::Arc;

use gpui_kit::{
    AppContext, BorrowAppContext, Context, Entity, EventEmitter, Image, IntoElement, ParentElement,
    Render, SharedString, Styled, Window,
    base::{
        input::{InputBaseState, InputMode, InputState},
        v_flex,
    },
    component::{
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
    },
    div, px,
};

use crate::{
    app::{TEXT_SIZE, styled_input, titlebar},
    preferences::ApplicationPreferences,
};

pub struct ConnectToArcInfo {
    pub ip_address: SharedString,
}

pub struct ConnectToArcWindow {
    ip_input: Entity<InputBaseState<InputMode>>,
    logo: Arc<Image>,
    remember_ip: bool,
}

impl EventEmitter<ConnectToArcInfo> for ConnectToArcWindow {}

impl ConnectToArcWindow {
    pub fn new(logo: Arc<Image>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // TODO: validate IP addresses
        // TODO: are both ipv4 and ipv6 supported?
        let default_ip = cx
            .global::<ApplicationPreferences>()
            .arc_ip_address
            .clone()
            .unwrap_or("000.000.000.000".to_string());
        let ip_input = cx.new(|cx| InputState::new(window, cx).default_value(default_ip));
        Self {
            ip_input,
            logo,
            remember_ip: false,
        }
    }
}

impl Render for ConnectToArcWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .text_size(TEXT_SIZE)
            .child(titlebar("Connect to ARC".into(), self.logo.clone(), window, cx))
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .p_5()
                    .gap(px(10.0))
                    .child("IP Address")
                    // TODO: better input for IP address?
                    // TODO: tooltip
                    .child(styled_input("ip-address-input", &self.ip_input, window, cx))
                                 .child(
                    div().col_span(2).child(
                        Checkbox::new("remember-settings")
                            .label("Remember these settings")
                            .tooltip(
                                "The IP address will be saved after clicking connect if checked.",
                            ).checked(self.remember_ip).on_change(cx.listener(|this, checked, _window, _cx| {
                                this.remember_ip = *checked;
                            }))
                    ),
                )
                .child(
                    Button::new("cancel")
                        .label("Cancel")
                        .secondary()
                        .on_click(|_, window, _| window.remove_window()),
                )
                .child(
                    Button::new("connect")
                        .label("Connect")
                        .secondary()
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.remember_ip {
                                let ip_address = this.ip_input.read(cx).value();
                                cx.update_global(|state: &mut ApplicationPreferences, _cx| {
                                    state.arc_ip_address = Some(ip_address.to_string());
                                });
                            }

                            cx.emit(ConnectToArcInfo {
                                ip_address: this.ip_input.read(cx).value().clone(),
                            });
                            // Make sure the event is emitted before the window actually closes.
                            // TODO: Is there a better way to have the parent respond to submitting an address?
                            cx.defer_in(window, |_, window, _| {
                                window.remove_window();
                            });
                        })),
                ),
            )
    }
}
