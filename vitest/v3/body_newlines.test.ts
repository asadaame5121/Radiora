import { describe, expect, it } from "vitest";
import { restoreLineBreaks, toEditorText } from "../../src/v3/body_newlines.ts";

describe("body line breaks", () => {
	it("turns every line break into LF for the editor", () => {
		expect(toEditorText("a\r\nb\rc\nd")).toBe("a\nb\nc\nd");
		expect(toEditorText("a\r\n\r\nb")).toBe("a\n\nb");
	});

	it.each([
		["LF", "a\nb", "x\ny"],
		["CRLF", "a\r\nb", "x\r\ny"],
		["CR", "a\rb", "x\ry"],
		["none", "a", "x\ny"],
		["mostly CRLF", "a\r\nb\r\nc\nd", "x\r\ny"],
		["mostly LF", "a\nb\nc\r\nd", "x\ny"],
		["a tie", "a\nb\r\nc", "x\ny"],
	])("restores the most used line break: %s", (_name, original, expected) => {
		expect(restoreLineBreaks("x\ny", original)).toBe(expected);
	});
});
