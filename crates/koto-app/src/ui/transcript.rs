use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::{
    Align, Color, ConfiguredOverlay, Cx, DisplayTarget, Drag, El, KeyPolicy, LiveRev, OverlayInput,
    OverlayLevel, OverlayOptions, OverlayPlacement, OverlaySpec, Phase, ScreenEdge, ScrollFade,
    ScrollPos, ScrollSpec, TextStyle, col, el, row, text,
};

use crate::settings_store::{DEFAULT_TRANSCRIPT_SIZE, clamp_transcript_size};
use crate::theme::{ThemeTokens, srgb_hex};
use crate::ui::transcript_chrome::{
    card_material, cursor_screen_pos, resize_corner_grip, scrollbar_overlay,
    transcript_window_origin,
};
use crate::ui::transcript_motion::{self, TimedWord, word_anim, word_grain_layer};

#[cfg(test)]
pub const DEFAULT_WIDTH: f32 = DEFAULT_TRANSCRIPT_SIZE[0] as f32;
#[cfg(test)]
pub const DEFAULT_HEIGHT: f32 = DEFAULT_TRANSCRIPT_SIZE[1] as f32;
pub const DEFAULT_EDGE_MARGIN: f32 = 24.0;

pub type ResizeCallback = Arc<dyn Fn(Option<[i32; 2]>, [u32; 2], bool) + Send + Sync>;

#[derive(Debug, Clone, Copy)]
pub struct ResizeOrigin {
    pub cursor_pt: [f32; 2],
    pub start_size: [u32; 2],
    pub anchor_pos: Option<[i32; 2]>,
}

/// Callbacks dispatched back to `KotoState` when the user moves or resizes the unlocked window.
#[derive(Clone)]
pub struct TranscriptActions {
    pub on_move: Arc<dyn Fn([i32; 2]) + Send + Sync>,
    pub on_resize: ResizeCallback,
}

/// Live UI state rendered inside the tall rounded frosted Live Active Transcript overlay.
pub struct TranscriptOverlayState {
    pub theme: ThemeTokens,
    pub locked: bool,
    pub hovered: bool,
    pub grip_hovered: bool,
    pub is_listening: bool,
    pub size: [u32; 2],
    pub last_pos: Option<[i32; 2]>,
    pub phase: f32,
    pub words: Vec<TimedWord>,
    pub committed_word_count: usize,
    pub next_seed: u32,
    pub text_signature: String,
    pub resize_active: bool,
    pub resize_origin: Option<ResizeOrigin>,
    pub last_resize_sent_at: Option<Instant>,
    pub last_resize_sent_size: [u32; 2],
    pub display_scale_bits: Arc<AtomicU32>,
    pub scroll_metrics: Arc<Mutex<(f32, f32, f32)>>,
    pub scroll_rev: LiveRev,
    pub actions: Option<TranscriptActions>,
}

impl Default for TranscriptOverlayState {
    fn default() -> Self {
        Self {
            theme: ThemeTokens::dark(),
            locked: true,
            hovered: false,
            grip_hovered: false,
            is_listening: false,
            size: DEFAULT_TRANSCRIPT_SIZE,
            last_pos: None,
            phase: 0.0,
            words: Vec::new(),
            committed_word_count: 0,
            next_seed: 0,
            text_signature: String::new(),
            resize_active: false,
            resize_origin: None,
            last_resize_sent_at: None,
            last_resize_sent_size: DEFAULT_TRANSCRIPT_SIZE,
            display_scale_bits: Arc::new(AtomicU32::new(1.0_f32.to_bits())),
            scroll_metrics: Arc::new(Mutex::new((0.0, 0.0, 0.0))),
            scroll_rev: LiveRev::new(),
            actions: None,
        }
    }
}

impl TranscriptOverlayState {
    pub fn with_actions(
        locked: bool,
        size: [u32; 2],
        pos: Option<[i32; 2]>,
        actions: TranscriptActions,
    ) -> Self {
        let clamped = clamp_transcript_size(size);
        Self {
            locked,
            size: clamped,
            last_resize_sent_size: clamped,
            last_pos: pos,
            actions: Some(actions),
            ..Self::default()
        }
    }

    pub fn reset_words(&mut self) {
        self.words.clear();
        self.committed_word_count = 0;
        self.text_signature.clear();
        if let Ok(mut m) = self.scroll_metrics.lock() {
            *m = (0.0, 0.0, 0.0);
        }
        self.scroll_rev.bump();
    }

