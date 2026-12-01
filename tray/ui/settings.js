// Tandem's settings window (Material 3): each app's accounts (apps in the drawer), with menus
// and dialogs; general; about.
"use strict";

let apps = [];        // the apps Tandem works with: { key, name, color, installed, watches_sign_in, sign_in_steps }
let currentApp = null; // the app whose accounts are showing
let allAccounts = []; // every app's accounts and default windows
let accounts = [];    // the current app's
let swatchList = [];
let signing = null;   // id of the account whose sign-in Tandem is watching
let addFlow = null;   // { account, stage } while the Add dialog shows sign-in progress
let menu = null;      // the open menu, if any
let dlg = null;       // { scrim, box, render } for the open dialog, if any

document.getElementById("about-mark").append(mark(56));
document.getElementById("add-slot").append(btn("filled", "Add account", "add", () => openAdd()));
document.getElementById("recheck-slot").append(btn("text", "Check again", "refresh", () => loadInfo(true)));

/** The current app (or one by key). */
function appOf(key) {
  return apps.find((x) => x.key === (key || currentApp)) || apps[0] || { key: "claude", name: "Claude", color: "#d97757", watches_sign_in: true, sign_in_steps: [] };
}

// ------------------------------------------------------------------ navigation

/** Pages: "accounts" (the current app's), "app:<key>", "add", "general", "about". */
function go(page) {
  if (page === "add") { go("accounts"); openAdd(); return; }
  if (page.startsWith("app:")) { currentApp = page.slice(4); page = "accounts"; }
  if (!document.getElementById("page-" + page)) page = "accounts";
  for (const s of document.querySelectorAll(".page")) s.classList.toggle("on", s.id === "page-" + page);
  for (const b of document.querySelectorAll(".drawer-i")) {
    const here = b.dataset.app ? page === "accounts" && b.dataset.app === currentApp : b.dataset.page === page;
    if (here) b.setAttribute("aria-current", "page"); else b.removeAttribute("aria-current");
  }
  if (page === "accounts") showApp(); else loadInfo();
  document.querySelector(".main").scrollTop = 0;
}
for (const b of document.querySelectorAll(".drawer-i[data-page]")) b.addEventListener("click", () => go(b.dataset.page));

/** The drawer's apps: each with its badge and how many accounts it has. */
function renderApps() {
  const nav = document.getElementById("apps-nav");
  document.getElementById("apps-label").hidden = apps.length < 2;
  nav.replaceChildren(...apps.map((x) => {
    const n = allAccounts.filter((a) => a.app === x.key && !a.main).length;
    const b = el("button", { class: "drawer-i sl" + (x.installed ? "" : " missing"), type: "button", "data-app": x.key,
      title: x.installed ? x.name : `${x.name} isn't installed` },
      appBadge(x), el("span", { class: "label-large" }, x.name), n ? el("span", { class: "count" }, String(n)) : null);
    b.addEventListener("click", () => go("app:" + x.key));
    return b;
  }));
  const onAccounts = document.getElementById("page-accounts").classList.contains("on");
  for (const b of nav.children) if (onAccounts && b.dataset.app === currentApp) b.setAttribute("aria-current", "page");
}

/** The accounts page for the current app. */
function showApp() {
  const x = appOf();
  document.getElementById("h-accounts").textContent = apps.length > 1 ? x.name : "Accounts";
  document.getElementById("accounts-lede").textContent =
    `Each account opens in its own ${x.name} window. Your default ${x.name} is never changed.`;
  accounts = allAccounts.filter((a) => a.app === x.key);
  renderList();
}

// ------------------------------------------------------------------ accounts list

function primaryAction(a) {
  if (a.main) return btn("tonal", a.open ? "Show" : "Open", null, () => openIt(a));
  if (signing === a.id) return btn("text", "Stop waiting", null, () => invoke("cancel_sign_in"));
  if (a.signin === "out" || (a.signin !== "in" && appOf(a.app).watches_sign_in)) return btn("filled", "Sign in", null, () => signIn(a));
  return btn("tonal", a.open ? "Show" : "Open", null, () => openIt(a));
}

