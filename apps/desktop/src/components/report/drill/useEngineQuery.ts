import { useEffect, useState } from 'react';

const nativeCache = new Map<string, unknown>();

/**
 * Executa uma consulta de drill/matriz pelo motor nativo (Tauri), com cache
 * por chave e `data: null` enquanto a resposta não chega.
 *
 * v0.12 Rodada 2 Frente D2: o fallback TS (`runTs`) saiu — o app é só
 * desktop, o motor nativo é o único caminho (ver `docs/V012.md` Rodada 2).
 */
export function useEngineQuery<T>(
  key: string,
  enabled: boolean,
  runNative: () => Promise<T>
): { data: T | null; error: string | null } {
  const [state, setState] = useState<{ key: string; data: T | null; error: string | null }>({
    key: '',
    data: null,
    error: null,
  });

  useEffect(() => {
    if (!enabled) {
      setState({ key, data: null, error: null });
      return;
    }
    if (nativeCache.has(key)) {
      setState({ key, data: nativeCache.get(key) as T, error: null });
      return;
    }
    let cancelled = false;
    runNative()
      .then(data => {
        if (cancelled) return;
        if (nativeCache.size >= 250) nativeCache.clear();
        nativeCache.set(key, data);
        setState({ key, data, error: null });
      })
      .catch(err => {
        if (cancelled) return;
        setState({ key, data: null, error: err instanceof Error ? err.message : String(err) });
      });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, key]);

  if (state.key === key) return { data: state.data, error: state.error };
  return { data: null, error: null };
}
