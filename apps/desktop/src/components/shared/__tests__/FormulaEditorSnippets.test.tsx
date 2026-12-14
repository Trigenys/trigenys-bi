// @vitest-environment jsdom
/**
 * v0.12 Rodada 4 (Frente H): autocomplete de snippets ligado ao editor de
 * fórmulas de medida — os itens "Snippet: ..." (nomes reais do modelo via
 * `snippetResolver`) aparecem junto das funções ao digitar e com Ctrl+Espaço;
 * escolher um insere o CORPO da medida (sem DEFINE/EVALUATE); snippets sem o
 * que o modelo precisa aparecem desabilitados, com o motivo.
 */
import React from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { FormulaEditor } from '../FormulaEditor';
import { Table, Measure } from '../../../types/bi';

afterEach(() => cleanup());

const fact: Table = {
  id: 'fVendas',
  name: 'f_Vendas',
  originalName: 'f_Vendas',
  columns: [{ name: 'Valor', dataType: 'number' }] as any,
  rows: [{ Valor: 10 }, { Valor: 20 }],
};

const dateDim: Table = {
  id: 'dCalendario',
  name: 'd_Calendario',
  originalName: 'd_Calendario',
  columns: [{ name: 'Data', dataType: 'date' }, { name: 'Ano', dataType: 'number' }] as any,
  rows: [{ Data: '2026-01-01', Ano: 2026 }],
};

const measures: Measure[] = [{ id: 'm1', name: 'Receita', tableName: 'f_Vendas', formula: 'SUM(f_Vendas[Valor])' } as any];

function TestHarness({ tables, meas }: { tables: Table[]; meas: Measure[] }) {
  const [value, setValue] = React.useState('');
  return <FormulaEditor value={value} onChange={setValue} dialect="dax" tables={tables} measures={meas} />;
}

describe('FormulaEditor: autocomplete de snippets (v0.12 Frente H)', () => {
  it('Ctrl+Espaço abre a lista completa incluindo itens "Snippet: ..."', () => {
    render(<TestHarness tables={[fact, dateDim]} meas={measures} />);
    const textarea = screen.getByPlaceholderText('Digite a fórmula aqui...');
    fireEvent.keyDown(textarea, { key: ' ', code: 'Space', ctrlKey: true });
    expect(screen.getByText(/Snippet: Acumulado no Ano/)).toBeTruthy();
  });

  it('digitar "yoy" filtra e mostra o snippet correspondente', () => {
    render(<TestHarness tables={[fact, dateDim]} meas={measures} />);
    const textarea = screen.getByPlaceholderText('Digite a fórmula aqui...') as HTMLTextAreaElement;
    fireEvent.change(textarea, { target: { value: 'yoy' } });
    fireEvent.keyUp(textarea, { key: 'y' });
    expect(screen.getByText(/Snippet: Crescimento YoY/)).toBeTruthy();
  });

  it('escolher um snippet habilitado insere o CORPO da medida com nomes reais do modelo', () => {
    const onChange = vi.fn();
    render(<FormulaEditor value="" onChange={onChange} dialect="dax" tables={[fact, dateDim]} measures={measures} />);
    const textarea = screen.getByPlaceholderText('Digite a fórmula aqui...');
    fireEvent.keyDown(textarea, { key: ' ', code: 'Space', ctrlKey: true });
    const item = screen.getByText(/Snippet: Acumulado no Ano/);
    fireEvent.click(item);
    expect(onChange).toHaveBeenCalled();
    const inserted = onChange.mock.calls[0][0] as string;
    expect(inserted).toContain('TOTALYTD');
    expect(inserted).toContain('Receita'); // nome REAL da medida, não "[Medida]" do template
    expect(inserted).toContain('d_Calendario');
  });

  it('snippet sem o que o modelo precisa aparece DESABILITADO, com o motivo, e não insere nada ao clicar', () => {
    const onChange = vi.fn();
    // Sem tabela de calendário (nem medida): snippets de inteligência de tempo ficam desabilitados.
    render(<FormulaEditor value="" onChange={onChange} dialect="dax" tables={[fact]} measures={[]} />);
    const textarea = screen.getByPlaceholderText('Digite a fórmula aqui...');
    fireEvent.keyDown(textarea, { key: ' ', code: 'Space', ctrlKey: true });
    const item = screen.getByText(/Snippet: Acumulado no Ano/);
    expect(item.closest('[title]')?.getAttribute('title') || item.parentElement?.parentElement?.getAttribute('title')).toBeTruthy();
    fireEvent.click(item);
    expect(onChange).not.toHaveBeenCalled();
  });

  it('dialect="column" não mostra snippets (só o editor de MEDIDA liga esse autocomplete)', () => {
    render(<FormulaEditor value="" onChange={() => {}} dialect="column" tables={[fact, dateDim]} measures={measures} />);
    const textarea = screen.getByPlaceholderText('Digite a fórmula aqui...');
    fireEvent.keyDown(textarea, { key: ' ', code: 'Space', ctrlKey: true });
    expect(screen.queryByText(/Snippet:/)).toBeNull();
  });
});
