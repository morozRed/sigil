// The film is a pure function of time: scene(t) sets every class, string and the pointer's position from t alone.
// That is what makes pausing, jumping, replaying and `?t=12.5` stills safe. CSS transitions only soften the edges.
import { AT, BANNERS, BEATS, CLOCK, CURSOR, DOC, END, FOCUS, KEYS, LINES, NOTE, START, WINDOWS } from "../data/story";

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const on = (el: Element, cls: string, yes: boolean) => el.classList.toggle(cls, yes);
const text = (el: Element, s: string) => { if (el.textContent !== s) el.textContent = s; };
const clamp = (n: number, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, n));
/** How far t is through the `dur` seconds that start at `from`, 0 to 1. */
const prog = (t: number, from: number, dur: number) => clamp((t - from) / dur);

const root = document.documentElement;
const screen = $("screen"), stage = $("stage"), cursor = $("cursor"), hud = $("hud"), clock = $("clock"), appname = $("appname");
const panel = $("panel"), content = $("pcontent"), field = $<HTMLInputElement>("field"), list = $("plist"), about = $("about");
const intro = $("intro");
const sys = $("sys"), menu = $("sysmenu"), playbtn = $("playbtn"), summon = $("summon");
const wins = WINDOWS.map((w) => ({ ...w, el: $("w-" + w.id) }));
const rows = Array.from(list.children) as HTMLElement[];
const streams = [0, 1, 2].map((i) => $("stream-" + i));
const banners = BANNERS.map((_, i) => $("nc-" + i));
const calm = matchMedia("(prefers-reduced-motion: reduce)");

// ── Typing

type Step = { from: number; to: number; text?: string; del?: number };
/** Every keystroke of a script as [second, text so far]. The gaps are uneven, the way hands are. */
function keystrokes(steps: readonly Step[]): [number, string][] {
  const out: [number, string][] = [];
  let s = "", n = 0;
  for (const step of steps) {
    const chars: (string | null)[] = step.text ? [...step.text] : Array(step.del).fill(null);
    const weights = chars.map((ch, i) => {
      const jitter = 0.5 + ((Math.sin(++n * 12.9898) * 43758.5453) % 1 + 1) % 1;
      return jitter * (ch === " " ? 1.5 : 1) * (/[,.:]/.test(chars[i - 1] ?? "") ? 2.4 : 1);
    });
    const total = weights.reduce((a, b) => a + b, 0);
    let at = step.from;
    chars.forEach((ch, i) => {
      at += (weights[i] / total) * (step.to - step.from);
      s = ch === null ? s.slice(0, -1) : s + ch;
      out.push([at, s]);
    });
  }
  return out;
}
/** What has been typed by t, and whether a key went down in the last half second (a caret does not blink mid-word). */
function typed(keys: [number, string][], t: number) {
  let value = "", last = -9;
  for (const [at, s] of keys) { if (at > t) break; value = s; last = at; }
  return { value, busy: t - last < 0.5 };
}
const docKeys = keystrokes(DOC), noteKeys = keystrokes(NOTE);
const lineKeys = LINES.map((l) => keystrokes([l]));
const savedAt = LINES.map((l) => l.to + 0.12);

// ── Easing

function bezier(x1: number, y1: number, x2: number, y2: number) {
  const cx = 3 * x1, bx = 3 * (x2 - x1) - cx, ax = 1 - cx - bx, cy = 3 * y1, by = 3 * (y2 - y1) - cy, ay = 1 - cy - by;
  return (x: number) => {
    let u = x;
    for (let i = 0; i < 6; i++) u -= (((ax * u + bx) * u + cx) * u - x) / ((3 * ax * u + 2 * bx) * u + cx || 1);
    return ((ay * u + by) * u + cy) * u;
  };
}
const easeOut = bezier(0.2, 0.8, 0.2, 1), rollEase = bezier(0.55, 0, 0.15, 1);

