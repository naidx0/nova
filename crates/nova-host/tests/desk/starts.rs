//! Runs the script of Node that stands behind it in its own file, as Linux and a Mac run one by its first line. So a test on Windows
//! has a program with the name and the place of a real one.

use std::{
    env, fs,
    process::{Command, ExitCode},
};

const HERE: &[u8] = b"\n// starts\n";

fn main() -> ExitCode {
    let own = env::current_exe().expect("its own file");
    let all = fs::read(&own).expect("its own file can be read");
    // The words above are in it too, and before the script.
    let at = all.windows(HERE.len()).rposition(|it| it == HERE).expect("a script behind it") + HERE.len();
    let script = String::from_utf8_lossy(&all[at..]);
    let mut node = Command::new("node");
    node.args(["-e", &script, "--"]).arg(&own).args(env::args_os().skip(1));
    let code = node.status().ok().and_then(|it| it.code()).and_then(|it| u8::try_from(it).ok());
    ExitCode::from(code.unwrap_or(1))
}
