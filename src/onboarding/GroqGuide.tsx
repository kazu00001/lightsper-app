// Groq key guide: 4 illustrated steps, drawn inline (no external images).
// Colors come from theme variables through the .gi-* classes.

import type { ReactNode } from "react";

function Frame({ children, url = "console.groq.com" }: { children: ReactNode; url?: string }) {
  return (
    <svg viewBox="0 0 160 96" className="gi" aria-hidden>
      <rect className="gi-frame" x="1" y="1" width="158" height="94" rx="8" />
      <rect className="gi-bar" x="1" y="1" width="158" height="16" rx="8" />
      <rect className="gi-bar" x="1" y="9" width="158" height="8" />
      <circle className="gi-dot" cx="10" cy="9" r="2.2" />
      <circle className="gi-dot" cx="17" cy="9" r="2.2" />
      <circle className="gi-dot" cx="24" cy="9" r="2.2" />
      <rect className="gi-url" x="34" y="4.5" width="92" height="9" rx="4.5" />
      <text className="gi-url-text" x="40" y="11.4">
        {url}
      </text>
      {children}
    </svg>
  );
}

const ART: ReactNode[] = [
  // 1. Sign in.
  <Frame key="1">
    <rect className="gi-line" x="50" y="30" width="60" height="6" rx="3" />
    <rect className="gi-line gi-soft" x="38" y="42" width="84" height="5" rx="2.5" />
    <rect className="gi-hi" x="52" y="58" width="56" height="16" rx="5" />
    <text className="gi-hi-text" x="80" y="69" textAnchor="middle">
      Sign in
    </text>
  </Frame>,
  // 2. Open API Keys in the menu.
  <Frame key="2">
    <rect className="gi-side" x="1" y="17" width="44" height="78" />
    <rect className="gi-line gi-soft" x="8" y="26" width="28" height="5" rx="2.5" />
    <rect className="gi-line gi-soft" x="8" y="37" width="24" height="5" rx="2.5" />
    <rect className="gi-hi" x="5" y="47" width="36" height="12" rx="4" />
    <text className="gi-hi-text gi-small" x="23" y="55.5" textAnchor="middle">
      API Keys
    </text>
    <rect className="gi-line gi-soft" x="8" y="66" width="26" height="5" rx="2.5" />
    <rect className="gi-line" x="56" y="28" width="70" height="6" rx="3" />
    <rect className="gi-line gi-soft" x="56" y="42" width="90" height="5" rx="2.5" />
    <rect className="gi-line gi-soft" x="56" y="52" width="80" height="5" rx="2.5" />
  </Frame>,
  // 3. Create API Key + name.
  <Frame key="3">
    <rect className="gi-hi" x="88" y="24" width="62" height="13" rx="4" />
    <text className="gi-hi-text gi-small" x="119" y="33" textAnchor="middle">
      Create API Key
    </text>
    <rect className="gi-card" x="22" y="44" width="116" height="42" rx="6" />
    <rect className="gi-line gi-soft" x="30" y="51" width="40" height="4" rx="2" />
    <rect className="gi-input" x="30" y="60" width="100" height="12" rx="3" />
    <text className="gi-input-text" x="34" y="68.5">
      CaptionTool
    </text>
    <rect className="gi-line" x="104" y="76" width="26" height="6" rx="3" />
  </Frame>,
  // 4. Copy the gsk_ key.
  <Frame key="4">
    <rect className="gi-card" x="14" y="30" width="132" height="40" rx="6" />
    <rect className="gi-input" x="22" y="44" width="92" height="14" rx="3" />
    <text className="gi-key-text" x="27" y="54">
      gsk_8f2c•••••••
    </text>
    <rect className="gi-hi" x="119" y="43" width="20" height="16" rx="4" />
    <rect className="gi-hi-icon" x="125" y="47" width="7" height="8" rx="1.5" />
    <rect className="gi-hi-icon gi-hi-icon--back" x="127.5" y="49.5" width="7" height="8" rx="1.5" />
  </Frame>,
];

export function GroqGuide({ steps }: { steps: string[] }) {
  return (
    <ol className="groq-guide">
      {steps.map((text, i) => (
        <li key={i}>
          {ART[i]}
          <p>
            <b>{i + 1}</b>
            {text}
          </p>
        </li>
      ))}
    </ol>
  );
}
