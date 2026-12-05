import latest from '../../../resources/study/core-v1.json';
import previous from '../../../resources/study/core-v1.previous.json';
import type { Pack } from './model';

/** Enrich unchanged stock cards; keep custom edits and every progress key. */
export function upgradeBuiltin(pack: Pack): Pack {
  const builtin = latest as Pack;
  if (pack.id !== builtin.id || (pack.contentRevision ?? 1) >= (builtin.contentRevision ?? 1))
    return pack;
  const cards = pack.cards.map((card) => {
    const old = previous.cards.find((c) => c.id === card.id);
    const updated = builtin.cards.find((c) => c.id === card.id);
    if (
      !old ||
      !updated ||
      card.question !== old.question ||
      (card.answer !== old.answer && card.answer !== updated.answer)
    )
      return card;
    const next = { ...card };
    if (card.answer === old.answer) next.answer = updated.answer;
    if (!card.explanation?.length) next.explanation = updated.explanation;
    if (JSON.stringify(card.sources) === JSON.stringify(old.sources))
      next.sources = updated.sources;
    if (!card.sourceNames && JSON.stringify(next.sources) === JSON.stringify(updated.sources))
      next.sourceNames = updated.sourceNames;
    return next;
  });
  return { ...pack, cards, contentRevision: builtin.contentRevision };
}