// ── Layout. The screen is laid out in points and scaled to the viewport.

let s = 1, compact = false, pts: { x: number; y: number }[] = [];
function fit() {
  const vw = root.clientWidth, vh = root.clientHeight;
  compact = vw < vh || vw < 700;
  s = compact ? Math.min(vw / 430, vh / 900) : Math.min(vw / 1280, vh / 720);
  const W = vw / s, H = vh / s, stageW = compact ? W : 1280;
  on(screen, "compact", compact);
  screen.style.cssText = `width:${W}px;height:${H}px;zoom:${s}`;
  stage.style.cssText = `left:${(W - stageW) / 2}px;top:24px;width:${stageW}px;height:${H - 24}px`;
  panel.style.setProperty("--pw", (compact ? W - 20 : 720) + "px");
  measure();
}
/** Where the pointer has to be at each of its stops, found by laying out the desktop as it is at that moment. */
function measure() {
  stale = live;
  if (live) return pose(panelOpen ? 9 : -1);
  root.classList.add("seek");
  const origin = screen.getBoundingClientRect();
  pts = CURSOR.map((m) => {
    scene(m.at);
    const r = document.querySelector(m.to)!.getBoundingClientRect();
    return { x: (r.left - origin.left + r.width * m.fx) / s, y: (r.top - origin.top + r.height * m.fy) / s };
  });
  scene(t);
  void screen.offsetWidth;
  root.classList.remove("seek");
}

// ── The Sigil panel's opening: the star draws itself, rolls left as the field widens, then the panel extends down.

const K = 1.15; // summon.html plays at 1.4; a touch quicker reads better at film pace
function pose(e: number, fade = 1) {
  const W = panel.offsetWidth, a = 0.26 * K, b = 0.32 * K, c = a + b + 0.2 * K;
  const roll = rollEase(prog(e, a, b)), ext = easeOut(prog(e, c, 0.34 * K));
  const set = (k: string, v: string | number) => panel.style.setProperty(k, String(v));
  on(panel, "on", e >= 0 && fade > 0);
  set("--po", e >= 0 ? fade : 0);
  set("--bo", prog(e, 0, 0.12 * K));
  set("--bs", 0.7 + 0.3 * easeOut(prog(e, 0, 0.16 * K)));
  set("--bd", 1.02 * (1 - prog(e, 0, a)));
  set("--bx", (1 - roll) * (W / 2 - 28) + "px");
  set("--br", -360 * roll + "deg");
  set("--so", prog(e, a, 0.09 * K));
  set("--sw", 28 + (W - 28) * roll + "px");
  set("--sh", 48 + (content.offsetHeight - 48) * ext + "px");
  set("--oi", prog(e, a + 0.14 * K, 0.15 * K));
  [0.04, 0.09, 0.17].forEach((d, i) => set("--o" + (i + 1), prog(e, c + d * K, 0.16 * K)));
}

// ── The scene at second t

let t = START, playing = false, last = 0, live = false, panelOpen = true, aboutOpen: boolean | null = null;
let stale = false, booted = false; // stale: the pointer's stops were not measured since the last resize

function order(t: number) {
  const ids: string[] = WINDOWS.map((w) => w.id);
  for (const f of FOCUS) if (f.at <= t) ids.push(ids.splice(ids.indexOf(f.id), 1)[0]);
  return ids;
}
function clockAt(t: number) {
  let i = CLOCK.length - 1;
  while (i > 0 && CLOCK[i][0] > t) i--;
  const lapse = i >= CLOCK.length - 2 ? prog(t, AT.lapse, AT.lapseEnd - AT.lapse) : 0;
  const m = Math.round(CLOCK[i][1] + (i === CLOCK.length - 2 ? (CLOCK[i + 1][1] - CLOCK[i][1]) * lapse * lapse * (3 - 2 * lapse) : 0));
  return `${((Math.floor(m / 60) + 11) % 12) + 1}:${String(m % 60).padStart(2, "0")} ${m < 720 ? "AM" : "PM"}`;
}
function setView(summary: boolean) {
  on(panel, "is-summary", summary);
  $("v-summary").setAttribute("aria-pressed", String(summary));
  $("v-list").setAttribute("aria-pressed", String(!summary));
}

