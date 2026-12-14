import React, { useState } from 'react';
import { X, FileDown, Loader2 } from 'lucide-react';
import { toPng } from 'html-to-image';
import { useBiStore } from '../../store/useBiStore';
import { useTranslation } from '../../i18n';
import { exportReportPdf, pickSaveReportPdfDialog, PdfPageInput, PdfPageSize } from '../../bridge/tauriBridge';

interface ReportPdfExportModalProps {
  onClose: () => void;
}

/**
 * v0.13 Rodada 2, Frente D (docs/V013.md §D): exportação do relatório
 * inteiro em PDF (uma página do relatório por folha).
 *
 * Abordagem escolhida (ver relatório da rodada): renderizar cada página
 * para PNG em alta resolução no frontend (a mesma `#vetrobi-report-canvas`
 * que o usuário já vê, com o ECharts/DOM reais — sem duplicar a lógica de
 * desenho num motor de render separado) e montar o PDF multipágina no
 * Rust (`export_report_pdf`, `printpdf`). Isso evita depender de um motor
 * headless externo, que não está disponível de forma confiável no
 * WebKitGTK deste ambiente — ver `docs/CLI.md` para o motivo de a CLI não
 * oferecer `--pdf` por esse mesmo motivo (precisa da janela real).
 *
 * Progresso/cancelamento: uma página por vez, com uma pausa de dois
 * quadros de animação para o ECharts/DOM assentarem antes da captura; o
 * botão Cancelar interrompe no próximo quadro (sem deixar a UI travada).
 */
