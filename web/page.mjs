// The page: unkernel's display and console for psboot and what it boots.
import { bundledBoot, checkSupport, dataDiskInfo, domCodeToLinux, fetchRoutes, openDataDisk, openDistroDisk, openHttpDisk, resetDataDisk } from "unkernel";
import { hex } from "./bytes.mjs";
import { DISK_BYTES, normalRef, pull, relabel } from "./container.mjs";
import { boot, within } from "./host.mjs";

const $ = (id) => document.getElementById(id);
const status = (s) => ($("status").textContent = s);
// One of the page's own files, revalidated: a copy cached from an earlier deploy may not fit this page.
const get = async (url) => {
  const r = await fetch(url, { cache: "no-cache" });
  if (!r.ok) throw new Error(`HTTP ${r.status} for ${url}`);
  return r;
};
// build.sh's: the registry proxy and the source's URL.
const config = await get("config.json")
  .then((r) => r.json())
  .catch((e) => {
    status(`This page cannot start: its config.json did not load (${e.message}). Reload to try again.`);
    throw e;
  });
$("source").href = config.source;
$("licenses").href = `${config.source}#license`;
const screen = $("screen");
const ctx = screen.getContext("2d");
// 120 columns, as the guest's console has no way to learn another width: a narrower page scrolls them.
const term = new globalThis.Terminal({ cols: 120, rows: 30, convertEol: false, fontSize: 13 });
term.open($("term"));
let vm = null;

term.onData((d) => vm?.write(d));

// Keys go to the guest's keyboard while its screen has the focus and a program has the keyboard open (psboot's
// menu). The screen takes the focus when it comes up and when it is clicked; with the focus elsewhere the keys
// are the page's. Escape twice within ESCAPE_TWICE_MS gives the focus back to the page: the second one is not the
// guest's. Keys and buttons still down when the focus leaves are let go.
const ESCAPE_TWICE_MS = 500;
let escaped = -Infinity;
const held = new Set();
for (const type of ["keydown", "keyup"]) {
  screen.addEventListener(type, (e) => {
    const code = domCodeToLinux(e.code);
    if (!vm?.evdev?.keyboardOpen || !code) return;
    const down = type === "keydown";
    if (down && e.code === "Escape" && !e.repeat) {
      if (e.timeStamp - escaped < ESCAPE_TWICE_MS) {
        e.preventDefault();
        escaped = -Infinity;
        screen.blur();
        return;
      }
      escaped = e.timeStamp;
    }
    vm.evdev.key(code, down);
    if (down) held.add(code);
    else held.delete(code);
    e.preventDefault();
  });
}
// The buttons down, each with how to let it go: the screen holds the pointer from a press to its release.
const pressed = new Map();
const press = (btn, down) => {
  if (down) {
    const send = vm?.evdev?.tabletOpen ? (d) => vm?.evdev?.tabletButton(btn, d) : (d) => vm?.evdev?.button(btn, d);
    pressed.set(btn, send);
    send(true);
  } else {
    pressed.get(btn)?.(false);
    pressed.delete(btn);
  }
};
const letGo = () => {
  for (const code of held) vm?.evdev?.key(code, false);
  held.clear();
  for (const send of pressed.values()) send(false);
  pressed.clear();
};
screen.addEventListener("blur", letGo);
screen.addEventListener("pointercancel", letGo);
screen.addEventListener("pointermove", (e) => {
  const r = screen.getBoundingClientRect();
  const at = (v, from, size) => Math.min(1, Math.max(0, (v - from) / size));
  if (vm?.evdev?.tabletOpen) vm.evdev.moveTo(at(e.clientX, r.left, r.width), at(e.clientY, r.top, r.height));
  else vm?.evdev?.move(e.movementX, e.movementY);
});
for (const type of ["pointerdown", "pointerup"]) {
  screen.addEventListener(type, (e) => {
    const down = type === "pointerdown";
    const btn = [0x110, 0x112, 0x111][e.button]; // BTN_LEFT, BTN_MIDDLE, BTN_RIGHT; back and forward are the page's
    if (btn === undefined) return;
    if (down) screen.setPointerCapture(e.pointerId);
    press(btn, down);
    if (down) screen.focus();
  });
}
// A right click is the guest's while it runs.
screen.addEventListener("contextmenu", (e) => vm && e.preventDefault());
(function draw() {
  // A GL client's frames (GNOME's) are on the GPU's scanout; else the display's pixels.
  const gpu = vm?.gl?.gpu;
  const s = gpu?.scanout;
  const resized = s && (screen.width !== s.width || screen.height !== s.height);
  if (resized) [screen.width, screen.height] = [s.width, s.height];
  if (s) screen.hidden = false;
  const f = s && gpu.drawFrame(ctx, resized) !== null ? null : vm?.frame?.();
  if (f) {
    if (screen.width !== f.width || screen.height !== f.height) [screen.width, screen.height] = [f.width, f.height];
    ctx.putImageData(new ImageData(f.data, f.width, f.height), 0, 0);
  }
  requestAnimationFrame(draw);
})();

