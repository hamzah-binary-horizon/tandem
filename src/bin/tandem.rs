//! `tandem`: the command-line side of Tandem.

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use tandem::accounts::{self, Status};
use tandem::apps::{self, App};
use tandem::config::Profile;
use tandem::identity;
use tandem::launch::{self, Opened};
use tandem::links;
use tandem::shim;
use tandem::signin::{self, Outcome, SignIn};

#[derive(Parser)]
#[command(
    name = "tandem",
    version,
    about = "Run several accounts of a desktop app (Claude Desktop) side by side."
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show your accounts and which ones are open
    List,
    /// Add an account: it gets its own window, then you sign in.
    /// Leave out the name to name it after the organisation (or person) that signs in
    Add {
        name: Option<String>,
        /// Which app it's an account of
        #[arg(long, default_value = apps::DEFAULT)]
        app: String,
        /// amber, blue, green, pink, violet, teal or red
        #[arg(long)]
        color: Option<String>,
        /// Don't wait for the sign-in
        #[arg(long)]
        no_signin: bool,
        /// Don't make Desktop and Start menu shortcuts
        #[arg(long)]
        no_shortcut: bool,
    },
    /// Use a folder an app is already signed in with as an account
    Adopt {
        name: String,
        #[arg(long, default_value = apps::DEFAULT)]
        app: String,
        /// The folder the app was started with (--user-data-dir)
        #[arg(long)]
        data: PathBuf,
        /// Its second folder (Claude: Claude Code's, CLAUDE_CONFIG_DIR)
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        color: Option<String>,
    },
    /// Open an account's window, or bring it to the front. "main" is Claude's default window,
    /// "<app>:main" another app's
    Open { name: String },
    /// Sign an account in again (opens it, then waits for the sign-in)
    Signin {
        name: String,
        #[arg(long, default_value_t = 15)]
        minutes: u64,
    },
    /// Rename an account or a default window (its shortcuts follow)
    Rename { name: String, new_name: String },
    /// Change an account's colour (its icon and shortcuts follow)
    Color { name: String, color: String },
    /// Move an account's folders into Tandem's own folder, named after the account
    Move { name: String },
    /// Remove an account; its folders and shortcuts go to the Recycle Bin
    Remove {
        name: String,
        /// Forget the account but leave its folders where they are
        #[arg(long)]
        keep_files: bool,
        /// Don't ask to confirm
        #[arg(long, short)]
        yes: bool,
    },
    /// Make (or remake) an account's Desktop and Start menu shortcuts
    Shortcut {
        name: String,
        #[arg(long)]
        no_desktop: bool,
        #[arg(long)]
        no_start: bool,
    },
    /// Open apps' links (sign-ins, connectors) in the window you're using: offers Tandem to
    /// Windows and opens Default apps, where you choose it
    Links {
        /// Take Tandem's offer back; links go to the app's default window again
        #[arg(long)]
        off: bool,
    },
    /// Make `claude` (as other apps run it, say `claude mcp add`) use the Claude Code folder of
    /// the Claude window you used last. Tandem turns this on at every start
    ClaudeShim {
        /// Take it off your PATH again
        #[arg(long)]
        off: bool,
        /// Only say whether it's on
        #[arg(long)]
        status: bool,
    },
    /// Check that the apps and Tandem are set up correctly
    Doctor,
}

fn main() {
    let cli = Cli::parse();
    let r = match cli.cmd {
        Cmd::List => list(),
        Cmd::Add {
            name,
            app,
            color,
            no_signin,
            no_shortcut,
        } => add(&app, name.as_deref(), color.as_deref(), no_signin, no_shortcut),
        Cmd::Adopt {
            name,
            app,
            data,
            config,
            color,
        } => adopt(&app, &name, &data, config.as_deref(), color.as_deref()),
        Cmd::Open { name } => open(&name),
        Cmd::Signin { name, minutes } => signin_again(&name, minutes),
        Cmd::Rename { name, new_name } => rename(&name, &new_name),
        Cmd::Color { name, color } => set_color(&name, &color),
        Cmd::Move { name } => move_account(&name),
        Cmd::Remove { name, keep_files, yes } => remove(&name, keep_files, yes),
        Cmd::Shortcut {
            name,
            no_desktop,
            no_start,
        } => shortcuts(&name, !no_desktop, !no_start),
        Cmd::Links { off } => link_handling(off),
        Cmd::ClaudeShim { off, status } => claude_shim(off, status),
        Cmd::Doctor => doctor(),
    };
    if let Err(e) = r {
        eprintln!("✗ {e:#}");
        std::process::exit(1);
    }
}

