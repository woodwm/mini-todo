// Making a board, and changing its name and columns. The rules follow kanban.rs:
// a deleted column's cards move to the first one that remains.
import { all, project } from "./model.js";
import { markEnds, movers, nameMovers, placed, sortable } from "./drag.js";
import { edit, state } from "./store.js";
import { $, act, ask, button, element, go, iconButton, mark, toast, unmarked } from "./ui.js";

// Column::color is an index into these. Any other index means no colour.
const NAMES = ["Slate", "Gold", "Violet", "Blue", "Green", "Coral"];
const NONE = 255;

/** The layouts of domain::workflow. The index is also the board's icon on the desktop. */
export const LAYOUTS = [
  ["Blank", ["To do"]],
  ["Research", ["Ideas", "Experiments", "Writing", "Review", "Published"]],
  ["Launch", ["To do", "In progress", "Review", "Done"]],
  ["Learning", ["Resources", "Studying", "Practising", "Mastered"]],
  ["Personal", ["Someday", "Next", "Doing", "Done"]],
  ["Travel", ["Wishlist", "Planning", "Booked", "Ready"]],
];
export const lanes = (style) => LAYOUTS[style][1].map((name, index, names) =>
  ({ id: String(index), name, color: index > 0 && index === names.length - 1 ? 4 : index }));

/** A field of the form, with room for what is wrong with it. */
function textField(id, text) {
  const input = element("input");
  input.id = id;
  input.maxLength = 200;
  input.autocomplete = "off";
  const label = element("label", "", text);
  label.htmlFor = id;
  const problem = element("p", "error");
  problem.id = `${id}-problem`;
  problem.setAttribute("role", "alert");
  problem.hidden = true;
  input.setAttribute("aria-describedby", problem.id);
  return {
    input,
    label,
    problem,
    complain(sentence) {
      problem.textContent = sentence;
      problem.hidden = !sentence;
      mark(input, "aria-invalid", sentence && "true");
    },
  };
}

/** Ask for a name and a layout, and open the new board. */
export function newBoard() {
  const dialog = element("dialog", "board-form");
  dialog.setAttribute("aria-labelledby", "new-board-title");
  const title = element("h2", "", "New board");
  title.id = "new-board-title";
  const name = textField("new-board-name", "Name");
  const choices = LAYOUTS.map(([label, columns], style) => {
    const option = element("input");
    option.type = "radio";
    option.name = "layout";
    option.value = String(style);
    option.checked = style === 0;
    return element("label", "layout", option, element("span", "", element("span", "name", label), element("span", "detail", columns.join(", "))));
  });
  const form = element("form", "", name.label, name.input, name.problem,
    element("fieldset", "layouts", element("legend", "", "Columns"), ...choices),
    element("div", "answers", button("quiet", "Cancel", () => dialog.close()), element("button", "primary", "Create board")));
  let busy = false;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (busy) return;
    if (!name.input.value.trim()) {
      name.complain("Enter a name.");
      name.input.focus();
      return;
    }
    busy = true;
    const style = Number(new FormData(form).get("layout"));
    const text = name.input.value.trim();
    const result = await edit({ op: "create_project", name: text, style, columns: lanes(style) });
    busy = false;
    name.complain(result.ok ? "" : result.problem);
    if (!result.ok) {
      name.input.focus();
      return;
    }
    dialog.close();
    toast(`Created “${text}”`, result.undo);
    go(`boards/${result.id}`);
  });
  dialog.addEventListener("close", () => dialog.remove());
  dialog.append(title, form);
  document.body.append(dialog);
  dialog.showModal();
  name.input.focus();
}