export const ReportPdfExportModal: React.FC<ReportPdfExportModalProps> = ({ onClose }) => {
  const { t } = useTranslation();
  const pages = useBiStore(s => s.pages);
  const activePageId = useBiStore(s => s.activePageId);
  const setActivePageId = useBiStore(s => s.setActivePageId);

  const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set(pages.map(p => p.id)));
  const [pageSize, setPageSize] = useState<PdfPageSize>('widescreen');
  const [running, setRunning] = useState(false);
  const [current, setCurrent] = useState(0);
  const [cancelRequested, setCancelRequested] = useState(false);
  const [message, setMessage] = useState<{ kind: 'success' | 'error'; text: string } | null>(null);

  const togglePage = (id: string) => {
    setSelectedIds(prev => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const waitTwoFrames = () =>
    new Promise<void>(resolve => {
      requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
    });

  const handleExport = async () => {
    const targetPages = pages.filter(p => selectedIds.has(p.id));
    if (!targetPages.length) return;
    const path = await pickSaveReportPdfDialog('relatorio.pdf');
    if (!path) return;

    setRunning(true);
    setCancelRequested(false);
    setMessage(null);
    const renderedPages: PdfPageInput[] = [];
    const previousPageId = activePageId;

    for (let i = 0; i < targetPages.length; i++) {
      if (cancelRequested) break;
      setCurrent(i + 1);
      setActivePageId(targetPages[i].id);
      await waitTwoFrames();
      const canvas = document.getElementById('vetrobi-report-canvas');
      if (!canvas) continue;
      try {
        const dataUrl = await toPng(canvas, { pixelRatio: 2, backgroundColor: '#ffffff', cacheBust: true });
        const base64 = dataUrl.split(',')[1] || '';
        const binary = atob(base64);
        const bytes: number[] = new Array(binary.length);
        for (let j = 0; j < binary.length; j++) bytes[j] = binary.charCodeAt(j);
        renderedPages.push({ pngBytes: bytes });
      } catch {
        // Página individual falhou ao capturar — segue para a próxima em
        // vez de abortar o PDF inteiro.
      }
    }

    setActivePageId(previousPageId);

    if (cancelRequested) {
      setRunning(false);
      setMessage({ kind: 'error', text: t.exportPdf.cancelled });
      return;
    }
    if (!renderedPages.length) {
      setRunning(false);
      setMessage({ kind: 'error', text: t.exportPdf.failure.replace('{error}', 'nenhuma página renderizada') });
      return;
    }
    try {
      await exportReportPdf(renderedPages, path, pageSize);
      setMessage({ kind: 'success', text: t.exportPdf.success });
    } catch (e) {
      setMessage({ kind: 'error', text: t.exportPdf.failure.replace('{error}', String(e)) });
    } finally {
      setRunning(false);
    }
  };

  return (
    <div className="fixed inset-0 z-[200] bg-black/50 flex items-center justify-center p-4">
      <div className="bg-white dark:bg-slate-900 rounded-lg shadow-2xl w-full max-w-md border border-slate-200 dark:border-slate-700">
        <div className="flex items-center justify-between px-4 py-3 border-b border-slate-100 dark:border-slate-800">
          <h2 className="text-sm font-semibold text-slate-800 dark:text-slate-100 flex items-center gap-2">
            <FileDown className="w-4 h-4 text-amber-600" />
            {t.exportPdf.dialogTitle}
          </h2>
          <button onClick={onClose} className="p-1 rounded hover:bg-slate-100 dark:hover:bg-slate-800" disabled={running}>
            <X className="w-4 h-4 text-slate-500" />
          </button>
        </div>

        <div className="p-4 space-y-4 text-sm">
          <p className="text-xs text-slate-500 dark:text-slate-400">{t.exportPdf.dialogSubtitle}</p>

          <div>
            <label className="text-xs font-semibold text-slate-600 dark:text-slate-300 block mb-1">
              {t.exportPdf.pageSizeWidescreen} / {t.exportPdf.pageSizeA4}
            </label>
            <div className="flex gap-2">
              <button
                onClick={() => setPageSize('widescreen')}
                disabled={running}
                className={`flex-1 px-2 py-1.5 rounded border text-xs ${
                  pageSize === 'widescreen'
                    ? 'border-amber-500 bg-amber-50 dark:bg-amber-950/40 text-amber-700 dark:text-amber-300 font-semibold'
                    : 'border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300'
                }`}
              >
                {t.exportPdf.pageSizeWidescreen}
              </button>
              <button
                onClick={() => setPageSize('a4-landscape')}
                disabled={running}
                className={`flex-1 px-2 py-1.5 rounded border text-xs ${
                  pageSize === 'a4-landscape'
                    ? 'border-amber-500 bg-amber-50 dark:bg-amber-950/40 text-amber-700 dark:text-amber-300 font-semibold'
                    : 'border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300'
                }`}
              >
                {t.exportPdf.pageSizeA4}
              </button>
            </div>
          </div>

          <div>
            <label className="text-xs font-semibold text-slate-600 dark:text-slate-300 block mb-1">
              {selectedIds.size === pages.length ? t.exportPdf.allPages : t.exportPdf.selectedPages}
            </label>
            <div className="max-h-40 overflow-y-auto border border-slate-200 dark:border-slate-700 rounded divide-y divide-slate-100 dark:divide-slate-800">
              {pages.map(p => (
                <label
                  key={p.id}
                  className="flex items-center gap-2 px-2 py-1.5 text-xs text-slate-700 dark:text-slate-200 cursor-pointer"
                >
                  <input
                    type="checkbox"
                    checked={selectedIds.has(p.id)}
                    disabled={running}
                    onChange={() => togglePage(p.id)}
                  />
                  <span className="truncate">{p.name}</span>
                </label>
              ))}
            </div>
          </div>

          {running && (
            <div className="flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300">
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
              <span>{t.exportPdf.progressLabel.replace('{current}', String(current)).replace('{total}', String(selectedIds.size))}</span>
            </div>
          )}
          {message && (
            <div className={`text-xs ${message.kind === 'success' ? 'text-emerald-600 dark:text-emerald-400' : 'text-red-600 dark:text-red-400'}`}>
              {message.text}
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-slate-100 dark:border-slate-800">
          {running ? (
            <button
              onClick={() => setCancelRequested(true)}
              className="px-3 py-1.5 rounded text-xs font-semibold border border-red-300 text-red-600 hover:bg-red-50 dark:hover:bg-red-950/40"
            >
              {t.exportPdf.cancel}
            </button>
          ) : (
            <>
              <button
                onClick={onClose}
                className="px-3 py-1.5 rounded text-xs font-semibold border border-slate-300 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800"
              >
                {t.exportPdf.cancel}
              </button>
              <button
                onClick={handleExport}
                disabled={selectedIds.size === 0}
                className="px-3 py-1.5 rounded text-xs font-semibold bg-amber-600 text-white hover:bg-amber-700 disabled:opacity-50"
              >
                {t.exportPdf.savePdf}
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
};
