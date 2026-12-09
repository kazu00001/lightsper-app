// Floating "what's new" window (see whatsnew.rs): one card, bottom-right.
import { useEffect, useMemo, useState } from "react";
import { app as appApi } from "../shared/api";
import { mount } from "../shared/bootstrap";
import { on } from "../shared/rpc";
import { cardFor } from "./changelog";
import { WhatsNewCard } from "./WhatsNewCard";

function Page() {
  const [target, setTarget] = useState(() => new URLSearchParams(location.search).get("v") ?? "");
  useEffect(() => on<{ target: string }>("whatsnew:show", (p) => setTarget(p.target)), []);
  // Memoized: the card resets to its first item when its identity changes.
  const card = useMemo(() => cardFor(target), [target]);
  const close = () => void appApi.closeWhatsNew().catch(() => {});

  // Unknown version: nothing to show.
  useEffect(() => {
    if (!card) close();
  }, [card]);

  return <main className="wn-stage">{card && <WhatsNewCard card={card} onClose={close} />}</main>;
}

mount(<Page />, { transparent: true });