function scene(t: number) {
  text(clock, clockAt(t));
  const day = prog(t, AT.lapse, AT.lapseEnd - AT.lapse);
  root.style.setProperty("--dusk", (day * day * (3 - 2 * day)).toFixed(3));

  // Windows: which are open, which is in front, whose name is in the menu bar.
  const z = order(t);
  let front: (typeof wins)[number] | undefined;
  for (const w of wins) {
    const open = t >= w.open && t < ("close" in w ? w.close : Infinity);
    on(w.el, "open", open);
    w.el.style.zIndex = String(z.indexOf(w.id) + 1);
    if (open && (!front || z.indexOf(w.id) >= z.indexOf(front.id))) front = w;
  }
  for (const w of wins) on(w.el, "active", w === front);
  text(appname, front?.app ?? "Finder");

  on(screen, "later", t >= AT.dismiss + 0.3);

  // The document.
  const doc = typed(docKeys, t);
  text($("doc-text"), doc.value);
  on($("doc-caret"), "on", true);
  on($("doc-caret"), "busy", doc.busy);
  on($("doc-rest"), "on", t >= AT.lapse + 0.9);

  // Chat, and the tab it opens.
  [BANNERS[0].from, AT.jonas, AT.priya].forEach((at, i) => on($("chat-" + i), "on", t >= at));
  text($("sl-typing"), t >= AT.jonasTyping && t < AT.jonas ? "Jonas is typing…" : t >= AT.priyaTyping && t < AT.priya ? "Priya is typing…" : "");
  on($("w-web"), "t1", t >= AT.link);
  on($("web-tab0"), "cur", t < AT.link);
  on($("web-tab1"), "cur", t >= AT.link);
  text($("web-url"), t >= AT.link ? "tracker.kestrel.example/LAUNCH-212" : "wiki.kestrel.example");
  $("web-load").style.setProperty("--load", String(easeOut(prog(t, AT.link, 1.3))));

  // Mail.
  const picked = t >= AT.northwind ? 1 : 0;
  on($("mail-2"), "on", t >= AT.tom);
  [0, 1].forEach((i) => { on($("mail-" + i), "sel", i === picked); on($("read-" + i), "on", i === picked); });
  on($("mail-1"), "unread", t < AT.northwind);
  on($("mail-2"), "unread", true);
  text($("mail-count"), `${t >= AT.tom ? 43 : 42} messages, ${3 + +(t >= AT.tom) - picked} unread`);

  // One more to-do list.
  const note = typed(noteKeys, t), br = note.value.indexOf("\n");
  const title = br < 0 ? note.value : note.value.slice(0, br), body = br < 0 ? "" : note.value.slice(br + 1);
  text($("note-title"), title);
  text($("note-body"), body);
  text($("nrow-title"), title || "New Note");
  text($("nrow-prev"), body.split("\n")[0] || "No additional text");
  document.querySelectorAll("#note-text .caret").forEach((el, i) => { on(el, "on", (br >= 0) === !!i); on(el, "busy", note.busy); });

  // Notifications. A new one takes the top slot and pushes the others down.
  const shown = BANNERS.map((b) => t >= b.from && t < b.to);
  banners.forEach((el, i) => {
    on(el, "on", shown[i]);
    el.style.setProperty("--slot", String(shown.slice(i + 1).filter(Boolean).length));
  });

  // Shortcuts.
  const key = KEYS.find((k) => t >= k.at && t < k.at + ("brief" in k ? 0.42 : 1.5));
  on(hud, "on", !!key);
  if (key && hud.dataset.keys !== key.keys.join()) {
    hud.dataset.keys = key.keys.join();
    hud.replaceChildren(...key.keys.map((k) => Object.assign(document.createElement("kbd"), { textContent: k })));
  }

  // Sigil. Once the visitor owns the panel the film leaves it alone.
  if (!live) {
    const capturing = t < AT.later;
    const n = savedAt.findIndex((at) => t < at); // the line being typed; -1 once all six are saved
    const draft = capturing && n >= 0 ? typed(lineKeys[n], t) : { value: "", busy: false };
    text($("fake-text"), draft.value);
    on(panel, "busy", draft.busy);
    on(panel, "empty", !draft.value);
    rows.forEach((el, i) => on(el, "on", t >= savedAt[i]));
    list.scrollTop = list.scrollHeight;
    setView(t >= AT.dismiss + 0.3);
    streams.forEach((el, i) => el.setAttribute("aria-expanded", String(i === 0 && t >= AT.expand)));
    pose(capturing ? t - AT.summon : t - AT.later, capturing ? 1 - prog(t, AT.dismiss, 0.12) : 1);
  }

  // The pointer.
  if (pts.length) {
    let i = 0;
    while (i + 1 < CURSOR.length && t >= CURSOR[i + 1].at - CURSOR[i + 1].travel) i++;
    const m = CURSOR[i], to = pts[i], from = pts[i - 1] ?? to;
    const u = m.travel ? prog(t, m.at - m.travel, m.travel) : 1, e = u * u * u * (u * (u * 6 - 15) + 10);
    const dx = to.x - from.x, dy = to.y - from.y, d = Math.hypot(dx, dy) || 1;
    // A hand moves in a shallow arc and lands a few points long before it settles.
    const bow = Math.sin(Math.PI * e) * d * 0.07 * (i % 2 ? 1 : -1), over = Math.sin(Math.PI * prog(u, 0.68, 0.32)) * Math.min(6, d * 0.02);
    const x = from.x + dx * e + (-dy / d) * bow + (dx / d) * over, y = from.y + dy * e + (dx / d) * bow + (dy / d) * over;
    cursor.style.transform = `translate(${x.toFixed(1)}px,${y.toFixed(1)}px)`;
    const rest = "shape" in m ? m.shape : "arrow", prev = CURSOR[i - 1];
    cursor.dataset.shape = u >= 1 || (prev && "shape" in prev && prev.shape === rest) ? rest : "arrow";
    on(cursor, "press", CURSOR.some((c) => "click" in c && t >= c.click - 0.03 && t < c.click + 0.1));
    const typing = u >= 1 && (doc.busy || note.busy); // macOS hides a resting pointer while you type
    on(cursor, "on", !live && !typing && t >= -0.2 && (t < AT.lapse + 0.2 || (t >= AT.later + 1.5 && t < AT.about + 0.3)));
    CURSOR.forEach((c, k) => {
      if ("hover" in c) on(document.querySelector(c.to)!, "hov", t >= c.at - 0.15 && t < (CURSOR[k + 1].at - CURSOR[k + 1].travel));
    });
  }

  showAbout(aboutOpen ?? t >= AT.about);
  setLive(t >= AT.live);
}

