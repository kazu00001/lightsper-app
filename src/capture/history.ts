/** Linear undo/redo stack of immutable snapshots. */
export class History<T> {
  private past: T[] = [];
  private future: T[] = [];
  private value: T;

  constructor(
    initial: T,
    private readonly limit = 200,
  ) {
    this.value = initial;
  }

  get present(): T {
    return this.value;
  }
  get canUndo(): boolean {
    return this.past.length > 0;
  }
  get canRedo(): boolean {
    return this.future.length > 0;
  }

  push(next: T): T {
    if (Object.is(next, this.value)) return this.value;
    this.past.push(this.value);
    if (this.past.length > this.limit) this.past.shift();
    this.future = [];
    this.value = next;
    return next;
  }

  undo(): T {
    const prev = this.past.pop();
    if (prev === undefined) return this.value;
    this.future.push(this.value);
    this.value = prev;
    return prev;
  }

  redo(): T {
    const next = this.future.pop();
    if (next === undefined) return this.value;
    this.past.push(this.value);
    this.value = next;
    return next;
  }

  reset(value: T): void {
    this.past = [];
    this.future = [];
    this.value = value;
  }
}
