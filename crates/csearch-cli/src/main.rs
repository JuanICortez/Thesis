use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use csearch_cli::{run, Query};

/// Searches a C program for an S-expression pattern and prints the matching lines.
#[derive(Parser)]
struct Cli {
    /// C source given inline; without it, the first argument is a file path.
    #[arg(short, long)]
    expr: Option<String>,

    /// Treat the patterns as statement tokens (`...` or an S-expression) instead of one expression.
    #[arg(long)]
    stmts: bool,

    /// `[FILE] PATTERN...` (FILE is omitted when `--expr` is used).
    #[arg(required = true, num_args = 1..)]
    rest: Vec<String>,
}

/// Turns the parsed arguments into the C source text and the query to run on it.
fn resolve(cli: Cli) -> Result<(String, Query), String> {
    let (source, patterns) = match cli.expr {
        Some(code) => {
            if let Some(file) = cli.rest.iter().find(|arg| PathBuf::from(arg).is_file()) {
                return Err(format!("both --expr and a file ({file}) were given; use one"));
            }
            (code, cli.rest)
        }
        None => {
            let mut rest = cli.rest.into_iter();
            let path = PathBuf::from(rest.next().ok_or("no source given")?);
            let code = fs::read_to_string(&path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            (code, rest.collect())
        }
    };
    let query = if cli.stmts {
        if patterns.is_empty() {
            return Err("--stmts needs at least one token".into());
        }
        Query::Stmts(patterns)
    } else {
        match <[String; 1]>::try_from(patterns) {
            Ok([pattern]) => Query::Expr(pattern),
            Err(_) => return Err("expected exactly one pattern (use --stmts for several)".into()),
        }
    };
    Ok((source, query))
}

fn main() -> ExitCode {
    let result = resolve(Cli::parse()).and_then(|(source, query)| run(&source, &query));
    match result {
        Ok(outcome) => {
            eprint!("{}", outcome.stderr);
            print!("{}", outcome.stdout);
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}
