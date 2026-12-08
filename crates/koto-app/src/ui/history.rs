use rune::{Cx, El, SharedWindowSpec, TextStyle, col, icon, text};

use crate::app_state::KotoState;
use crate::assets::CLOCK_01;
use crate::ui::window_shell::{
    SecondaryWindowConfig, build_shared_window, close_on_escape, glassy_window_frame,
};

pub const HISTORY_WINDOW_KEY: &str = "history";
pub const HISTORY_WIDTH: f32 = 680.0;
pub const HISTORY_HEIGHT: f32 = 480.0;

pub fn window_spec(dark: bool) -> SharedWindowSpec<KotoState> {
    build_shared_window(SecondaryWindowConfig {
        key: HISTORY_WINDOW_KEY,
        title: "History",
        size: (HISTORY_WIDTH, HISTORY_HEIGHT),
        min_size: (520.0, 380.0),
        dark,
        view,
        on_focus: |s, focused, _| s.history_focused = focused,
        on_close: |s, _| s.on_history_closed(),
        on_key: |_, ev, tx| close_on_escape(ev, tx),
    })
}

pub fn view(s: &KotoState, cx: &mut Cx<KotoState>) -> El {
    let t = &s.theme;
    let body = col()
        .key("history-body")
        .w_full()
        .px(26.0)
        .pb(26.0)
        .center()
        .gap(10.0)
        .child(icon(&CLOCK_01, 24.0).color(t.text_dim))
        .child(
            text("No dictations yet")
                .key("history-empty-title")
                .font(TextStyle::new(14.5, 500.0))
                .color(t.text_primary),
        )
        .child(
            text("Completed dictations will appear here once local SQLite history is wired.")
                .key("history-empty-subtitle")
                .font(TextStyle::new(12.5, 400.0))
                .color(t.text_muted),
        );

    glassy_window_frame(
        "history-window",
        "History",
        "close-history",
        s.history_focused,
        t,
        cx,
        body,
    )
}
