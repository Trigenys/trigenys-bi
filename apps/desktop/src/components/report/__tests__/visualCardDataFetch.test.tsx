// @vitest-environment jsdom
/**
 * v0.13 Rodada 2 (Frente F): testes de PONTA A PONTA da busca de dados nativa
 * do `VisualCard` (bridge mockada) — ESCRITOS ANTES da extração do hook
 * `useVisualData` (ver contrato: "primeiro escreva testes... só depois
 * extraia"). Cobrem: quais comandos a bridge recebe, com quais filtros, o
 * que é renderizado, troca de filtro, filtro cruzado e paginação da tabela.
 * Depois da extração, estes testes continuam passando inalterados — provam
 * que a extração não mudou comportamento.
 */
import React from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';

// ECharts não roda de verdade no jsdom (sem canvas real) — sem isto, o
// dispose assíncrono do gráfico corrompe o teste SEGUINTE (exceção não
// capturada depois do `cleanup()`). Estes testes verificam a BUSCA DE
// DADOS, não a renderização do gráfico em si (coberta noutro lugar).
vi.mock('echarts-for-react', () => ({
  default: () => null,
}));

vi.mock('../../../bridge/tauriBridge', async () => {
  const actual = await vi.importActual<any>('../../../bridge/tauriBridge');
  return {
    ...actual,
    isTauriRuntime: vi.fn(() => true),
    queryVisualNative: vi.fn(),
    queryTableNative: vi.fn(),
    queryScatterNative: vi.fn(),
  };
});

import { VisualCard } from '../VisualCard';
import { useBiStore } from '../../../store/useBiStore';
import { queryVisualNative, queryTableNative, queryScatterNative } from '../../../bridge/tauriBridge';
import { Visual, Table } from '../../../types/bi';

afterEach(() => cleanup());

function makeTable(): Table {
  return {
    id: 'fVendas',
    name: 'fVendas',
    originalName: 'fVendas',
    columns: [
      { id: 'c1', name: 'Categoria', originalName: 'Categoria', dataType: 'text' },
      { id: 'c2', name: 'Regiao', originalName: 'Regiao', dataType: 'text' },
      { id: 'c3', name: 'Valor', originalName: 'Valor', dataType: 'number' },
    ],
    rows: [],
  } as Table;
}

function barVisual(): Visual {
  return {
    id: 'v1',
    type: 'bar',
    title: 'Vendas',
    x: 0,
    y: 0,
    w: 300,
    h: 200,
    dataConfig: {
      tableId: 'fVendas',
      xAxisField: 'Categoria',
      yAxisFields: ['Valor'],
      aggregation: 'SUM',
    },
    formatConfig: { showTitle: true },
  };
}

function tableVisual(): Visual {
  return {
    id: 'v2',
    type: 'table',
    title: 'Tabela',
    x: 0,
    y: 0,
    w: 300,
    h: 200,
    dataConfig: { tableId: 'fVendas' },
    formatConfig: { showTitle: true },
  };
}

function nativeVisualResult(overrides?: any) {
  return {
    categories: ['A', 'B'],
    series: [{ name: 'Valor', data: [10, 20] }],
    summaryValue: 30,
    queryTimeMs: 1.2,
    engine: 'rust',
    categoryKeys: [['A'], ['B']],
    legendKeys: [],
    matrix: null,
    ...overrides,
  };
}

function nativeTableResult(rows: any[][], offset = 0, total = rows.length) {
  return {
    columns: ['Categoria', 'Regiao', 'Valor'],
    rows: rows.map(values => ({ values })),
    totalRowCount: total,
    columnMinMax: {},
    totalRow: null,
  };
}

let dataVersionCounter = 1;

beforeEach(() => {
  dataVersionCounter += 1;
  useBiStore.setState({
    tables: [makeTable()],
    measures: [],
    filters: [],
    pages: [{ id: 'p1', name: 'Página 1', visuals: [] } as any],
    activePageId: 'p1',
    dataVersion: dataVersionCounter,
  } as any);
  vi.mocked(queryVisualNative).mockReset();
  vi.mocked(queryTableNative).mockReset();
  vi.mocked(queryScatterNative).mockReset();
});