// A default window gets everything that leaves the app's own folder alone. Sign-in is the
// app's own business there, and it can't be moved or removed: it *is* the app.
function menuFor(a) {
  return [
    { icon: "edit", label: "Edit name and colour", run: () => openEdit(a) },
    !a.main && a.signin === "in" && signing !== a.id && appOf(a.app).watches_sign_in && { icon: "refresh", label: "Sign in again", run: () => signIn(a) },
    a.pinned
      ? { icon: "pinned", label: "Pinned to taskbar", run: () => toast("To unpin it, right-click it on the taskbar and choose Unpin from taskbar.") }
      : { icon: "pin", label: "Pin to taskbar", run: () => pinIt(a) },
    { icon: "link", label: a.shortcuts ? "Make shortcuts again" : "Add Desktop and Start shortcuts", run: () => makeShortcuts(a) },
    { icon: "folder", label: "Show folder", run: () => invoke("show_folder", { id: a.id }) },
    !a.main && !a.managed && { icon: "move", label: "Move into Tandem's folder", run: () => moveIt(a) },
    !a.main && "-",
    !a.main && { icon: "trash", label: "Remove account", danger: true, run: () => openRemove(a) },
  ].filter(Boolean);
}

function accountItem(a) {
  const name = a.title;
  return el("div", { class: "item", role: "listitem", "data-id": a.id },
    avatar(a),
    el("div", { class: "text" },
      el("span", { class: "body-large", title: name }, name),
      el("span", { class: "body-medium variant status" }, statusDot(a, signing), stateLine(a, signing))),
    el("div", { class: "trail" },
      primaryAction(a),
      iconBtn("more", `More options for ${name}`, (e) => showMenu(e.currentTarget, menuFor(a)), { "aria-haspopup": "menu" })),
  );
}

function renderList() {
  if (menu) return; // don't pull the list out from under an open menu
  const list = document.getElementById("list");
  const items = accounts.map(accountItem);
  if (accounts.length <= 1) {
    items.push(el("div", { class: "item" },
      el("span", { class: "lead i", "aria-hidden": "true" }, ICON.add),
      el("div", { class: "text" },
        el("span", { class: "body-large" }, "Add a second account"),
        el("span", { class: "body-medium variant" }, `Use two ${appOf().name} accounts side by side, each in its own window`)),
      el("div", { class: "trail" }, btn("text", "Add account", null, () => openAdd()))));
  }
  list.replaceChildren(...items);
}

// ------------------------------------------------------------------ menu

function closeMenu() {
  if (menu) { menu.remove(); menu = null; }
}

function showMenu(anchor, items) {
  closeMenu();
  const m = el("div", { class: "menu", role: "menu" },
    items.map((it) => it === "-" ? el("hr", { role: "separator" }) :
      el("button", { class: "menu-i sl" + (it.danger ? " danger" : ""), role: "menuitem", type: "button",
        onclick: () => { closeMenu(); it.run(); } }, icon(it.icon), it.label)));
  document.body.append(m);
  const r = anchor.getBoundingClientRect();
  let top = r.bottom + 4;
  if (top + m.offsetHeight > innerHeight - 8) { top = Math.max(8, r.top - m.offsetHeight - 4); m.style.transformOrigin = "bottom right"; }
  m.style.left = Math.max(8, r.right - m.offsetWidth) + "px";
  m.style.top = top + "px";
  menu = m;
  m.querySelector(".menu-i")?.focus();
  m.addEventListener("keydown", (e) => {
    const all = [...m.querySelectorAll(".menu-i")];
    const i = all.indexOf(document.activeElement);
    if (e.key === "ArrowDown") { e.preventDefault(); (all[i + 1] || all[0]).focus(); }
    if (e.key === "ArrowUp") { e.preventDefault(); (all[i - 1] || all[all.length - 1]).focus(); }
    if (e.key === "Escape" || e.key === "Tab") { e.preventDefault(); closeMenu(); anchor.focus(); }
  });
}
document.addEventListener("pointerdown", (e) => { if (menu && !menu.contains(e.target)) closeMenu(); }, true);
window.addEventListener("blur", closeMenu);

// ------------------------------------------------------------------ dialogs

