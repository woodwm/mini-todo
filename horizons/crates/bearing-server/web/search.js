import { element } from "./ui.js";

export const search = {
  title: () => "Search",
  mount(container) {
    container.append(element("p", "muted empty", "Not built yet."));
    return { update() {} };
  },
};
