// The sidebar's hover/focus label (Sidebar.tsx draws it).

export interface Tip {
  text: string;
  x: number;
  y: number;
  side: "top" | "right";
}

/** Whether two tips are the same label at the same spot (then the sidebar keeps the old one and skips a render). */
export function sameTip(a: Tip | null, b: Tip | null): boolean {
  return a === b || (!!a && !!b && a.text === b.text && a.x === b.x && a.y === b.y && a.side === b.side);
}