// ── After the film the desktop belongs to the visitor

function showAbout(yes: boolean) {
  on(about, "open", yes);
  on(about, "active", yes);
  about.inert = !yes;
}
function setLive(yes: boolean) {
  if (live === yes) return;
  live = yes;
  on(panel, "live", yes);
  field.readOnly = !yes;
  field.value = "";
  field.placeholder = yes ? "Try it: type a line, press ↵" : "What just happened?";
  text($("pstatus"), yes ? "Demo. Nothing is saved or sent" : "Saved locally");
  list.querySelectorAll(".mine").forEach((el) => el.remove());
  if (yes) showPanel(true, false, booted);
  else { panel.inert = true; summon.hidden = true; }
}
let panelTimer = 0;
/** Open or hide the live panel, with the same opening the film uses. */
function showPanel(yes: boolean, animate = !calm.matches, focus = true) {
  panelOpen = yes;
  panel.inert = !yes;
  summon.hidden = yes;
  cancelAnimationFrame(panelTimer);
  if (!yes) { pose(-1); field.blur(); return; }
  const from = performance.now();
  const step = (now: number) => {
    const e = animate ? (now - from) / 1000 : 9;
    pose(e);
    if (e < 2) panelTimer = requestAnimationFrame(step);
  };
  step(from);
  // A phone would answer focus with its keyboard, so there the visitor taps the field first.
  if (focus && (animate || matchMedia("(pointer: fine)").matches)) field.focus({ preventScroll: true });
}
// Threads opening and lines landing change the panel's height after the opening has finished.
new ResizeObserver(() => { if (live && panelOpen) panel.style.setProperty("--sh", content.offsetHeight + "px"); }).observe(content);

