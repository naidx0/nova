//! GitHub's device flow at the registry. Provider credentials never enter Nova sessions.
use seq_id::Claims;
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

/// One HTTPS call to GitHub. Shared by the calls in flight, so it keeps no state of its own between them.
pub trait GitHubHttp: Send + Sync {
    fn request(
        &self,
        path: &str,
        body: Option<Value>,
        bearer: Option<&str>,
    ) -> Result<(u16, Value), String>;
}

pub struct CurlGitHub;
impl GitHubHttp for CurlGitHub {
    fn request(
        &self,
        path: &str,
        body: Option<Value>,
        bearer: Option<&str>,
    ) -> Result<(u16, Value), String> {
        #[cfg(windows)]
        let program = std::env::var_os("SystemRoot")
            .map(std::path::PathBuf::from)
            .filter(|root| root.is_absolute())
            .ok_or("Missing system folder")?
            .join("System32/curl.exe");
        #[cfg(not(windows))]
        let program = "/usr/bin/curl";
        let mut cmd = Command::new(program);
        sequence_core::process::hide_console(&mut cmd);
        cmd.env_clear();
        for k in ["SystemRoot", "WINDIR", "TMP", "TEMP"] {
            if let Some(v) = std::env::var_os(k) {
                cmd.env(k, v);
            }
        }
        cmd.args([
            "-q",
            "-sS",
            "-w",
            "\n%{http_code}",
            "--connect-timeout",
            "3",
            "--max-time",
            "6",
            "--max-filesize",
            "65536",
            "-A",
            "Nova-Connect",
            "-H",
            "Accept: application/json",
        ]);
        // Neither a token nor the app secret belongs in the process list.
        let input = match (path, body, bearer) {
            ("/user/emails", None, Some(t))
                if !t.is_empty() && t.bytes().all(|b| b.is_ascii_graphic()) =>
            {
                cmd.args(["-H", "@-", "https://api.github.com/user/emails"]);
                format!("Authorization: Bearer {t}\n")
            }
            ("/login/device/code" | "/login/oauth/access_token", Some(v), None) => {
                cmd.args([
                    "-H",
                    "Content-Type: application/json",
                    "--data-binary",
                    "@-",
                    &format!("https://github.com{path}"),
                ]);
                v.to_string()
            }
            _ => return Err("Invalid GitHub request".into()),
        };
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let failed = "GitHub sign-in failed";
        let mut child = cmd.spawn().map_err(|_| failed)?;
        let sent = child
            .stdin
            .take()
            .ok_or(failed)?
            .write_all(input.as_bytes());
        let out = child.wait_with_output().map_err(|_| failed)?;
        if sent.is_err() || !out.status.success() {
            return Err(failed.into());
        }
        let output = std::str::from_utf8(&out.stdout).map_err(|_| failed)?;
        let (body, status) = output.rsplit_once('\n').ok_or(failed)?;
        Ok((
            status.parse().map_err(|_| failed)?,
            crate::json_from_str(body).map_err(|_| failed)?,
        ))
    }
}

pub struct GitHubClaims {
    client: String,
    http: Box<dyn GitHubHttp>,
}

pub enum Poll {
    Waiting(Option<u64>),
    Authorized(String),
}

impl GitHubClaims {
    pub fn new(client: &str, http: Box<dyn GitHubHttp>) -> Self {
        Self {
            client: client.into(),
            http,
        }
    }

    fn request(
        &self,
        path: &str,
        body: Option<Value>,
        bearer: Option<&str>,
    ) -> Result<Value, String> {
        let (status, v) = self.http.request(path, body, bearer)?;
        if matches!(path, "/login/device/code" | "/login/oauth/access_token")
            && v["error"] == "device_flow_disabled"
        {
            return Err("Ask the server owner to enable Device Flow for the GitHub app.".into());
        }
        if !(200..300).contains(&status) {
            return Err("GitHub sign-in failed".into());
        }
        Ok(v)
    }

    pub fn start(&self) -> Result<Value, String> {
        let v = self.request(
            "/login/device/code",
            Some(json!({"client_id":self.client,"scope":"user:email"})),
            None,
        )?;
        let uri = "https://github.com/login/device";
        if v["verification_uri"] != uri
            || !["device_code", "user_code"].iter().all(|k| {
                v[*k]
                    .as_str()
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic()))
            })
            || !["expires_in", "interval"]
                .iter()
                .all(|k| matches!(v[*k].as_u64(), Some(1..=3600)))
        {
            return Err("Invalid GitHub device authorization".into());
        }
        Ok(
            json!({"verification_uri":uri,"device_code":v["device_code"],"user_code":v["user_code"],"expires_in":v["expires_in"],"interval":v["interval"]}),
        )
    }

    pub fn poll(&self, code: &str) -> Result<Poll, String> {
        let body = json!({"client_id":self.client,"device_code":code,"grant_type":"urn:ietf:params:oauth:grant-type:device_code"});
        let v = self.request("/login/oauth/access_token", Some(body), None)?;
        match v["error"].as_str() {
            Some("authorization_pending") => Ok(Poll::Waiting(None)),
            Some("slow_down") => Ok(Poll::Waiting(Some(
                v["interval"]
                    .as_u64()
                    .filter(|n| (1..=3600).contains(n))
                    .ok_or("Invalid GitHub poll interval")?,
            ))),
            Some("expired_token") => Err("GitHub device code expired".into()),
            Some(_) => Err("GitHub authorization refused".into()),
            None => Ok(Poll::Authorized(
                v["access_token"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("Missing GitHub grant")?
                    .into(),
            )),
        }
    }
}

impl Claims for GitHubClaims {
    fn email_of(&self, credential: &str) -> Result<String, String> {
        let v = self.request("/user/emails", None, Some(credential))?;
        v.as_array()
            .and_then(|rows| {
                rows.iter()
                    .find(|r| r["primary"] == true && r["verified"] == true)
            })
            .and_then(|r| r["email"].as_str())
            .map(str::to_owned)
            .ok_or_else(|| "GitHub did not verify a primary email".into())
    }
}
