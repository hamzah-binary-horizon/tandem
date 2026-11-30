//! `tandem`: the command-line side of Tandem.

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use tandem::accounts::{self, Status};
use tandem::config::Profile;
use tandem::launch::{self, Opened};
use tandem::signin::{self, Outcome, SignIn};
use tandem::{claude, identity};

#[derive(Parser)]
#[command(
    name = "tandem",
    version,
    about = "Run several Claude Desktop accounts side by side."
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show your accounts and which ones are open
    List,
    /// Add an account: it gets its own window, then you sign in with Google.
    /// Leave out the name to name it after the organisation (or person) that signs in
    Add {
        name: Option<String>,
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
    /// Use a Claude folder you already signed in to as an account
    Adopt {
        name: String,
        /// The folder Claude was started with (--user-data-dir)
        #[arg(long)]
        data: PathBuf,
        /// Its Claude Code folder (CLAUDE_CONFIG_DIR)
        #[arg(long)]
        config: Option<PathBuf>,
        #[arg(long)]
        color: Option<String>,
    },
    /// Open an account's window, or bring it to the front. "main" is Claude's default window
    Open { name: String },
    /// Sign an account in again (opens it, then waits for Continue with Google)
    Signin {
        name: String,
        #[arg(long, default_value_t = 15)]
        minutes: u64,
    },
    /// Rename an account (its shortcuts follow)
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
    /// Check that Claude and Tandem are set up correctly
    Doctor,
}

fn main() {
    let cli = Cli::parse();
    let r = match cli.cmd {
        Cmd::List => list(),
        Cmd::Add {
            name,
            color,
            no_signin,
            no_shortcut,
        } => add(name.as_deref(), color.as_deref(), no_signin, no_shortcut),
        Cmd::Adopt {
            name,
            data,
            config,
            color,
        } => adopt(&name, &data, config.as_deref(), color.as_deref()),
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
    let install = claude::find()?;
    println!("Claude {}\n", install.version().unwrap_or("(version unknown)"));
    let who = |id: Option<identity::Identity>| {
        id.map(|i| match i.plan() {
            Some(plan) => format!("{} ({plan})", i.email_address),
            None => i.email_address,
        })
        .unwrap_or_default()
    };
    let main_name = cfg
        .main_name
        .clone()
        .unwrap_or_else(|| "Claude's default window".into());
    let rows: Vec<[String; 4]> = std::iter::once([
        "main".to_string(),
        main_name,
        who(identity::for_main()),
        match accounts::main_state() {
            (true, _) => "open",
            (false, true) => "in the tray",
            _ => "closed",
        }
        .to_string(),
    ])
    .chain(cfg.profiles.iter().map(|p| {
        [
            p.id.clone(),
            p.name.clone(),
            who(identity::for_profile(p)),
            state_text(&accounts::status(p)),
        ]
    }))
    .collect();
    let width = |k: usize| rows.iter().map(|r| r[k].chars().count()).max().unwrap_or(4);
    let (w0, w1, w2) = (width(0), width(1), width(2));
    for [id, name, email, state] in &rows {
        println!("  {id:<w0$}  {name:<w1$}  {email:<w2$}  {state}");
    }
    if cfg.profiles.is_empty() {
        println!("\nNo extra accounts yet. Add one with: tandem add <name>");
    }
    Ok(())
}

fn add(name: Option<&str>, color: Option<&str>, no_signin: bool, no_shortcut: bool) -> Result<()> {
    let install = claude::find()?;
    let p = accounts::create(name, color)?;
    println!("✓ Added {}", end(&p.name));
    if !no_shortcut {
        match accounts::make_shortcuts(&install, &p, true, true) {
            Ok(made) => made.iter().for_each(|m| println!("✓ Shortcut: {}", m.display())),
            Err(e) => println!("! No shortcuts: {e:#}"),
        }
    }
    launch::open(&install.alias, Some(&p))?;
    println!("✓ Opening its window.");
    if no_signin {
        return Ok(());
    }
    wait_sign_in(&install, &p, 15)
}

fn wait_sign_in(install: &claude::Install, p: &Profile, minutes: u64) -> Result<()> {
    println!();
    println!("Now sign in, in the new window:");
    println!("  1. Click Continue with Google.");
    println!("  2. Pick the account in your browser.");
    println!("  3. When the browser asks, click Open Claude.");
    println!();
    println!("Waiting (up to {minutes} minutes, Ctrl+C to stop)...");
    let never = AtomicBool::new(false);
    let outcome = signin::wait_for_sign_in(&install.alias, p, Duration::from_secs(minutes * 60), &never, |_| {
        println!("  Got the sign-in from your browser. Passing it to the right window...")
    })?;
    match outcome {
        Outcome::SignedIn => {
            println!("✓ Signed in.");
            // Claude records who signed in a few seconds later.
            if identity::wait_for(p, Duration::from_secs(30)).is_some()
                && let Ok(Some((named, who))) = accounts::name_from_identity(install, &p.id)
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

fn adopt(name: &str, data: &std::path::Path, config: Option<&std::path::Path>, color: Option<&str>) -> Result<()> {
    let p = accounts::adopt(name, data, config, color)?;
    println!("✓ {} now uses {}", p.name, p.data_dir.display());
    println!("  Make shortcuts with: tandem shortcut {}", p.id);
    Ok(())
}

fn open(name: &str) -> Result<()> {
    let install = claude::find()?;
    let (cfg, _) = accounts::load()?;
    let (label, opened) = if name.eq_ignore_ascii_case("main") {
        ("Your normal Claude".to_string(), launch::open(&install.alias, None)?)
    } else {
        let p = accounts::get(&cfg, name)?;
        (p.name.clone(), launch::open(&install.alias, Some(p))?)
    };
    match opened {
        Opened::Focused => println!("✓ {label} is in front."),
        Opened::AskedToShow => println!("✓ {label} was in the tray; showing it."),
        Opened::Started => println!("✓ Opening {}", end(&label)),
    }
    Ok(())
}

fn signin_again(name: &str, minutes: u64) -> Result<()> {
    let install = claude::find()?;
    let (cfg, _) = accounts::load()?;
    let p = accounts::get(&cfg, name)?;
    let s = accounts::status(p);
    if s.open && s.signin == SignIn::SignedIn {
        println!("{} already looks signed in. Waiting anyway, in case it isn't.", p.name);
    }
    launch::open(&install.alias, Some(p))?;
    wait_sign_in(&install, p, minutes)
}

fn rename(name: &str, new_name: &str) -> Result<()> {
    let p = accounts::rename(&claude::find()?, name, new_name)?;
    println!("✓ Renamed to {}", end(&p.name));
    Ok(())
}

fn set_color(name: &str, color: &str) -> Result<()> {
    let p = accounts::set_color(&claude::find()?, name, color)?;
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
    let install = claude::find()?;
    let p = accounts::find_any(name)?;
    for m in accounts::make_shortcuts(&install, &p, desktop, start)? {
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
