# Security

## Reporting a problem

Please report vulnerabilities privately through GitHub: **Security → Report a vulnerability** on this repository. Don't open a public issue. You'll get a reply within a week.

## What Tandem touches

- **Sign-in links.** While an account is signing in, Tandem reads the command line of the short-lived `Claude.exe` that Windows starts for a `claude://login/…` link, and starts Claude again with that link for the right account.
  - The link is never written to disk, logged or sent anywhere.
  - Any other `claude://` link is left alone.
- **Your default Claude account.** Tandem only reads its folders: whether it's running, and which email is signed in (from Claude Code's `.claude.json`). It refuses to use or change any of Claude's own folders.
- **Extra accounts** live in `%LOCALAPPDATA%\Tandem\profiles`. Each one holds that account's sign-in, protected by Windows the same way Claude protects your default account.
- **Network.** Tandem makes no network requests of its own.
- **Removals** go to the Recycle Bin, and only for folders marked as Tandem's.
