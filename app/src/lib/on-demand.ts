import { useEffect, useState } from "react";

/** A part of the interface kept out of the startup bundle. `value` is set
 * once it has loaded, so every later first render already has it. */
export type OnDemand<T> = {readonly value: T | undefined; load: () => Promise<T>};

/** Uses that overlap share one load; a failed one is not kept, so the next use
 * asks again (WebKit itself may repeat the failure until the app restarts). */
export function onDemand<T>(load: () => Promise<T>): OnDemand<T> {
  let value: T | undefined, pending: Promise<T> | undefined;
  return {
    get value() { return value; },
    load: () => pending ??= load().then(loaded => value = loaded, error => { pending = undefined; throw error; }),
  };
}

/** Loads the part while the calling component is on screen. Not lazy() with
 * Suspense: React keeps a fallback up for at least 300 ms once it is shown,
 * however soon the part is ready. */
export function useOnDemand<T>(part: OnDemand<T>): {value: T | undefined; error: unknown} {
  const [, setLoaded] = useState(part.value !== undefined);
  const [error, setError] = useState<unknown>();
  useEffect(() => {
    let active = true;
    part.load().then(() => { if (active) setLoaded(true); }, reason => { if (active) setError(reason); });
    return () => { active = false; };
  }, [part]);
  return {value: part.value, error};
}