// A local file as a read-only disk.
const fileDisk = (f) => ({
  size: f.size - (f.size % 512),
  readOnly: true,
  async read(off, views) {
    for (const v of views) {
      v.set(new Uint8Array(await f.slice(off, off + v.length).arrayBuffer()));
      off += v.length;
    }
  },
  write() {
    throw new Error("read-only");
  },
});

// With the samples, psboot gets the sample disks (samples.json, from
// build.sh) and network entries (entries.txt) from http://psboot.web/, which
// is this page's directory; an entry's web.image= is unkernel's distro image
// to attach when it boots. All are read over HTTP as they are used. A guest
// names the path: one that leads to another host or out of the directory
// (/https://host/, //host/) is not fetched.
const net = fetchRoutes(undefined, {
  "psboot.web": async (req) => {
    const u = within(new URL(req.url).pathname, location.href);
    if (!u) return new Response("", { status: 404 });
    const r = await fetch(u);
    const b = await r.arrayBuffer();
    return new Response(b, { status: r.status, headers: { "content-length": String(b.byteLength) } });
  },
});
async function disks() {
  const urls = $("samples").checked ? await get("samples.json").then((r) => r.json()) : [];
  const d = [...urls.map((u) => openHttpDisk(u, { persist: false })), ...[...$("files").files].map(fileDisk)];
  return Promise.all(d);
}
// An entry may come from a disk image of anyone's: its web.image= too stays in the page's directory.
const disksFor = async (cmdline) =>
  Promise.all(cmdline.split(" ").flatMap((a) => (a.startsWith("web.image=") && within(`/${a.slice(10)}`, location.href) ? [openDistroDisk(a.slice(10))] : [])));

