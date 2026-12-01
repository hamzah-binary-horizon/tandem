// UI smoke test for the tray app. It drives Tandem's own pages through WebView2's DevTools port,
// so no mouse or keyboard is involved, and it never touches your real Tandem or Claude:
//   * a throwaway Tandem home (TANDEM_HOME) with made-up accounts,
//   * a stand-in program instead of Claude Desktop (TANDEM_CLAUDE_ALIAS),
//   * its own WebView2 data folder, and no single-instance lock (TANDEM_TEST_INSTANCE).
//
//   node tests/ui/smoke.mjs                      build, then run the checks
//   node tests/ui/smoke.mjs --no-build           use what's already built
//   node tests/ui/smoke.mjs --screenshots docs   also save screenshots for the README
//
// Needs Node 22+ (built-in fetch and WebSocket). Windows only, like Tandem.

import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const args = process.argv.slice(2);
const root = resolve(import.meta.dirname, "..", "..");
const shotsDir = args.includes("--screenshots") ? resolve(args[args.indexOf("--screenshots") + 1] || "docs") : null;
const port = Number(process.env.TANDEM_UI_PORT || 9334);
// Every check runs with a second, test-only app, except when taking the README's screenshots,
// which show Tandem as people get it: Claude alone.
const twoApps = !shotsDir;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

if (!args.includes("--no-build")) {
  console.log("Building…");
  execFileSync("cargo", ["build", "--workspace", "--bins", "--examples"], { cwd: root, stdio: "inherit" });
}
const bin = join(root, "target", "debug");
const exe = { tray: join(bin, "tandem-tray.exe"), cli: join(bin, "tandem.exe"), fake: join(bin, "examples", "fakeclaude.exe") };
for (const f of Object.values(exe)) if (!existsSync(f)) throw new Error(`missing ${f}; run cargo build --workspace --bins --examples`);

// ------------------------------------------------------------------ a throwaway world
const tmp = mkdtempSync(join(tmpdir(), "tandem-ui-"));
const home = join(tmp, "home");
const team = (email, org) => JSON.stringify({ oauthAccount: { accountUuid: email, emailAddress: email, displayName: "Sam",
  organizationName: org, organizationType: "claude_team" } });
const personal = (email) => JSON.stringify({ oauthAccount: { accountUuid: email, emailAddress: email, displayName: "Sam",
  organizationName: `${email}'s Organization`, organizationType: "claude_pro" } });
writeFileSync(join(tmp, "main.claude.json"), personal("sam@example.com"));

const env = {
  ...process.env,
  TANDEM_HOME: home,
  TANDEM_CLAUDE_ALIAS: exe.fake,
  TANDEM_MAIN_CLAUDE_JSON: join(tmp, "main.claude.json"),
  TANDEM_TEST_INSTANCE: "1",
  // Links aren't set up on this "PC", whatever the real one chose.
  TANDEM_LINKS_HANDLER: "off",
  FAKE_CLAUDE_MS: "300",
  WEBVIEW2_USER_DATA_FOLDER: join(tmp, "webview"),
  TANDEM_DEVTOOLS_PORT: String(port),
  // A second app that only exists in tests, so every check runs with two apps.
  ...(twoApps ? { TANDEM_SAMPLE_APP: exe.fake } : {}),
};

/** An already signed-in account, registered the way `tandem adopt` does it. */
function seed(name, claudeJson) {
  const dir = join(tmp, "seed", name.replace(/\W+/g, "-"));
  mkdirSync(join(dir, "data"), { recursive: true });
  mkdirSync(join(dir, "config"), { recursive: true });
  writeFileSync(join(dir, "data", "Local State"), "{}");
  writeFileSync(join(dir, "data", "config.json"), "{}");
  writeFileSync(join(dir, "config", ".claude.json"), claudeJson);
  execFileSync(exe.cli, ["adopt", name, "--data", join(dir, "data"), "--config", join(dir, "config")], { env });
}
seed("Acme Corp", team("sam@acme.example", "Acme Corp"));
seed("Personal", personal("sam.lee@mail.example"));
// The sample app's account: its own folder, nothing to say who signed in.
if (twoApps) {
  const dir = join(tmp, "seed", "sample-work");
  mkdirSync(join(dir, "data"), { recursive: true });
  writeFileSync(join(dir, "data", "Local State"), "{}");
  execFileSync(exe.cli, ["adopt", "Sample Work", "--app", "sample", "--data", join(dir, "data")], { env });
}

