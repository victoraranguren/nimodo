mod app;
mod core;
mod features;
mod shared;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};

use crate::app::App;
use crate::core::input::InputReader;
use crate::core::terminal::TerminalGuard;
use crate::core::theme::ThemeId;
use crate::features::blockchain::{BlockchainState, WorkbenchMode};
use crate::features::media_viewer::graphics::detect_native_protocol;
use crate::shared::icons::IconMode;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliTheme {
    OneDark,
    OneDarkDarker,
    TokyoNight,
    DarkPlus,
    Catppuccin,
    Dracula,
    Gruvbox,
}

impl From<CliTheme> for ThemeId {
    fn from(value: CliTheme) -> Self {
        match value {
            CliTheme::OneDark => ThemeId::OneDarkPro,
            CliTheme::OneDarkDarker => ThemeId::OneDarkProDarker,
            CliTheme::TokyoNight => ThemeId::TokyoNight,
            CliTheme::DarkPlus => ThemeId::VsCodeDarkPlus,
            CliTheme::Catppuccin => ThemeId::CatppuccinMocha,
            CliTheme::Dracula => ThemeId::Dracula,
            CliTheme::Gruvbox => ThemeId::GruvboxDark,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliIcons {
    Nerd,
    Unicode,
    Ascii,
}

impl From<CliIcons> for IconMode {
    fn from(value: CliIcons) -> Self {
        match value {
            CliIcons::Nerd => IconMode::Nerd,
            CliIcons::Unicode => IconMode::Unicode,
            CliIcons::Ascii => IconMode::Ascii,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AuditFormat {
    Md,
    Json,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run Blockchain Mode static security & Rent/Storage audit on a project (CI-ready)
    Audit {
        /// Project directory to scan (defaults to current directory)
        #[arg(value_name = "PATH")]
        path: Option<PathBuf>,

        /// Output format (`md` or `json`)
        #[arg(long, value_enum, default_value_t = AuditFormat::Md)]
        format: AuditFormat,

        /// Exit with non-zero status if Critical or High findings are detected (for CI gates)
        #[arg(long, default_value_t = false)]
        ci: bool,
    },
}

#[derive(Debug, Parser)]
#[command(
    name = "nimodo",
    version,
    about = "VS Code inside your terminal in Rust — zero Vim modes, VS Code color & icon themes, Open VSX, GitLens, multi-session terminal, native LSP, and Standard/Blockchain (Solana + EVM) modes."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Directory or file to open (defaults to current directory)
    #[arg(value_name = "PATH")]
    path: Option<PathBuf>,

    /// Launch directly in Blockchain Mode (Solana/Anchor + Solidity security shield & Rent/Gas lenses)
    #[arg(long, default_value_t = false)]
    web3: bool,

    /// Launch explicitly in Standard Mode
    #[arg(long, default_value_t = false)]
    standard: bool,

    /// Override color theme on startup (defaults to saved config / Tokyo Night)
    #[arg(long, value_enum)]
    theme: Option<CliTheme>,

    /// Override icon set (`nerd`, `unicode`, or `ascii`)
    #[arg(long, value_enum)]
    icons: Option<CliIcons>,

    /// Shorthand for `--icons ascii`
    #[arg(long, default_value_t = false)]
    ascii: bool,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("nimodo error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();

    if let Some(Commands::Audit { path, format, ci }) = cli.command {
        let root = match path {
            Some(p) if p.is_absolute() => p,
            Some(p) => std::env::current_dir()?.join(p),
            None => std::env::current_dir()?,
        };
        let canonical = root.canonicalize().unwrap_or(root);
        let mut state = BlockchainState::new(WorkbenchMode::Blockchain);
        state.analyze_workspace(&canonical);
        match format {
            AuditFormat::Md => print!("{}", state.export_markdown(&canonical)),
            AuditFormat::Json => println!("{}", state.export_json()),
        }
        let (crit, high, _, _) = state.severity_counts();
        if ci && (crit > 0 || high > 0) {
            return Ok(ExitCode::from(2));
        }
        return Ok(ExitCode::SUCCESS);
    }

    let (workspace_root, initial_file) = resolve_startup_paths(cli.path)?;
    let icon_override = if cli.ascii {
        Some(IconMode::Ascii)
    } else {
        cli.icons.map(IconMode::from)
    };
    let web3_override = if cli.web3 {
        Some(true)
    } else if cli.standard {
        Some(false)
    } else {
        None
    };

    let mut app = App::new(
        workspace_root,
        initial_file,
        cli.theme.map(ThemeId::from),
        icon_override,
        web3_override,
    );

    let mut guard = TerminalGuard::enter()?;
    app.enhanced_keys = guard.enhanced_keys();
    app.media.native_protocol = detect_native_protocol();
    let mut input = InputReader::new()?;
    let mut needs_redraw = true;

    while !app.should_quit {
        if needs_redraw || app.poll_background_dirty() {
            guard.terminal.draw(|frame| app.render(frame))?;
            let _ = app
                .media
                .flush_native_graphics(guard.terminal.backend_mut());
            needs_redraw = false;
        }

        if let Some(ev) = input.poll_event(Duration::from_millis(16))? {
            app.handle_app_event(ev);
            needs_redraw = true;

            while !app.should_quit {
                match input.poll_event(Duration::from_millis(0))? {
                    Some(next_ev) => app.handle_app_event(next_ev),
                    None => break,
                }
            }
        }
    }

    Ok(ExitCode::SUCCESS)
}

fn resolve_startup_paths(arg: Option<PathBuf>) -> Result<(PathBuf, Option<PathBuf>)> {
    let cwd = std::env::current_dir()?;
    let Some(target) = arg else {
        return Ok((cwd, None));
    };

    let full = if target.is_absolute() {
        target
    } else {
        cwd.join(target)
    };

    if full.is_dir() {
        let canonical = full.canonicalize().unwrap_or(full);
        Ok((canonical, None))
    } else if full.exists() {
        let canonical = full.canonicalize().unwrap_or(full);
        let parent = canonical
            .parent()
            .map_or_else(|| cwd.clone(), PathBuf::from);
        Ok((parent, Some(canonical)))
    } else {
        let parent = full
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| cwd.clone(), PathBuf::from);
        Ok((parent, Some(full)))
    }
}