    pub fn sync_text(&mut self, committed_text: &str, interim_text: &str, phase: f32) {
        self.phase = phase;
        let committed_trimmed = committed_text.trim();
        let interim_trimmed = interim_text.trim();
        let full_text = match (committed_trimmed.is_empty(), interim_trimmed.is_empty()) {
            (true, true) => String::new(),
            (false, true) => committed_trimmed.to_string(),
            (true, false) => interim_trimmed.to_string(),
            (false, false) => format!("{committed_trimmed} {interim_trimmed}"),
        };
        let committed_count = committed_trimmed.split_whitespace().count();
        self.committed_word_count = committed_count;
        if self.text_signature != full_text {
            self.text_signature = full_text;
            transcript_motion::reconcile_words(
                &mut self.words,
                &self.text_signature,
                phase,
                &mut self.next_seed,
            );
        }
    }

    pub(super) fn handle_resize_drag(&mut self, d: &mut Drag) {
        if self.locked {
            self.resize_origin = None;
            self.resize_active = false;
            return;
        }
        const RESIZE_THROTTLE: Duration = Duration::from_millis(50);
        const RESIZE_MIN_STEP: i32 = 4;

        let scale = f32::from_bits(self.display_scale_bits.load(Ordering::Relaxed)).max(0.5);
        // Use true OS cursor pixels on Windows so multi-monitor overlays never fight stale window origins.
        let pt = if let Some([sx, sy]) = cursor_screen_pos() {
            [sx as f32 / scale, sy as f32 / scale]
        } else if let Some((sx, sy)) = d.screen_point() {
            [sx as f32 / scale, sy as f32 / scale]
        } else {
            d.window_point()
        };

        match d.phase {
            Phase::Down => {
                let anchor_pos = transcript_window_origin()
                    .map(|[px, py]| {
                        [
                            (px as f32 / scale).round() as i32,
                            (py as f32 / scale).round() as i32,
                        ]
                    })
                    .or(self.last_pos);
                self.resize_active = true;
                self.resize_origin = Some(ResizeOrigin {
                    cursor_pt: pt,
                    start_size: self.size,
                    anchor_pos,
                });
                self.last_resize_sent_at = None;
                self.last_resize_sent_size = self.size;
                if let Some(pos) = anchor_pos {
                    self.last_pos = Some(pos);
                }
            }
            Phase::Move | Phase::Up => {
                let Some(origin) = self.resize_origin else {
                    self.resize_active = false;
                    return;
                };
                let dx = pt[0] - origin.cursor_pt[0];
                let dy = pt[1] - origin.cursor_pt[1];
                let raw_w = (origin.start_size[0] as f32 + dx).round().max(1.0) as u32;
                let raw_h = (origin.start_size[1] as f32 + dy).round().max(1.0) as u32;
                let clamped = clamp_transcript_size([raw_w, raw_h]);
                let commit = d.phase == Phase::Up;
                if commit {
                    self.resize_active = false;
                    self.resize_origin = None;
                }
                self.size = clamped;

                let dw = (clamped[0] as i32 - self.last_resize_sent_size[0] as i32).abs();
                let dh = (clamped[1] as i32 - self.last_resize_sent_size[1] as i32).abs();
                let elapsed_ok = self
                    .last_resize_sent_at
                    .is_none_or(|prev| prev.elapsed() >= RESIZE_THROTTLE);

                if commit || ((dw >= RESIZE_MIN_STEP || dh >= RESIZE_MIN_STEP) && elapsed_ok) {
                    self.last_resize_sent_at = Some(Instant::now());
                    self.last_resize_sent_size = clamped;
                    if let Some(actions) = &self.actions {
                        (actions.on_resize)(origin.anchor_pos, clamped, commit);
                    }
                }
            }
        }
    }

    fn handle_screen_layout(&mut self, rect: [f32; 4]) {
        if self.locked || self.resize_active {
            return;
        }
        let scale = f32::from_bits(self.display_scale_bits.load(Ordering::Relaxed)).max(0.5);
        let pos = transcript_window_origin()
            .map(|[px, py]| {
                [
                    (px as f32 / scale).round() as i32,
                    (py as f32 / scale).round() as i32,
                ]
            })
            .unwrap_or([rect[0].round() as i32, rect[1].round() as i32]);
        let changed = self
            .last_pos
            .is_none_or(|prev| (prev[0] - pos[0]).abs() >= 2 || (prev[1] - pos[1]).abs() >= 2);
        if changed {
            self.last_pos = Some(pos);
            if let Some(actions) = &self.actions {
                (actions.on_move)(pos);
            }
        }
    }
}

