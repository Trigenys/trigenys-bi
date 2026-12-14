/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */

import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Search, FileText, LayoutGrid, Sigma, Table2, DatabaseZap, Zap } from 'lucide-react';
import { useBiStore } from '../../store/useBiStore';
import {
  buildCommandItems,
  filterCommandItems,
  COMMAND_GROUP_LABEL,
  CommandItem,
  CommandItemType,
} from '../../lib/commandPalette';

const GROUP_ORDER: CommandItemType[] = ['page', 'visual', 'measure', 'table', 'column', 'query', 'action'];

const GROUP_ICON: Record<CommandItemType, React.ElementType> = {
  page: FileText,
  visual: LayoutGrid,
  measure: Sigma,
  table: Table2,
  column: Table2,
  query: DatabaseZap,
  action: Zap,
};

/**
 * v0.13 Rodada 2 (Frente E): Paleta de Comandos (Ctrl+K / Ctrl+Shift+P).
 * Busca fuzzy (sem acento, sem diferenciar maiúsculas) em páginas,
 * visuais, medidas, tabelas/colunas, consultas do Power Query e TODAS as
 * ações do registro de atalhos — ver `src/lib/commandPalette.ts`.
 *
 * Acessibilidade: `role="dialog"` no overlay, `role="listbox"` na lista,
 * `aria-activedescendant` apontando para a opção realçada, navegação só
 * por teclado (setas, Enter, Esc) sem precisar de mouse.
 */
export const CommandPalette: React.FC = () => {
  const open = useBiStore(s => s.commandPaletteOpen);
  const setOpen = useBiStore(s => s.setCommandPaletteOpen);
  const recentIds = useBiStore(s => s.recentCommandIds);
  const addRecentId = useBiStore(s => s.addRecentCommandId);
  const language = useBiStore(s => s.language);

  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  // Snapshot do estado completo só quando a paleta abre, p/ não reconstruir
  // a lista (páginas x visuais x medidas x tabelas x colunas) a cada tecla.
  const allItems = useMemo<CommandItem[]>(() => {
    if (!open) return [];
    return buildCommandItems(useBiStore.getState());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const filtered = useMemo(
    () => filterCommandItems(allItems, query, recentIds),
    [allItems, query, recentIds]
  );

  useEffect(() => {
    if (open) {
      setQuery('');
      setActiveIndex(0);
      // Foca o input no próximo tick (o modal acabou de montar).
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [open]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  const groups = useMemo(() => {
    const byType = new Map<CommandItemType, CommandItem[]>();
    for (const item of filtered) {
      const list = byType.get(item.type) || [];
      list.push(item);
      byType.set(item.type, list);
    }
    return GROUP_ORDER.map(type => ({ type, items: byType.get(type) || [] })).filter(g => g.items.length > 0);
  }, [filtered]);

  const runItem = (item: CommandItem) => {
    addRecentId(item.id);
    item.run();
    setOpen(false);
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      setOpen(false);
      return;
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setActiveIndex(i => Math.min(i + 1, filtered.length - 1));
      return;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      setActiveIndex(i => Math.max(i - 1, 0));
      return;
    }
    if (e.key === 'Enter') {
      e.preventDefault();
      const item = filtered[activeIndex];
      if (item) runItem(item);
    }
  };

  // Mantém o item ativo visível ao navegar pelas setas.
  useEffect(() => {
    const el = listRef.current?.querySelector(`[data-index="${activeIndex}"]`);
    el?.scrollIntoView?.({ block: 'nearest' });
  }, [activeIndex]);

  if (!open) return null;

  const activeId = filtered[activeIndex] ? `command-palette-option-${filtered[activeIndex].id}` : undefined;

  return (
    <div
      className="fixed inset-0 z-[200] flex items-start justify-center pt-[12vh] bg-black/40 backdrop-blur-xs"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Paleta de comandos"
        className="w-full max-w-xl mx-4 bg-white dark:bg-slate-900 rounded-lg shadow-2xl border border-slate-200 dark:border-slate-700 overflow-hidden flex flex-col max-h-[70vh]"
        onKeyDown={handleKeyDown}
      >
        <div className="flex items-center gap-2 px-3 py-2.5 border-b border-slate-200 dark:border-slate-700">
          <Search className="w-4 h-4 text-slate-400 shrink-0" />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Buscar páginas, visuais, medidas, tabelas, ações… ('>' ações, '#' medidas, '@' páginas)"
            className="flex-1 bg-transparent outline-none text-sm text-slate-800 dark:text-slate-100 placeholder:text-slate-400"
            role="combobox"
            aria-expanded={true}
            aria-controls="command-palette-listbox"
            aria-activedescendant={activeId}
            autoComplete="off"
            spellCheck={false}
          />
          <kbd className="text-[10px] px-1.5 py-0.5 rounded border border-slate-300 dark:border-slate-600 text-slate-400 shrink-0">
            Esc
          </kbd>
        </div>

        <div
          ref={listRef}
          id="command-palette-listbox"
          role="listbox"
          aria-label="Resultados da paleta de comandos"
          className="flex-1 overflow-y-auto py-1"
        >
          {filtered.length === 0 && (
            <div className="px-4 py-8 text-center text-sm text-slate-400">Nenhum resultado</div>
          )}
          {(() => {
            let runningIndex = -1;
            return groups.map(group => {
              const Icon = GROUP_ICON[group.type];
              return (
                <div key={group.type} className="mb-1">
                  <div className="px-3 pt-2 pb-1 text-[11px] font-semibold uppercase tracking-wide text-slate-400">
                    {COMMAND_GROUP_LABEL[group.type][language] || COMMAND_GROUP_LABEL[group.type]['pt-BR']}
                  </div>
                  {group.items.map(item => {
                    runningIndex += 1;
                    const idx = runningIndex;
                    const isActive = idx === activeIndex;
                    return (
                      <div
                        key={item.id}
                        id={`command-palette-option-${item.id}`}
                        data-index={idx}
                        role="option"
                        aria-selected={isActive}
                        onMouseEnter={() => setActiveIndex(idx)}
                        onClick={() => runItem(item)}
                        className={`flex items-center gap-2.5 px-3 py-2 cursor-pointer text-sm ${
                          isActive
                            ? 'bg-amber-100 dark:bg-amber-900/40 text-slate-900 dark:text-slate-50'
                            : 'text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800'
                        }`}
                      >
                        <Icon className="w-3.5 h-3.5 shrink-0 text-slate-400" />
                        <div className="flex-1 min-w-0">
                          <div className="truncate">{item.label}</div>
                          {item.sublabel && (
                            <div className="truncate text-[11px] text-slate-400">{item.sublabel}</div>
                          )}
                        </div>
                        {item.shortcutHint && (
                          <kbd className="text-[10px] px-1.5 py-0.5 rounded border border-slate-300 dark:border-slate-600 text-slate-400 shrink-0">
                            {item.shortcutHint}
                          </kbd>
                        )}
                      </div>
                    );
                  })}
                </div>
              );
            });
          })()}
        </div>
      </div>
    </div>
  );
};
