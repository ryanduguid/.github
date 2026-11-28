use drift_report::api::GhCli;
use std::process::ExitCode;

fn main() -> ExitCode {
    let gh = GhCli {
        program: "gh".into(),
    };
    let code = drift_report::report::run(
        std::env::args_os(),
        &gh,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    );
    ExitCode::from(code)
}
