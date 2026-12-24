/**
 * A textarea turns every line break into LF. Bodies keep their own line breaks in storage, so the
 * editor form (LF only) is derived from the saved body and converted back when it is saved.
 */
const LINE_BREAK = /\r\n|\r|\n/g;

export function toEditorText(body: string): string {
	return body.includes("\r") ? body.replace(LINE_BREAK, "\n") : body;
}

/** `text` with the line breaks `original` uses most (LF when it has none or on a tie). */
export function restoreLineBreaks(text: string, original: string): string {
	const counts = new Map([
		["\n", 0],
		["\r\n", 0],
		["\r", 0],
	]);
	for (const [lineBreak] of original.matchAll(LINE_BREAK))
		counts.set(lineBreak, (counts.get(lineBreak) ?? 0) + 1);
	const [style] = [...counts].reduce((most, next) => (next[1] > most[1] ? next : most));
	return style === "\n" ? text : text.replaceAll("\n", style);
}
