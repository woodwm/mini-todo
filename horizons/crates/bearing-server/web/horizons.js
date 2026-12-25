import { element } from "./ui.js";

export const horizons = {
  title: () => "Horizons",
  mount(container) {
    container.append(element("p", "muted empty", "Not built yet."));
    return { update() {} };
  },
};
