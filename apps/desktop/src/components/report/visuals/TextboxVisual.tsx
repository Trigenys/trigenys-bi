import React from 'react';
import type { Visual } from '../../../types/bi';

export interface TextboxVisualProps {
  visual: Visual;
}

/** v0.12 Rodada 3, Frente F: visual `textbox`, extraído de `VisualCard.tsx`. */
export const TextboxVisual: React.FC<TextboxVisualProps> = ({ visual }) => (
  <div className="w-full h-full overflow-auto p-2 flex items-center text-xs text-slate-700 dark:text-slate-200 whitespace-pre-wrap leading-relaxed">
    {visual.formatConfig.textContent || visual.title}
  </div>
);
