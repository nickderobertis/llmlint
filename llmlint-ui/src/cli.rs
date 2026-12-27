//! The command line. Each flag stands above the variable and the settings that say the
//! same: this program's own (`LLMLINT_UI_…`), or llmlint's and llmlint-test's.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use llmlint::cli::DiscoveryArgs;

use crate::serve::Bind;
use crate::suites::TestProgram;
use crate::{links, process, serve, suites, ApiError, ErrorCode, LlmlintApi};

const EXITS: &str = "Exit codes:\n  0  it was told to end, and did\n  \
                     2  an option, a setting or the address cannot be used; stderr says which";

/// The variable that says where the page is served.
const BIND: &str = "LLMLINT_UI_BIND";

/// Browse the rules llmlint enforces, what they caught and what each judge said.
#[derive(Debug, Parser)]
#[command(name = "llmlint-ui", version = env!("CARGO_PKG_VERSION"), about, after_help = EXITS)]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Serve the page and its API over every repository in this machine's history, until
    /// it is interrupted.
    Serve(ServeArgs),
}

#[derive(Debug, Args)]
struct ServeArgs {
    /// The history directory [default: LLMLINT_HISTORY_DIR, the user-level config's
    /// `history.dir`, else the one `llmlint` records into].
    #[arg(long, value_name = "DIR")]
    dir: Option<PathBuf>,

    #[command(flatten)]
    discovery: DiscoveryArgs,

    /// The llmlint-test whose suite runs and cases to show [default:
    /// LLMLINT_UI_LLMLINT_TEST, else the one on PATH, where there is one].
    #[arg(long, value_name = "PATH")]
    llmlint_test: Option<PathBuf>,

    /// Show nothing of llmlint-test's.
    #[arg(long, conflicts_with_all = ["llmlint_test", "llmlint_test_set"])]
    no_llmlint_test: bool,

    /// A setting to ask llmlint-test with, given it as its own `--set`: its history
    /// directory (`history.dir=DIR`), say. Repeatable.
    #[arg(long, value_name = "PATH=VALUE")]
    llmlint_test_set: Vec<String>,

    /// The onevcs that makes links [default: LLMLINT_UI_ONEVCS, one beside this program,
    /// else the one on PATH].
    #[arg(long, value_name = "PATH")]
    onevcs: Option<PathBuf>,

    /// The address to serve on; port 0 takes a free one [default: LLMLINT_UI_BIND, else
    /// 127.0.0.1:8474].
    #[arg(long, value_name = "ADDRESS")]
    bind: Option<Bind>,
}

impl Cli {
    /// Run it until it ends.
    pub fn run(self) -> Result<(), ApiError> {
        let Command::Serve(args) = self.command;
        let mut api = LlmlintApi::builder().removal(true);
        if let Some(directory) = args.dir {
            api = api.directory(directory);
        }
        if let Some(plugins) = args.discovery.given()? {
            api = api.discovery(plugins);
        }
        if let Some(program) = &args.onevcs {
            api = api.onevcs(program.clone());
        }
        named("--onevcs", args.onevcs, links::VARIABLE)?;
        let program = named("--llmlint-test", args.llmlint_test, suites::VARIABLE)?;
        let set = args.llmlint_test_set;
        let api = api.tests(match program {
            _ if args.no_llmlint_test => TestProgram::Off,
            Some(program) => TestProgram::At { program, set },
            None => TestProgram::Found { set },
        });
        let bind = match (args.bind, process::variable(BIND)) {
            (Some(bind), _) => bind,
            (None, Some(bind)) => bind
                .to_string_lossy()
                .parse()
                .map_err(|why| ApiError::query(BIND, why))?,
            (None, None) => Bind::default(),
        };
        serve::serve(api.build()?, &bind)
    }
}

/// The program a flag, else a variable, names; one that is not there is a mistake to hear
/// of now, and not on a page that shows less than was asked for.
fn named(flag: &str, given: Option<PathBuf>, variable: &str) -> Result<Option<PathBuf>, ApiError> {
    let (by, program) = match (given, process::variable(variable)) {
        (Some(program), _) => (flag, program),
        (None, Some(program)) => (variable, PathBuf::from(program)),
        (None, None) => return Ok(None),
    };
    if !program.is_file() {
        return Err(ApiError::new(
            ErrorCode::BadQuery,
            format!(
                "{by} names {}, which is no file; give the path of the program",
                program.display()
            ),
        ));
    }
    Ok(Some(program))
}
