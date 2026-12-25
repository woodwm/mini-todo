import { element } from "./ui.js";

export const task = {
  title: () => "Task",
  mount(container) {
    container.append(element("p", "muted empty", "Not built yet."));
    return { update() {} };
  },
};