// Container images pulled before (their disks are kept in IndexedDB), and
// the registry proxy (registry-proxy/; ?proxy= for one on this machine: a
// link must not send pulls through any server).
const asked = URL.parse(new URLSearchParams(location.search).get("proxy") ?? "");
const local = asked?.protocol === "http:" && ["localhost", "127.0.0.1"].includes(asked.hostname);
const PROXY = local ? asked.href : config.proxy;
$("proxy").textContent = new URL(PROXY).host;
// The pulled images, `{ ref, label, title, at }` (`at`: when), the newest last; `pending` while the pull runs, and
// while the disk is deleted.
const KEY = "psboot.images";
const saved = () => {
  try {
    const list = JSON.parse(localStorage.getItem(KEY));
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
};
const save = (list) => {
  try {
    localStorage.setItem(KEY, JSON.stringify(list));
  } catch {}
};
const finished = () => saved().filter((i) => !i.pending);
const without = (label) => saved().filter((i) => i.label !== label);
const size = (n) => (n < 2 ** 30 ? `${Math.ceil(n / 2 ** 20)} MB` : `${(n / 2 ** 30).toFixed(1)} GB`);
// Whether a boot, a pull or a forget runs: the buttons wait for its end.
let working = false;
// The list of the pulled images.
function shown() {
  const list = finished();
  $("pulled").hidden = !list.length;
  $("forget").hidden = list.length < 2;
  $("images").replaceChildren(...list.map((i) => {
    const row = document.createElement("li");
    const name = document.createElement("span");
    name.textContent = i.ref;
    const facts = document.createElement("small");
    const pulled = i.at ? `pulled ${new Date(i.at).toLocaleDateString()}` : "";
    facts.textContent = pulled;
    dataDiskInfo({ name: i.label }).then(({ bytes }) => bytes && (facts.textContent = [pulled, size(bytes)].filter(Boolean).join(", "))).catch(() => {});
    const button = (text, does) => {
      const b = document.createElement("button");
      Object.assign(b, { type: "button", className: "plain", textContent: text, ariaLabel: `${text}: ${i.ref}` });
      b.addEventListener("click", () => does(i.ref));
      return b;
    };
    row.append(name, facts, button("Boot", bootPulled), button("Pull again", pullAgain), button("Forget", forgetOne));
    return row;
  }));
  waiting();
}
const waiting = () => document.querySelectorAll("#boot, #pulled button").forEach((b) => (b.disabled = working));
async function work(does) {
  if (working) return;
  working = true;
  waiting();
  try {
    await does();
  } catch (err) {
    status(String(err.message ?? err));
  } finally {
    vm = null;
    release();
    working = false;
    shown();
  }
}
shown();
// Another tab's pulls and forgets.
addEventListener("storage", (e) => [KEY, null].includes(e.key) && shown());
// A pull the tab closed on left its disk: freed, unless a pull in another tab holds it.
const lock = (label) => `psboot.pull ${label}`;
for (const { label } of saved().filter((i) => i.pending)) {
  navigator.locks?.request(lock(label), { ifAvailable: true }, async (held) => {
    if (!held) return;
    await resetDataDisk({ name: label }).catch(() => {});
    save(without(label));
    shown();
  });
}
// The images this tab pulls or boots are held until its boot ends: their disks are written to, so another tab
// neither boots nor forgets them.
const useLock = (label) => `psboot.use ${label}`;
const inUse = new Map();
// Whether this tab holds `label`: not when another one does.
const hold = (label) =>
  new Promise((ok, no) => {
    if (!navigator.locks || inUse.has(label)) return ok(true);
    navigator.locks.request(useLock(label), { ifAvailable: true }, (held) => held ? new Promise((end) => (inUse.set(label, end), ok(true))) : ok(false)).catch(no);
  });
const release = () => {
  for (const end of inUse.values()) end();
  inUse.clear();
};
async function forget(label) {
  await resetDataDisk({ name: label }).catch(() => {});
  save(without(label));
}
function bootPulled(ref) {
  $("image").value = ref;
  $("form").requestSubmit();
}
function forgetOne(ref) {
  if (!confirm(`Forget ${ref}? Its disk is deleted, with all that was done in that system.`)) return;
  work(async () => {
    const label = finished().find((i) => i.ref === ref)?.label;
    if (label && !(await hold(label))) throw new Error(`${ref} is in use in another tab`);
    if (label) await forget(label);
    status(`${ref} forgotten.`);
  });
}
$("forget").addEventListener("click", () => {
  if (!confirm("Forget all pulled images? Their disks are deleted, with all that was done in those systems.")) return;
  work(async () => {
    let kept = 0;
    for (const { label } of saved()) {
      if (await hold(label)) await forget(label);
      else kept++;
    }
    status(kept ? `Pulled images forgotten, but for ${kept} in use in another tab.` : "Pulled images forgotten.");
  });
});

const labelOf = async (ref) => {
  const sum = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(ref)));
  return `psb-${hex(sum.slice(0, 6))}`;
};

async function loadKernel() {
  const support = await checkSupport();
  if (!support.ok) throw new Error(`This browser cannot run unkernel: ${support.problems.join("; ")}`);
  status("Loading the kernel…");
  return WebAssembly.compileStreaming(get("unkernel/unkernel.wasm"));
}

// Pulls `ref` onto a new disk, `label`, which this tab holds. `old`, the label of an earlier pull of it, is forgotten
// once that is done, and stays when it fails.
async function pullTo(kernel, { ref, label, title, old }) {
  const stage = new Uint8Array(await (await get("pull.cpio")).arrayBuffer());
  const pullNew = async () => {
    await resetDataDisk({ name: label }).catch(() => {});
    save([...without(label), { ref, label, pending: true }]);
    const disk = await openDataDisk({ name: label, template: bundledBoot(kernel).datadisk, size: DISK_BYTES });
    await relabel(disk, label);
    // Kept storage has more room in some browsers (Firefox), and is not evicted.
    await navigator.storage?.persist?.().catch(() => {});
    await pull({
      kernel, stage, disk, ref, label, title, proxy: PROXY,
      setup: [...$("setup").querySelectorAll("input:checked")].map((i) => i.value),
      attach(v) {
        vm = v;
        term.reset();
        v.onOutput((b) => term.write(b));
      },
      log: (m) => status(`Pulling ${ref}: ${m}`),
    }).catch(async (e) => {
      // The disk is in the browser's storage, IndexedDB or OPFS alike: its quota is the limit.
      const q = await navigator.storage?.estimate?.().catch(() => null);
      const gb = (n) => (n / 2 ** 30).toFixed(1);
      await forget(label);
      throw q?.quota ? new Error(`${e.message} (this site may keep ${gb(q.quota)} GB here, ${gb(q.usage)} GB used)`) : e;
    });
    return disk;
  };
  const disk = await (navigator.locks ? navigator.locks.request(lock(label), pullNew) : pullNew());
  vm = null;
  save([...without(label).map((i) => (i.label === old ? { ...i, pending: true } : i)), { ref, label, title, at: Date.now() }]);
  if (old) await forget(old);
  shown();
  return disk;
}

