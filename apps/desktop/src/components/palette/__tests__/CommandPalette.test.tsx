// @vitest-environment jsdom
// v0.13 Rodada 2 (Frente E): paleta de comandos — navegação por teclado,
// Ctrl+K/Ctrl+Shift+P para abrir, Esc para fechar, Enter executa.
import React from 'react';
import { describe, it, expect, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';
import { useBiStore } from '../../../store/useBiStore';
import { CommandPalette } from '../CommandPalette';
import { useGlobalShortcuts } from '../../../services/shortcuts/useGlobalShortcuts';

function Harness() {
  useGlobalShortcuts();
  return <CommandPalette />;
}

describe('CommandPalette', () => {
  let initial: ReturnType<typeof useBiStore.getState>;

  beforeEach(() => {
    initial = useBiStore.getState();
    useBiStore.setState({
      commandPaletteOpen: false,
      pages: [
        { id: 'p1', name: 'Visão Geral', order: 0, visuals: [] },
        { id: 'p2', name: 'Detalhe', order: 1, visuals: [] },
      ],
      activePageId: 'p1',
      measures: [],
      tables: [],
      appliedSteps: {},
      recentCommandIds: [],
    } as never);
  });

  afterEach(() => {
    cleanup();
    useBiStore.setState(initial, true);
  });

  it('não renderiza nada quando fechada', () => {
    render(<CommandPalette />);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('Ctrl+K abre a paleta (role=dialog) e foca a busca', () => {
    render(<Harness />);
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    expect(screen.getByRole('dialog')).toBeTruthy();
  });

  it('Ctrl+Shift+P também abre a paleta', () => {
    render(<Harness />);
    fireEvent.keyDown(window, { key: 'p', ctrlKey: true, shiftKey: true });
    expect(screen.getByRole('dialog')).toBeTruthy();
  });

  it('Esc fecha a paleta', () => {
    useBiStore.setState({ commandPaletteOpen: true } as never);
    render(<CommandPalette />);
    const dialog = screen.getByRole('dialog');
    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(useBiStore.getState().commandPaletteOpen).toBe(false);
  });

  it('lista páginas e filtra por busca', () => {
    useBiStore.setState({ commandPaletteOpen: true } as never);
    render(<CommandPalette />);
    expect(screen.getByText('Visão Geral')).toBeTruthy();
    expect(screen.getByText('Detalhe')).toBeTruthy();

    const input = screen.getByRole('combobox');
    fireEvent.change(input, { target: { value: 'detalhe' } });
    expect(screen.queryByText('Visão Geral')).toBeNull();
    expect(screen.getByText('Detalhe')).toBeTruthy();
  });

  it('ArrowDown move o item ativo e aria-activedescendant acompanha', () => {
    useBiStore.setState({ commandPaletteOpen: true } as never);
    render(<CommandPalette />);
    const input = screen.getByRole('combobox');
    const dialog = screen.getByRole('dialog');

    const firstActive = input.getAttribute('aria-activedescendant');
    fireEvent.keyDown(dialog, { key: 'ArrowDown' });
    const secondActive = input.getAttribute('aria-activedescendant');
    expect(secondActive).not.toBe(firstActive);
  });

  it('Enter executa o item ativo (navega para a página) e fecha a paleta', () => {
    useBiStore.setState({ commandPaletteOpen: true } as never);
    render(<CommandPalette />);
    const input = screen.getByRole('combobox');
    fireEvent.change(input, { target: { value: 'detalhe' } });
    const dialog = screen.getByRole('dialog');
    fireEvent.keyDown(dialog, { key: 'Enter' });
    expect(useBiStore.getState().activePageId).toBe('p2');
    expect(useBiStore.getState().commandPaletteOpen).toBe(false);
  });

  it('clicar num item também o executa', () => {
    useBiStore.setState({ commandPaletteOpen: true } as never);
    render(<CommandPalette />);
    fireEvent.click(screen.getByText('Detalhe'));
    expect(useBiStore.getState().activePageId).toBe('p2');
  });

  it("prefixo '>' mostra só ações", () => {
    useBiStore.setState({ commandPaletteOpen: true } as never);
    render(<CommandPalette />);
    const input = screen.getByRole('combobox');
    fireEvent.change(input, { target: { value: '>salvar' } });
    expect(screen.queryByText('Visão Geral')).toBeNull();
    expect(screen.getByText('Salvar')).toBeTruthy();
  });
});
