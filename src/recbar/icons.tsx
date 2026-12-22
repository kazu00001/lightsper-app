// Small stroke icons for the recording windows (currentColor, 20 px grid).

const base = { width: 18, height: 18, viewBox: "0 0 20 20", fill: "none", stroke: "currentColor", strokeWidth: 1.8, strokeLinecap: "round", strokeLinejoin: "round" } as const;

export const IconPause = () => (
  <svg {...base} aria-hidden>
    <path d="M7 4.5v11M13 4.5v11" />
  </svg>
);

export const IconPlay = () => (
  <svg {...base} aria-hidden>
    <path d="M6.5 4.2v11.6L15.5 10z" fill="currentColor" stroke="none" />
  </svg>
);

export const IconStop = () => (
  <svg {...base} aria-hidden>
    <rect x="5" y="5" width="10" height="10" rx="2" fill="currentColor" stroke="none" />
  </svg>
);

export const IconPhoto = () => (
  <svg {...base} aria-hidden>
    <path d="M3 7.2c0-1 .8-1.7 1.7-1.7h1.8l1.2-1.8h4.6l1.2 1.8h1.8c1 0 1.7.8 1.7 1.7v7.1c0 1-.8 1.7-1.7 1.7H4.7c-1 0-1.7-.8-1.7-1.7z" />
    <circle cx="10" cy="10.6" r="2.8" />
  </svg>
);

export const IconPen = () => (
  <svg {...base} aria-hidden>
    <path d="M4 16l1-3.8L13.3 3.9a1.6 1.6 0 0 1 2.3 0l.5.5a1.6 1.6 0 0 1 0 2.3L7.8 15z" />
    <path d="M11.8 5.4l2.8 2.8" />
  </svg>
);

export const IconClose = () => (
  <svg {...base} aria-hidden>
    <path d="M5.5 5.5l9 9M14.5 5.5l-9 9" />
  </svg>
);

export const IconEraser = () => (
  <svg {...base} aria-hidden>
    <path d="M8.5 16H16M3.8 11.8l6.9-6.9a1.8 1.8 0 0 1 2.5 0l2 2a1.8 1.8 0 0 1 0 2.5L10 14.6a1.8 1.8 0 0 1-2.5 0z" />
  </svg>
);

export const IconHighlighter = () => (
  <svg {...base} aria-hidden>
    <path d="M7 13.5l-1.6 1.6h-2l1.9-1.9M6.6 11.9l2.5 2.5M6.6 11.9l6.9-7.6a1.7 1.7 0 0 1 2.4 0l.2.2a1.7 1.7 0 0 1 0 2.4l-7 7.5" />
    <path d="M10 17h6.5" />
  </svg>
);

export const IconArrow = () => (
  <svg {...base} aria-hidden>
    <path d="M4.5 15.5l11-11M8.5 4.5h7v7" />
  </svg>
);

export const IconRect = () => (
  <svg {...base} aria-hidden>
    <rect x="3.5" y="5" width="13" height="10" rx="1.5" />
  </svg>
);

export const IconEllipse = () => (
  <svg {...base} aria-hidden>
    <ellipse cx="10" cy="10" rx="6.8" ry="5.5" />
  </svg>
);

export const IconUndo = () => (
  <svg {...base} aria-hidden>
    <path d="M7.5 5L4 8.5 7.5 12" />
    <path d="M4 8.5h7.5a4.3 4.3 0 0 1 0 8.6H9" />
  </svg>
);

export const IconFolder = () => (
  <svg {...base} aria-hidden>
    <path d="M3 6.2c0-.9.7-1.7 1.7-1.7h3.2l1.6 1.8h5.8c.9 0 1.7.8 1.7 1.7v6.3c0 .9-.8 1.7-1.7 1.7H4.7c-1 0-1.7-.8-1.7-1.7z" />
  </svg>
);

export const IconScissors = () => (
  <svg {...base} aria-hidden>
    <circle cx="5.5" cy="6" r="2.3" />
    <circle cx="5.5" cy="14" r="2.3" />
    <path d="M7.5 7.3 16 14M7.5 12.7 16 6" />
  </svg>
);

export const IconBin = () => (
  <svg {...base} aria-hidden>
    <path d="M3.5 5.5h13M8 5.5V4h4v1.5M5.5 5.5l.8 10.5h7.4l.8-10.5M8.5 9v4M11.5 9v4" />
  </svg>
);

export const IconSound = () => (
  <svg {...base} aria-hidden>
    <path d="M3.5 8v4h2.8L10 15.2V4.8L6.3 8z" />
    <path d="M12.9 7.6a3.4 3.4 0 0 1 0 4.8M15 5.5a6.4 6.4 0 0 1 0 9" />
  </svg>
);

export const IconMuted = () => (
  <svg {...base} aria-hidden>
    <path d="M3.5 8v4h2.8L10 15.2V4.8L6.3 8z" />
    <path d="M13 8l4 4M17 8l-4 4" />
  </svg>
);
