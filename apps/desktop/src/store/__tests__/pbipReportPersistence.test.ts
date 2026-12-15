import { describe, it, expect } from 'vitest';
import { migrateProjectState } from '../../lib/migrations';
import { sameRecentSource, type RecentProjectEntry } from '../helpers/recentProjects';
const path = '/synthetic/AcmeOutfitters.pbip';
const report = 'Acme Outfitters - Stores.Report';
describe('PBIP source identity', () => {
  it('preserves the source and selected report through repeated project migrations', () => {
    const state = migrateProjectState({ sourcePbipPath: path, sourcePbipReport: report });
    const reopened = migrateProjectState(JSON.parse(JSON.stringify(state)));
    expect(reopened.sourcePbipPath).toBe(path);
    expect(reopened.sourcePbipReport).toBe(report);
  });
  it('keeps old single-report projects compatible and rejects unrelated report metadata', () => {
    expect(migrateProjectState({ sourcePbipPath:path }).sourcePbipReport).toBeNull();
    expect(migrateProjectState({ sourcePbipReport:report }).sourcePbipReport).toBeNull();
    expect(migrateProjectState({ sourcePbipPath:'/x.pbix', sourcePbipReport:report }).sourcePbipReport).toBeNull();
  });
  it('does not replace a recent report merely because it shares a PBIP path', () => {
    const stores: RecentProjectEntry = { id:'stores', name:'Stores', type:'pbip', path, report, openedAt:'2026-12-15' };
    const online = {...stores, id:'online', report:'Acme Outfitters - Online.Report'};
    expect(sameRecentSource(stores,online)).toBe(false);
    expect(sameRecentSource(stores,{...stores,id:'new-id'})).toBe(true);
    expect(sameRecentSource(stores,{...stores,id:'legacy',report:undefined})).toBe(false);
  });
});
