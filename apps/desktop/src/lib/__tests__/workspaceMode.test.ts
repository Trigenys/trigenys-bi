import { describe, expect, it } from 'vitest';
import { WORKSPACE_MODES, showNavigationView, normalizeWorkspaceMode, effectiveRibbonTab, workspaceModeLabels } from '../workspaceMode';
import type { ActiveView } from '../../types/bi';
const views: ActiveView[] = ['report','data','model','query','daxquery','daxcompliance','metabase','dashboard','governance'];
describe('progressive disclosure', () => {
  it('exposes core features in essential mode and all views in expert', () => {
    expect(views.filter(v => showNavigationView('essential',v))).toEqual(['report','data','dashboard']);
    expect(views.filter(v => showNavigationView('analyst',v))).toEqual(['report','data','model','query','metabase','dashboard']);
    expect(views.filter(v => showNavigationView('expert',v))).toEqual(views);
  });
  it('preserves active advanced editor on a mode change or shortcut', () => {
    expect(showNavigationView('essential','daxquery','daxquery')).toBe(true);
    expect(showNavigationView('essential','daxquery','report')).toBe(false);
  });
  it('uses a visible ribbon tab and restores expert modeling', () => {
    expect(effectiveRibbonTab('essential','modelagem')).toBe('inicio');
    expect(effectiveRibbonTab('expert','modelagem')).toBe('modelagem');
  });
  it('supports all four languages and validates persisted input', () => {
    expect(normalizeWorkspaceMode('bad')).toBe('essential');
    for (const labels of Object.values(workspaceModeLabels)) {
      for (const mode of WORKSPACE_MODES) expect(labels[mode].length).toBeGreaterThan(0);
    }
    expect(workspaceModeLabels['fr-FR'].essential).toBe('Essentiel');
  });
});
