// The images the page pulled, whose disks the browser keeps: which there are, which disk a pull goes to, and when one is
// deleted. `storage` is a Storage, `locks` a LockManager or none, and `reset(label)` deletes the disk `label`.
import { hex } from "./bytes.mjs";

export const KEY = "psboot.images";
const pullLock = (label) => `psboot.pull ${label}`;
const useLock = (label) => `psboot.use ${label}`;

const labelOf = async (ref) => {
  const sum = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(ref)));
  return `psb-${hex(sum.slice(0, 6))}`;
};

/** The label of the next pull of `ref`: the other of its two when `old` is the one there. */
export async function nextLabel(ref, old) {
  const first = await labelOf(ref);
  return old === first ? labelOf(`${ref} again`) : first;
}

export function pulledImages({ storage, locks, reset }) {
  // `{ ref, label, title, at }` (`at`: when), the newest last; `pending` while the pull runs, and while the disk is
  // deleted.
  const saved = () => {
    try {
      const list = JSON.parse(storage.getItem(KEY));
      return Array.isArray(list) ? list : [];
    } catch {
      return [];
    }
  };
  const save = (list) => {
    try {
      storage.setItem(KEY, JSON.stringify(list));
    } catch {}
  };
  const pending = (label) => saved().some((i) => i.label === label && i.pending);
  const without = (label) => saved().filter((i) => i.label !== label);
  const forget = async (label) => {
    await reset(label).catch(() => {});
    save(without(label));
  };
  // The images this tab pulls or boots are held until its boot ends: their disks are written to, so another tab
  // neither boots nor forgets them.
  const inUse = new Map();
  return {
    saved,
    finished: () => saved().filter((i) => !i.pending),
    forget,
    /** Whether this tab holds `label`: not when another one does. */
    hold: (label) =>
      new Promise((ok, no) => {
        if (!locks || inUse.has(label)) return ok(true);
        locks.request(useLock(label), { ifAvailable: true }, (held) => held ? new Promise((end) => (inUse.set(label, end), ok(true))) : ok(false)).catch(no);
      }),
    held: (label) => !locks || inUse.has(label),
    release() {
      for (const end of inUse.values()) end();
      inUse.clear();
    },
    /**
     * `fill()`, which pulls `ref` onto a new disk, `label`, and gives it. `old`, the label of an earlier pull of it, is
     * forgotten once that is done, and stays when it fails.
     */
    async pull({ ref, label, title, old }, fill) {
      const pullNew = async () => {
        await reset(label).catch(() => {});
        save([...without(label), { ref, label, pending: true }]);
        const disk = await fill().catch(async (e) => {
          await forget(label);
          throw e;
        });
        save([...without(label).map((i) => (i.label === old ? { ...i, pending: true } : i)), { ref, label, title, at: Date.now() }]);
        return disk;
      };
      const disk = await (locks ? locks.request(pullLock(label), pullNew) : pullNew());
      if (old) await forget(old);
      return disk;
    },
    /** A pull a tab closed on left its disk: freed, unless a pull in another tab holds it. */
    clean: () =>
      Promise.all(saved().filter((i) => i.pending).map(({ label }) =>
        locks?.request(pullLock(label), { ifAvailable: true }, (held) => held && pending(label) && forget(label)))),
  };
}
