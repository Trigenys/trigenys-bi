/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */

/**
 * v0.12 Rodada 2 (passo final): o VetroBI é SOMENTE desktop. Fora do Tauri
 * (ex.: `pnpm dev` aberto num navegador comum), não existe mais um modo
 * navegador paralelo — mostra isto em vez de qualquer parte do app.
 */
export function DesktopOnlyScreen() {
  const isPtBr = typeof navigator !== 'undefined' && /^pt/i.test(navigator.language || '');

  return (
    <div className="flex h-screen w-screen items-center justify-center bg-slate-100 dark:bg-slate-950 px-6 text-center font-sans">
      <div className="max-w-md">
        <h1 className="text-xl font-bold text-slate-800 dark:text-slate-100 mb-3">
          {isPtBr ? 'O VetroBI é um aplicativo desktop' : 'VetroBI is a desktop application'}
        </h1>
        <p className="text-sm text-slate-600 dark:text-slate-300 mb-1">
          {isPtBr
            ? 'Esta página só funciona dentro do aplicativo instalado (Tauri). Baixe em:'
            : 'This page only works inside the installed (Tauri) app. Download it at:'}
        </p>
        <a
          href="https://ludoviciphilip.github.io/VetroBI/"
          target="_blank"
          rel="noreferrer"
          className="text-sm font-semibold text-sky-600 dark:text-sky-400 hover:underline"
        >
          https://ludoviciphilip.github.io/VetroBI/
        </a>
      </div>
    </div>
  );
}
