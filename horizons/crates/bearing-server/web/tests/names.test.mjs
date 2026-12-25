// What a screen reader finds in the page: names, states and lists.
import assert from "node:assert/strict";
import { test } from "node:test";
import { document } from "./dom.mjs";
import { element, list, mark } from "../ui.js";

test("a state has a value, or is not there at all", () => {
  const link = element("a");
  mark(link, "aria-current", "page");
  assert.equal(link.getAttribute("aria-current"), "page");
  mark(link, "aria-current", false);
  assert.equal(link.getAttribute("aria-current"), null);
  mark(link, "aria-invalid", "" && "true");
  assert.equal(link.getAttribute("aria-invalid"), null);
});

test("a list without markers is still said to be a list", () => {
  assert.equal(list([]).getAttribute("role"), "list");
});
