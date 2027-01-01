//! Icons are from Lucide (ISC license, file `assets/LUCIDE-LICENSE`).

use rune::Icon;

pub static ADD: Icon = Icon {
    name: "plus",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14" /> <path d="M12 5v14" /></g>"##,
};

pub static PLAY: Icon = Icon {
    name: "play",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="6 3 20 12 6 21 6 3" /></g>"##,
};

pub static PAUSE: Icon = Icon {
    name: "pause",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="14" y="4" width="4" height="16" rx="1" /> <rect x="6" y="4" width="4" height="16" rx="1" /></g>"##,
};

pub static BACK5: Icon = Icon {
    name: "rewind",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 19 2 12 11 5 11 19" /> <polygon points="22 19 13 12 22 5 22 19" /></g>"##,
};

pub static FWD5: Icon = Icon {
    name: "fast-forward",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 19 22 12 13 5 13 19" /> <polygon points="2 19 11 12 2 5 2 19" /></g>"##,
};

pub static BACK1: Icon = Icon {
    name: "step-back",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="18" x2="18" y1="20" y2="4" /> <polygon points="14,20 4,12 14,4" /></g>"##,
};

pub static FWD1: Icon = Icon {
    name: "step-forward",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="6" x2="6" y1="4" y2="20" /> <polygon points="10,4 20,12 10,20" /></g>"##,
};

pub static MARK_IN: Icon = Icon {
    name: "arrow-right-from-line",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 5v14" /> <path d="M21 12H7" /> <path d="m15 18 6-6-6-6" /></g>"##,
};

pub static MARK_OUT: Icon = Icon {
    name: "arrow-right-to-line",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 12H3" /> <path d="m11 18 6-6-6-6" /> <path d="M21 5v14" /></g>"##,
};

pub static RANGE: Icon = Icon {
    name: "repeat",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m17 2 4 4-4 4" /> <path d="M3 11v-1a4 4 0 0 1 4-4h14" /> <path d="m7 22-4-4 4-4" /> <path d="M21 13v1a4 4 0 0 1-4 4H3" /></g>"##,
};

pub static SCISSORS: Icon = Icon {
    name: "scissors",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="6" r="3" /> <path d="M8.12 8.12 12 12" /> <path d="M20 4 8.12 15.88" /> <circle cx="6" cy="18" r="3" /> <path d="M14.8 14.8 20 20" /></g>"##,
};

pub static SETTINGS: Icon = Icon {
    name: "settings",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" /> <circle cx="12" cy="12" r="3" /></g>"##,
};

pub static FILM: Icon = Icon {
    name: "film",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2" /> <path d="M7 3v18" /> <path d="M3 7.5h4" /> <path d="M3 12h18" /> <path d="M3 16.5h4" /> <path d="M17 3v18" /> <path d="M17 7.5h4" /> <path d="M17 16.5h4" /></g>"##,
};

pub static FOLDER: Icon = Icon {
    name: "folder-open",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2" /></g>"##,
};

pub static REFRESH: Icon = Icon {
    name: "refresh-cw",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" /> <path d="M21 3v5h-5" /> <path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" /> <path d="M8 16H3v5" /></g>"##,
};

pub static CANCEL: Icon = Icon {
    name: "x",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18" /> <path d="m6 6 12 12" /></g>"##,
};

pub static SAVE: Icon = Icon {
    name: "save",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z" /> <path d="M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7" /> <path d="M7 3v4a1 1 0 0 0 1 1h7" /></g>"##,
};

pub static CHEVRON_DOWN: Icon = Icon {
    name: "chevron-down",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6" /></g>"##,
};

pub static CHECK: Icon = Icon {
    name: "check",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5" /></g>"##,
};

pub static STAMP: Icon = Icon {
    name: "stamp",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 22h14" /><path d="M19.27 13.73A2.5 2.5 0 0 0 17.5 13h-11A2.5 2.5 0 0 0 4 15.5V17a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-1.5c0-.66-.26-1.3-.73-1.77Z" /><path d="M14 13V8.5C14 7 15 7 15 5a3 3 0 0 0-3-3c-1.66 0-3 1-3 3s1 2 1 3.5V13" /></g>"##,
};

pub static LAYERS: Icon = Icon {
    name: "layers",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z" /><path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65" /><path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65" /></g>"##,
};

pub static ALERT: Icon = Icon {
    name: "triangle-alert",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z" /><path d="M12 9v4" /><path d="M12 17h.01" /></g>"##,
};

pub static TRASH: Icon = Icon {
    name: "trash-2",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18" /><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6" /><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2" /></g>"##,
};

pub static LOGO: Icon = Icon::svg(
    "cutlet",
    r##"<svg viewBox="0 0 512 512" xmlns="http://www.w3.org/2000/svg"><rect x="3" y="3" width="506" height="506" rx="113" fill="#F4F1EA" stroke="#E0DACD" stroke-width="6"/><path d="M168 128 L333 216 L168 282 Z" transform="translate(20 -8)" fill="#F26B1D" stroke="#F26B1D" stroke-width="20" stroke-linejoin="round"/><path d="M168 326 L380 241 L408 256 L168 384 Z" fill="#17181D" stroke="#17181D" stroke-width="20" stroke-linejoin="round"/></svg>"##,
);

pub static UP: Icon = Icon {
    name: "chevron-up",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6" /></g>"##,
};

pub static UNDO: Icon = Icon {
    name: "undo",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 14 4 9l5-5" /> <path d="M4 9h11a5 5 0 0 1 0 10h-3" /></g>"##,
};

pub static COPY: Icon = Icon {
    name: "copy",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="12" height="12" rx="2" /> <path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1" /></g>"##,
};

pub static MERGE: Icon = Icon {
    name: "merge",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h3l6 6-6 6H3" /> <path d="M12 12h9" /> <path d="m18 9 3 3-3 3" /></g>"##,
};

pub static MAGNET: Icon = Icon {
    name: "magnet",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3v9a6 6 0 0 0 12 0V3" /> <path d="M6 7h4" /> <path d="M14 7h4" /> <path d="M10 3v9a2 2 0 0 0 4 0V3" /></g>"##,
};

pub static ZOOM_IN: Icon = Icon {
    name: "zoom-in",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7" /> <path d="m21 21-4-4" /> <path d="M8 11h6" /> <path d="M11 8v6" /></g>"##,
};

pub static ZOOM_OUT: Icon = Icon {
    name: "zoom-out",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7" /> <path d="m21 21-4-4" /> <path d="M8 11h6" /></g>"##,
};

pub static MUSIC: Icon = Icon {
    name: "music",
    view: 24.0,
    body: r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13" /> <circle cx="6" cy="18" r="3" /> <circle cx="18" cy="16" r="3" /></g>"##,
};