function closeDialog() {
  if (!dlg) return;
  dlg.scrim.remove();
  const after = dlg.onClose;
  dlg = null;
  after?.();
  refresh();
}

/** Open a dialog. `render(box)` fills it; call `dlg.render()` again to redraw. */
function showDialog(render, onClose) {
  closeMenu();
  closeDialog();
  const box = el("div", { class: "dialog", role: "dialog", "aria-modal": "true" });
  const scrim = el("div", { class: "scrim", onpointerdown: (e) => { if (e.target === scrim) closeDialog(); } }, box);
  dlg = { scrim, box, onClose, render: () => { box.replaceChildren(); render(box); focusFirst(box); } };
  document.body.append(scrim);
  dlg.render();
}

function focusFirst(box) {
  const f = box.querySelector("input[type=text]") || box.querySelector(".actions .btn.filled") || box.querySelector(".actions .btn");
  setTimeout(() => f?.focus(), 30);
}

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && dlg && !menu) closeDialog();
});

function field(label, value, help) {
  const input = el("input", { type: "text", placeholder: " ", maxlength: "48", autocomplete: "off", spellcheck: "false" });
  input.value = value || "";
  const wrap = el("label", { class: "field" }, input, el("span", {}, label));
  const helpEl = el("div", { class: "field-help body-small" }, help || "");
  return { input, wrap, helpEl, error(msg) { wrap.classList.toggle("invalid", !!msg); helpEl.classList.toggle("error", !!msg); helpEl.textContent = msg || help || ""; } };
}

/** Colour choices. `ownApp` adds that app's own colour first (only a default window has it). */
function swatches(current, onPick, label, ownApp) {
  const group = el("div", { class: "swatches", role: "radiogroup", "aria-label": label || "Colour" });
  const choices = ownApp ? [{ name: "own", hex: ownApp.color }, ...swatchList] : swatchList;
  const draw = (cur) => {
    group.replaceChildren(...choices.map((s) => {
      const b = el("button", {
        class: "sw sl", type: "button", role: "radio", "aria-checked": String(s.name === cur),
        "aria-label": s.name, title: s.name === "own" ? `${ownApp.name}'s own` : s.name[0].toUpperCase() + s.name.slice(1),
        onclick: () => { onPick(s.name); draw(s.name); },
      }, icon("check"));
      b.style.background = s.name === "own" ? ownGradient(s.hex) : s.hex;
      return b;
    }));
  };
  draw(current);
  return group;
}

/** Names are unique across every app's accounts and default windows. */
function nameProblem(v, exceptId) {
  if (!v) return "Give it a name";
  if (v.toLowerCase() === "main") return "'Main' means an app's default window; pick another name";
  if (allAccounts.some((a) => a.id !== exceptId && a.name.toLowerCase() === v.toLowerCase() && !(a.main && a.name === "Default")))
    return "You already have an account with that name";
  return "";
}

// --- add

function freeColour() {
  return (swatchList.find((s) => !allAccounts.some((a) => a.color === s.name)) || swatchList[0] || {}).name;
}

function openAdd() {
  addFlow = null;
  const x = appOf();
  let colour = freeColour();
  let shortcuts = true;
  showDialog((box) => {
    if (addFlow) { renderAddProgress(box); return; }
    // Apps that can say who signed in name new accounts themselves; for others, a name is needed.
    const auto = x.key === "claude";
    const f = field(auto ? "Name (optional)" : "Name", "", auto ? "Leave it empty to use the account's organisation, or your name" : "");
    const sc = el("input", { type: "checkbox" });
    sc.checked = shortcuts;
    sc.addEventListener("change", () => { shortcuts = sc.checked; });
    const add = btn("filled", "Add account", null, null, { type: "submit" });
    const form = el("form", { onsubmit: async (e) => {
      e.preventDefault();
      const v = f.input.value.trim();
      const problem = v || !auto ? nameProblem(v) : "";
      if (problem) { f.error(problem); f.input.focus(); return; }
      add.disabled = true;
      try {
        const account = await invoke("add_account", { appKey: x.key, name: v || null, color: colour, shortcuts });
        addFlow = { account, stage: x.watches_sign_in ? "waiting" : "manual" };
        dlg?.render();
      } catch (err) {
        f.error(errText(err));
        add.disabled = false;
      }
    } },
      el("h2", { class: "headline-small" }, apps.length > 1 ? `Add a ${x.name} account` : "Add account"),
      el("p", { class: "body-medium supporting" }, `It gets its own ${x.name} window and colour. You sign in once, and it stays signed in.`),
      f.wrap, f.helpEl,
      el("div", { class: "label-large section-label" }, "Colour"),
      swatches(colour, (c) => { colour = c; }, "Colour for the new account"),
      el("label", { class: "checkbox body-medium" }, sc, "Add shortcuts to the Desktop and Start"),
      el("div", { class: "actions" }, btn("text", "Cancel", null, closeDialog), add));
    f.input.addEventListener("input", () => f.error(""));
    box.append(form);
  }, () => { addFlow = null; });
}

