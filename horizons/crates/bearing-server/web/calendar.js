import { element } from "./ui.js";

export const calendar = {
  title: () => "Calendar",
  mount(container) {
    container.append(element("p", "muted empty", "Not built yet."));
    return { update() {} };
  },
};