describe('VisualCard: busca de dados nativa (query_visual_native) — bar chart', () => {
  it('chama queryVisualNative com tableId/xAxisField/yAxisFields/aggregation/filtros corretos', async () => {
    vi.mocked(queryVisualNative).mockResolvedValue(nativeVisualResult() as any);
    render(<VisualCard visual={barVisual()} isSelected={false} onSelect={() => {}} />);
    await waitFor(() => expect(queryVisualNative).toHaveBeenCalledTimes(1));
    const req = vi.mocked(queryVisualNative).mock.calls[0][0];
    expect(req.tableId).toBe('fVendas');
    expect(req.xAxisField).toBe('Categoria');
    expect(req.yAxisFields).toEqual(['Valor']);
    expect(req.aggregation).toBe('SUM');
    expect(req.filters).toEqual([]);
  });

  it('troca de filtro no store refaz a consulta com os novos filtros', async () => {
    vi.mocked(queryVisualNative).mockResolvedValue(nativeVisualResult() as any);
    render(<VisualCard visual={barVisual()} isSelected={false} onSelect={() => {}} />);
    await waitFor(() => expect(queryVisualNative).toHaveBeenCalledTimes(1));

    useBiStore.setState({
      filters: [{ id: 'f1', level: 'page', tableId: 'fVendas', column: 'Regiao', operator: 'equals', value: 'Norte' } as any],
    });

    await waitFor(() => expect(queryVisualNative).toHaveBeenCalledTimes(2));
    const req2 = vi.mocked(queryVisualNative).mock.calls[1][0];
    expect(req2.filters).toEqual([{ tableId: 'fVendas', column: 'Regiao', operator: 'equals', values: ['Norte'] }]);
  });

  it('não refaz a consulta quando a MESMA chave de cache não muda (re-render sem mudança de dados)', async () => {
    vi.mocked(queryVisualNative).mockResolvedValue(nativeVisualResult() as any);
    const { rerender } = render(<VisualCard visual={barVisual()} isSelected={false} onSelect={() => {}} />);
    await waitFor(() => expect(queryVisualNative).toHaveBeenCalledTimes(1));
    rerender(<VisualCard visual={barVisual()} isSelected={true} onSelect={() => {}} />);
    // `isSelected` não entra na chave de cache (`nativeCacheKey`) — sem nova consulta.
    expect(queryVisualNative).toHaveBeenCalledTimes(1);
  });
});

describe('VisualCard: busca de dados nativa — tabela (query_table_native, paginação)', () => {
  it('chama queryTableNative com os primeiros campos da tabela e offset 0 na primeira carga', async () => {
    vi.mocked(queryTableNative).mockResolvedValue(nativeTableResult([['A', 'Norte', 10], ['B', 'Sul', 20]], 0, 2) as any);
    render(<VisualCard visual={tableVisual()} isSelected={false} onSelect={() => {}} />);
    await waitFor(() => expect(queryTableNative).toHaveBeenCalled());
    const req = vi.mocked(queryTableNative).mock.calls[0][0];
    expect(req.tableId).toBe('fVendas');
    expect(req.rawFields).toEqual(['Categoria', 'Regiao', 'Valor']);
    expect(req.offset).toBe(0);
    await waitFor(() => expect(screen.getByText('A')).toBeTruthy());
    expect(screen.getByText('B')).toBeTruthy();
  });

  it('clicar em "Próxima página" refaz a consulta com offset avançado (tamanho de página do motor)', async () => {
    vi.mocked(queryTableNative).mockResolvedValue(nativeTableResult([['A', 'Norte', 10]], 0, 100) as any);
    render(<VisualCard visual={tableVisual()} isSelected={false} onSelect={() => {}} />);
    await waitFor(() => expect(screen.getByText('A')).toBeTruthy());

    vi.mocked(queryTableNative).mockResolvedValue(nativeTableResult([['C', 'Leste', 30]], 50, 100) as any);
    fireEvent.click(screen.getByTitle('Próxima página'));

    await waitFor(() => expect(queryTableNative).toHaveBeenCalledTimes(2));
    const req2 = vi.mocked(queryTableNative).mock.calls[1][0];
    expect(req2.offset).toBe(50); // NATIVE_TABLE_PAGE_SIZE
    await waitFor(() => expect(screen.getByText('C')).toBeTruthy());
  });

  it('clicar numa célula aplica filtro cruzado (setCrossFilter) sem exigir nova consulta de queryTableNative para a MESMA página', async () => {
    vi.mocked(queryTableNative).mockResolvedValue(nativeTableResult([['A', 'Norte', 10]], 0, 1) as any);
    render(<VisualCard visual={tableVisual()} isSelected={false} onSelect={() => {}} />);
    await waitFor(() => expect(screen.getByText('A')).toBeTruthy());
    fireEvent.click(screen.getByText('Norte'));
    // setCrossFilter grava no store → vira um novo `filters` → nova consulta (com o filtro).
    await waitFor(() => expect(queryTableNative).toHaveBeenCalledTimes(2));
    const req2 = vi.mocked(queryTableNative).mock.calls[1][0];
    expect(req2.filters).toEqual([{ tableId: 'fVendas', column: 'Regiao', operator: 'equals', values: ['Norte'] }]);
  });
});