/// Builds the default or saved placement for the Live Active Transcript overlay.
pub fn placement_for(pos: Option<[i32; 2]>, size: [u32; 2]) -> OverlayPlacement {
    let size = clamp_transcript_size(size);
    match pos {
        Some([x, y]) => OverlayPlacement::Rect {
            x: x as f32,
            y: y as f32,
            width: size[0] as f32,
            height: size[1] as f32,
        },
        None => OverlayPlacement::Edge {
            edge: ScreenEdge::Right,
            margin: DEFAULT_EDGE_MARGIN,
            align: Align::Center,
            inset: 0.0,
        },
    }
}

/// Builds the non-activating always-on-top Rune overlay spec for Live Active Transcript.
pub fn configured_overlay(
    locked: bool,
    pos: Option<[i32; 2]>,
    size: [u32; 2],
) -> ConfiguredOverlay<TranscriptOverlayState> {
    let clamped = clamp_transcript_size(size);
    let options = OverlayOptions {
        placement: Some(placement_for(pos, clamped)),
        display: DisplayTarget::Primary,
        level: OverlayLevel::AboveOverlays,
        keys: KeyPolicy::None,
        input: if locked {
            OverlayInput::None
        } else {
            OverlayInput::Regions
        },
        prewarm: true,
        ..Default::default()
    };

    OverlaySpec::new(
        "koto-live-transcript",
        (clamped[0] as f32, clamped[1] as f32),
        view,
    )
    .options(options)
    .srgb_blend(true)
}

fn render_words(s: &TranscriptOverlayState) -> El {
    let t = &s.theme;
    if s.words.is_empty() {
        let pulse = 0.36 + 0.14 * (s.phase * 3.8).sin();
        let alpha = if s.is_listening {
            pulse.clamp(0.24, 0.54)
        } else {
            0.0
        };
        return text("Listening…")
            .key("transcript-placeholder")
            .font(TextStyle::new(14.5, 450.0).lh(23.0))
            .color(t.text_primary.alpha(alpha));
    }

    let mut flow = row()
        .key("transcript-word-flow")
        .w_full()
        .flex_wrap()
        .gap(4.5);

    for (idx, word) in s.words.iter().enumerate() {
        let is_committed = idx < s.committed_word_count;
        let word_color = if is_committed {
            t.text_primary
        } else {
            t.text_primary.alpha(0.76)
        };
        let anim = word_anim(s.phase - word.appeared_at);
        if anim.settled {
            flow = flow.child(
                text(&word.text)
                    .font(TextStyle::new(15.0, 450.0).lh(23.0))
                    .color(word_color),
            );
        } else {
            let mut label = text(&word.text)
                .font(TextStyle::new(15.0, 450.0).lh(23.0))
                .color(word_color)
                .opacity(anim.opacity)
                .offset(0.0, anim.offset_y);
            if anim.blur_sigma > 0.12 {
                label = label.blur(anim.blur_sigma);
            }

            let wrapped = el()
                .key(format!("tw-{}", word.seed))
                .child(word_grain_layer(anim, word.seed, word.text.len(), t))
                .child(label);
            flow = flow.child(wrapped);
        }
    }

    flow
}

