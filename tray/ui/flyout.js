// The tray flyout: one click (or a number key) to open, or bring forward, any account.
"use strict";

const rows = document.getElementById("rows");
const fly = document.getElementById("fly");
let signing = null;
let accounts = [];

document.getElementById("brand").append(mark(20));
document.getElementById("settings-slot").append(iconBtn("settings", "Settings", () => invoke("open_settings", { page: "accounts" })));
document.getElementById("foot").append(btn("text", "Add account", "add", () => invoke("open_settings", { page: "add" })));

function fit() {
  invoke("fit_flyout", { height: Math.ceil(fly.getBoundingClientRect().height) });
}

function trailing(a, i) {
  const parts = [];
  if (signing === a.id) parts.push(spinner(true));
  else if (!a.main && a.signin !== "in") parts.push(el("span", { class: "label-large act" }, "Sign in"));
  else if (a.open) parts.push(el("span", { class: "dot on", title: "Open" }));
  if (i < 9) parts.push(el("span", { class: "n", title: `Press ${i + 1}` }, String(i + 1)));
  return parts;
}

function row(a, i) {
  return el("button", {
    class: "row sl", role: "listitem", type: "button", "data-id": a.id,
    title: `Open ${a.title}`,
    onclick: () => attempt(() => invoke("open_account", { id: a.id })),
  },
    avatar(a),
    el("div", { class: "text" },
      el("span", { class: "body-large" }, a.title),
      el("span", { class: "body-medium variant" }, stateLine(a, signing))),
    el("div", { class: "end" }, trailing(a, i)),
  );
}

/** Every account, app by app. With more than one app, each app's come under its name;
 *  the 1–9 keys count across all of them. */
function render() {
  const several = new Set(accounts.map((a) => a.app)).size > 1;
  const out = [];
  accounts.forEach((a, i) => {
    if (several && (i === 0 || accounts[i - 1].app !== a.app)) {
      out.push(el("div", { class: "app-h label-medium", role: "presentation" }, appBadge({ name: a.app_name, color: a.app_color }), a.app_name));
    }
    out.push(row(a, i));
  });
  rows.replaceChildren(...out);
  if (accounts.length === 1) {
    rows.append(el("p", { class: "empty body-small" }, "Add a second account to use them side by side."));
  }
  requestAnimationFrame(fit);
}

async function refresh() {
  const [list, current] = await Promise.all([
    invoke("list_accounts").catch(() => accounts),
    invoke("signing_in").catch(() => null),
  ]);
  accounts = list;
  signing = current;
  render();
}

// Keyboard: 1–9 open an account, arrows move, Enter opens, Esc closes.
document.addEventListener("keydown", (e) => {
  const list = [...rows.querySelectorAll(".row")];
  const i = list.indexOf(document.activeElement);
  if (e.key === "Escape") invoke("hide_flyout");
  else if (e.key === "ArrowDown") { e.preventDefault(); (list[i + 1] || list[0])?.focus(); }
  else if (e.key === "ArrowUp") { e.preventDefault(); (list[i - 1] || list[list.length - 1])?.focus(); }
  else if (/^[1-9]$/.test(e.key) && list[+e.key - 1]) list[+e.key - 1].click();
});

listen("flyout-shown", () => {
  fly.classList.remove("enter");
  void fly.offsetWidth;
  fly.classList.add("enter");
  // Focus the panel, not a row: keys work at once, without a focus ring on mouse use.
  refresh().then(() => fly.focus({ preventScroll: true }));
});
listen("accounts-changed", refresh);
listen("signin", (e) => {
  const { id, stage } = e.payload;
  signing = stage === "waiting" || stage === "passed" ? id : null;
  render();
});

refresh();