function step(n, text, state) {
  return el("li", { class: "step " + state },
    el("span", { class: "n" }, state === "done" ? icon("check") : String(n)),
    el("span", { class: "t body-medium" }, text));
}

function renderAddProgress(box) {
  const { account: a, stage } = addFlow;
  const label = a.auto_name ? "your new account" : a.name;
  if (stage === "done") {
    box.append(
      el("div", { class: "hero ok" }, icon("check"), el("h2", { class: "headline-small" }, `${a.name} is signed in`)),
      addFlow.email ? el("p", { class: "body-large" }, addFlow.email) : null,
      el("p", { class: "body-medium supporting" }, (addFlow.named ? "Tandem named it after the account; change that any time from its ⋯ menu. " : "") +
        "From now on it opens already signed in."),
      linkState && linkState.apps.length && !linkState.on
        ? el("div", { class: "tip links-tip", id: "links-tip" },
          el("span", { class: "t body-medium" }, `One more thing: so connectors you set up in your browser come back to this window, let Tandem open ${linkState.apps.join(" and ")} links.`),
          btn("tonal", "Set up", null, setUpLinks))
        : null,
      el("div", { class: "actions" }, btn("text", "Done", null, closeDialog), btn("filled", `Show ${a.name}`, null, () => { openIt(a); closeDialog(); })));
    return;
  }
  if (["timeout", "closed", "stopped", "error"].includes(stage)) {
    const why = stage === "closed" ? "Its window was closed before signing in."
      : stage === "stopped" ? "Stopped waiting for the sign-in."
      : "Tandem didn't see a sign-in.";
    box.append(
      el("div", { class: "hero bad" }, icon("error"), el("h2", { class: "headline-small" }, a.auto_name ? "Not signed in yet" : `${a.name} isn't signed in yet`)),
      el("p", { class: "body-medium supporting" }, `${why} The account is saved, so you can sign in any time.`),
      el("div", { class: "actions" }, btn("text", "Later", null, closeDialog),
        btn("filled", "Try again", null, async () => { addFlow.stage = "waiting"; dlg?.render(); await invoke("sign_in_again", { id: a.id }); })));
    return;
  }
  const x = appOf(a.app);
  const steps = [step(1, `Its own ${x.name} window is open`, "done"),
    ...x.sign_in_steps.map((t, i) => step(i + 2, t, stage === "passed" ? "done" : "now"))];
  if (stage === "manual") {
    // Tandem can't tell when this app has signed in: say what to do, and let them carry on.
    box.append(
      el("div", { class: "hero ok" }, icon("check"), el("h2", { class: "headline-small" }, `${label[0].toUpperCase() + label.slice(1)} is ready`)),
      el("p", { class: "body-medium supporting" }, "Sign in, in its window. From then on it opens already signed in."),
      el("ol", { class: "steps" }, ...steps),
      el("div", { class: "actions" }, btn("text", "Show the window", null, () => invoke("open_account", { id: a.id })), btn("filled", "Done", null, closeDialog)));
    return;
  }
  box.append(
    el("div", { class: "hero" }, spinner(), el("h2", { class: "headline-small" }, `Signing in to ${label}`)),
    el("p", { class: "body-medium supporting" }, "Tandem is watching for it. Take your time."),
    el("ol", { class: "steps" }, ...steps),
    x.key === "claude" ? el("p", { class: "tip body-small" }, "Signing in with email instead? On the browser page choose Log in with code, then type the code into the new window.") : null,
    el("div", { class: "actions" },
      btn("text", "Stop waiting", null, () => invoke("cancel_sign_in")),
      el("span", { class: "spacer" }),
      btn("tonal", "Show the window", null, () => invoke("open_account", { id: a.id }))));
}

