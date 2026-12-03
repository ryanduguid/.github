use drift_report::api::GhCli;
use drift_report::report::{Args, Parser};
use std::process::ExitCode;

fn main() -> ExitCode {
    let gh = GhCli {
        program: "gh".into(),
    };
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let today = drift_report::apply::civil_date(seconds);
    let code = drift_report::report::run(
        Args::try_parse(),
        &gh,
        &gh,
        &today,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    );
    ExitCode::from(code)
}
