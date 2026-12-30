// pulled.mjs under Node, with two tabs on one faked storage and lock manager: which disks a pull and a forget delete.
// Usage: node pulled-test.mjs
import { nextLabel, pulledImages } from "./pulled.mjs";

const stored = new Map();
const storage = { getItem: (k) => stored.get(k) ?? null, setItem: (k, v) => stored.set(k, v) };
// Exclusive locks: one asked for with ifAvailable is not waited for.
const taken = new Map();
const locks = {
  async request(name, ...rest) {
    const does = rest.pop();
    if (rest[0]?.ifAvailable && taken.has(name)) return does(null);
    while (taken.has(name)) await taken.get(name);
    const run = Promise.resolve(does({ name }));
    taken.set(name, run.catch(() => {}));
    return run.finally(() => taken.delete(name));
  },
};
let deleted = [];
const reset = async (label) => void deleted.push(label);
const tab = () => pulledImages({ storage, locks, reset });
const [a, b] = [tab(), tab()];

const fails = [];
const check = (ok, what) => (ok ? console.log(`ok: ${what}`) : fails.push(what));
const labels = () => a.finished().map((i) => i.label).join();

const one = await nextLabel("alpine");
const two = await nextLabel("alpine", one);
check(one !== two && (await nextLabel("alpine", two)) === one, "an image has two labels, which take turns");

let during;
await a.pull({ ref: "alpine", label: one, title: "Alpine" }, async () => {
  deleted = [];
  await b.clean();
  during = [a.finished().length, deleted.length];
});
check(during.join() === "0,0", "a pull that runs is not listed, and another tab leaves its disk");
await b.clean();
check(labels() === one && !deleted.length, "one that is done is listed and stays");

deleted = [];
await a.pull({ ref: "alpine", label: two, old: one }, async () => { throw new Error("no"); }).catch(() => {});
check(labels() === one && !deleted.includes(one), "pulled again and failed, the disk from before stays");
await a.pull({ ref: "alpine", label: two, old: one }, async () => check(!deleted.includes(one), "and while it is pulled"));
check(labels() === two && deleted.at(-1) === one, "pulled again, the disk from before is deleted");

check((await a.hold(two)) && a.held(two) && !(await b.hold(two)), "a disk one tab boots is not another's");
a.release();
await new Promise((ok) => setTimeout(ok));
check(await b.hold(two), "until that boot ends");
b.release();

storage.setItem("psboot.images", JSON.stringify([...a.saved(), { ref: "gone", label: "psb-gone", pending: true }]));
deleted = [];
await b.clean();
check(deleted.join() === "psb-gone" && a.saved().length === 1, "what a closed tab's pull left is deleted, and nothing else");
stored.set("psboot.images", "{");
check(!a.saved().length, "a list that does not parse is none");

if (fails.length) throw new Error(`failed: ${fails.join("; ")}`);
