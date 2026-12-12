use gpui_kit::{
    AppContext, Context, Entity, EventEmitter, IntoElement, ParentElement, Render, SharedString,
    Styled, Window,
    base::input::{InputBaseState, InputMode, InputState},
    component::{
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
    },
    div, px,
};

use crate::app::{TEXT_SIZE, styled_input};

pub struct ConnectToArcInfo {
    pub ip_address: SharedString,
}

pub struct ConnectToArcWindow {
    ip_input: Entity<InputBaseState<InputMode>>,
}

impl EventEmitter<ConnectToArcInfo> for ConnectToArcWindow {}

impl ConnectToArcWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // TODO: get/set preferences values
        // TODO: validate IP addresses
        // TODO: are both ipv4 and ipv6 supported?
        let ip_input = cx.new(|cx| InputState::new(window, cx).default_value("000.000.000.000"));
        Self { ip_input }
    }
}

impl Render for ConnectToArcWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .text_size(TEXT_SIZE)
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
                        .tooltip("The IP address will be saved after clicking connect if checked."),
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
                        cx.emit(ConnectToArcInfo {
                            ip_address: this.ip_input.read(cx).value().clone(),
                        });
                        // Make sure the event is emitted before the window actually closes.
                        // TODO: Is there a better way to have the parent respond to submitting an address?
                        cx.defer_in(window, |_, window, _| {
                            window.remove_window();
                        });
                    })),
            )
    }
}
