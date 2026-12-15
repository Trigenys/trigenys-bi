// Adaptador para os 6 comandos Tauri do ETL (docs/ETL_V09.md).
// v0.12 Rodada 2 (passo final): o VetroBI é só desktop — saiu o motor ETL
// de fallback do navegador (mesclagens, M, agregações reimplementadas em TS
// só para rodar fora do Tauri). Fora do Tauri agora é erro, não um motor
// limitado paralelo.
import { invoke } from '@tauri-apps/api/core';
import { isTauriRuntime } from '../../bridge/tauriBridge';
import { EtlFromMResult, EtlLoadRawResult, EtlPreviewResult, EtlQuery, EtlSource, ImportedTablePayload } from '../../types/etl';

function requireTauri(op: string): never {
  throw new Error(`[etlClient] ${op}: o VetroBI é um aplicativo desktop e precisa rodar dentro do Tauri.`);
}

export async function etlLoadRaw(args: { query: string; source: EtlSource; pbipRoot?: string }): Promise<EtlLoadRawResult> {
  if (!isTauriRuntime()) requireTauri('etlLoadRaw');
  return invoke('etl_load_raw', args);
}

export async function etlPreview(args: { query: EtlQuery; uptoStep?: number; limit?: number }): Promise<EtlPreviewResult> {
  if (!isTauriRuntime()) requireTauri('etlPreview');
  return invoke('etl_preview', args);
}

/** `null`: a consulta não produz colunas (tabela que só hospeda medidas). */
export async function etlApply(args: { query: EtlQuery; targetTable: string }): Promise<ImportedTablePayload | null> {
  if (!isTauriRuntime()) requireTauri('etlApply');
  return invoke('etl_apply', args);
}

export async function etlToM(args: { query: EtlQuery }): Promise<string> {
  if (!isTauriRuntime()) requireTauri('etlToM');
  return invoke('etl_to_m', args);
}

export async function etlFromM(args: { name: string; m: string }): Promise<EtlFromMResult> {
  if (!isTauriRuntime()) requireTauri('etlFromM');
  return invoke('etl_from_m', args);
}

/** Rodada 2: expressão M só da etapa `index`, como a barra de fórmulas do Power Query. */
export async function etlStepM(args: { query: EtlQuery; index: number }): Promise<string> {
  if (!isTauriRuntime()) requireTauri('etlStepM');
  return invoke('etl_step_m', args);
}

/** One native transaction. Do not retry via per-table imports on failure. */
export async function etlRefreshBatch(args: { queries: EtlQuery[]; pbipRoot?: string }): Promise<ImportedTablePayload[]> {
  if (!isTauriRuntime()) requireTauri('etlRefreshBatch');
  return invoke('etl_refresh_batch', args);
}

export async function etlCancelBatch():Promise<boolean>{return invoke('etl_cancel_batch');}
