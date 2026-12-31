/** Changes that show at once and are saved one after another. `show` puts a state on the screen. When some could not be saved, what really was comes
 * back, but only once nothing is left to save: before that, a later change would be taken off the screen while it is still on its way. */
export function queue<T>(now: () => T | undefined, show: (t: T) => void, again: () => void) {
  let left = 0, bad = false, saved: T | undefined, last: Promise<unknown> = Promise.resolve();
  return (change: (t: T) => T, send: () => Promise<unknown>, failed: (e: Error) => void) => {
    if (!left++) { saved = now(); bad = false; }
    const t = now();
    if (t !== undefined) show(change(t));
    last = last.then(send).then(() => { if (saved !== undefined) saved = change(saved); }, (e: Error) => { bad = true; failed(e); })
      .then(() => { if (--left || !bad) return; if (saved !== undefined) show(saved); again(); });
    return last;
  };
}
