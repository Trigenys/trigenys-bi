/**
 * v0.12 Rodada 2, Frente D1: ponte entre a UI (modais de medida,
 * DaxImportModal, DaxQueryView, DaxComplianceView, DaxAiAssistantModal) e
 * os comandos Tauri nativos em Rust (`dax_validate`/`dax_query_execute`,
 * `src-tauri/src/dax/query_view/**`).
 *
 * Desde a v0.12 o VetroBI é SOMENTE desktop (sem modo navegador) e este
 * módulo não tem mais fallback para o motor TS: toda validação/avaliação
 * de DAX passa pelo `dax_validate` do Rust. Isso resolve a divergência
 * relatada no contrato (TS e Rust rodando em paralelo e discordando, ex.:
 * "A coluna [] não existe" ao lado de "Sintaxe DAX válida") -- agora só
 * existe UMA resposta, vinda do Rust.
 */
import {
  daxValidateNative,
  NativeDaxValidateContext,
  NativeDaxDiagnostic,
} from './tauriBridge';

export interface UnifiedDaxValidationResult {
  isValid: boolean;
  /** Alias de `isValid`, mantido pelos chamadores legados. */
  valid: boolean;
  errorMessage?: string;
  error?: string;
  referencedTables: string[];
  referencedColumns: string[];
  referencedMeasures: string[];
  /** Posição (1-based) do primeiro diagnóstico, quando disponível. */
  line?: number;
  column?: number;
  length?: number;
  diagnostics?: NativeDaxDiagnostic[];
  resultType?: string | null;
  sampleValue?: any;
  /** Sempre 'native': validado pelo comando Tauri `dax_validate` (Rust). */
  engine: 'native';
}

/**
 * Evaluates a single DAX expression (e.g. a measure's formula) in the
 * model's unfiltered scope, for places that just want "what's the current
 * value" (AI narrative summaries, etc.) rather than full validation UI.
 * Reuses `dax_validate`'s own evaluation (context `'measure'` already
 * evaluates and returns `sampleValue` when the expression is valid) so
 * there's no separate native "evaluate" path to keep in sync.
 */
export async function evaluateMeasureDax(formula: string, _tables?: unknown, _measures?: unknown): Promise<any> {
  const native = await daxValidateNative(formula, 'measure');
  if (!native.ok) {
    throw new Error(native.diagnostics[0]?.message || 'Erro ao avaliar a fórmula DAX.');
  }
  return native.sampleValue;
}

/**
 * Valida uma expressão DAX (medida/coluna calculada/tabela calculada/
 * cálculo visual) usando `dax_validate` (Rust). `table` dá contexto de
 * linha (RELATED, colunas da própria linha) para `calculatedColumn`.
 * `tables`/`measures` ficam no sinal por compatibilidade com os
 * chamadores existentes; o Rust já conhece o modelo sincronizado.
 */
export async function validateDaxFormula(
  formula: string,
  _tables?: unknown,
  _measures?: unknown,
  context: NativeDaxValidateContext = 'measure',
  table?: string
): Promise<UnifiedDaxValidationResult> {
  if (!formula.trim()) {
    return {
      isValid: true,
      valid: true,
      referencedTables: [],
      referencedColumns: [],
      referencedMeasures: [],
      engine: 'native',
    };
  }
  const native = await daxValidateNative(formula, context, table);
  const first = native.diagnostics[0];
  const errorMessage = first ? `${first.message} (linha ${first.line}, coluna ${first.column})` : undefined;
  return {
    isValid: native.ok,
    valid: native.ok,
    errorMessage,
    error: errorMessage,
    referencedTables: [],
    referencedColumns: [],
    referencedMeasures: [],
    line: first?.line,
    column: first?.column,
    length: first?.length,
    diagnostics: native.diagnostics,
    resultType: native.resultType,
    sampleValue: native.sampleValue,
    engine: 'native',
  };
}