fn state_text(s: &Status) -> String {
    let when = s.since.as_ref().map(|w| format!(" (as of {w})")).unwrap_or_default();
    let st = match s.signin {
        SignIn::SignedIn => format!("signed in{when}"),
        SignIn::SignedOut => format!("signed out{when}"),
        SignIn::Unknown => "never opened".to_string(),
    };
    match (s.open, s.running) {
        (true, _) => format!("open · {st}"),
        (false, true) => format!("in the tray · {st}"),
        _ => st,
    }
}

/// Add a full stop unless the text already ends in one ("Inc." stays "Inc.").
fn end(s: &str) -> String {
    if s.ends_with(['.', '!', '?']) {
        s.to_string()
    } else {
        format!("{s}.")
    }
}

fn list() -> Result<()> {
    let (cfg, _) = accounts::load()?;
    let who = |p: &Profile| {
        accounts::who(p)
            .map(|i| match i.plan() {
                Some(plan) => format!("{} ({plan})", i.email_address),
                None => i.email_address,
            })
            .unwrap_or_default()
    };
    let mut any = false;
    for app in apps::all() {
        let accounts: Vec<&Profile> = cfg.profiles.iter().filter(|p| p.app == app.key()).collect();
        let installed = app.find();
        if installed.is_err() && accounts.is_empty() {
            continue;
        }
        any = true;
        match &installed {
            Ok(i) => println!("{} {}", app.name(), i.version.as_deref().unwrap_or("(version unknown)")),
            Err(_) => println!("{} (not installed)", app.name()),
        }
        let main = accounts::main_profile(app)?;
        let main_name = cfg
            .app(app.key())
            .default_name
            .unwrap_or_else(|| format!("{}'s default window", app.name()));
        let mut rows: Vec<[String; 4]> = vec![[
            accounts::main_key(app),
            main_name,
            who(&main),
            match accounts::main_state(app) {
                (true, _) => "open",
                (false, true) => "in the tray",
                _ => "closed",
            }
            .to_string(),
        ]];
        rows.extend(
            accounts
                .iter()
                .map(|p| [p.id.clone(), p.name.clone(), who(p), state_text(&accounts::status(p))]),
        );
        let width = |k: usize| rows.iter().map(|r| r[k].chars().count()).max().unwrap_or(4);
        let (w0, w1, w2) = (width(0), width(1), width(2));
        for [id, name, email, state] in &rows {
            println!("  {id:<w0$}  {name:<w1$}  {email:<w2$}  {state}");
        }
        println!();
    }
    if !any {
        bail!("none of the apps Tandem works with is installed. Install Claude Desktop from claude.ai/download");
    }
    if cfg.profiles.is_empty() {
        println!("No extra accounts yet. Add one with: tandem add <name>");
    }
    Ok(())
}

fn add(app: &str, name: Option<&str>, color: Option<&str>, no_signin: bool, no_shortcut: bool) -> Result<()> {
    let app = apps::get(app)?;
    let install = app.find()?;
    let p = accounts::create(app.key(), name, color)?;
    println!("✓ Added {}", end(&p.name));
    if !no_shortcut {
        match accounts::make_shortcuts(&p, true, true) {
            Ok(made) => made.iter().for_each(|m| println!("✓ Shortcut: {}", m.display())),
            Err(e) => println!("! No shortcuts: {e:#}"),
        }
    }
    launch::open(app, &install, Some(&p))?;
    println!("✓ Opening its window.");
    if no_signin {
        return Ok(());
    }
    wait_sign_in(app, &install, &p, 15)
}

fn wait_sign_in(app: &'static dyn App, install: &apps::Install, p: &Profile, minutes: u64) -> Result<()> {
    println!();
    println!("Now sign in, in the new window:");
    for (i, step) in app.sign_in_steps().iter().enumerate() {
        println!("  {}. {step}.", i + 1);
    }
    println!();
    println!("Waiting (up to {minutes} minutes, Ctrl+C to stop)...");
    let never = AtomicBool::new(false);
    let outcome = signin::wait_for_sign_in(app, install, p, Duration::from_secs(minutes * 60), &never, |_| {
        println!("  Got the sign-in from your browser. Passing it to the right window...")
    })?;
    match outcome {
        Outcome::SignedIn => {
            println!("✓ Signed in.");
            // The app records who signed in a few seconds later.
            if identity::wait_for(app, p, Duration::from_secs(30)).is_some()
                && let Ok(Some((named, who))) = accounts::name_from_identity(&p.id)
            {
                println!("✓ {} is {}", end(&named.name), who.email_address);
            }
        }
        Outcome::TimedOut => println!("! Didn't see a sign-in. Try again with: tandem signin {}", p.id),
        Outcome::WindowClosed => println!(
            "! The window closed before signing in. Try again with: tandem signin {}",
            p.id
        ),
        Outcome::Stopped => println!("Stopped."),
    }
    Ok(())
}