// ------------------------------------------------------------------ DevTools plumbing
async function page(name) {
  let seen = "nothing yet";
  for (let i = 0; i < 120; i++) {
    if (appExit !== null) throw new Error(`Tandem quit (exit ${appExit}) before the ${name} page appeared`);
    try {
      const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      const t = targets.find((x) => x.type === "page" && x.url.includes(name));
      if (t) return connect(t.webSocketDebuggerUrl);
      seen = `pages: ${targets.map((x) => `${x.type} ${x.url}`).join(", ") || "none"}`;
    } catch (e) { seen = `DevTools port ${port}: ${e.cause?.code || e.message}`; }
    await sleep(500);
  }
  throw new Error(`the ${name} page never appeared (last seen: ${seen})`);
}

async function connect(url) {
  const ws = new WebSocket(url);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let n = 0;
  const waiting = new Map();
  ws.onmessage = (m) => { const d = JSON.parse(m.data); waiting.get(d.id)?.(d); waiting.delete(d.id); };
  const send = (method, params = {}) => new Promise((r) => { const id = ++n; waiting.set(id, r); ws.send(JSON.stringify({ id, method, params })); });
  const js = async (expr) => {
    const r = await send("Runtime.evaluate", { expression: `(async () => { ${expr} })()`, awaitPromise: true, returnByValue: true });
    if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description || "script error");
    return r.result?.result?.value;
  };
  /** Poll until `expr` returns something truthy. */
  const until = async (expr, what, ms = 8000) => {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      const v = await js(expr).catch(() => null);
      if (v) return v;
      await sleep(150);
    }
    throw new Error(`timed out waiting for ${what}`);
  };
  const shot = async (file) => {
    const r = await send("Page.captureScreenshot", { format: "png" });
    writeFileSync(file, Buffer.from(r.result.data, "base64"));
  };
  return { js, until, send, shot, close: () => ws.close() };
}

const text = (sel) => `return (document.querySelector(${JSON.stringify(sel)})?.innerText || "").replace(/\\s+/g, " ").trim();`;
const click = (sel, label) => label
  ? `[...document.querySelectorAll(${JSON.stringify(sel)})].find(b => b.innerText.includes(${JSON.stringify(label)})).click();`
  : `document.querySelector(${JSON.stringify(sel)}).click();`;
const itemFor = (name) => `[...document.querySelectorAll("#list .item")].find(i => i.querySelector(".body-large")?.innerText === ${JSON.stringify(name)})`;

// ------------------------------------------------------------------ the checks
const results = [];
async function check(name, fn) {
  try {
    await fn();
    results.push([true, name]);
    console.log(`  ✓ ${name}`);
  } catch (e) {
    results.push([false, name, e.message]);
    console.log(`  ✗ ${name}\n      ${e.message}`);
  }
}
function assert(cond, msg) { if (!cond) throw new Error(msg); }

