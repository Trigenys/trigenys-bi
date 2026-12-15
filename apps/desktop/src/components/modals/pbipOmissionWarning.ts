type Locale = 'fr-FR' | 'en-US' | 'pt-BR' | 'es-ES';
type Kind = 'shape' | 'image' | 'other';
type PageLabel = { id: string; name: string };

const labels: Record<Locale, Record<Kind, [string, string]>> = {
  'fr-FR': {shape:['forme','formes'], image:['image','images'], other:['élément visuel','éléments visuels']},
  'en-US': {shape:['shape','shapes'], image:['image','images'], other:['visual record','visual records']},
  'pt-BR': {shape:['forma','formas'], image:['imagem','imagens'], other:['elemento visual','elementos visuais']},
  'es-ES': {shape:['forma','formas'], image:['imagen','imágenes'], other:['elemento visual','elementos visuales']},
};

/** Display known native omission warnings without changing persisted diagnostics.
 * Unknown/legacy warnings remain visible verbatim.
 */
export function formatPbipOmissionWarning(raw: string, locale: Locale, pages: PageLabel[]): string {
  const match = /^PBIR: page (.+): ([1-9][0-9]*) omitted visual record\(s\) \((shape|image|other)\); not imported\.$/.exec(raw);
  if (!match) return raw;
  const count = Number(match[2]);
  if (!Number.isSafeInteger(count)) return raw;
  const page = pages.find(p => p.id === match[1])?.name || match[1];
  const kind = match[3] as Kind;
  const noun = labels[locale][kind][count === 1 ? 0 : 1];
  const number = count.toLocaleString(locale);
  const suffix = {
    'fr-FR': " — non importé(s).",
    'en-US': " — not imported.",
    'pt-BR': " — não importado(s).",
    'es-ES': " — sin importar.",
  }[locale];
  return `${page} : ${number} ${noun}${suffix}`;
}
