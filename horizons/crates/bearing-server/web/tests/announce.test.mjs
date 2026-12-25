// What a screen reader is told after a move, and where focus goes.
import assert from "node:assert/strict";
import { test } from "node:test";
import { placed, slotted } from "../drag.js";
import { gist, nextFocus } from "../ui.js";

test("a move names the new place, and the column when it changed", () => {
  assert.equal(placed("Buy milk", ["2", "1", "3"], "1"), "Moved “Buy milk” to 2 of 3");
  assert.equal(placed("Buy milk", ["2", "1", "3", "4"], "1", "Planning"), "Moved “Buy milk” to Planning, 2 of 4");
});

test("a place is counted in the whole list", () => {
  // The starred task 9 and the finished task 8 cannot change places with these.
  assert.deepEqual(slotted(["9", "1", "8", "2"], ["2", "1"]), ["9", "2", "8", "1"]);
  assert.deepEqual(slotted(["1", "2"], ["2", "1"]), ["2", "1"]);
});

test("focus stays on an item, else goes to the next one, else the previous one", () => {
  const before = ["check 1", "body 1", "check 2", "body 2", "check 3", "body 3"];
  const without = (...ids) => before.filter((key) => !ids.includes(key.split(" ")[1]));
  assert.equal(nextFocus(before, "check 2", before), "check 2");
  assert.equal(nextFocus(before, "check 2", without("2")), "check 3");
  assert.equal(nextFocus(before, "body 2", without("2", "3")), "body 1");
  assert.equal(nextFocus(before, "check 3", without("3")), "check 2");
  assert.equal(nextFocus(before, "check 1", []), null);
  assert.equal(nextFocus(["Today", "Next day"], "Today", ["Next day"]), null);
});

test("the count of waiting edits alone is not said again", () => {
  assert.equal(gist("Offline. 2 edits will be sent later."), "Offline.");
  assert.equal(gist("Offline."), "Offline.");
  assert.match(gist("Offline. 1 edit will be sent later. Keep this page open until then, because this browser does not store them."), /Keep this page open/);
});
