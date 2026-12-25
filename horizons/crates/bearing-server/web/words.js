// Plain sentences about edits that were not saved.

/** Codes of bearing-core, and a few of the page's own. */
const REASONS = {
  task_not_found: "The task is no longer in the planner.",
  project_not_found: "The board is no longer in the planner.",
  column_not_found: "The column is no longer on the board.",
  last_column: "A board needs at least one column.",
  name_taken: "That name is already in use.",
  superseded: "It was changed later on another device, and that change was kept.",
  invalid_parent: "A task cannot be a step of itself.",
  invalid_schedule: "That date or time is not possible.",
  storage_error: "The server could not store it.",
  no_room: "This browser has no room to keep the change, so it was not saved.",
  signed_out: "Sign in first.",
  undo_conflict: "This was changed since, so it cannot be undone here.",
  failed: "The server had a problem. Try again.",
};
export const UNKNOWN = "No answer from the server. Check whether it was undone, then try again.";

/** Why a change was refused at once. */
export const explain = (code) => REASONS[code] ?? "That could not be saved. Check the text and try again.";

const PARTS = {
  set_schedule: "The new date",
  set_recurrence: "The repetition",
  set_deadline: "The deadline",
  set_priority: "The star",
  assign_task: "The new board",
  set_parent: "The new parent",
  place_task: "The new place",
  rename_project: "The new name",
  rename_column: "The new name",
  color_column: "The new colour",
  move_column: "The new place",
};
const FAILED = {
  create_task: "added",
  create_project: "created",
  add_column: "added",
  delete_task: "deleted",
  delete_project: "deleted",
  remove_column: "deleted",
};

function part(change) {
  if (change.op !== "update_task") return `${PARTS[change.op]} of`;
  const names = [
    change.title !== undefined && "title",
    change.notes !== undefined && "notes",
    (change.add_tags || change.remove_tags) && "tags",
  ].filter(Boolean);
  return `The new ${names.join(" and ")} of`;
}

/** What to tell about a set-aside edit. `text` is what the person wrote, so that they can copy it. */
export function report({ key, title, change, problem }) {
  const name = `“${title}”`;
  const reason = REASONS[problem] ?? "The server did not accept it.";
  const text = change.op === "update_task" ? [change.title, change.notes].filter(Boolean).join("\n\n") : "";
  let sentence;
  if (problem === "undo_conflict") sentence = `${name} was already saved and could not be undone.`;
  else if (problem === "lost_parent") sentence = `${name} was added on its own. The task it belonged to is no longer in the planner.`;
  else if (problem === "lost_board") sentence = `${name} was added without a board. The board is no longer in the planner.`;
  else if (change.op in FAILED) sentence = `${name} was not ${FAILED[change.op]}. ${reason}`;
  else if (change.op === "set_completion") sentence = `${name} was not ${change.completed ? "completed" : "reopened"}. ${reason}`;
  else sentence = `${part(change)} ${name} ${change.notes !== undefined || change.add_tags ? "were" : "was"} not saved. ${reason}`;
  return { key, sentence, text };
}
