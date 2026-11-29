//! The Forum's local side from the terminal: issues, pull requests, branches and runs.
use super::{Args, Fail, Out};

pub fn run(cmd: &str, _args: &Args) -> Out {
    Err(Fail::Error(format!("{cmd} isn't built yet")))
}
