/**
 * v0.12 Rodada 2 Frente D (passo final): instância compartilhada de
 * `InMemoryModelAccess` para os testes de UI que mockam a bridge Tauri
 * (`vi.mock('.../bridge/tauriBridge', ...)`). Mora num módulo próprio (não
 * inline no arquivo de teste) porque `vi.mock(...)` é içado (hoisted) para o
 * topo do arquivo pelo Vitest — uma `const` de nível superior no mesmo
 * arquivo do teste quebraria com "Cannot access before initialization".
 * Como módulos ES são cacheados, o mesmo singleton é visto tanto pelo corpo
 * do teste (import estático, fora da função mockada) quanto pela fábrica do
 * `vi.mock` (import dinâmico dentro de uma função async, não içado).
 */
import { InMemoryModelAccess } from '../modelAccess';

export const globalDataEngine = new InMemoryModelAccess();