// --- edit

function openEdit(a) {
  let colour = a.color;
  showDialog((box) => {
    const x = appOf(a.app);
    const f = field("Name", a.name, a.main ? `Shown in Tandem, on its shortcuts and its pin. ${x.name} itself doesn't change.` : "");
    const save = btn("filled", "Save", null, null, { type: "submit" });
    box.append(el("form", { onsubmit: async (e) => {
      e.preventDefault();
      const v = f.input.value.trim();
      const problem = nameProblem(v, a.id);
      if (problem) { f.error(problem); return; }
      save.disabled = true;
      let ok = true;
      if (v !== a.name) ok = (await attempt(() => invoke("rename_account", { id: a.id, name: v }))) !== undefined;
      if (ok && colour !== a.color) ok = (await attempt(() => invoke("set_account_color", { id: a.id, color: colour }))) !== undefined;
      if (ok) { closeDialog(); toast(a.shortcuts || a.pinned ? "Saved. Its icon and shortcuts are updated." : "Saved."); } else save.disabled = false;
    } },
      el("h2", { class: "headline-small" }, a.main ? `Edit your default ${x.name}` : "Edit account"),
      f.wrap, f.helpEl,
      el("div", { class: "label-large section-label" }, "Colour"),
      swatches(colour, (c) => { colour = c; }, `${a.name}'s colour`, a.main ? x : null),
      el("div", { class: "actions" }, btn("text", "Cancel", null, closeDialog), save)));
    f.input.addEventListener("input", () => f.error(""));
  });
}

// --- pin

async function pinIt(a) {
  toast(`Asking Windows to pin ${a.name}…`);
  const r = await attempt(() => invoke("pin_account", { id: a.id }));
  if (r === "pinned" && a.main) openUnpinOriginal(a);
  else if (r === "pinned") toast(`${a.name} is pinned to the taskbar.`);
  else if (r === "already") toast(`${a.name} is already pinned to the taskbar.`);
  else if (r === "declined") toast(`${a.name} wasn't pinned.`);
  else if (r === "unavailable") openPinByHand(a);
}

/** A default window now joins the new pin, so the app's original pin is just a launcher. */
function openUnpinOriginal(a) {
  const n = a.app_name;
  showDialog((box) => box.append(
    el("div", { class: "hero ok" }, icon("check"), el("h2", { class: "headline-small" }, `${a.name} is pinned`)),
    el("p", { class: "body-medium supporting" }, `Its window now opens on this new pin. ${n}'s original pin would be a second button for the same window, so unpin it:`),
    el("ol", { class: "steps" },
      step(1, `Right-click ${n}'s original button on the taskbar`, "now"),
      step(2, "Choose Unpin from taskbar", "now")),
    el("div", { class: "actions" }, btn("filled", "Done", null, closeDialog))));
}

/** When Windows won't take the request: pin it from its own taskbar button. */
function openPinByHand(a) {
  showDialog((box) => box.append(
    el("h2", { class: "headline-small" }, `Pin ${a.name} from the taskbar`),
    el("p", { class: "body-medium supporting" }, "Windows didn't let Tandem ask, but you can pin it yourself:"),
    el("ol", { class: "steps" },
      step(1, a.open ? `${a.name}'s window is open, with its own taskbar button` : `Open ${a.name}`, a.open ? "done" : "now"),
      step(2, "Right-click its button on the taskbar", "now"),
      step(3, "Choose Pin to taskbar", "now")),
    el("div", { class: "actions" }, btn("text", "Close", null, closeDialog),
      a.open ? null : btn("filled", `Open ${a.name}`, null, () => { openIt(a); closeDialog(); }))));
}

// --- remove

