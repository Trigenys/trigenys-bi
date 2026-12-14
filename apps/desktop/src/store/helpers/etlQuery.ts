import { EtlQuery } from '../../types/etl';

/** A tabela tem uma consulta ETL que precisa ser reexecutada na atualização. */
export function hasEtlQuery(q: EtlQuery | undefined): q is EtlQuery {
  return !!q && (q.steps.length > 0 || q.source.kind !== 'inline');
}
