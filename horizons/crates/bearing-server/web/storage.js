// Where the page keeps its copy and the unsent edits. Every tab of a browser
// shares it, so each change is one transaction that reads before it writes.
//
//   load(held)    { meta, edits, copy }. `copy` is left out if it is the one in `held`.
//   update(work)  Calls work({ meta, edits }), which returns any of
//                 { meta, copy, add, put, remove }. Resolves to { meta, edits } as stored.
//   clear()       Deletes everything.
//   lasting       Whether it survives closing the page.

export const blank = () => ({ now: 0, skew: 0, held: null, signedOut: false, sent: [] });

/** Whether a copy, or null, is the stored one. */
export const isHeld = (meta, copy) =>
  meta.held?.generation === copy?.generation && meta.held?.counter === copy?.counter;

/** For browsers that refuse to store anything, and for tests. */
export function memory() {
  let stored = { meta: blank(), copy: null, edits: [] };
  let last = 0;
  const read = () => structuredClone({ meta: stored.meta, edits: stored.edits });
  return {
    lasting: false,
    async load(held) {
      return isHeld(stored.meta, held) ? read() : structuredClone(stored);
    },
    async update(work) {
      const { meta = stored.meta, copy = stored.copy, add, put = [], remove = [] } = structuredClone(work(read()) ?? {});
      const changed = new Map(put.map((edit) => [edit.seq, edit]));
      const edits = stored.edits.filter(({ seq }) => !remove.includes(seq)).map((edit) => changed.get(edit.seq) ?? edit);
      if (add) edits.push({ ...add, seq: ++last });
      stored = { meta, copy, edits };
      return read();
    },
    async clear() {
      stored = { meta: blank(), copy: null, edits: [] };
    },
  };
}

const NAME = "bearing";

function connect() {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(NAME, 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore("edits", { keyPath: "seq", autoIncrement: true });
      request.result.createObjectStore("kept");
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

function disk() {
  let connection = null;

  function open() {
    connection ??= connect().then((db) => {
      const forget = () => { connection = null; };
      db.onclose = forget;
      db.onversionchange = () => { db.close(); forget(); };
      return db;
    });
    connection.catch(() => { connection = null; });
    return connection;
  }

  /** `work` gets the stores and a function that sets the result. */
  async function transact(mode, work) {
    const run = (db) => new Promise((resolve, reject) => {
      const transaction = db.transaction(["edits", "kept"], mode, { durability: "strict" });
      let result;
      const [edits, kept] = ["edits", "kept"].map((name) => transaction.objectStore(name));
      transaction.oncomplete = () => resolve(result);
      transaction.onabort = transaction.onerror = () => reject(transaction.error ?? new Error("aborted"));
      work({ edits, kept }, (value) => { result = value; }, (error) => { transaction.abort(); reject(error); });
    });
    try {
      return await run(await open());
    } catch (error) {
      // Phones drop the connection of a page that was in the background.
      if (error?.name !== "InvalidStateError") throw error;
      connection = null;
      return run(await open());
    }
  }

  return {
    lasting: true,
    load: (held) => transact("readonly", ({ edits, kept }, done) => {
      const result = {};
      kept.get("meta").onsuccess = ({ target }) => {
        result.meta = target.result ?? blank();
        if (!isHeld(result.meta, held)) {
          kept.get("copy").onsuccess = ({ target }) => { result.copy = target.result ?? null; };
        }
      };
      edits.getAll().onsuccess = ({ target }) => { result.edits = target.result; };
      done(result);
    }),
    update: (work) => transact("readwrite", ({ edits, kept }, done, fail) => {
      const result = {};
      const finish = (event) => {
        result.edits = event.target.result;
        let changes;
        try {
          changes = work({ meta: result.meta, edits: result.edits }) ?? {};
        } catch (error) {
          fail(error);
          return;
        }
        const { meta, copy, add, put = [], remove = [] } = changes;
        if (meta) kept.put(meta, "meta");
        if (copy === null) kept.delete("copy");
        else if (copy) kept.put(copy, "copy");
        for (const edit of put) edits.put(edit);
        for (const seq of remove) edits.delete(seq);
        if (add) edits.add(add);
        kept.get("meta").onsuccess = ({ target }) => { result.meta = target.result ?? blank(); };
        edits.getAll().onsuccess = ({ target }) => { result.edits = target.result; };
      };
      kept.get("meta").onsuccess = ({ target }) => {
        result.meta = target.result ?? blank();
        edits.getAll().onsuccess = finish;
      };
      done(result);
    }),
    clear: () => transact("readwrite", ({ edits, kept }) => {
      edits.clear();
      kept.clear();
    }),
  };
}

/** The browser's database, or memory if it has none or does not answer. */
export async function openStorage() {
  if (!globalThis.indexedDB) return memory();
  const storage = disk();
  let timer;
  const late = new Promise((_, reject) => { timer = setTimeout(() => reject(new Error("late")), 4000); });
  try {
    // Some private windows only fail when something is written.
    await Promise.race([storage.update(({ meta }) => ({ meta })), late]);
    return storage;
  } catch {
    return memory();
  } finally {
    clearTimeout(timer);
  }
}
