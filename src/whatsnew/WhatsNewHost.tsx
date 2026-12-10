// Shows the card Rust asked for (see whatsnew.rs) over Settings: after an
// update with news, or when onboarding finishes. The card waits in a pending
// slot, taken when this mounts and again on `whatsnew:pending`.

import { useEffect, useState } from "react";
import { app as appApi } from "../shared/api";
import { on } from "../shared/rpc";
import { WhatsNewOverlay } from "./WhatsNewOverlay";

const takeFromRust = () => appApi.takePendingWhatsNew();
const onPending = (cb: () => void) => on("whatsnew:pending", cb);

export function WhatsNewHost({
  take = takeFromRust,
  subscribe = onPending,
}: {
  take?: () => Promise<string | null>;
  subscribe?: (cb: () => void) => () => void;
}) {
  const [target, setTarget] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    const pull = () =>
      void take()
        .then((t) => {
          if (alive && t) setTarget(t);
        })
        .catch(() => {});
    pull();
    const off = subscribe(pull);
    return () => {
      alive = false;
      off();
    };
  }, [take, subscribe]);

  // Keyed: a card that arrives while another is leaving gets its own overlay.
  return target ? <WhatsNewOverlay key={target} target={target} onClose={() => setTarget(null)} /> : null;
}
