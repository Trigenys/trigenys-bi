import { describe, expect, it } from 'vitest';
import { formatPbipOmissionWarning } from '../pbipOmissionWarning';

const pages = [{id:'page1', name:'Store Performance'}];
describe('formatPbipOmissionWarning', () => {
  it('uses the report page name and localized category', () => {
    const raw = 'PBIR: page page1: 2 omitted visual record(s) (shape); not imported.';
    expect(formatPbipOmissionWarning(raw,'fr-FR',pages)).toBe('Store Performance : 2 formes — non importé(s).');
    expect(formatPbipOmissionWarning(raw,'en-US',pages)).toBe('Store Performance : 2 shapes — not imported.');
    expect(formatPbipOmissionWarning(raw,'pt-BR',pages)).toContain('2 formas');
    expect(formatPbipOmissionWarning(raw,'es-ES',pages)).toContain('2 formas');
  });
  it('preserves unknown warnings and uses the ID if the name is missing', () => {
    expect(formatPbipOmissionWarning('Native warning','fr-FR',pages)).toBe('Native warning');
    expect(formatPbipOmissionWarning('PBIR: page missing: 1 omitted visual record(s) (image); not imported.','fr-FR',pages)).toBe('missing : 1 image — non importé(s).');
  });
  it('does not interpret malformed or unsafe counts', () => {
    const raw = 'PBIR: page page1: 999999999999999999 omitted visual record(s) (other); not imported.';
    expect(formatPbipOmissionWarning(raw,'fr-FR',pages)).toBe(raw);
  });
});
