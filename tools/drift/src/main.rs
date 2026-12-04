use drift_report::api::GhCli;
use drift_report::report::{Args, Parser};
use std::process::ExitCode;

fn main() -> ExitCode {
    let gh = GhCli {
        program: "gh".into(),
    };
    let code = drift_report::report::run(
        Args::try_parse(),
        &gh,
        &gh,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    );
    ExitCode::from(code)
}
