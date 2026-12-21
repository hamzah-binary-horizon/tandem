<p align="center"><img src="tray/icons/icon-512.png" width="88" alt=""></p>
<h1 align="center">Tandem</h1>
<p align="center"><b>All your accounts of a desktop app, side by side, on Windows.</b><br>
Work and personal at the same time, each in its own window, one click away in the tray.<br>
Works with Claude Desktop today; built to take more apps.</p>

<p align="center">
  <img src="docs/img/settings-dark.png" width="560" alt="Tandem's settings: every account with its email, plus Add account">
  <img src="docs/img/flyout-light.png" width="280" alt="Tandem's tray list: click an account or press its number">
</p>

## Which apps?

| App | Status |
|---|---|
| [Claude Desktop](https://claude.ai/download) | Supported: one-click Google sign-in, accounts named after who signs in |
| Others | Tandem works through one `App` interface, so another app can be added. See [Adding an app](CONTRIBUTING.md#adding-an-app) |

## Get started (with Claude Desktop)

1. Install [Claude Desktop](https://claude.ai/download) and sign in as usual.
2. Download **`Tandem-<version>-setup.exe`** from [Releases](../../releases/latest) and run it. No admin rights needed.
3. Click the Tandem icon by the clock → **Add account** → **Continue with Google** → **Open Claude**.

That's it. The new account opens in its own window and stays signed in. Your usual Claude keeps working exactly as before.

**One more setting, once:** after your first account signs in, Tandem asks you to let it open Claude links. Click **Set up** and choose Tandem for CLAUDE links in Windows. Connectors (and sign-ins) you finish in the browser then come back to the window you started them in. (Skipped it? It's in **Settings → General → Links**.)

> Windows may say "Windows protected your PC" because the installer isn't code-signed yet. Click **More info → Run anyway**.

## Everyday use

| To… | Do this |
|---|---|
| Switch accounts | Click the tray icon, then an account, or press **1–9** |
| Open one directly | Use its Desktop or Start shortcut, which has a dot in the account's colour |
| Keep one on the taskbar | **Settings → ⋯ → Pin to taskbar**. Each account has its own taskbar button |
| Rename, recolour, sign in again, remove | **Settings → ⋯** next to the account |
| Start Tandem with Windows | **Settings → General** |

Removing an account moves its folder to the Recycle Bin, so you can change your mind.

## How it works

- **Each account is the app's own program**, started with its own data folder (`--user-data-dir`). Tandem doesn't modify or patch the app. With Claude, each account also gets its own Claude Code folder (`CLAUDE_CONFIG_DIR`).
- **Each account has its own taskbar button**, which you can pin; it lights up when that account is open.
- **Signing in:** when a browser sign-in hands back to the app (Claude's "Open Claude" link), the link goes to the app's default window. Tandem catches that hand-off and passes the link to the window that is signing in. It only does this for sign-in links (Claude: `claude://login/…`, and single sign-on).
- **Links open in the window you're using:** sign-ins and connectors you finish in the browser come back as a link (Claude's "Open Claude", `claude://…`), and Windows gives those to the app's default window. Choose Tandem for these links once (**Settings → General → Links**, then pick Tandem in Windows' Default apps) and Tandem hands each one to the window you were last using, account or default. Nothing has to be running for this. Uninstalling Tandem gives the links back to the app.
- **Updates don't lose your accounts:** when Claude updates itself it closes every window and starts only the default one again. While an account is open, a small hidden helper (`tandem-open --keep`) watches, and reopens the windows the update closed. Windows you close yourself stay closed, and the helper ends once no account is open. It notes what it reopened in `%LOCALAPPDATA%\Tandem\keeper.log`.
- **`claude` follows the window you used last:** apps set up Claude Code by running `claude mcp add` and `claude mcp login`, and those write to one Claude Code folder (`CLAUDE_CONFIG_DIR`), the default account's unless it is set. Tandem puts a small `claude.exe` first on your user PATH (`%LOCALAPPDATA%\Tandem\bin`). It sets `CLAUDE_CONFIG_DIR` to the Claude Code folder of the Claude window you used last, then runs the real Claude Code. A `CLAUDE_CONFIG_DIR` that is already set is kept. With the default window, or no Claude window, nothing is set. The tray app installs it at each start. Apps that were already running see the new PATH only after a restart. Turn it off with `tandem claude-shim --off`; uninstalling Tandem takes it off too. `tandem claude-shim --status` shows where it stands, and `tandem doctor` checks that it is first on PATH.
- **Each app's default window is left alone.** Tandem only reads its folder (with Claude, to show which email is signed in).
- **Where things live:** accounts in `%LOCALAPPDATA%\Tandem\profiles\<app>`, settings in `%LOCALAPPDATA%\Tandem\tandem.toml`.

## Command line

The installer also adds `tandem.exe`, for scripts and power users:

```text
tandem list                 accounts by app, emails, open or not
tandem add [name] [--app]   new account (Claude names it after its organisation if you leave the name out)
tandem open <name|main>     open or bring to front ("main" is Claude's default window, "<app>:main" another app's)
tandem remove <name>        to the Recycle Bin
tandem links [--off]        open links in the window you're using (or stop)
tandem claude-shim [--off|--status]   make `claude` follow the window you used last (or stop, or show)
tandem doctor               health checks
```

Run `tandem --help` for the rest.

## Build from source

You need Windows 10/11, [Rust](https://rustup.rs) (MSVC), Visual Studio Build Tools with C++, and Node.js 20+ for the UI tests.

```powershell
git clone https://github.com/hamzah-binary-horizon/tandem; cd tandem
cargo run -p tandem-tray        # the app
cargo test --workspace          # unit and integration tests
node tests/ui/smoke.mjs         # UI tests (a separate test copy, made-up accounts)
.\scripts\build-installer.ps1   # installer → .\dist
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for how the code is laid out, and [docs/RELEASING.md](docs/RELEASING.md) for releases.

## FAQ

**Is this made by Anthropic, or by any app's maker?** No. Tandem is an independent open-source project, not affiliated with or endorsed by Anthropic or any app it works with. Claude is a trademark of Anthropic.

**Does it change the app?** No. It starts the app's own program with a separate folder. Uninstall Tandem and the app is exactly as it was. Your extra accounts' folders stay in `%LOCALAPPDATA%\Tandem\profiles` until you delete them.

**Do I have to sign in again?** Once per account. After that, each window opens already signed in, like your usual one.

**Can it do my other app?** If the app keeps each account's data in a folder you can choose (most Electron and WebView2 apps do), probably. `tools\check-app.ps1` tries it in a minute; see [Adding an app](CONTRIBUTING.md#adding-an-app).

## License

[MIT](LICENSE)
