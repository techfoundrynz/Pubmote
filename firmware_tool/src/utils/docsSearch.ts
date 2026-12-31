import type { DocMeta, DocSection } from 'virtual:docs';

export interface SearchResult {
  url: string;
  page: string;
  title: string;
  /** The text around the first match. */
  text: string;
}

const EXCERPT = 90;

/** Every word must be somewhere in the section or in the title of its page. Matches in a title come first. */
export function searchDocs(
  query: string,
  pages: DocMeta[],
  index: { route: string; sections: DocSection[] }[],
): SearchResult[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  const results: (SearchResult & { score: number })[] = [];
  for (const { route, sections } of index) {
    const page = pages.find((item) => item.route === route)!;
    for (const { id, title, text } of sections) {
      const [inPage, inTitle, inText] = [page.title, title, text].map((part) => part.toLowerCase());
      if (
        !words.every(
          (word) => inTitle.includes(word) || inText.includes(word) || inPage.includes(word),
        )
      )
        continue;
      // The title of the page alone is one result, not one for each of its sections.
      if (id && words.every((word) => inPage.includes(word))) continue;
      const start = Math.max(
        0,
        Math.min(...words.map((word) => inText.indexOf(word)).filter((i) => i >= 0), text.length) -
          30,
      );
      const from = start < text.length && start > 0 ? text.indexOf(' ', start) + 1 : 0;
      results.push({
        url: `/docs/${route}/${id && '#' + id}`,
        page: page.title,
        title,
        text: text.slice(from, from + EXCERPT) + (text.length > from + EXCERPT ? '…' : ''),
        score: words.filter((word) => inTitle.includes(word)).length * 2 + (id ? 0 : 1),
      });
    }
  }
  return results.sort((a, b) => b.score - a.score).slice(0, 12);
}
