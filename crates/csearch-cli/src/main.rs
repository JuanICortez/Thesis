use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use std::time::Duration;

use csearch_cli::{run, Options, Query};
use csearch_core::codebase::SaturationLimits;

/// Searches a C program for an S-expression pattern and prints the matching lines.
#[derive(Parser)]
struct Cli {
    /// C source given inline; without it, the first argument is a file path.
    #[arg(short, long)]
    expr: Option<String>,

    /// Treat the patterns as statement tokens (`...` or an S-expression) instead of one expression.
    #[arg(long)]
    stmts: bool,

    /// JSON file of rewrite rules; repeat the flag for several files.
    #[arg(long = "rules", value_name = "FILE")]
    rules: Vec<PathBuf>,

    /// Stop saturating once the e-graph holds this many nodes.
    #[arg(long, default_value_t = SaturationLimits::default().node_limit)]
    node_limit: usize,

    /// Stop saturating after this many iterations.
    #[arg(long, default_value_t = SaturationLimits::default().iter_limit)]
    iter_limit: usize,

    /// Stop saturating after this many seconds.
    #[arg(long, default_value_t = SaturationLimits::default().time_limit.as_secs())]
    time_limit: u64,

    /// Union each known constant with its expression, so a sum and its value share spans.
    #[arg(long)]
    materialize_constants: bool,

    /// Write the e-graph (after saturation, if rules were given) to this file.
    #[arg(long, value_name = "FILE")]
    dump_egraph: Option<PathBuf>,

    /// `[FILE] PATTERN...` (FILE is omitted when `--expr` is used).
    #[arg(required = true, num_args = 1..)]
    rest: Vec<String>,
}

/// Turns the parsed arguments into the C source text, the query and the rule options.
fn resolve(cli: Cli) -> Result<(String, Query, Options), String> {
    let options = Options {
        rule_files: cli.rules.clone(),
        limits: SaturationLimits {
            node_limit: cli.node_limit,
            iter_limit: cli.iter_limit,
            time_limit: Duration::from_secs(cli.time_limit),
        },
        materialize_constants: cli.materialize_constants,
        dump_egraph: cli.dump_egraph,
    };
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
    Ok((source, query, options))
}

fn main() -> ExitCode {
    let result = resolve(Cli::parse()).and_then(|(source, query, options)| run(&source, &query, &options));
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
