// Turns the text of a message into what the window shows. A message is written by whoever can
// publish to a topic, so nothing in it is trusted: no HTML is passed through, links are opened by
// the app after it has checked them, and pictures are fetched by the app.
import MarkdownIt from 'markdown-it';

const markdown = new MarkdownIt({ html: false, linkify: true, breaks: true });
// Only what is written as an address becomes a link, not every word with a dot in it.
markdown.linkify.set({ fuzzyLink: false, fuzzyEmail: false, fuzzyIP: false });

// A picture is left without a source: MessageBody.vue asks the app for it, or shows a link instead.
markdown.renderer.rules.image = (tokens, index) => {
  const token = tokens[index]!;
  const { escapeHtml } = markdown.utils;
  const source = String(token.attrGet('src') ?? '');
  return `<img data-remote-src="${escapeHtml(source)}" alt="${escapeHtml(token.content)}">`;
};

/** A message written in Markdown, as HTML. */
export function renderMarkdown(text: string): string {
  return markdown.render(text);
}

export interface TextSegment {
  text: string;
  /** Where the text leads, if it is an address. */
  link?: string;
}

/** A message written as plain text, cut into what is an address and what is not. */
export function linkify(text: string): TextSegment[] {
  const segments: TextSegment[] = [];
  let at = 0;
  for (const match of markdown.linkify.match(text) ?? []) {
    if (match.index > at) segments.push({ text: text.slice(at, match.index) });
    segments.push({ text: match.text, link: match.url });
    at = match.lastIndex;
  }
  if (at < text.length) segments.push({ text: text.slice(at) });
  return segments;
}