// ── Transport

function frame(ms: number) {
  if (!playing) return;
  t = Math.min(END, t + Math.min(0.1, (ms - last) / 1000)); // a hidden tab resumes where it stopped
  last = ms;
  scene(t);
  if (t >= END) return setPlaying(false);
  requestAnimationFrame(frame);
}
function setPlaying(yes: boolean) {
  const label = yes ? "Pause" : t >= END ? "Replay" : "Play";
  playbtn.dataset.icon = label.toLowerCase();
  playbtn.setAttribute("aria-label", label + " the demo");
  text($("m-play").firstElementChild!, yes ? "Pause Demo" : "Play Demo");
  ($("m-play") as HTMLButtonElement).disabled = ($("m-skip") as HTMLButtonElement).disabled = t >= END;
  ($("m-show") as HTMLButtonElement).disabled = t < END;
  if (yes === playing) return;
  playing = yes;
  if (yes) { last = performance.now(); requestAnimationFrame(frame); }
}
/** Jump to a moment without animating the difference. */
function seek(to: number, play = !calm.matches) {
  root.classList.add("seek");
  t = clamp(to, START, END);
  if (t < AT.live) { aboutOpen = null; setLive(false); }
  if (stale && !live) measure();
  scene(t);
  void screen.offsetWidth;
  root.classList.remove("seek");
  setPlaying(play && t < END);
}
const toggle = () => (t >= END ? seek(START, true) : setPlaying(!playing));
const skip = (dir: number) => seek(dir > 0 ? BEATS.find((b) => b > t + 0.05) ?? END : [...BEATS].reverse().find((b) => b < t - 1.2) ?? 0, playing || t >= END);

// ── The menu under the star

const items = () => Array.from(menu.querySelectorAll<HTMLElement>("[role=menuitem]:not(:disabled)")).filter((el) => el.offsetParent);
function openMenu(yes: boolean, focus = false) {
  menu.hidden = !yes;
  sys.setAttribute("aria-expanded", String(yes));
  if (yes && focus) items()[0].focus();
}
sys.addEventListener("click", (e) => openMenu(menu.hidden, e.detail === 0));
menu.addEventListener("click", () => openMenu(false));
menu.addEventListener("keydown", (e) => {
  const all = items(), i = all.indexOf(document.activeElement as HTMLElement);
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); e.stopPropagation(); all[(i + (e.key === "ArrowDown" ? 1 : all.length - 1)) % all.length].focus(); }
  if (e.key === "Escape") { e.stopPropagation(); openMenu(false); sys.focus(); }
  if (e.key === " ") e.stopPropagation(); // Space presses the item, it does not pause the film
});
addEventListener("pointerdown", (e) => { if (!menu.hidden && !menu.contains(e.target as Node) && !sys.contains(e.target as Node)) openMenu(false); });
menu.addEventListener("focusout", (e) => { if (!menu.contains(e.relatedTarget as Node) && e.relatedTarget !== sys) openMenu(false); });

