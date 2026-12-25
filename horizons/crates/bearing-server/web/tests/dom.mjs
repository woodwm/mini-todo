// As much of a document as ui.js needs to draw a list and to move the focus.
class Node {
  constructor(tag) {
    Object.assign(this, { tag, children: [], attributes: new Map(), dataset: {}, className: "", hidden: false, parent: null });
  }
  append(...parts) {
    for (const part of parts) {
      if (typeof part === "object") part.parent = this;
      this.children.push(part);
    }
  }
  replaceChildren(...parts) {
    this.children = [];
    this.append(...parts);
  }
  setAttribute(name, value) { this.attributes.set(name, String(value)); }
  getAttribute(name) { return this.attributes.get(name) ?? null; }
  removeAttribute(name) { this.attributes.delete(name); }
  addEventListener(type, call) { if (type === "click") this.click = call; }
  focus() { document.activeElement = this; }
  get textContent() {
    return this.children.map((part) => (typeof part === "object" ? part.textContent : String(part))).join("");
  }
  /** Every element below this one. */
  all() {
    return this.children.filter((part) => typeof part === "object").flatMap((part) => [part, ...part.all()]);
  }
  find(className) { return this.all().filter((node) => node.className.split(" ").includes(className)); }
  closest(tag) { return this.tag === tag ? this : this.parent?.closest(tag) ?? null; }
  // Only for "[data-key]:not([hidden])".
  querySelectorAll() { return this.all().filter((node) => node.dataset.key !== undefined && !node.hidden); }
}

const ids = new Map();
export const document = {
  activeElement: null,
  createElement: (tag) => new Node(tag),
  createElementNS: (_, tag) => new Node(tag),
  getElementById(id) {
    if (!ids.has(id)) ids.set(id, new Node("div"));
    return ids.get(id);
  },
};

globalThis.document = document;
globalThis.location = { hash: "" };
