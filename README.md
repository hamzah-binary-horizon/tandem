<p align="center"><img src="tray/icons/icon-512.png" width="88" alt=""></p>
<h1 align="center">Tandem</h1>
<p align="center"><b>All your Claude accounts, side by side, on Windows.</b><br>
Work and personal at the same time, each in its own Claude window, one click away in the tray.</p>

<p align="center">
  <img src="docs/img/settings-dark.png" width="560" alt="Tandem's settings: every account with its email, plus Add account">
  <img src="docs/img/flyout-light.png" width="280" alt="Tandem's tray list: click an account or press its number">
</p>

## Get started

1. Install [Claude Desktop](https://claude.ai/download) and sign in as usual.
2. Download **`Tandem-<version>-setup.exe`** from [Releases](../../releases/latest) and run it. No admin rights needed.
3. Click the Tandem icon by the clock → **Add account** → **Continue with Google** → **Open Claude**.

That's it. The new account opens in its own window and stays signed in. Your usual Claude keeps working exactly as before.

> Windows may say "Windows protected your PC" because the installer isn't code-signed yet. Click **More info → Run anyway**.

## Everyday use

| To… | Do this |
|---|---|
| Switch accounts | Click the tray icon, then an account, or press **1–9** |
| Open one directly | Use its Desktop or Start shortcut, which has a dot in the account's colour |
| Rename, recolour, sign in again, remove | **Settings → ⋯** next to the account |
| Start Tandem with Windows | **Settings → General** |

Removing an account moves its folder to the Recycle Bin, so you can change your mind.

## How it works

- **Each account is Claude Desktop's own app**, started with its own data folder (`--user-data-dir`) and its own Claude Code folder (`CLAUDE_CONFIG_DIR`). Tandem doesn't modify or patch Claude.
- **Google sign-in:** the browser's "Open Claude" link always goes to Claude's default window. Tandem catches that hand-off and passes the link to the window that is signing in. It only does this for `claude://login/…` links.
- **Your default Claude is left alone.** Tandem only reads its folder, to show which email is signed in.
- **Where things live:** accounts in `%LOCALAPPDATA%\Tandem\profiles`, settings in `%LOCALAPPDATA%\Tandem\tandem.toml`.

## Command line

The installer also adds `tandem.exe`, for scripts and power users:

```text
tandem list                 accounts, emails, open or not
tandem add [name]           new account (named after its organisation if you leave the name out)
tandem open <name|main>     open or bring to front
tandem remove <name>        to the Recycle Bin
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

**Is this made by Anthropic?** No. Tandem is an independent open-source project, not affiliated with or endorsed by Anthropic. Claude is a trademark of Anthropic.

**Does it change my Claude install?** No. It starts Claude's own app with a separate folder. Uninstall Tandem and Claude is exactly as it was. Your extra accounts' folders stay in `%LOCALAPPDATA%\Tandem\profiles` until you delete them.

**Do I have to sign in again?** Once per account. After that, each window opens already signed in, like your usual Claude.

## License

[MIT](LICENSE)
