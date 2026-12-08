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
