const inFlight = new Set<string>();

export type FlightResult<T> = { status: "success"; value: T } | { status: "skipped" };

export type ActionOutcome<T = void> =
  | { status: "success"; value: T }
  | { status: "skipped" }
  | { status: "failed"; error: unknown };

function normalizeKeys(keys: string | readonly string[]): string[] {
  return [...new Set(typeof keys === "string" ? [keys] : keys)];
}

/**
 * Atomically acquire all resource keys, then run the task. A conflicting
 * caller gets an explicit skipped result without invoking the task or toast.
 * Task errors release every key and propagate to the caller.
 */
export async function runSingleFlight<T>(
  keys: string | readonly string[],
  task: () => Promise<T>,
): Promise<FlightResult<T>> {
  const list = normalizeKeys(keys);
  if (list.some((key) => inFlight.has(key))) return { status: "skipped" };
  for (const key of list) inFlight.add(key);
  try {
    return { status: "success", value: await task() };
  } finally {
    for (const key of list) inFlight.delete(key);
  }
}

export function isSingleFlightPending(keys: string | readonly string[]): boolean {
  return normalizeKeys(keys).some((key) => inFlight.has(key));
}
