import React, { useState } from 'react';
import { parseDashcraftInspection, type DashcraftInspection, type PbiProjectSummary } from '../../bridge/tauriBridge';
import { useTranslation } from '../../i18n';

const labels = {
  'fr-FR': {title:'Diagnostic complémentaire DashCraft', open:'Charger le rapport JSON', note:'Rapport externe non vérifié : comparez uniquement les métadonnées. Vérifiez qu’il concerne le même fichier et la même révision. Aucun calcul ni import automatique.', native:'Aperçu natif', external:'DashCraft (déclaré)', tables:'Tables', measures:'Mesures', columns:'Colonnes', relationships:'Relations', pages:'Pages', visuals:'Visuels', reports:'Rapports', warnings:'Avertissements', errors:'Erreurs', multi:'Les totaux DashCraft couvrent plusieurs modèles ou rapports ; leur périmètre peut différer.', invalid:'Impossible de lire ce rapport JSON.', limit:'Le rapport dépasse 8 Mio.', noModel:'Le rapport ne confirme pas de modèle local.'},
  'en-US': {title:'Additional DashCraft diagnostics', open:'Load JSON report', note:'Unverified external report: compare metadata only. Verify it refers to the same file and revision. No automatic calculation or import.', native:'Native preview', external:'DashCraft (reported)', tables:'Tables', measures:'Measures', columns:'Columns', relationships:'Relationships', pages:'Pages', visuals:'Visuals', reports:'Reports', warnings:'Warnings', errors:'Errors', multi:'DashCraft totals include multiple models or reports; scope may differ.', invalid:'Unable to read this JSON report.', limit:'Report exceeds 8 MiB.', noModel:'Report does not confirm a local model.'},
  'pt-BR': {title:'Diagnóstico adicional DashCraft', open:'Carregar relatório JSON', note:'Relatório externo não verificado: compare apenas metadados. Verifique o mesmo arquivo e revisão. Sem cálculo ou importação automática.', native:'Prévia nativa', external:'DashCraft (declarado)', tables:'Tabelas', measures:'Medidas', columns:'Colunas', relationships:'Relações', pages:'Páginas', visuals:'Visuais', reports:'Relatórios', warnings:'Avisos', errors:'Erros', multi:'Os totais podem incluir vários modelos ou relatórios.', invalid:'Não foi possível ler o JSON.', limit:'Relatório excede 8 MiB.', noModel:'O relatório não confirma um modelo local.'},
  'es-ES': {title:'Diagnóstico adicional DashCraft', open:'Cargar informe JSON', note:'Informe externo no verificado: compare solo metadatos. Compruebe el mismo archivo y revisión. Sin cálculo ni importación automática.', native:'Vista nativa', external:'DashCraft (declarado)', tables:'Tablas', measures:'Medidas', columns:'Columnas', relationships:'Relaciones', pages:'Páginas', visuals:'Visuales', reports:'Informes', warnings:'Avisos', errors:'Errores', multi:'Los totales pueden incluir varios modelos o informes.', invalid:'No se pudo leer el JSON.', limit:'Informe superior a 8 MiB.', noModel:'El informe no confirma un modelo local.'},
};
export function DashcraftDiagnostics({summary, disabled}: {summary:PbiProjectSummary;disabled:boolean}) {
  const {language}=useTranslation();
  const t=labels[language];
  const [report,setReport]=useState<DashcraftInspection|null>(null);
  const [error,setError]=useState('');
  const [busy,setBusy]=useState(false);
  async function read(file:File|undefined) {
    if (!file || busy || disabled) return;
    setReport(null);setError('');setBusy(true);
    try {
      if(file.size>8*1024*1024){setError(t.limit);return;}
      setReport(await parseDashcraftInspection(await file.text()));
    } catch {setError(t.invalid);} finally {setBusy(false);}
  }
  const native={tables:summary.tables.length,columns:summary.tables.reduce((n,x)=>n+x.columns.length,0),
    measures:summary.tables.reduce((n,x)=>n+x.measures.length,0),relationships:summary.relationships.length,
    pages:summary.pages.length,visuals:summary.pages.reduce((n,x)=>n+x.visuals.length,0)};
  return <section className="p-3 rounded-xl border border-slate-300 dark:border-slate-700 space-y-2">
    <h4 className="font-bold">{t.title}</h4>
    <p>{t.note}</p>
    <label className="block font-medium">{t.open}
      <input type="file" accept=".json,application/json" disabled={disabled||busy} className="block mt-1 max-w-full" onChange={e=>{const file=e.target.files?.[0];e.target.value='';void read(file);}}/>
    </label>
    {error&&<p role="alert" className="text-red-600">{error}</p>}
    {report&&<div className="space-y-2">
      <div className="grid grid-cols-3 gap-1 font-medium"><span/><span>{t.native}</span><span>{t.external}</span></div>
      {(Object.keys(native) as (keyof typeof native)[]).map(k=><div key={k} className="grid grid-cols-3 gap-1"><span>{t[k]}</span><span>{native[k]}</span><span className={native[k]!==report.counts[k]?'text-amber-600 dark:text-amber-400 font-bold':''}>{report.counts[k]}</span></div>)}
      <p>{t.reports}: {report.counts.reports} · {t.warnings}: {report.counts.warnings} · {t.errors}: {report.counts.errors}</p>
      {(report.extraModels>0||report.counts.reports>1)&&<p className="text-amber-600">{t.multi}</p>}
      {!report.localModel&&<p className="text-amber-600">{t.noModel}</p>}
    </div>}
  </section>;
}