console.log("Starting Tandem (test copy)…");
const app = spawn(exe.tray, [], { env: { ...env, RUST_BACKTRACE: "1" }, stdio: ["ignore", "pipe", "pipe"] });
// Keep what the app prints, to show if something goes wrong.
let appLog = "";
let appExit = null;
for (const st of [app.stdout, app.stderr]) st.on("data", (d) => { appLog = (appLog + d).slice(-8000); });
app.on("exit", (code, signal) => { appExit = signal ?? code; });
let s, f;
try {
  s = await page("settings.html");
  f = await page("flyout.html");
  await s.until(`return document.querySelectorAll("#list .item").length >= 3`, "the account list");

  await check("lists the default window by its signed-in email, then each account", async () => {
    const rows = await s.js(`return [...document.querySelectorAll("#list .item")].map(i => i.innerText.replace(/\\s+/g, " "));`);
    assert(rows[0].includes("sam@example.com") && rows[0].includes("Default") && rows[0].includes("Pro"), `default row: ${rows[0]}`);
    assert(rows.some((r) => r.includes("Acme Corp")), "Acme Corp missing");
    assert(rows.some((r) => r.includes("Personal")), "Personal missing");
  });

  await check("Add account refuses a name that's taken", async () => {
    await s.js(click("#add-slot .btn"));
    await s.until(`return !!document.querySelector(".dialog form")`, "the Add dialog");
    await s.js(`document.querySelector(".dialog input[type=text]").value = "acme corp"; document.querySelector(".dialog form").requestSubmit();`);
    await s.until(`return document.querySelector(".dialog .field-help.error")?.innerText.includes("already")`, "the duplicate-name error");
    await s.js(`closeDialog();`);
  });

  await check("adds an account, shows the sign-in steps, and can stop waiting", async () => {
    await s.js(click("#add-slot .btn"));
    await s.until(`return !!document.querySelector(".dialog form")`, "the Add dialog");
    await s.js(`
      document.querySelector(".dialog input[type=text]").value = "Added Co";
      const sc = document.querySelector(".dialog input[type=checkbox]"); sc.checked = false; sc.dispatchEvent(new Event("change"));
      document.querySelector(".dialog form").requestSubmit();`);
    await s.until(`return document.querySelector(".dialog")?.innerText.includes("Signing in to Added Co")`, "the sign-in steps");
    await s.js(click(".dialog .actions button", "Stop waiting"));
    await s.until(`return document.querySelector(".dialog")?.innerText.includes("isn't signed in yet")`, "the stopped message");
    await s.js(click(".dialog .actions button", "Later"));
    await s.until(`return !!${itemFor("Added Co")}`, "Added Co in the list");
  });

  await check("edits an account's name and colour", async () => {
    await s.js(`${itemFor("Added Co")}.querySelector(".icon-btn").click();`);
    await s.until(`return !!document.querySelector(".menu")`, "the account menu");
    await s.js(click(".menu-i", "Edit name"));
    await s.until(`return !!document.querySelector(".dialog form")`, "the Edit dialog");
    await s.js(`
      document.querySelector(".dialog input[type=text]").value = "Added Renamed";
      document.querySelector('.dialog .sw[aria-label="violet"]').click();
      document.querySelector(".dialog form").requestSubmit();`);
    await s.until(`return !!${itemFor("Added Renamed")}`, "the new name in the list");
    await s.until(`return ${itemFor("Added Renamed")}?.querySelector(".avatar").style.background.includes("139, 92, 246")`, "the violet avatar");
    const saved = readFileSync(join(home, "tandem.toml"), "utf8");
    assert(saved.includes('name = "Added Renamed"') && saved.includes('color = "violet"'), "tandem.toml wasn't updated");
  });

  await check("accounts can be pinned; avatars show initials", async () => {
    await s.js(`${itemFor("Acme Corp")}.querySelector(".icon-btn").click();`);
    await s.until(`return !!document.querySelector(".menu")`, "the account menu");
    const items = await s.js(`return [...document.querySelectorAll(".menu-i")].map(b => b.innerText.trim());`);
    assert(items.some((t) => t.includes("Pin to taskbar")), items.join(" | "));
    await s.js(`closeMenu();`);
    const avatars = await s.js(`return [...document.querySelectorAll("#list .item .avatar")].map(a => a.innerText);`);
    assert(avatars[0] === "S" && avatars.includes("A") && avatars.includes("P"), `avatars: ${avatars.join(", ")}`);
  });

  await check("the default Claude has every option that leaves Claude's folder alone", async () => {
    const main = `document.querySelector('#list .item[data-id="main"]')`;
    await s.js(`${main}.querySelector(".icon-btn").click();`);
    await s.until(`return !!document.querySelector(".menu")`, "the default's menu");
    const items = await s.js(`return [...document.querySelectorAll(".menu-i")].map(b => b.innerText.trim()).join(" | ");`);
    for (const want of ["Edit name and colour", "Pin to taskbar", "shortcuts", "Show folder"]) assert(items.includes(want), `missing ${want}: ${items}`);
    for (const never of ["Remove", "Move", "Sign in again"]) assert(!items.includes(never), `shouldn't offer ${never}: ${items}`);
    await s.js(click(".menu-i", "Edit name and colour"));
    await s.until(`return !!document.querySelector('.dialog .sw[aria-label="own"]')`, "the Edit dialog, with Claude's own colour");
    await s.js(`
      document.querySelector(".dialog input[type=text]").value = "Personal Main";
      document.querySelector('.dialog .sw[aria-label="teal"]').click();
      document.querySelector(".dialog form").requestSubmit();`);
    await s.until(`return ${main}?.querySelector(".body-large").innerText === "Personal Main"`, "the new name");
    await s.until(`return ${main}?.querySelector(".avatar").style.background.includes("20, 184, 166")`, "the teal avatar");
    assert(await s.js(`return ${main}.querySelector(".avatar").innerText === "PM" && ${main}.innerText.includes("sam@example.com");`), "initials and email");
    const saved = readFileSync(join(home, "tandem.toml"), "utf8");
    // Where every Tandem, old or new, reads Claude's default window.
    assert(saved.includes('main_name = "Personal Main"') && saved.includes('main_color = "teal"') && saved.includes("version = 1"), `tandem.toml wasn't updated:\n${saved}`);
  });

  if (twoApps) await check("apps sit in the drawer, each with its own accounts", async () => {
    const nav = await s.js(`return [...document.querySelectorAll("#apps-nav .drawer-i")].map(b => b.dataset.app + ":" + b.textContent.trim());`);
    assert(nav.length === 2 && nav[0].startsWith("claude:") && nav[1].startsWith("sample:"), `drawer: ${nav.join(" | ")}`);
    assert(nav[1].endsWith("1"), `the sample app has one account: ${nav[1]}`);
    await s.js(`document.querySelector('#apps-nav [data-app="sample"]').click();`);
    await s.until(`return document.getElementById("h-accounts").textContent === "Sample"`, "the Sample page");
    const rows = await s.js(`return [...document.querySelectorAll("#list .item")].map(i => i.innerText.replace(/\\s+/g, " "));`);
    assert(rows.length === 2 && rows[0].includes("Sample") && rows[0].includes("Default") && rows[1].includes("Sample Work"), rows.join(" | "));
    assert(await s.js(`return document.querySelector('#apps-nav [data-app="sample"]').getAttribute("aria-current") === "page";`), "the drawer marks Sample");
    // An app that can't say who signed in needs a name for a new account.
    await s.js(click("#add-slot .btn"));
    await s.until(`return document.querySelector(".dialog h2")?.innerText === "Add a Sample account"`, "the Add dialog for Sample");
    await s.js(`document.querySelector(".dialog form").requestSubmit();`);
    await s.until(`return document.querySelector(".dialog .field-help.error")?.innerText.includes("name")`, "a name is required");
    await s.js(`closeDialog(); document.querySelector('#apps-nav [data-app="claude"]').click();`);
    await s.until(`return document.getElementById("h-accounts").textContent === "Claude"`, "back to Claude");
  });

  await check("the tray flyout lists every account, numbered", async () => {
    await f.js(`await refresh();`);
    const rows = await f.js(`return [...document.querySelectorAll(".row")].map(r => r.innerText.replace(/\\s+/g, " ").trim());`);
    assert(rows.length === (twoApps ? 6 : 4), `expected ${twoApps ? "6 rows (4 Claude, 2 Sample)" : "4 rows"}, got ${rows.length}`);
    assert(rows[0].includes("sam@example.com") && rows[1].includes("Acme Corp") && rows[1].includes("sam@acme.example"), rows.join(" | "));
    assert(rows[rows.length - 1].endsWith(String(rows.length)), "numbered (across apps) for the 1–9 keys: " + rows[rows.length - 1]);
    const heads = await f.js(`return [...document.querySelectorAll(".app-h")].map(h => h.textContent.trim());`);
    assert(heads.join(",") === (twoApps ? "CClaude,SSample" : ""), `app headings: ${heads.join(",")}`);
  });

  await check("the signed-in screen suggests setting up links", async () => {
    await s.js(`openAdd(); addFlow = { account: allAccounts.find((a) => !a.main), stage: "done", email: "pat@example.com" }; dlg.render();`);
    await s.until(`return !!document.getElementById("links-tip")`, "the links card on the signed-in screen");
    const tip = await s.js(text("#links-tip"));
    assert(tip.includes("Claude links") && tip.includes("Set up"), `card: ${tip}`);
    await s.js(`closeDialog();`);
  });

  await check("suggests setting up links until you say Not now, and remembers", async () => {
    await s.until(`return !document.getElementById("links-banner").hidden`, "the links banner");
    const banner = await s.js(text("#links-banner"));
    assert(banner.includes("Open links in the right window") && banner.includes("Set up") && banner.includes("Not now"), `banner: ${banner}`);
    await s.js(`go("general");`);
    await s.until(`return !document.getElementById("links-btn").hidden`, "Set up on the General page");
    const help = await s.js(text("#links-help"));
    assert(help.startsWith("Off"), `General says: ${help}`);
    await s.js(`go("accounts");`);
    await s.js(click("#links-banner button", "Not now"));
    await s.until(`return document.getElementById("links-banner").hidden`, "the banner gone");
    assert(readFileSync(join(home, "tandem.toml"), "utf8").includes("links_prompt_dismissed = true"), "tandem.toml doesn't remember Not now");
    await s.js(`refresh();`);
    await new Promise((r) => setTimeout(r, 800));
    assert(await s.js(`return document.getElementById("links-banner").hidden`), "the banner came back");
  });

  await check("Tandem can stop staying in the tray (and then can't start with Windows)", async () => {
    await s.js(`go("general");`);
    await s.until(`return document.getElementById("stay-in-tray").checked`, "the tray switch, on");
    await s.js(`document.getElementById("stay-in-tray").click();`);
    await s.until(`return document.getElementById("autostart").disabled && !document.getElementById("autostart").checked`, "start with Windows greyed out");
    assert(readFileSync(join(home, "tandem.toml"), "utf8").includes("stay_in_tray = false"), "tandem.toml wasn't updated");
    await s.js(`document.getElementById("stay-in-tray").click();`);
    await s.until(`return !document.getElementById("autostart").disabled`, "start with Windows available again");
    assert(!readFileSync(join(home, "tandem.toml"), "utf8").includes("stay_in_tray"), "back to the default");
    await s.js(`go("accounts");`);
  });

  await check("About shows the health checks", async () => {
    await s.js(`go("about");`);
    await s.until(`return document.querySelectorAll("#checks .item").length >= 3`, "health checks");
    await s.js(`go("accounts");`);
  });

  await check("removes an account (to the Recycle Bin) after confirming", async () => {
    const folder = await s.js(`return accounts.find(a => a.name === "Added Renamed").folder;`);
    await s.js(`${itemFor("Added Renamed")}.querySelector(".icon-btn").click();`);
    await s.until(`return !!document.querySelector(".menu")`, "the account menu");
    await s.js(click(".menu-i", "Remove account"));
    await s.until(`return document.querySelector(".dialog")?.innerText.includes("Remove Added Renamed?")`, "the confirmation");
    await s.js(click(".dialog .btn.danger"));
    await s.until(`return !${itemFor("Added Renamed")}`, "the account to leave the list");
    assert(!existsSync(folder), `${folder} is still there`);
  });

  if (shotsDir) {
    mkdirSync(shotsDir, { recursive: true });
    for (const scheme of ["dark", "light"]) {
      await s.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: scheme }] });
      await s.js(`closeDialog(); closeMenu(); go("accounts"); document.getElementById("snackbar")?.remove();`);
      await sleep(600);
      await s.shot(join(shotsDir, `settings-${scheme}.png`));
      await f.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: scheme }] });
      await f.js(`await refresh();`);
      await sleep(300);
      await f.shot(join(shotsDir, `flyout-${scheme}.png`));
    }
    console.log(`  Screenshots saved to ${shotsDir}`);
  }
} catch (e) {
  results.push([false, "setup", e.message]);
  console.log(`  ✗ ${e.message}`);
  console.log(appLog.trim() ? `\nWhat Tandem printed:\n${appLog.trim()}` : "\nTandem printed nothing.");
  // Is WebView2 there, and did it start for us (with the DevTools port)?
  try {
    console.log(execFileSync("powershell", ["-NoProfile", "-Command", `
      $k = 'HKLM:\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
      "WebView2 runtime: " + $(try { (Get-ItemProperty $k -ErrorAction Stop).pv } catch { 'not found' })
      "Session: " + [Diagnostics.Process]::GetCurrentProcess().SessionId + ", interactive: " + [Environment]::UserInteractive
      $w = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
      "WebView2 processes: " + @($w).Count + ", with the DevTools port: " + @($w | Where-Object CommandLine -match 'remote-debugging-port').Count
      $w | Select-Object -First 1 | ForEach-Object { "first: " + $_.CommandLine.Substring(0, [Math]::Min(400, $_.CommandLine.Length)) }
    `], { encoding: "utf8" }));
  } catch (e) { console.log(`(couldn't look: ${e.message})`); }
} finally {
  s?.close();
  f?.close();
  app.kill();
  await sleep(1500);
  rmSync(tmp, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
}

const failed = results.filter((r) => !r[0]);
console.log(failed.length ? `\n${failed.length} of ${results.length} checks failed.` : `\nAll ${results.length} checks passed.`);
process.exit(failed.length ? 1 : 0);
