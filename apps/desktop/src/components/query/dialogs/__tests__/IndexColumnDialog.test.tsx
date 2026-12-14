// @vitest-environment jsdom
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { IndexColumnDialog } from '../IndexColumnDialog';

describe('IndexColumnDialog', () => {
  it('defaults to Índice/0/1 when adding a new step', () => {
    const onApply = vi.fn();
    render(<IndexColumnDialog onClose={() => {}} onApply={onApply} />);
    fireEvent.click(screen.getByText('OK'));
    expect(onApply).toHaveBeenCalledWith({ newColumn: 'Índice', start: 0, step: 1 });
  });

  it('Bug 3: editing an existing addIndexColumn step opens prefilled and edits the same step', () => {
    const onApply = vi.fn();
    render(<IndexColumnDialog initial={{ newColumn: 'Seq', start: 1, step: 2 }} onClose={() => {}} onApply={onApply} />);

    expect((screen.getByDisplayValue('Seq') as HTMLInputElement).value).toBe('Seq');
    expect((screen.getByDisplayValue('1') as HTMLInputElement).value).toBe('1');
    expect((screen.getByDisplayValue('2') as HTMLInputElement).value).toBe('2');

    fireEvent.click(screen.getByText('OK'));

    expect(onApply).toHaveBeenCalledWith({ newColumn: 'Seq', start: 1, step: 2 });
  });
});
