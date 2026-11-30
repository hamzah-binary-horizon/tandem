// Shared helpers for Tandem's pages.
"use strict";

const tauri = window.__TAURI__;
const invoke = tauri.core.invoke;
const listen = tauri.event.listen;

/** Build an element: el("div", { class: "x", onclick: fn }, "text", child) — text is never parsed as HTML. */
function el(tag, attrs, ...kids) {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith("on")) n.addEventListener(k.slice(2), v);
    else if (k === "class") n.className = v;
    else n.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat()) {
    if (kid === null || kid === undefined || kid === false) continue;
    n.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  return n;
}

/** Segoe Fluent Icons glyphs. */
const ICON = {
  settings: "", add: "", people: "", info: "", edit: "",
  folder: "", check: "", close: "", chevron: "", trash: "",
  link: "", open: "", refresh: "", lock: "", more: "",
  error: "", signin: "", move: "", keyboard: "", power: "",
};
Object.assign(ICON, { pin: "", pinned: "", color: "" });
function icon(name) {
  return el("span", { class: "i", "aria-hidden": "true" }, ICON[name] || "");
}

/** A button: btn("tonal", "Open", "open", handler). Kinds: filled, tonal, outlined, text, danger. */
function btn(kind, label, iconName, onclick, extra) {
  return el("button", {
    class: `btn sl ${kind}` + (iconName ? " has-icon" : ""), type: "button", onclick, ...(extra || {}),
  }, iconName ? icon(iconName) : null, label);
}

function iconBtn(iconName, label, onclick, extra) {
  return el("button", { class: "icon-btn sl", type: "button", title: label, "aria-label": label, onclick, ...(extra || {}) }, icon(iconName));
}

function spinner(small) {
  const ns = "http://www.w3.org/2000/svg";
  const s = document.createElementNS(ns, "svg");
  s.setAttribute("class", "spinner" + (small ? " sm" : ""));
  s.setAttribute("viewBox", "0 0 48 48");
  s.setAttribute("role", "progressbar");
  s.setAttribute("aria-label", "Working");
  const c = document.createElementNS(ns, "circle");
  c.setAttribute("cx", "24"); c.setAttribute("cy", "24"); c.setAttribute("r", "20");
  s.append(c);
  return s;
}

function initial(name) {
  const c = (name || "").trim()[0];
  return c ? c.toUpperCase() : "?";
}

/** The account's initials on its colour (a default window: your initials, the way the app shows
 *  them, on the app's own colour unless you picked one). */
function avatar(a, small) {
  const text = a.initials || initial(a.title || a.name);
  const own = a.color === "own";
  const n = el("div", { class: "avatar" + (small ? " sm" : "") + (own ? " on-claude" : "") + (text.length > 1 ? " two" : ""), "aria-hidden": "true" }, text);
  n.style.background = own ? ownGradient(a.hex) : a.hex;
  return n;
}

/** An app's own colour as a soft gradient (as Claude's coral avatar looks). */
function ownGradient(hex) {
  return `linear-gradient(135deg, ${hex}, color-mix(in srgb, ${hex} 72%, black))`;
}

/** A small square badge for an app: its first letter on its colour. */
function appBadge(app) {
  const b = el("span", { class: "app-badge", "aria-hidden": "true" }, (app.name || "?")[0]);
  b.style.background = app.color;
  return b;
}

/** "03:33" from "2026-11-29 03:33:49", or the date if it isn't today. */
function shortWhen(since) {
  if (!since) return "";
  const [d, t] = since.split(" ");
  const now = new Date();
  const today = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
  return d === today ? (t || "").slice(0, 5) : d;
}

/** One line about an account: open or not, then who is signed in (or the plan, for the default window). */
function stateLine(a, signing) {
  if (signing === a.id) return "Signing in…";
  const parts = a.open ? ["Open"] : a.running ? ["In the tray"] : [];
  if (a.main) parts.push("Default", a.email && a.title !== a.email ? a.email : a.plan);
  else if (a.signin === "in") parts.push(a.email || "Signed in");
  else parts.push(a.signin === "out" ? "Signed out" : "Not signed in yet");
  return parts.filter(Boolean).join(" · ");
}

function statusDot(a, signing) {
  if (signing === a.id) return spinner(true);
  if (!a.main && a.signin !== "in") return el("span", { class: "dot warn" });
  return el("span", { class: "dot" + (a.open ? " on" : "") });
}

let snackTimer = 0;
function toast(message, kind) {
  let t = document.getElementById("snackbar");
  if (!t) {
    t = el("div", { id: "snackbar", class: "snackbar", role: "status", "aria-live": "polite" });
    document.body.append(t);
  }
  t.textContent = message;
  t.className = "snackbar show" + (kind === "bad" ? " bad" : "");
  clearTimeout(snackTimer);
  snackTimer = setTimeout(() => t.classList.remove("show"), kind === "bad" ? 6000 : 3500);
}

function errText(e) {
  return String(e).replace(/^Error:\s*/, "");
}

/** Run a command; show its error instead of failing silently. */
async function attempt(fn, okMessage) {
  try {
    const r = await fn();
    if (okMessage) toast(okMessage);
    return r === undefined ? true : r;
  } catch (e) {
    toast(errText(e), "bad");
    return undefined;
  }
}

/** Tandem's mark: two offset windows. */
function mark(size) {
  const ns = "http://www.w3.org/2000/svg";
  const s = document.createElementNS(ns, "svg");
  s.setAttribute("viewBox", "0 0 32 32");
  s.setAttribute("width", size);
  s.setAttribute("height", size);
  s.setAttribute("aria-hidden", "true");
  const id = "m" + Math.random().toString(36).slice(2, 8);
  s.innerHTML =
    `<defs><mask id="${id}"><rect width="32" height="32" fill="#fff"/>` +
    `<rect x="11.2" y="11.2" width="19.6" height="19.6" rx="5.8" fill="#000"/></mask></defs>` +
    `<rect x="2.5" y="2.5" width="17.5" height="17.5" rx="4.4" fill="#e8734a" mask="url(#${id})"/>` +
    `<rect x="12.8" y="12.8" width="17.5" height="17.5" rx="4.4" fill="#f59e0b"/>`;
  return s;
}