function openRemove(a) {
  showDialog((box) => {
    if (a.running) {
      box.append(
        el("h2", { class: "headline-small" }, `Quit ${a.name} first`),
        el("p", { class: "body-medium supporting" }, a.open
          ? `Quit its ${a.app_name} window (also from its tray icon), then remove it.`
          : `Its ${a.app_name} is still running in the tray: right-click its tray icon and choose Quit, then remove it.`),
        el("div", { class: "actions" }, btn("text", "OK", null, closeDialog)));
      return;
    }
    const remove = btn("text danger", "Remove", null, async () => {
      remove.disabled = true;
      const r = await attempt(() => invoke("remove_account", { id: a.id }));
      closeDialog();
      if (r) toast(`Removed ${a.name}. Its folder is in the Recycle Bin.`);
    });
    box.append(
      el("h2", { class: "headline-small" }, `Remove ${a.name}?`),
      el("p", { class: "body-medium supporting" }, "Its folder and shortcuts go to the Recycle Bin, so you can restore them."),
      a.pinned ? el("p", { class: "body-medium supporting" }, "It's pinned to the taskbar: right-click it there and choose Unpin from taskbar.") : null,
      el("div", { class: "actions" }, btn("text", "Cancel", null, closeDialog), remove));
  });
}

// ------------------------------------------------------------------ actions

async function openIt(a) { await attempt(() => invoke("open_account", { id: a.id })); }

async function signIn(a) {
  const ok = await attempt(() => invoke("sign_in_again", { id: a.id }));
  if (ok) toast(a.app === "claude"
    ? `In ${a.name}'s window, click Continue with Google, then Open Claude in your browser.`
    : `Sign in, in ${a.name}'s window.`);
}

async function makeShortcuts(a) {
  await attempt(() => invoke("make_shortcuts", { id: a.id }), `${a.name}'s shortcuts are on your Desktop and in Start.`);
}

async function moveIt(a) {
  if (a.running) { toast(`Quit ${a.name} first (also from its tray icon), then move it.`, "bad"); return; }
  await attempt(() => invoke("move_account", { id: a.id }), `${a.name} now lives in Tandem's folder.`);
}

// ------------------------------------------------------------------ general and about

async function loadInfo(showChecking) {
  const checks = document.getElementById("checks");
  if (showChecking) checks.replaceChildren(el("div", { class: "item check-i" }, el("span", { class: "lead" }, spinner(true)), el("span", { class: "text body-medium variant" }, "Checking…")));
  const info = await invoke("app_info").catch(() => null);
  if (!info) return;
  document.getElementById("versions").textContent = `Version ${info.version}` + (info.apps.length ? ` · works with ${info.apps.join(", ")}` : "");
  document.getElementById("autostart").checked = info.autostart;
  showTraySetting(info.stay_in_tray);
  loadLinks();
  checks.replaceChildren(...info.checks.map((c) =>
    el("div", { class: "item check-i" },
      el("span", { class: "lead i " + (c.ok ? "ok" : "no"), "aria-label": c.ok ? "OK" : "Problem" }, c.ok ? ICON.check : ICON.error),
      el("span", { class: "text body-medium" }, c.text))));
}

/** The tray switch, and what follows from it: no tray, nothing to start with Windows. */
function showTraySetting(on) {
  document.getElementById("stay-in-tray").checked = on;
  document.getElementById("stay-in-tray-help").textContent = on
    ? "Closing this window leaves Tandem by the clock, one click away"
    : "Closing this window quits Tandem. Your pinned accounts and shortcuts still work";
  const auto = document.getElementById("autostart");
  auto.disabled = !on;
  if (!on) auto.checked = false;
  auto.closest(".item").classList.toggle("disabled", !on);
}

document.getElementById("stay-in-tray").addEventListener("change", async (e) => {
  const want = e.target.checked;
  const on = await attempt(() => invoke("set_stay_in_tray", { on: want }));
  if (on === undefined) { e.target.checked = !want; return; }
  showTraySetting(on);
  toast(on ? "Tandem stays in the tray when you close it." : "Closing Tandem now quits it.");
});