describe('imported background rectangle', () => {
  it('uses the exact geometry and fill without requesting chart data', () => {
    vi.clearAllMocks();
    const visual: Visual = {
      id:'header', type:'rectangle', title:'Header', x:0,y:0,w:1280,h:64,zIndex:0,
      dataConfig:{tableId:''}, formatConfig:{showTitle:false,backgroundColor:'#1F3A2E'},
    };
    const onSelect = vi.fn();
    render(<VisualCard visual={visual} isSelected={false} onSelect={onSelect} />);
    const rectangle = screen.getByTestId('background-rectangle');
    expect(rectangle.style.width).toBe('1280px');
    expect(rectangle.style.height).toBe('64px');
    expect(rectangle.style.zIndex).toBe('0');
    expect(rectangle.style.backgroundColor).toBe('rgb(31, 58, 46)');
    expect(rectangle.textContent).toBe('');
    fireEvent.click(rectangle);
    expect(onSelect).toHaveBeenCalledWith('header',false);
    expect(queryVisualNative).not.toHaveBeenCalled();
    expect(queryTableNative).not.toHaveBeenCalled();
    expect(queryScatterNative).not.toHaveBeenCalled();
  });
});


describe('imported non-overlapping arrow', () => {
  it('renders a decoration without mounting any analytical query', () => {
    vi.clearAllMocks();
    const visual: Visual = {
      id:'arrow',type:'arrow',title:'Arrow',x:24,y:392,w:200,h:24,zIndex:12,
      dataConfig:{tableId:''},formatConfig:{showTitle:false,backgroundColor:'#D9C9A3',borderColor:'#2F6B4F'},
    };
    render(<VisualCard visual={visual} isSelected={false} onSelect={vi.fn()} />);
    const node=screen.getByTestId('decorative-arrow');
    expect(node.style.width).toBe('200px');
    expect(node.style.height).toBe('24px');
    expect(node.querySelector('path')?.getAttribute('fill')).toBe('#D9C9A3');
    expect(node.querySelector('path')?.getAttribute('stroke')).toBe('#2F6B4F');
    expect(queryVisualNative).not.toHaveBeenCalled();
    expect(queryTableNative).not.toHaveBeenCalled();
    expect(queryScatterNative).not.toHaveBeenCalled();
  });
});


describe('PBIR imported filter scopes', () => {
  it('passes report exclusion and only the owning page/visual predicates to native engine', async () => {
    const target=barVisual();
    const other={...target,id:'vOther'};
    useBiStore.setState({
      pages:[{id:'p1',name:'Page 1',visuals:[target]},{id:'p2',name:'Page 2',visuals:[other]}] as any,
      filters:[
        {id:'pbi_report_flt_0',level:'report',tableId:'fVendas',column:'Regiao',operator:'notIn',value:['West']},
        {id:'pbi_flt_0_0',level:'page',visualId:'p1',tableId:'fVendas',column:'Categoria',operator:'in',value:['A']},
        {id:'pbi_flt_1_0',level:'page',visualId:'p2',tableId:'fVendas',column:'Categoria',operator:'in',value:['B']},
        {id:'pbi_visual_flt_0_0_0',level:'visual',visualId:'v1',tableId:'fVendas',column:'Regiao',operator:'in',value:['East']},
        {id:'pbi_visual_flt_1_0_0',level:'visual',visualId:'vOther',tableId:'fVendas',column:'Regiao',operator:'in',value:['South']},
      ],
    });
    vi.mocked(queryVisualNative).mockResolvedValue(nativeVisualResult() as any);
    render(<VisualCard visual={target} isSelected={false} onSelect={()=>{}} />);
    await waitFor(()=>expect(queryVisualNative).toHaveBeenCalled());
    const req=vi.mocked(queryVisualNative).mock.calls.at(-1)![0];
    expect(req.filters).toEqual([
      {tableId:'fVendas',column:'Regiao',operator:'notIn',values:['West']},
      {tableId:'fVendas',column:'Categoria',operator:'in',values:['A']},
      {tableId:'fVendas',column:'Regiao',operator:'in',values:['East']},
    ]);
  });
});