function pullAgain(ref) {
  if (!confirm(`Pull ${ref} again? Its disk is replaced, and all that was done in that system is lost.`)) return;
  work(async () => {
    const { label: old, title = ref } = finished().find((i) => i.ref === ref) ?? {};
    // The old disk stays until the new one is done: the new one takes the other of an image's two labels.
    const first = await labelOf(ref);
    const label = old === first ? await labelOf(`${ref} again`) : first;
    if ((old && !(await hold(old))) || !(await hold(label))) throw new Error(`${ref} is in use in another tab`);
    const kernel = await loadKernel();
    await pullTo(kernel, { ref, label, title, old }).catch((e) => {
      throw old ? new Error(`${e.message ?? e}. The one pulled before is kept.`) : e;
    });
    status(`${ref} pulled again.`);
  });
}

// The disks of the pulled images that no other tab uses, how many one does (`busy`), and the label of the one typed
// in, which is pulled first if it was not before.
// Images are known by their full reference: alpine is docker.io/library/alpine:latest.
async function images(kernel) {
  const template = bundledBoot(kernel).datadisk;
  const open = new Map();
  const typed = $("image").value.trim();
  const ref = typed && normalRef(typed);
  let chosen = ref && finished().find((i) => typeof i.ref === "string" && normalRef(i.ref) === ref)?.label;
  const label = chosen ?? (ref && await labelOf(ref));
  if (ref && !(await hold(label))) throw new Error(`${ref} is in use in another tab`);
  if (ref && !chosen) {
    open.set(label, await pullTo(kernel, { ref, label, title: typed }));
    chosen = label;
  }
  let busy = 0;
  for (const i of finished()) if (!(await hold(i.label))) busy++;
  // Read again: another tab may have forgotten one before it was held.
  const attached = await Promise.all(finished().filter((i) => !navigator.locks || inUse.has(i.label)).map((i) => open.get(i.label) ?? openDataDisk({ name: i.label, template })));
  return { attached, chosen, busy };
}

$("form").addEventListener("submit", (e) => {
  e.preventDefault();
  work(async () => {
    const kernel = await loadKernel();
    const { attached: pulled, chosen, busy } = await images(kernel);
    status("Loading psboot…");
    const [stage1, d] = await Promise.all([
      get("stage1.cpio").then((r) => r.arrayBuffer()).then((b) => new Uint8Array(b)),
      disks(),
    ]);
    const others = busy ? ` (pulled images in use in another tab: ${busy})` : "";
    if (!d.length && !pulled.length && !$("samples").checked) throw new Error(`nothing to boot: pick the samples, disk images or a container image${others}`);
    const end = await boot({
      kernel,
      stage1,
      disksFor,
      // A pulled image's disk has no partition type to be found by: the one typed in is the default.
      cmdline: [
        "psboot.menu=10",
        $("samples").checked && "psboot.url=http://psboot.web/entries.txt",
        chosen && `psboot.root=LABEL=${chosen}`,
      ].filter(Boolean).join(" "),
      opts: {
        net,
        memoryMiB: pulled.length ? 2048 : 512,
        disks: [...d, ...pulled],
        display: { width: 1024, height: 640 },
        onDisplay: (mode) => {
          screen.hidden = !mode;
          if (mode) screen.focus();
        },
      },
      // A virtio-gpu drawing through the browser's WebGL2, for what psboot boots.
      osOpts: { gl: { forwarder: false }, gpu: true },
      attach(v, what) {
        vm = v;
        term.reset();
        screen.hidden = true;
        // The screen had the focus, and keys reach the console only through the terminal's.
        term.focus();
        status(what === "psboot" ? `psboot: pick an entry${others}` : `Booted with ${what}; rebooting goes back to psboot`);
        v.onOutput((b) => term.write(b));
      },
    });
    status(`Stopped (${end.kind}, ${end.code}). Boot again to start over.`);
  });
});
// index.html keeps Boot disabled until here.
$("boot").disabled = false;
