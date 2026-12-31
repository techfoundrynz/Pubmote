declare module 'virtual:docs' {
  export interface DocMeta {
    /** The Markdown file, from the main folder of the repository. */
    source: string;
    /** The address is `/docs/<route>/`. */
    route: string;
    title: string;
    group: string;
    description: string;
  }
  export interface DocPage extends DocMeta {
    html: string;
    headings: { id: string; title: string; level: number }[];
  }
  /** The text below one heading, for the search. The first one of a page has no `id`. */
  export interface DocSection {
    id: string;
    title: string;
    text: string;
  }
  export const pages: DocMeta[];
  export function loadPage(route: string): Promise<DocPage | null>;
  export function loadSearch(): Promise<{ route: string; sections: DocSection[] }[]>;
}
