import { create } from 'zustand';
import { BiState } from './types';
import { createModelSlice } from './slices/modelSlice';
import { createReportSlice } from './slices/reportSlice';
import { createPowerQuerySlice } from './slices/powerQuerySlice';
import { createUiSlice, PRESET_THEMES } from './slices/uiSlice';
import { createHistorySlice } from './slices/historySlice';
import { createProjectSlice } from './slices/projectSlice';
import { createPaletteSlice } from './slices/paletteSlice';
import { initSystemThemeListener, applyThemeToDocument } from '../services/themeService';

export type { BiState };
export { PRESET_THEMES };
export { hasEtlQuery } from './helpers/etlQuery';
export { uniqueStepName } from '../services/etl/stepNaming';
export type { ApplyAllQueriesResult } from './slices/powerQuerySlice';
export type { RecentProjectEntry } from './helpers/recentProjects';

/**
 * v0.12 Rodada 3 (Frente E): useBiStore continua expondo o MESMO estado e
 * as MESMAS acoes de sempre (ver src/store/types.ts BiState) -- a unica
 * mudanca e organizacional: cada dominio (modelo, relatorio, Power Query,
 * UI, historico de undo/redo, sincronizacao com o Rust) agora vive no seu
 * proprio slice em src/store/slices/** , no padrao de slices do Zustand
 * (StateCreator<BiState, [], [], XSlice>). Nenhum componente precisa mudar.
 */
export const useBiStore = create<BiState>()((...a) => ({
  ...createModelSlice(...a),
  ...createReportSlice(...a),
  ...createPowerQuerySlice(...a),
  ...createUiSlice(...a),
  ...createHistorySlice(...a),
  ...createProjectSlice(...a),
  ...createPaletteSlice(...a),
}));

if (typeof window !== 'undefined') {
  initSystemThemeListener((isSystemDark) => {
    if (useBiStore.getState().themeMode === 'system') {
      applyThemeToDocument('system');
      useBiStore.setState({ isDarkMode: isSystemDark });
    }
  });
}
