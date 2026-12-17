const inFlight = new Set<string>();

/**
 * Run an async action at most once per key while a previous invocation is
 * still pending. Duplicate callers resolve to the supplied fallback instead of
 * issuing another IPC call or showing another toast.
 */
export function runSingleFlight<T>(key: string, task: () => Promise<T>, fallback: T): Promise<T> {
  if (inFlight.has(key)) return Promise.resolve(fallback);
  inFlight.add(key);
  return task().finally(() => {
    inFlight.delete(key);
  });
}

export function isSingleFlightPending(key: string): boolean {
  return inFlight.has(key);
}
