//! The wallr-ui binary.

#![allow(clippy::result_large_err)]

use std::process::ExitCode;

use adw::prelude::*;
use clap::Parser;
use miette::MietteHandlerOpts;

mod cli;
mod config;
mod error;
mod files;
mod i18n;
mod library;
mod preferences;
mod state;
#[cfg(test)]
mod testing;
mod ui;
mod wallr;

use cli::Cli;
use error::Result;

fn main() -> ExitCode {
    let args = Cli::parse();
    let verbose = args.verbose > 0 || std::env::var_os("RUST_BACKTRACE").is_some();
    install_miette_hook(verbose);

    match run() {
        Ok(code) => code,
        Err(error) => {
            // Rendered here rather than returned as `miette::Result`, so the
            // exit code is chosen explicitly instead of inherited from
            // whatever the report wrapper decides.
            eprintln!("{:?}", miette::Report::new(error));
            ExitCode::FAILURE
        }
    }
}

/// Run the application until its last window closes.
fn run() -> Result<ExitCode> {
    let app = adw::Application::builder()
        .application_id(ui::APP_ID)
        .build();
    app.connect_activate(ui::activate);

    // clap has already parsed the command line, so GTK receives no arguments.
    Ok(app.run_with_args::<&str>(&[]).into())
}

/// Install miette's diagnostic handler.
///
/// `--verbose` (or `RUST_BACKTRACE`, so a bug report already carries it)
/// prints the full cause chain; otherwise only the primary diagnostic
/// shows, since a source error the user did not ask for is noise more
/// often than it is the answer. Colour is left to miette's own
/// auto-detection so `NO_COLOR`/`TERM=dumb` still produce plain output.
fn install_miette_hook(verbose: bool) {
    let _ = miette::set_hook(Box::new(move |_| {
        let opts = MietteHandlerOpts::new();
        let opts = if verbose {
            opts.with_cause_chain()
        } else {
            opts.without_cause_chain()
        };
        Box::new(opts.build())
    }));
}