document.getElementById("autostart").addEventListener("change", async (e) => {
  const want = e.target.checked;
  const on = await attempt(() => invoke("set_autostart", { on: want }));
  if (on === undefined) { e.target.checked = !want; return; }
  e.target.checked = on;
  toast(on ? "Tandem will start with Windows." : "Tandem won't start with Windows.");
});

/** Whether Windows opens apps' links with Tandem: { apps, on, dismissed }, once known. */
let linkState = null;

/** Open Windows' Default apps, where Tandem is chosen for the links. */
async function setUpLinks() {
  await attempt(() => invoke("choose_link_handler"));
}

/** Suggest setting up links: once there's an account to need it, until it's on or put off. */
function renderLinksBanner() {
  const b = document.getElementById("links-banner");
  const st = linkState;
  const show = !!st && st.apps.length > 0 && !st.on && !st.dismissed && allAccounts.some((a) => !a.main);
  b.hidden = !show;
  if (!show) { b.replaceChildren(); return; }
  if (b.childElementCount) return;
  const names = st.apps.join(" and ");
  b.append(
    el("span", { class: "i", "aria-hidden": "true" }, ""),
    el("span", { class: "text" },
      el("span", { class: "title-medium" }, "Open links in the right window"),
      el("span", { class: "body-medium" }, `Connectors and sign-ins you finish in your browser come back to the ${names} window you started them in. It takes one setting in Windows.`)),
    el("span", { class: "banner-actions" },
      btn("text", "Not now", null, async () => {
        await attempt(() => invoke("dismiss_links_prompt"));
        if (linkState) linkState.dismissed = true;
        renderLinksBanner();
        toast("You can set this up any time in Settings → General.");
      }),
      btn("filled", "Set up", null, setUpLinks)));
}

/** Whether Windows opens apps' links (sign-ins, connectors) with Tandem, and the way to set it up. */
async function loadLinks() {
  const st = await invoke("links_status").catch(() => null);
  const changed = st?.on !== linkState?.on;
  linkState = st;
  renderLinksBanner();
  // The sign-in finished screen asks too: drop its card once links are set up.
  if (changed && addFlow && addFlow.stage === "done") dlg?.render();
  const help = document.getElementById("links-help");
  const btn = document.getElementById("links-btn");
  if (!st || !st.apps.length) { document.getElementById("links-item").hidden = true; return; }
  const names = st.apps.join(" and ");
  help.textContent = st.on
    ? `On. When your browser hands back a sign-in or a connector, it opens in the ${names} window you were using`
    : `Off: links from your browser open in ${names}'s default window. Click Set up, then choose Tandem for ${st.apps.map((n) => n.toUpperCase()).join(" and ")} links`;
  btn.hidden = st.on;
}

document.getElementById("links-btn").addEventListener("click", setUpLinks);

// Back from Windows' Default apps: show what was chosen.
window.addEventListener("focus", () => loadLinks());

// ------------------------------------------------------------------ data and events

async function refresh() {
  const [list, cur] = await Promise.all([
    invoke("list_accounts").catch((e) => { toast(errText(e), "bad"); return allAccounts; }),
    invoke("signing_in").catch(() => null),
  ]);
  allAccounts = list;
  signing = cur;
  renderApps();
  showApp();
  loadLinks();
}

listen("accounts-changed", () => refresh());
listen("navigate", (e) => go(e.payload));
listen("signin", (e) => {
  const { id, stage } = e.payload;
  signing = stage === "waiting" || stage === "passed" ? id : null;
  if (addFlow && addFlow.account.id === id) {
    addFlow.stage = stage;
    if (stage === "done") {
      const { name, email } = e.payload;
      addFlow.named = !!(addFlow.account.auto_name && name);
      if (name) addFlow.account = { ...addFlow.account, name, auto_name: false };
      addFlow.email = email || null;
    }
    dlg?.render();
  }
  renderList();
});

// Keep Open/Closed honest while the window is up.
setInterval(() => { if (!document.hidden) refresh(); }, 4000);

(async () => {
  swatchList = await invoke("colors");
  apps = await invoke("list_apps").catch(() => []);
  currentApp = apps[0]?.key || "claude";
  await refresh();
  go(window.__TANDEM_PAGE || "accounts");
})();
