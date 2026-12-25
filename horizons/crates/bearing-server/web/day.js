// One day, and the backlog.
import { backlog, finished, inline, long, named, peers, planned, shift } from "./model.js";
import { state } from "./store.js";
import { button, element, go, iconButton, list, replace } from "./ui.js";

const chosen = (params) => params[0] ?? state().today;
const step = (params, days) => {
  const date = shift(chosen(params), days);
  // Without a date the page follows today, also past midnight.
  go(date === state().today ? "day" : `day/${date}`);
};

export const day = {
  title: (params) => named(chosen(params), state().today),
  subtitle: (params) => long(chosen(params)),
  tools(params) {
    const today = chosen(params) === state().today;
    return [
      iconButton("back", "Previous day", () => step(params, -1)),
      today ? null : button("quiet", "Today", () => go("day")),
      iconButton("forward", "Next day", () => step(params, 1)),
    ];
  },
  capture: (params) => ({
    label: inline(chosen(params), state().today),
    change: { schedule: { horizon: "day", date: chosen(params) } },
  }),
  mount(container) {
    const open = element("div");
    const done = element("details", "", element("summary"), element("div"));
    container.append(open, done);
    return {
      update(params) {
        const date = chosen(params);
        const tasks = planned(state(), date);
        replace(open, tasks.length ? list(tasks, { among: (task) => peers(planned(state(), date), task) }) : element("p", "muted empty", "Nothing planned."));
        const completed = finished(state(), date);
        done.hidden = !completed.length;
        done.firstChild.textContent = `Completed (${completed.length})`;
        replace(done.lastChild, list(completed));
      },
    };
  },
};

export const later = {
  title: () => "Backlog",
  subtitle: () => "No date, or a day that has passed",
  capture: () => ({ label: "Backlog", change: {} }),
  mount(container) {
    return {
      update() {
        const tasks = backlog(state());
        replace(container, tasks.length ? list(tasks, { dated: true, among: (task) => peers(backlog(state()), task, false) }) : element("p", "muted empty", "The backlog is empty."));
      },
    };
  },
};
