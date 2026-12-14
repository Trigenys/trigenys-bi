// @vitest-environment jsdom
import React from 'react';
import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';
import { VisualSortMenu } from '../VisualSortMenu';

afterEach(() => cleanup());

describe('VisualSortMenu — itens de exportação (v0.13 Rodada 2, Frente D)', () => {
  it('sem exportActions, só mostra os itens de classificação (comportamento antigo preservado)', () => {
    render(
      <VisualSortMenu
        fields={[{ field: 'Produto', label: 'Produto' }]}
        activeOrder="asc"
        onSelectField={() => {}}
        onSelectOrder={() => {}}
      />
    );
    fireEvent.click(screen.getByRole('button', { name: 'Mais opções' }));
    expect(screen.queryByRole('menuitem', { name: /Exportar CSV/ })).toBeNull();
  });

  it('com exportActions, mostra CSV/Excel/Copiar imagem/Salvar PNG e chama o handler certo', () => {
    const onExportCsv = vi.fn();
    const onExportXlsx = vi.fn();
    const onCopyImage = vi.fn();
    const onSavePng = vi.fn();
    render(
      <VisualSortMenu
        fields={[]}
        activeOrder="asc"
        onSelectField={() => {}}
        onSelectOrder={() => {}}
        showSortDirection={false}
        exportActions={{ onExportCsv, onExportXlsx, onCopyImage, onSavePng }}
      />
    );
    fireEvent.click(screen.getByRole('button', { name: 'Mais opções' }));

    fireEvent.click(screen.getByRole('menuitem', { name: /Exportar CSV/ }));
    expect(onExportCsv).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Mais opções' }));
    fireEvent.click(screen.getByRole('menuitem', { name: /Exportar Excel/ }));
    expect(onExportXlsx).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Mais opções' }));
    fireEvent.click(screen.getByRole('menuitem', { name: /Copiar como imagem/ }));
    expect(onCopyImage).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Mais opções' }));
    fireEvent.click(screen.getByRole('menuitem', { name: /Salvar PNG/ }));
    expect(onSavePng).toHaveBeenCalledTimes(1);
  });

  it('showSortDirection=false some com "Ordem crescente/decrescente" mesmo com campos', () => {
    render(
      <VisualSortMenu
        fields={[{ field: 'Produto', label: 'Produto' }]}
        activeOrder="asc"
        onSelectField={() => {}}
        onSelectOrder={() => {}}
        showSortDirection={false}
        exportActions={{ onExportCsv: () => {}, onExportXlsx: () => {}, onCopyImage: () => {}, onSavePng: () => {} }}
      />
    );
    fireEvent.click(screen.getByRole('button', { name: 'Mais opções' }));
    expect(screen.queryByRole('menuitemradio', { name: /Ordem decrescente/ })).toBeNull();
  });
});