/** The page that changes one board. */
export function boardForm(container, id) {
  const board = () => project(state(), id);

  /** A name that saves when its field is left. What could not be saved stays in it. */
  function nameField(key, text, read, change, done) {
    const field = textField(key, text);
    const { input } = field;
    let shown = null;
    const save = async () => {
      const typed = input.value;
      if (shown === null || typed === shown || read() === undefined) return;
      const wanted = typed.trim();
      if (!wanted) {
        field.complain("Enter a name.");
        return;
      }
      const result = await edit({ ...change(wanted), board: id });
      field.complain(result.ok ? "" : result.problem);
      if (!result.ok || input.value !== typed) return;
      shown = input.value = wanted;
      if (result.undo) toast(done(wanted), result.undo);
    };
    input.addEventListener("change", save);
    input.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && !event.isComposing) input.blur();
    });
    return {
      ...field,
      save,
      update() {
        const saved = read();
        // Leave alone what is being typed, or could not be saved.
        if (shown !== null && input.value !== shown) return;
        shown = input.value = saved;
        field.complain("");
      },
    };
  }

  const name = nameField("board-name", "Name", () => board()?.name,
    (name) => ({ op: "rename_project", name }), (name) => `Renamed to “${name}”`);
  const rows = new Map(); // Column ID to { node, update, save }
  const list = unmarked("lanes");
  const add = textField("new-column", "New column");
  const adder = element("form", "adder", add.label, add.input, element("button", "", "Add"), add.problem);
  adder.addEventListener("submit", async (event) => {
    event.preventDefault();
    const text = add.input.value.trim();
    if (!text || !board()) return;
    add.input.value = "";
    const result = await edit({ op: "add_column", board: id, name: text, color: board().columns.length % NAMES.length });
    add.complain(result.ok ? "" : result.problem);
    if (result.ok) toast(`Added “${text}”`, result.undo);
    else add.input.value ||= text;
  });

  async function removeBoard() {
    const current = board();
    if (!current) return;
    const sure = await ask({
      title: `Delete “${current.name}”?`,
      text: "Its tasks stay in the planner and keep their dates. They will no longer have a board.",
      action: "Delete board",
    });
    if (!sure) return;
    go("boards");
    await act({ op: "delete_project", board: id }, `Deleted “${current.name}”`);
  }

  async function removeColumn(column) {
    const { columns } = board() ?? { columns: [] };
    const current = columns.find((other) => other.id === column);
    const first = columns.find((other) => other.id !== column);
    if (!current || !first) return;
    const cards = all(state()).filter((task) => task.project_id === id && task.column_id === column).length;
    const sure = !cards || await ask({
      title: `Delete “${current.name}”?`,
      text: `${cards === 1 ? "Its card will move" : `Its ${cards} cards will move`} to “${first.name}” and keep ${cards === 1 ? "its" : "their"} dates.`,
      action: "Delete column",
    });
    if (!sure) return;
    const at = columns.indexOf(current);
    await act({ op: "remove_column", board: id, column }, `Deleted “${current.name}”`);
    // On to the column that took its place, or the one before.
    const left = board()?.columns ?? [];
    const near = rows.get(left[Math.min(at, left.length - 1)]?.id)?.node;
    (near?.querySelector('[data-key^="remove "]') ?? $("title")).focus({ preventScroll: true });
  }

  sortable(list, {
    targets: () => [{ key: null, zone: list, ids: board()?.columns.map((column) => column.id) ?? [] }],
    drop(column, _, order) {
      const { name: label } = board().columns.find((other) => other.id === column);
      act({ op: "move_column", board: id, column, order }, placed(label, order, column));
    },
  });

  function row(column) {
    const read = () => board()?.columns.find((other) => other.id === column);
    const field = nameField(`column-${column}`, "Column name", () => read()?.name,
      (name) => ({ op: "rename_column", column, name }), (name) => `Renamed to “${name}”`);
    field.label.className = "hidden-label";
    const color = element("select");
    color.append(new Option("No colour", NONE), ...NAMES.map((label, index) => new Option(label, index)));
    color.addEventListener("change", () =>
      act({ op: "color_column", board: id, column, color: Number(color.value) }, `Changed the colour of “${read()?.name}”`));
    const grip = iconButton("grip", "", () => {}, "square plain grip");
    grip.dataset.grip = "";
    grip.setAttribute("aria-keyshortcuts", "ArrowUp ArrowDown");
    const remove = iconButton("close", "", () => removeColumn(column), "square plain");
    remove.dataset.key = `remove ${column}`;
    const moves = movers(column, "");
    const dot = element("span", "dot");
    const node = element("li", "lane", field.label, element("div", "line", grip, dot, field.input, remove), field.problem,
      element("div", "line tone", color), ...moves);
    node.dataset.drag = column;
    return {
      node,
      save: field.save,
      update(tint) {
        const { name: label, color: value } = read();
        const { columns } = board();
        field.update();
        dot.style.setProperty("--tint", tint({ color: value }) ?? "transparent");
        if (document.activeElement !== color) color.value = value < NAMES.length ? value : NONE;
        color.setAttribute("aria-label", `Colour of ${label}`);
        grip.setAttribute("aria-label", `Move ${label}. Drag it, or press the up or down arrow.`);
        grip.title = "Drag to move";
        remove.setAttribute("aria-label", `Delete ${label}`);
        remove.title = "Delete";
        nameMovers(moves, label);
        // Disabling it for real would drop the keyboard's focus.
        remove.setAttribute("aria-disabled", String(columns.length === 1));
      },
    };
  }

  const form = element("div", "form",
    element("div", "field", name.label, name.input, name.problem),
    element("section", "", element("h2", "", "Columns"), list, adder),
    button("danger", "Delete board", removeBoard));
  const gone = element("p", "muted empty", "This board is gone.");
  container.append(form, gone);

  return {
    update(tint) {
      const current = board();
      form.hidden = !current;
      gone.hidden = Boolean(current);
      if (!current) return;
      name.update();
      const held = new Set(current.columns.map((column) => column.id));
      for (const [column, { node }] of rows) {
        if (held.has(column)) continue;
        node.remove();
        rows.delete(column);
      }
      const focused = document.activeElement;
      current.columns.forEach((column, index) => {
        if (!rows.has(column.id)) rows.set(column.id, row(column.id));
        const { node } = rows.get(column.id);
        if (list.children[index] !== node) list.insertBefore(node, list.children[index] ?? null);
      });
      for (const each of rows.values()) each.update(tint);
      markEnds(list);
      // Moving a row in the page takes the focus away from it.
      if (list.contains(focused) && document.activeElement !== focused) focused.focus();
    },
    unmount() {
      name.save();
      for (const each of rows.values()) each.save();
    },
  };
}
