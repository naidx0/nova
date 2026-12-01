//! How seq-idd delivers emailed sign-in codes: `sendmail(8)` by default — a self-hoster's box already runs
//! postfix or exim, so no credentials and no provider account to configure. `log` is for development: the
//! code goes to stderr, never over the wire to the caller.
use seq_id::Mailer;
use std::io::Write;
use std::process::{Command, Stdio};

/// Sends codes through the local `sendmail -t` (default `/usr/sbin/sendmail`, `--sendmail` overrides).
pub struct Sendmail(pub String);

impl Mailer for Sendmail {
    fn send_code(&self, email: &str, code: &str) -> Result<(), String> {
        let mut c = Command::new(&self.0);
        c.arg("-t")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        sequence_core::process::hide_console(&mut c);
        let mut p = c.spawn().map_err(|e| format!("sendmail: {e}"))?;
        p.stdin
            .take()
            .map(|mut s| s.write_all(message(email, code).as_bytes()))
            .transpose()
            .map_err(|e| format!("sendmail: {e}"))?
            .ok_or("sendmail took no message")?;
        match p.wait().map_err(|e| format!("sendmail: {e}"))? {
            s if s.success() => Ok(()),
            s => Err(format!("sendmail exited {s}")),
        }
    }
}

fn message(email: &str, code: &str) -> String {
    format!(
        "To: {email}\r\nSubject: Your Sequence sign-in code\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{code}\r\n\r\nThis code signs you in to a Sequence account and lives ten minutes. If you did not ask for it, ignore this mail.\r\n"
    )
}

/// Writes codes to stderr. `seq-idd --mail log` only: development and single-box testing.
pub struct LogMailer;

impl Mailer for LogMailer {
    fn send_code(&self, email: &str, code: &str) -> Result<(), String> {
        eprintln!("seq-idd: sign-in code for {email}: {code}");
        Ok(())
    }
}
