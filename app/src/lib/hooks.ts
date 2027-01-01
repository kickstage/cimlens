import { useCallback, useEffect, useLayoutEffect, useRef, useState, type DependencyList } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

/** The value as of the last render, for what runs later: a handler that awaits, a listener set up once. */
export function useLatest<T>(value: T) {
  const ref = useRef(value);
  useLayoutEffect(() => {
    ref.current = value;
  });
  return ref;
}

/** A function that stays the same and always calls the newest `fn`: safe to hand to listeners and memoised children. */
export function useEvent<A extends unknown[], R>(fn: (...args: A) => R): (...args: A) => R {
  const latest = useLatest(fn);
  return useCallback((...args: A) => latest.current(...args), [latest]);
}

/**
 * Something fetched, and fetched again when `deps` change. While the next answer is on its way `data`
 * stays what it was, so a list does not blink; an answer that was overtaken is dropped.
 */
export function useResource<T>(fetcher: () => Promise<T> | T, deps: DependencyList) {
  const [state, setState] = useState<{ data: T | undefined; loading: boolean; error: unknown }>({ data: undefined, loading: true, error: undefined });
  const [nonce, setNonce] = useState(0);
  const fetch = useLatest(fetcher);
  useEffect(() => {
    let live = true;
    setState((s) => (s.loading ? s : { ...s, loading: true }));
    Promise.resolve()
      .then(() => fetch.current())
      .then(
        (data) => live && setState({ data, loading: false, error: undefined }),
        (error) => live && setState((s) => ({ data: s.data, loading: false, error })),
      );
    return () => {
      live = false;
    };
  }, [...deps, nonce]);
  const refetch = useCallback(() => setNonce((n) => n + 1), []);
  const mutate = useCallback((data: T) => setState({ data, loading: false, error: undefined }), []);
  return { ...state, refetch, mutate };
}

/** Listen to an event of this window for as long as the component is there. */
export function useWindowEvent<T>(event: string, handler: (payload: T) => void) {
  const latest = useLatest(handler);
  useEffect(() => {
    let gone = false;
    let unlisten: (() => void) | undefined;
    getCurrentWebviewWindow()
      .listen<T>(event, (e) => latest.current(e.payload))
      .then((un) => (gone ? un() : (unlisten = un)));
    return () => {
      gone = true;
      unlisten?.();
    };
  }, [event, latest]);
}
