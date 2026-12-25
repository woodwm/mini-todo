// What a screen reader finds in the page: names, states and lists.
import assert from "node:assert/strict";
import { test } from "node:test";
import { document } from "./dom.mjs";
import { element, focusArrival, leaveDeleted, list, mark, row, showCapture } from "../ui.js";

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

const task = (id, fields) => ({
  id, title: `Task ${id}`, completed: false, priority: false, horizon: "inbox", scheduled_start: null,
  scheduled_end: null, deadline: null, block: null, repeat: "off", project_id: null, ...fields,
});

test("the part that opens a starred task says that it has priority", () => {
  const body = (fields) => row(task("1", fields)).find("body")[0];
  assert.match(body({ priority: true }).textContent, /^Task 1Priority/);
  assert.equal(body({ priority: true }).find("name")[0].textContent, "Task 1");
  assert.doesNotMatch(body({}).textContent, /Priority/);
});

test("the bar that adds tasks is named after where it adds them", () => {
  showCapture({ label: "today" });
  assert.equal(document.getElementById("new-task").getAttribute("aria-label"), "Add to today");
});

/** Draw a list in the page, and return the parts that open its tasks. */
function drawn(...ids) {
  const node = list(ids.map((id) => task(id)));
  document.getElementById("main").replaceChildren(node);
  return node.find("body");
}

test("after a deletion the focus goes to the neighbour of the task, else to the title", () => {
  const title = document.getElementById("title");
  drawn("1", "2", "3")[1].click();
  assert.equal(location.hash, "#/task/2");
  focusArrival();
  assert.equal(document.activeElement, title);

  let left = drawn("1", "3");
  leaveDeleted("2");
  focusArrival();
  assert.equal(document.activeElement, left[1]);
  // Only once.
  focusArrival();
  assert.equal(document.activeElement, title);

  drawn("4", "5")[1].click();
  left = drawn("4");
  leaveDeleted("5");
  focusArrival();
  assert.equal(document.activeElement, left[0]);
  // A task that was not opened from a list.
  leaveDeleted("9");
  focusArrival();
  assert.equal(document.activeElement, title);
});
