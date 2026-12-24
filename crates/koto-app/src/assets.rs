use rune::Icon;

/// Hugeicons (Stroke Rounded) — 24x24 grid, 1.5px stroke, tinted via `El::color(...)`.
pub static CLOCK_01: Icon = Icon {
    name: "clock-01",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5"><circle cx="12" cy="12" r="9"/><path d="M12 8v4l2.5 2.5"/></g>"#,
};

pub static SETTINGS_02: Icon = Icon {
    name: "settings-02",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.5"><path d="M15.5 12a3.5 3.5 0 1 1-7 0a3.5 3.5 0 0 1 7 0Z"/><path stroke-linecap="round" d="M21.011 14.097c.522-.141.783-.212.886-.346c.103-.135.103-.351.103-.784v-1.934c0-.433 0-.65-.103-.784s-.364-.205-.886-.345c-1.95-.526-3.171-2.565-2.668-4.503c.139-.533.208-.8.142-.956s-.256-.264-.635-.479l-1.725-.98c-.372-.21-.558-.316-.725-.294s-.356.21-.733.587c-1.459 1.455-3.873 1.455-5.333 0c-.377-.376-.565-.564-.732-.587c-.167-.022-.353.083-.725.295l-1.725.979c-.38.215-.57.323-.635.48c-.066.155.003.422.141.955c.503 1.938-.718 3.977-2.669 4.503c-.522.14-.783.21-.886.345S2 10.6 2 11.033v1.934c0 .433 0 .65.103.784s.364.205.886.346c1.95.526 3.171 2.565 2.668 4.502c-.139.533-.208.8-.142.956s.256.264.635.48l1.725.978c.372.212.558.317.725.295s.356-.21.733-.587c1.46-1.457 3.876-1.457 5.336 0c.377.376.565.564.732.587c.167.022.353-.083.726-.295l1.724-.979c.38-.215.57-.323.635-.48s-.003-.422-.141-.955c-.504-1.937.716-3.976 2.666-4.502Z"/></g>"#,
};

pub static MIC_01: Icon = Icon {
    name: "mic-01",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M7 6.5a4.5 4.5 0 0 1 9 0v5a4.5 4.5 0 1 1-9 0zM11.5 19h-.417A7.18 7.18 0 0 1 4 13m7.5 6h.417A7.18 7.18 0 0 0 19 13m-7.5 6v3"/>"#,
};

pub static MIC_OFF_01: Icon = Icon {
    name: "mic-off-01",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M8.157 4.157A4.5 4.5 0 0 1 16.5 6.5v5q-.001.467-.092.908M7.5 7.5v4a4.5 4.5 0 0 0 7.422 3.422M2 2l20 20m-10-3h-.417A7.18 7.18 0 0 1 4.5 13m7.5 6h.417a7.17 7.17 0 0 0 4.77-1.813M12 19v3m7.5-9a7.2 7.2 0 0 1-.597 1.903"/>"#,
};

pub static MINUS_SIGN: Icon = Icon {
    name: "minus-sign",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M20 12H4"/>"#,
};

pub static SQUARE: Icon = Icon {
    name: "square",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-width="1.5" d="M2.5 12c0-4.478 0-6.718 1.391-8.109S7.521 2.5 12 2.5c4.478 0 6.718 0 8.109 1.391S21.5 7.521 21.5 12c0 4.478 0 6.718-1.391 8.109S16.479 21.5 12 21.5c-4.478 0-6.718 0-8.109-1.391S2.5 16.479 2.5 12Z"/>"#,
};

pub static CANCEL_01: Icon = Icon {
    name: "cancel-01",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M19 19L5 5.001M19 5L5 18.999"/>"#,
};

pub static ARROW_DOWN_01: Icon = Icon {
    name: "arrow-down-01",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M18 9.00005C18 9.00005 13.5811 15 12 15C10.4188 15 6 9 6 9"/>"#,
};

pub static AUDIO_WAVE: Icon = Icon {
    name: "audio-wave",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M3 12h2l2-5l3 10l3-13l3 15l2-7h3"/>"#,
};

pub static PIP_ON: Icon = Icon {
    name: "pip-on",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.5"><path stroke-linecap="round" stroke-linejoin="round" d="M11.5 20H10c-3.771 0-5.657 0-6.828-1.172S2 15.771 2 12s0-5.657 1.172-6.828S6.229 4 10 4h4c3.771 0 5.657 0 6.828 1.172C21.947 6.29 21.998 8.06 22 11.5"/><path d="M20.5 14h-5a1.5 1.5 0 0 0-1.5 1.5v3a1.5 1.5 0 0 0 1.5 1.5h5a1.5 1.5 0 0 0 1.5-1.5v-3a1.5 1.5 0 0 0-1.5-1.5Z"/><path stroke-linecap="round" stroke-linejoin="round" d="M11 9.5V12c.047.574-.397 1.024-1 1H7.5M6 8l4 4"/></g>"#,
};

pub static DOWNLOAD_01: Icon = Icon {
    name: "download-01",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M12 15V4m0 11l-4-4m4 4l4-4M4 17v1a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-1"/>"#,
};

pub static DELETE_02: Icon = Icon {
    name: "delete-02",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M19.5 5.5L18.88 15.525C18.722 18.086 18.643 19.367 18 20.288A4 4 0 0 1 16.92 21.3C15.96 22 14.677 22 12.11 22H11.89C9.323 22 8.04 22 7.08 21.3A4 4 0 0 1 6 20.288C5.357 19.367 5.278 18.086 5.12 15.525L4.5 5.5M3 5.5H21M16.056 5.5L15.373 4.092C14.92 3.156 14.693 2.689 14.302 2.397A2 2 0 0 0 13.78 2.126C13.314 2 12.794 2 11.755 2H12.245C11.206 2 10.686 2 10.22 2.126A2 2 0 0 0 9.698 2.397C9.307 2.689 9.08 3.156 8.627 4.092L7.944 5.5"/>"#,
};

pub static SHIELD_01: Icon = Icon {
    name: "shield-01",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M12 21c5.2-1.65 8-5.15 8-10.2V5.3L12 3L4 5.3v5.5C4 15.85 6.8 19.35 12 21Z"/>"#,
};

pub static SLIDERS_HORIZONTAL: Icon = Icon {
    name: "sliders-horizontal",
    view: 24.0,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M4 7h10m4 0h2M4 17h4m4 0h8M14 5v4M8 15v4"/>"#,
};

pub static INFORMATION_CIRCLE: Icon = Icon {
    name: "information-circle",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.85"><circle cx="12" cy="12" r="9.5"/><path d="M12 11.2v5.3"/></g><circle cx="12" cy="7.6" r="1.25" fill="currentColor"/>"#,
};

pub static LOCK_01: Icon = Icon {
    name: "lock-01",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.6"><rect x="4.5" y="10.5" width="15" height="10.5" rx="3"/><path d="M8 10.5V7a4 4 0 0 1 8 0v3.5"/></g>"#,
};

pub static LOCK_OPEN: Icon = Icon {
    name: "lock-open",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.6"><rect x="4.5" y="10.5" width="15" height="10.5" rx="3"/><path d="M8 10.5V7a4 4 0 0 1 7.6-1.7"/></g>"#,
};