$("m-about").addEventListener("click", () => { aboutOpen = true; showAbout(true); about.querySelector<HTMLElement>(".primary")!.focus(); });
$("about-close").addEventListener("click", () => { aboutOpen = false; showAbout(false); sys.focus(); });
$("m-play").addEventListener("click", toggle);
$("m-skip").addEventListener("click", () => seek(END));
$("m-replay").addEventListener("click", () => seek(START, true));
$("m-show").addEventListener("click", () => showPanel(true));
playbtn.addEventListener("click", toggle);
summon.addEventListener("click", () => showPanel(true));

// ── The live panel

$("v-summary").addEventListener("click", () => setView(true));
$("v-list").addEventListener("click", () => setView(false));
streams.forEach((el) => el.addEventListener("click", () => {
  const open = el.getAttribute("aria-expanded") !== "true";
  streams.forEach((s) => s.setAttribute("aria-expanded", String(s === el && open)));
}));
field.addEventListener("keydown", (e) => {
  e.stopPropagation(); // typing is typing: Space and the arrows belong to the field
  if (e.key === "Escape") return showPanel(false);
  if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.code === "Space") { e.preventDefault(); return showPanel(false); }
  const value = field.value.trim();
  if (e.key !== "Enter" || e.isComposing || !value) return;
  const row = document.createElement("li"), time = document.createElement("time"), line = document.createElement("span"), d = new Date();
  row.className = "on mine";
  time.textContent = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  line.textContent = value;
  row.append(time, line);
  list.append(row);
  field.value = "";
  setView(false);
  list.scrollTop = list.scrollHeight;
});

addEventListener("keydown", (e) => {
  if (e.repeat || e.altKey || !demo) return;
  const target = e.target as HTMLElement;
  if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.code === "Space") {
    e.preventDefault();
    return live ? showPanel(!panelOpen) : seek(END);
  }
  if (e.metaKey || e.ctrlKey) return;
  if (e.key === "Escape") return live ? panelOpen && showPanel(false) : seek(END);
  if (e.key === "ArrowRight") return skip(1);
  if (e.key === "ArrowLeft") return skip(-1);
  // On a button or link, Space is that control's own key.
  if (e.key === " " && !target.closest("a, button")) { e.preventDefault(); toggle(); }
});

new ResizeObserver(fit).observe(root);
calm.addEventListener("change", () => { if (demo && calm.matches) seek(END); });

// ── The landing page is the same desktop before anything is open. Playing the demo hides the text and opens the windows.

const still = new URLSearchParams(location.search).get("t");
let demo = false;
function setDemo(yes: boolean) {
  demo = yes;
  on(root, "demo", yes);
  intro.inert = yes;
}
function enter() {
  if (demo) return;
  aboutOpen = null;
  openMenu(false);
  setDemo(true);
  playbtn.focus({ preventScroll: true });
  if (calm.matches) return seek(END);
  t = START;
  setPlaying(true);
}
function leave() {
  if (!demo) return;
  openMenu(false);
  setPlaying(false);
  aboutOpen = null;
  t = START;
  setLive(false);
  if (stale) measure();
  scene(t); // not a seek: the windows close in view
  setDemo(false);
  $("play").focus({ preventScroll: true });
}
// The address decides, so the browser's Back button leaves the demo and a link to #demo opens it.
const route = () => (location.hash === "#demo" ? enter() : leave());
addEventListener("popstate", route);
addEventListener("hashchange", route);
$("exit").addEventListener("click", () => { history.pushState(null, "", location.pathname); leave(); });

// `?t=12.5` opens on a still, for screenshots and review. Reduced motion gets the finished desktop and no film.
fit();
if (still !== null) { setDemo(true); seek(Number(still) || 0, false); }
else if (location.hash === "#demo") { setDemo(true); seek(calm.matches ? END : START); }
else seek(START, false);
booted = true;
requestAnimationFrame(() => root.classList.add("ready"));
