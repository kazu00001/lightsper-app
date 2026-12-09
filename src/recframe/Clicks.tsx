// Optional "Resaltar los clics": a ring that grows and fades where each press
// landed. This window lets every click through and is recorded; Rust only
// sends presses while a recording runs with the option on.

import { useEffect, useRef, useState } from "react";
import { onSelf } from "../shared/rpc";
import { addRing, EVENT_CLICK, ringAt, type ClickEvent, type Ring } from "./rings";

export function ClickRings() {
  const [rings, setRings] = useState<Ring[]>([]);
  const nextId = useRef(1);

  useEffect(
    () =>
      onSelf<ClickEvent | null>(EVENT_CLICK, (c) => {
        if (!c) {
          setRings([]);
          return;
        }
        const ring = ringAt(c, window.devicePixelRatio, nextId.current++, performance.now());
        setRings((list) => addRing(list, ring));
      }),
    [],
  );

  const done = (id: number) => setRings((list) => list.filter((r) => r.id !== id));

  return (
    <>
      {rings.map((r) => (
        <span key={r.id} className="rf-click" style={{ left: r.x, top: r.y }} onAnimationEnd={() => done(r.id)} />
      ))}
    </>
  );
}
