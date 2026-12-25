import { element } from "./ui.js";

export const boards = {
  title: () => "Boards",
  mount(container) {
    container.append(element("p", "muted empty", "Not built yet."));
    return { update() {} };
  },
};