fn adopt(
    app: &str,
    name: &str,
    data: &std::path::Path,
    config: Option<&std::path::Path>,
    color: Option<&str>,
) -> Result<()> {
    let p = accounts::adopt(app, name, data, config, color)?;
    println!("✓ {} now uses {}", p.name, p.data_dir.display());
    println!("  Make shortcuts with: tandem shortcut {}", p.id);
    Ok(())
}

fn open(name: &str) -> Result<()> {
    let p = accounts::find_any(name)?;
    let app = apps::of(&p)?;
    let install = app.find()?;
    let main = p.id == accounts::MAIN;
    let label = if main {
        format!("Your default {}", app.name())
    } else {
        p.name.clone()
    };
    match launch::open(app, &install, (!main).then_some(&p))? {
        Opened::Focused => println!("✓ {label} is in front."),
        Opened::AskedToShow => println!("✓ {label} was in the tray; showing it."),
        Opened::Started => println!("✓ Opening {}", end(&label)),
    }
    Ok(())
}

fn signin_again(name: &str, minutes: u64) -> Result<()> {
    let (cfg, _) = accounts::load()?;
    let p = accounts::get(&cfg, name)?;
    let app = apps::of(p)?;
    let install = app.find()?;
    let s = accounts::status(p);
    if s.open && s.signin == SignIn::SignedIn {
        println!("{} already looks signed in. Waiting anyway, in case it isn't.", p.name);
    }
    launch::open(app, &install, Some(p))?;
    wait_sign_in(app, &install, p, minutes)
}

fn rename(name: &str, new_name: &str) -> Result<()> {
    let p = accounts::rename(name, new_name)?;
    println!("✓ Renamed to {}", end(&p.name));
    Ok(())
}

fn set_color(name: &str, color: &str) -> Result<()> {
    let p = accounts::set_color(name, color)?;
    println!("✓ {} is now {}.", p.name, p.color);
    Ok(())
}

fn move_account(name: &str) -> Result<()> {
    let p = accounts::move_into_tandem(name)?;
    println!(
        "✓ {} now lives in {}",
        p.name,
        p.data_dir.parent().unwrap_or(&p.data_dir).display()
    );
    Ok(())
}

fn shortcuts(name: &str, desktop: bool, start: bool) -> Result<()> {
    let p = accounts::find_any(name)?;
    for m in accounts::make_shortcuts(&p, desktop, start)? {
        println!("✓ {}", m.display());
    }
    Ok(())
}

fn confirm(question: &str, answer: &str) -> Result<bool> {
    print!("{question} ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().eq_ignore_ascii_case(answer))
}

fn remove(name: &str, keep_files: bool, yes: bool) -> Result<()> {
    let (cfg, _) = accounts::load()?;
    let p = accounts::get(&cfg, name)?.clone();
    if !yes {
        println!("This removes {} from Tandem.", p.name);
        if !keep_files {
            println!("Its folders and shortcuts go to the Recycle Bin.");
        }
        if !confirm(&format!("Type {} to confirm:", p.id), &p.id)? {
            println!("Nothing removed.");
            return Ok(());
        }
    }
    for line in accounts::remove(&p.id, keep_files)? {
        println!("✓ {line}");
    }
    Ok(())
}

fn link_handling(off: bool) -> Result<()> {
    if off {
        links::unregister()?;
        println!("✓ Links go to each app's default window again");
        return Ok(());
    }
    let with_links: Vec<_> = apps::all().into_iter().filter(|a| a.link_scheme().is_some()).collect();
    if with_links.iter().all(|a| links::is_handler(*a)) {
        println!("✓ Links already open in the window you're using");
        return Ok(());
    }
    accounts::offer_link_handling()?;
    links::open_settings()?;
    for a in &with_links {
        let scheme = a.link_scheme().unwrap_or_default().to_uppercase();
        println!("In the window that opened, set {scheme} links to Tandem.");
    }
    Ok(())
}

fn claude_shim(off: bool, status: bool) -> Result<()> {
    if status {
        println!("{}", shim::status()?);
    } else if off {
        shim::uninstall()?;
        println!("✓ `claude` is the real Claude Code again (apps started from now on)");
    } else {
        shim::install()?;
        println!("✓ {}. Apps started from now on use it", shim::status()?);
    }
    Ok(())
}

fn doctor() -> Result<()> {
    let checks = accounts::checks();
    for c in &checks {
        println!("{} {}", if c.ok { "✓" } else { "✗" }, c.text);
    }
    let bad = checks.iter().filter(|c| !c.ok).count();
    if bad == 0 {
        println!("\nAll good.");
        Ok(())
    } else {
        bail!("{bad} problem(s) found")
    }
}