pub fn view(s: &TranscriptOverlayState, _: &mut Cx<TranscriptOverlayState>) -> El {
    let t = &s.theme;
    let (card_fill, material, material_params) = card_material(t);

    let interactive = !s.locked;
    let show_affordance = interactive && (s.hovered || s.grip_hovered || s.resize_active);
    let border_color = if show_affordance {
        if t.dark {
            Color::WHITE.alpha(0.42)
        } else {
            srgb_hex(0x141418, 0.34)
        }
    } else {
        t.border_subtle
    };
    let highlight_color = if show_affordance {
        if t.dark {
            Color::WHITE.alpha(0.34)
        } else {
            Color::WHITE.alpha(0.88)
        }
    } else {
        t.glass_highlight
    };

    let highlight = el()
        .pin(Some(20.0), Some(0.0), Some(20.0), None)
        .h(1.0)
        .fill(highlight_color);

    let scroll_metrics_cb = Arc::clone(&s.scroll_metrics);
    let scroll_rev_cb = s.scroll_rev.clone();
    let content = col()
        .key("transcript-scroll-content")
        .w_full()
        .pl(22.0)
        .pr(20.0)
        .pt(26.0)
        .pb(32.0)
        .child(render_words(s));

    let scroller = col()
        .key("transcript-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::stick_bottom())
        .scroll_fade(ScrollFade::feather(48.0))
        .on_scroll_offset(move |pos: ScrollPos| {
            let next = (pos.offset[1], pos.max[1], pos.viewport[1]);
            let changed = scroll_metrics_cb
                .lock()
                .map(|mut cur| {
                    let diff = (cur.0 - next.0).abs() > 0.25
                        || (cur.1 - next.1).abs() > 0.25
                        || (cur.2 - next.2).abs() > 0.25;
                    if diff {
                        *cur = next;
                    }
                    diff
                })
                .unwrap_or(false);
            if changed {
                scroll_rev_cb.bump();
            }
        })
        .child(content);

    let scrollbar = scrollbar_overlay(
        t,
        &s.scroll_rev,
        Arc::clone(&s.scroll_metrics),
        Arc::clone(&s.display_scale_bits),
        show_affordance,
    );

    let mut card = col()
        .key("transcript-card")
        .w_full()
        .h_full()
        .radius(20.0)
        .clip_rounded(20.0)
        .fill(card_fill)
        .system_material_with(material, material_params)
        .border(if show_affordance { 1.25 } else { 1.0 }, border_color)
        .on_screen_layout(|s: &mut TranscriptOverlayState, rect| s.handle_screen_layout(rect))
        .child(highlight)
        .child(scroller)
        .child(scrollbar);

    if interactive {
        card = card
            .hit()
            .window_drag()
            .on_hover_change(|s: &mut TranscriptOverlayState, over, _| s.hovered = over);
    }

    let mut root = el()
        .key("transcript-overlay-root")
        .w_full()
        .h_full()
        .child(card);

    // Mount the corner resize zone outside `card` so `.window_drag()` never intercepts corner presses.
    if interactive {
        root = root.child(resize_corner_grip(t, show_affordance));
    }

    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn transcript_overlay_shows_subtle_hover_border_and_resize_grip_only_when_unlocked() {
        let state = TranscriptOverlayState {
            locked: true,
            ..TranscriptOverlayState::default()
        };
        let mut rt = Runtime::new(
            state,
            view,
            (DEFAULT_WIDTH, DEFAULT_HEIGHT),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.find("transcript-card").is_some());
        assert!(rt.find("transcript-resize-grip").is_none());

        rt.update(|s, _| s.locked = false);
        rt.frame(1.0 / 60.0);
        assert!(rt.find("transcript-resize-grip").is_some());

        rt.update(|s, _| {
            s.is_listening = true;
            s.sync_text("hello", "softly", 0.1);
        });
        rt.frame(2.0 / 60.0);
        assert!(rt.find("transcript-placeholder").is_none());
        assert!(rt.find("transcript-word-flow").is_some());

        let resized_to = Arc::new(Mutex::new([0u32; 2]));
        let committed = Arc::new(AtomicBool::new(false));
        let sz_slot = Arc::clone(&resized_to);
        let commit_flag = Arc::clone(&committed);
        rt.update(|s, _| {
            s.actions = Some(TranscriptActions {
                on_move: Arc::new(|_| {}),
                on_resize: Arc::new(move |_pos, sz, commit| {
                    if let Ok(mut guard) = sz_slot.lock() {
                        *guard = sz;
                    }
                    if commit {
                        commit_flag.store(true, Ordering::SeqCst);
                    }
                }),
            });
        });
        rt.frame(3.0 / 60.0);
        let (gx, gy) = rt.find("transcript-resize-grip").unwrap();
        rt.pointer_down(gx, gy);
        rt.pointer_move(gx + 24.0, gy + 30.0);
        rt.pointer_up(gx + 24.0, gy + 30.0);
        rt.frame(4.0 / 60.0);
        assert!(committed.load(Ordering::SeqCst));
        assert_eq!(*resized_to.lock().unwrap(), [304, 430]);
    }
}
