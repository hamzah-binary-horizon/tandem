# Security

## Reporting a problem

Please report vulnerabilities privately through GitHub: **Security → Report a vulnerability** on this repository. Don't open a public issue. You'll get a reply within a week.

## What Tandem touches

Tandem works the same way for every app it supports; Claude Desktop (the first) is the example below.

- **Sign-in links.** While an account is signing in, Tandem reads the command line of the short-lived copy of the app that Windows starts for a sign-in link (Claude: `Claude.exe` with `claude://login/…`), and starts the app again with that link for the right account.
  - The link is never written to disk, logged or sent anywhere.
  - Any other link is left alone (Claude: every `claude://` link that isn't a sign-in).
- **Each app's default window.** Tandem only reads its folders: whether it's running, and (where the app records it) which email is signed in, for Claude from Claude Code's `.claude.json`. It refuses to use or change any of the app's own folders.
- **Extra accounts** live in `%LOCALAPPDATA%\Tandem\profiles\<app>`. Each one holds that account's sign-in, protected by Windows the same way the app protects your default account.
- **Network.** Tandem makes no network requests of its own.
- **Removals** go to the Recycle Bin, and only for folders marked as Tandem's.
