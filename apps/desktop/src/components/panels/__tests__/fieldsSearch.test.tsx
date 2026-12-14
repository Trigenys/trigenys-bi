// @vitest-environment jsdom
// Busca do painel Dados/Campos: filtra colunas e medidas, ignora maiúsculas e
// acentos, mostra a tabela inteira quando o nome dela bate e expande as tabelas
// com resultado (antes, a busca só filtrava colunas de tabelas já expandidas).
import React from 'react';
import { describe, it, expect, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';
import { useBiStore } from '../../../store/useBiStore';
import { FieldsPane, normalizeSearch } from '../FieldsPane';

const col = (name: string, type = 'text') => ({ id: name, name, type });

describe('FieldsPane — pesquisa', () => {
  let initial: ReturnType<typeof useBiStore.getState>;
  beforeEach(() => {
    initial = useBiStore.getState();
    useBiStore.setState({
      tables: [
        { id: 'fLancamentos', name: 'fLançamentos', columns: [col('Data', 'date'), col('Descrição'), col('Valor', 'number')], rows: [] },
        { id: 'dCalendario', name: 'dCalendario', columns: [col('Data', 'date'), col('Mês/Ano'), col('Semestre')], rows: [] },
        { id: 'Medidas', name: 'Medidas', columns: [], rows: [] },
      ],
      measures: [
        { id: 'm1', name: 'Faturamento', tableName: 'Medidas', formula: '1', format: 'currency' },
        { id: 'm2', name: 'Valor Assinado', tableName: 'Medidas', formula: '1', format: 'currency' },
      ],
    } as never);
  });
  afterEach(() => {
    cleanup();
    useBiStore.setState(initial, true);
  });

  const search = (text: string) => {
    const input = screen.getByPlaceholderText(/pesquis|search|buscar/i);
    fireEvent.change(input, { target: { value: text } });
  };

  it('normaliza maiúsculas e acentos', () => {
    expect(normalizeSearch(' Lançamentos ')).toBe('lancamentos');
    expect(normalizeSearch('MÊS/ANO')).toBe('mes/ano');
  });

  it('encontra medidas (antes eram ignoradas) e expande a tabela sozinho', () => {
    render(<FieldsPane />);
    search('fatur');
    expect(screen.getByText('Faturamento')).toBeTruthy();
    expect(screen.queryByText('Valor Assinado')).toBeNull();
    expect(screen.queryByText('Semestre')).toBeNull();
  });

  it('encontra colunas sem acento e esconde tabelas sem resultado', () => {
    render(<FieldsPane />);
    search('mes/ano');
    expect(screen.getByText('Mês/Ano')).toBeTruthy();
    expect(screen.queryByText('fLançamentos')).toBeNull();
    expect(screen.queryByText('Faturamento')).toBeNull();
  });

  it('nome de tabela que bate mostra a tabela inteira', () => {
    render(<FieldsPane />);
    search('lancamentos');
    expect(screen.getByText('fLançamentos')).toBeTruthy();
    expect(screen.getByText('Descrição')).toBeTruthy();
    expect(screen.queryByText('dCalendario')).toBeNull();
  });
});
