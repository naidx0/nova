//! `seq-idd [--listen ADDR] [--store PATH] [--mail sendmail|log] [--sendmail PATH]
//!          [--google-client-id ID] [--github-client-id ID]`
//!
//! Listens on 127.0.0.1:7879 by default: expose it on purpose, behind a TLS proxy (Caddy, nginx), the same
//! deployment as seq-relay. `--mail sendmail` delivers codes through the local `sendmail -t`; `--mail log`
//! writes them to stderr for development. `--google-client-id` (or `GOOGLE_CLIENT_ID` in the environment)
//! turns on `POST /v1/signin/google` for the OAuth client id the app registers.
use seq_id::{Mailer, Registry, SqliteStore};
use seq_idd::claims::GoogleClaims;
use seq_idd::mail::{LogMailer, Sendmail};
use seq_idd::{serve, App};

fn usage() -> ! {
    eprintln!(
        "usage: seq-idd [--listen 127.0.0.1:7879] [--store seq-id.db] [--mail sendmail|log] [--sendmail /usr/sbin/sendmail] [--google-client-id ID] [--github-client-id ID]"
    );
    std::process::exit(2)
}

fn main() {
    let mut listen = "127.0.0.1:7879".to_string();
    let mut store = "seq-id.db".to_string();
    let mut mail = "sendmail".to_string();
    let mut sendmail = "/usr/sbin/sendmail".to_string();
    let mut github = std::env::var("GITHUB_CLIENT_ID").ok();
    let mut google = std::env::var("GOOGLE_CLIENT_ID").ok();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut val = || args.next().unwrap_or_else(|| usage());
        match a.as_str() {
            "--listen" => listen = val(),
            "--store" => store = val(),
            "--mail" => mail = val(),
            "--sendmail" => sendmail = val(),
            "--github-client-id" => github = Some(val()),
            "--google-client-id" => google = Some(val()),
            _ => usage(),
        }
    }
    let mailer: Box<dyn Mailer + Send> = match mail.as_str() {
        "sendmail" => Box::new(Sendmail(sendmail)),
        "log" => Box::new(LogMailer),
        _ => usage(),
    };
    let app = App {
        reg: Registry::new(
            SqliteStore::open(std::path::Path::new(&store)).unwrap_or_else(|e| {
                eprintln!("seq-idd: {store}: {e}");
                std::process::exit(1)
            }),
        ),
        mailer,
        github: github.filter(|id| !id.is_empty()).map(|id| {
            seq_idd::github::GitHubClaims::new(&id, Box::new(seq_idd::github::CurlGitHub))
        }),
        claims: google.map(|id| Box::new(GoogleClaims::live(&id)) as _),
    };
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("seq-idd: {e}");
            std::process::exit(1)
        }
    };
    let res: std::io::Result<()> = rt.block_on(async {
        let l = tokio::net::TcpListener::bind(&listen).await?;
        eprintln!("seq-idd listening on http://{}", l.local_addr()?);
        serve(l, app).await
    });
    if let Err(e) = res {
        eprintln!("seq-idd: {e}");
        std::process::exit(1)
    }
}
