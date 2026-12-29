//! Browser sign-in for an HTTP service. Discovery and registration happen only on a press.
//! MCP authorization (2025-11-25), RFC 9728, RFC 8414, RFC 8252 and RFC 9207.

use crate::{PROTOCOL, client};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use nova_model::servers::{Access, NO_REGISTER, NO_SIGN_IN, SLACK, SLACK_APP, Visit, is_slack};
use reqwest::{
    Response, StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{CONTENT_TYPE, WWW_AUTHENTICATE},
};
use ring::{
    digest::{SHA256, digest},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    net::IpAddr,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use url::{Host, Url, form_urlencoded};
use uuid::Uuid;

const INVALID: &str = "This service did not give Nova the details it needs to sign you in.";
const DIFFERENT: &str = "The sign-in came from a different service. Start again.";
const AWAY: &str = "The sign-in service did not answer. Try again.";
const CLOSED: &str = "Nova could not open the way back from your browser. Try again.";
const TIMED_OUT: &str = "The time to sign in ran out. Start again.";
const UNFINISHED: &str = "This service could not finish signing you in. Try again.";
const NOT_SAVED: &str = "Nova could not read the saved sign-in. Sign in again.";
/// The steps, as the log names them.
const RESOURCE: &str = "what the service says of its sign-in";
const SERVER: &str = "what the sign-in service says of itself";
const REGISTER: &str = "Nova's registration";
const BACK: &str = "the way back";
const CODE: &str = "the exchange of the code";
const MAX_PAGE: usize = 256 * 1024;
/// Slack sends the browser back only to an address that it knows before: these three, should somebody else have one.
const SLACK_PORTS: [u16; 3] = [47823, 47824, 47825];
/// What Nova may read there, and what it needs to answer. All of it as the person, and never as a robot of its own.
const SLACK_READS: &str = "search:read,im:history,mpim:history,channels:history,groups:history,im:read,mpim:read,channels:read,groups:read,users:read";
const SLACK_WRITES: &str = "chat:write";

/// Why it came to nothing.
#[derive(Debug, PartialEq, Eq)]
pub struct Failed {
    /// For the person.
    pub says: &'static str,
    /// For the log: which step it was, in words of ours, names of fields and numbers. Nothing that a service sent stands in
    /// it but the short name of an error.
    pub step: String,
}

impl From<&'static str> for Failed {
    fn from(says: &'static str) -> Self {
        Self { says, step: says.into() }
    }
}

impl From<Failed> for String {
    fn from(it: Failed) -> Self {
        it.says.into()
    }
}

fn at(says: &'static str, step: impl Into<String>) -> Failed {
    Failed { says, step: step.into() }
}

/// The name of an error as the standard writes them. Anything else could be more than a name.
fn named(error: &str) -> &str {
    let is = error.len() <= 40 && error.bytes().all(|ch| ch.is_ascii_lowercase() || ch == b'_');
    if is { error } else { "another error" }
}

type Result<T> = std::result::Result<T, Failed>;

/// A public service cannot send discovery or a token request into a private network.
struct Public;

fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_documentation()
                && !matches!(a, 0 | 224..=255)
                && !(a == 100 && (64..128).contains(&b))
                && !(a == 198 && matches!(b, 18 | 19))
                && !(a == 192 && b == 0 && ip.octets()[2] == 0)
        }
        IpAddr::V6(ip) => {
            ip.segments()[0] & 0xe000 == 0x2000 && !matches!(ip.segments(), [0x2001, 0xdb8, ..] | [0x2002, ..])
        }
    }
}

impl Resolve for Public {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((name.as_str().to_owned(), 0)).await?;
            Ok(Box::new(addresses.filter(|a| public(a.ip()))) as Addrs)
        })
    }
}

struct Pages {
    http: reqwest::Client,
    service: Url,
}

impl Pages {
    fn new(resource: &str) -> Result<Self> {
        let http = client::http(resource)?
            .no_proxy()
            .dns_resolver(Arc::new(Public))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| at(AWAY, "no way out of Nova"))?;
        let service = Url::parse(resource).map_err(|_| at(INVALID, "the address of the service is none"))?;
        let pages = Self { http, service };
        pages.url(resource, "the service")?;
        Ok(pages)
    }

    /// `of`: what it is the address of.
    fn url(&self, text: &str, of: &str) -> Result<Url> {
        let url = Url::parse(text).map_err(|_| at(INVALID, format!("{of}: no address")))?;
        let allowed = match url.host() {
            Some(Host::Domain(name)) => {
                let name = name.trim_end_matches('.');
                url.scheme() == "https"
                    && name.contains('.')
                    && !name.ends_with(".localhost")
                    && !name.ends_with(".local")
            }
            Some(Host::Ipv4(std::net::Ipv4Addr::LOCALHOST)) => {
                url.origin() == self.service.origin() && url.scheme() == "http"
            }
            Some(Host::Ipv4(ip)) => url.scheme() == "https" && public(ip.into()),
            Some(Host::Ipv6(ip)) => url.scheme() == "https" && public(ip.into()),
            None => false,
        };
        client::reaches(url.host_str().unwrap_or_default())?;
        if !allowed || !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
            return Err(at(INVALID, format!("{of}: an address that Nova does not go to")));
        }
        Ok(url)
    }

    async fn first(&self, places: &[String], of: &str) -> Result<Option<Value>> {
        let mut absent = true;
        for place in places {
            let reply = client::sent(self.http.get(self.url(place, of)?).header("MCP-Protocol-Version", PROTOCOL))
                .await
                .map_err(|_| at(AWAY, format!("{of}: no answer")))?;
            if reply.status().is_success() {
                return page(reply, of).await.map(Some);
            }
            if matches!(reply.status(), StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS) {
                return Err(at(AWAY, format!("{of}: status {}", reply.status().as_u16())));
            }
            // One that takes a key asks for it here too.
            absent &= reply.status().is_client_error();
        }
        if absent { Ok(None) } else { Err(at(INVALID, format!("{of}: the service failed there"))) }
    }

    /// `writes`: the person wants agents to change things there. Last, whether less was asked for than there is.
    async fn discover(&self, writes: bool) -> Result<(Value, String, String, String, bool)> {
        let hello = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":client::hello()});
        let reply = client::sent(client::request(&self.http, self.service.as_str(), PROTOCOL).body(hello.to_string()))
            .await
            .map_err(|_| at(AWAY, "the first question: no answer"))?;
        if reply.status() != StatusCode::UNAUTHORIZED {
            let step = format!("the first question: status {} and not 401", reply.status().as_u16());
            return Err(at(INVALID, step));
        }
        let ask = asked(&reply).ok_or_else(|| at(NO_SIGN_IN, "the first question: no word of a sign-in"))?;
        let root = self.service.origin().ascii_serialization();
        let places = match &ask.page {
            Some(page) => vec![page.clone()],
            None => {
                let base = format!("{root}/.well-known/oauth-protected-resource");
                let path = self.service.path().trim_end_matches('/');
                if path.is_empty() { vec![base] } else { vec![format!("{base}{path}"), base] }
            }
        };
        let resource = match self.first(&places, RESOURCE).await? {
            Some(resource) => resource,
            // Older services publish only the authorization server at their origin.
            None if ask.page.is_none() => json!({"resource":self.service.as_str(),"authorization_servers":[root]}),
            None => return Err(at(INVALID, format!("{RESOURCE}: not where the service says"))),
        };
        let target = field(&resource, "resource", RESOURCE)?;
        let allowed = self.url(target, RESOURCE)?;
        let prefix = allowed.path().trim_end_matches('/');
        if self.service.origin() != allowed.origin()
            || !self.service.path().strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            || (allowed.query().is_some() && allowed.query() != self.service.query())
        {
            return Err(at(DIFFERENT, format!("{RESOURCE}: for another service")));
        }
        let scope = ask.scope.unwrap_or_else(|| list(&resource, "scopes_supported").collect::<Vec<_>>().join(" "));
        let issuer = list(&resource, "authorization_servers").next();
        let issuer = issuer.ok_or_else(|| at(INVALID, format!("{RESOURCE}: no authorization_servers")))?;
        let url = self.url(issuer, "the issuer")?;
        if url.query().is_some() {
            return Err(at(INVALID, "the issuer: something behind its address"));
        }
        let root = url.origin().ascii_serialization();
        let path = url.path().trim_end_matches('/');
        let mut places = vec![
            format!("{root}/.well-known/oauth-authorization-server{path}"),
            format!("{root}/.well-known/openid-configuration{path}"),
        ];
        if !path.is_empty() {
            places.push(format!("{root}{path}/.well-known/openid-configuration"));
        }
        let server = self.first(&places, SERVER).await?;
        let server = server.ok_or_else(|| at(NO_SIGN_IN, format!("{SERVER}: there is none")))?;
        if field(&server, "issuer", SERVER)? != issuer {
            return Err(at(DIFFERENT, format!("{SERVER}: another issuer")));
        }
        if !list(&server, "code_challenge_methods_supported").any(|m| m == "S256") {
            return Err("Nova cannot confirm that this service protects the sign-in code.".into());
        }
        let reads = only_reads(&scope, &list(&server, "scopes_supported").collect::<Vec<_>>());
        let apart = !writes && reads != scope;
        Ok((server, issuer.into(), target.into(), if writes { scope } else { reads }, apart))
    }
}

/// Nova asks to read and for nothing more, where a service keeps the two apart. `offered` are the rights that its sign-in
/// knows: some name only the writing one of a pair to those who ask for a list.
fn only_reads(wanted: &str, offered: &[&str]) -> String {
    let changes = |right: &str| {
        let right = right.to_ascii_lowercase();
        ["write", "manage", "delete", "admin", "create", "update", "edit"].iter().any(|word| right.contains(word))
    };
    let mut reads: Vec<&str> = vec![];
    for right in wanted.split_whitespace() {
        // "Files.ReadWrite" and "files:write" have the same reading one beside them, written as the service writes it.
        let small = right.to_ascii_lowercase();
        let small = if changes(right) { small.replace("readwrite", "read").replace("write", "read") } else { small };
        let known = wanted.split_whitespace().chain(offered.iter().copied());
        let its =
            if changes(right) { known.into_iter().find(|it| it.eq_ignore_ascii_case(&small)) } else { Some(right) };
        if let Some(its) = its.filter(|it| !changes(it) && !reads.contains(it)) {
            reads.push(its);
        }
    }
    if reads.iter().any(|it| it.to_ascii_lowercase().contains("read")) { reads.join(" ") } else { wanted.into() }
}

async fn page(mut response: Response, of: &str) -> Result<Value> {
    let (mut bytes, status) = (Vec::new(), response.status().as_u16());
    while let Some(chunk) = response.chunk().await.map_err(|_| at(AWAY, format!("{of}: it broke off")))? {
        if bytes.len() + chunk.len() > MAX_PAGE {
            return Err(at(INVALID, format!("{of}: too long")));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| at(INVALID, format!("{of}: no JSON, status {status}")))
}

fn field<'a>(page: &'a Value, name: &str, of: &str) -> Result<&'a str> {
    page[name].as_str().filter(|s| !s.is_empty()).ok_or_else(|| at(INVALID, format!("{of}: no {name}")))
}

fn list<'a>(page: &'a Value, name: &str) -> impl Iterator<Item = &'a str> {
    page[name].as_array().into_iter().flatten().filter_map(Value::as_str)
}

#[derive(Default)]
struct Challenge {
    page: Option<String>,
    scope: Option<String>,
}

pub(crate) fn offered(reply: &Response) -> bool {
    asked(reply).is_some()
}

fn asked(reply: &Response) -> Option<Challenge> {
    // Without a challenge the MCP client looks for the well-known resource document.
    if !reply.headers().contains_key(WWW_AUTHENTICATE) {
        return Some(Challenge::default());
    }
    reply.headers().get_all(WWW_AUTHENTICATE).iter().find_map(|value| challenge(value.to_str().ok()?).ok().flatten())
}

/// A quoted realm or URL can itself contain a comma.
fn challenge(text: &str) -> Result<Option<Challenge>> {
    let mut answer = None;
    let (mut from, mut quote, mut escape) = (0, false, false);
    for (at, ch) in text.char_indices().chain([(text.len(), ',')]) {
        if escape {
            escape = false;
            continue;
        }
        if ch == '\\' && quote {
            escape = true;
            continue;
        }
        if ch == '"' {
            quote = !quote;
            continue;
        }
        if ch != ',' || quote {
            continue;
        }
        let mut part = text[from..at].trim();
        from = at + 1;
        if part.eq_ignore_ascii_case("bearer") {
            return Ok(Some(answer.unwrap_or_default()));
        }
        if let Some((scheme, rest)) = part.split_once(char::is_whitespace)
            && !scheme.contains('=')
            && !rest.trim_start().starts_with('=')
        {
            if answer.is_some() {
                break;
            }
            if scheme.eq_ignore_ascii_case("bearer") {
                answer = Some(Challenge::default());
                part = rest.trim();
            }
        }
        let Some(ask) = &mut answer else { continue };
        let Some((name, value)) = part.split_once('=') else { continue };
        let field = match name.trim().to_ascii_lowercase().as_str() {
            "resource_metadata" => &mut ask.page,
            "scope" => &mut ask.scope,
            _ => continue,
        };
        let value = value.trim().trim_matches('"');
        if value.is_empty() || value.contains(['\\', '"']) || field.replace(value.into()).is_some() {
            return Err(INVALID.into());
        }
    }
    if quote {
        return Err(INVALID.into());
    }
    Ok(answer)
}

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    SystemRandom::new().fill(&mut bytes).map_err(|_| CLOSED)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

#[derive(Serialize, Deserialize)]
struct Registration {
    client: String,
    resource: String,
    service: String,
    token: String,
}

/// Held only until the person's own browser comes back or the sign-in ends.
pub struct Pending {
    listener: TcpListener,
    registration: Registration,
    redirect: String,
    state: String,
    verifier: String,
    issuer: String,
    needs_issuer: bool,
    /// It was asked only for reading, and it has other rights.
    pub apart: bool,
}

pub async fn begin(address: &str, writes: bool) -> Result<(Visit, Pending)> {
    let pages = Pages::new(address)?;
    if is_slack(address) {
        return slack(&pages, address, writes).await;
    }
    let (server, issuer, resource, scope, apart) = pages.discover(writes).await?;
    let endpoint = |name| pages.url(field(&server, name, SERVER)?, name);
    let mut allow = endpoint("authorization_endpoint")?;
    let token = endpoint("token_endpoint")?;
    let register = endpoint("registration_endpoint").map_err(|why| at(NO_REGISTER, why.step))?;
    if allow.query_pairs().any(|(k, _)| {
        matches!(
            k.as_ref(),
            "client_id"
                | "redirect_uri"
                | "response_type"
                | "code_challenge"
                | "code_challenge_method"
                | "state"
                | "scope"
                | "resource"
        )
    }) {
        return Err(at(INVALID, "authorization_endpoint: words of the sign-in stand in it already"));
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|_| CLOSED)?;
    let redirect = format!("http://{}/", listener.local_addr().map_err(|_| CLOSED)?);
    let details = json!({"client_name":"Nova","redirect_uris":[redirect],"token_endpoint_auth_method":"none",
        "application_type":"native","grant_types":["authorization_code","refresh_token"],"response_types":["code"]});
    let registered =
        client::sent(pages.http.post(register).header(CONTENT_TYPE, "application/json").body(details.to_string()))
            .await
            .map_err(|_| at(AWAY, format!("{REGISTER}: no answer")))?;
    if !registered.status().is_success() {
        return Err(at(NO_REGISTER, format!("{REGISTER}: status {}", registered.status().as_u16())));
    }
    let details = page(registered, REGISTER).await?;
    if details["token_endpoint_auth_method"].as_str().is_some_and(|s| s != "none")
        || (details.get("redirect_uris").is_some() && !list(&details, "redirect_uris").any(|uri| uri == redirect))
    {
        return Err(at(NO_REGISTER, format!("{REGISTER}: not as Nova asked for it")));
    }
    let client = field(&details, "client_id", REGISTER)?;
    allow.query_pairs_mut().append_pair("resource", &resource);
    if !scope.is_empty() {
        allow.query_pairs_mut().append_pair("scope", &scope);
    }
    let registration = Registration { client: client.into(), resource, service: address.into(), token: token.into() };
    let needs_issuer = server["authorization_response_iss_parameter_supported"] == true;
    Pending::new(allow, listener, registration, redirect, issuer, needs_issuer, apart)
}

/// Slack says nowhere how a program signs in, and registers none: Nova has one number there for everybody.
async fn slack(pages: &Pages, address: &str, writes: bool) -> Result<(Visit, Pending)> {
    let own = address == SLACK;
    let client = if own { SLACK_APP } else { "pretend-nova" };
    if client.is_empty() {
        return Err(at(NO_REGISTER, "Slack: Nova has no number there"));
    }
    let root = address.trim_end_matches("/api");
    let mut allow = pages.url(&format!("{root}/oauth/v2/authorize"), "authorization_endpoint")?;
    let mut listener = Err(CLOSED);
    for port in if own { &SLACK_PORTS[..] } else { &[0] } {
        listener = TcpListener::bind(("127.0.0.1", *port)).await.map_err(|_| CLOSED);
        if listener.is_ok() {
            break;
        }
    }
    let listener = listener?;
    // It takes this name for a program on the person's computer, and a number not.
    let redirect = format!("http://localhost:{}/", listener.local_addr().map_err(|_| CLOSED)?.port());
    let rights = if writes { format!("{SLACK_READS},{SLACK_WRITES}") } else { SLACK_READS.into() };
    allow.query_pairs_mut().append_pair("user_scope", &rights);
    let token = format!("{address}/oauth.v2.access");
    let registration = Registration { client: client.into(), resource: String::new(), service: address.into(), token };
    Pending::new(allow, listener, registration, redirect, String::new(), false, !writes)
}

/// Slack says no with a status that says yes, and gives what is the person's own apart from what a robot would get.
/// Nothing: the person has to come back.
fn of_slack(mut token: Value) -> Result<Option<Value>> {
    if token["ok"] == true {
        let user = token["authed_user"].take();
        return Ok(Some(if user["access_token"].is_string() { user } else { token }));
    }
    let error = token["error"].as_str().unwrap_or_default();
    let over = ["invalid_code", "code_expired", "invalid_refresh_token", "token_revoked", "token_expired"];
    if over.contains(&error) {
        return Ok(None);
    }
    Err(at(UNFINISHED, format!("{CODE}: Slack says {}", named(error))))
}

impl Pending {
    /// What the browser opens, and what waits for it to come back.
    fn new(
        mut allow: Url,
        listener: TcpListener,
        registration: Registration,
        redirect: String,
        issuer: String,
        needs_issuer: bool,
        apart: bool,
    ) -> Result<(Visit, Self)> {
        let (state, verifier) = (random()?, random()?);
        let challenge = URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()));
        allow.query_pairs_mut().extend_pairs([
            ("client_id", registration.client.as_str()),
            ("response_type", "code"),
            ("redirect_uri", &redirect),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
            ("state", &state),
        ]);
        let me = Self { listener, registration, redirect, state, verifier, issuer, needs_issuer, apart };
        Ok((Visit(allow.into()), me))
    }

    pub async fn finish(self) -> Result<Grant> {
        let code = timeout(Duration::from_secs(300), self.returned()).await.map_err(|_| TIMED_OUT)??;
        drop(self.listener);
        let form = [
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &self.redirect),
            ("code_verifier", &self.verifier),
        ];
        let token =
            self.registration.exchange(&form).await?.ok_or("The service did not accept the sign-in. Start again.")?;
        self.registration.grant(token, None)
    }

    async fn returned(&self) -> Result<String> {
        let addr = self.redirect.trim_start_matches("http://").trim_end_matches('/');
        loop {
            let (mut stream, _) = self.listener.accept().await.map_err(|_| CLOSED)?;
            let query = timeout(Duration::from_secs(3), query(&mut stream, addr)).await.ok().flatten();
            let code = query.as_deref().and_then(|query| self.code(query));
            let (status, words) = match &code {
                Some(Ok(_)) => ("200 OK", "Return to Nova to finish signing in."),
                Some(Err(why)) => ("400 Bad Request", why.says),
                None => ("400 Bad Request", "This is not the sign-in Nova started."),
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{words}",
                words.len()
            );
            _ = stream.write_all(response.as_bytes()).await;
            // Browser prefetch, a favicon, or a return for another attempt must not end this one.
            if let Some(code) = code {
                return code;
            }
        }
    }

    fn code(&self, query: &str) -> Option<Result<String>> {
        let mut fields = std::collections::HashMap::new();
        for (name, value) in form_urlencoded::parse(query.as_bytes()) {
            if fields.insert(name, value).is_some() {
                return None;
            }
        }
        if fields.get("state")? != &self.state {
            return None;
        }
        match fields.get("iss") {
            Some(issuer) if issuer != &self.issuer => {
                return Some(Err(at(DIFFERENT, format!("{BACK}: another issuer"))));
            }
            None if self.needs_issuer => return Some(Err(at(DIFFERENT, format!("{BACK}: no issuer")))),
            _ => {}
        }
        if let Some(error) = fields.get("error") {
            let says = if error == "access_denied" {
                "You did not allow Nova to connect."
            } else {
                "Sign-in did not finish. Try again."
            };
            return Some(Err(at(says, format!("{BACK}: {}", named(error)))));
        }
        Some(
            fields
                .remove("code")
                .filter(|c| !c.is_empty())
                .map(|c| c.into_owned())
                .ok_or_else(|| at(INVALID, format!("{BACK}: no code"))),
        )
    }
}

async fn query(stream: &mut TcpStream, addr: &str) -> Option<String> {
    let mut bytes = [0; 16384];
    let mut used = 0;
    while !bytes[..used].windows(4).any(|s| s == b"\r\n\r\n") {
        let n = stream.read(&mut bytes[used..]).await.ok()?;
        if n == 0 {
            return None;
        }
        used += n;
    }
    let mut lines = std::str::from_utf8(&bytes[..used]).ok()?.lines();
    let query = lines.next()?.strip_prefix("GET /?")?.strip_suffix(" HTTP/1.1")?;
    let mut hosts = lines
        .take_while(|s| !s.is_empty())
        .filter_map(|s| s.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.trim());
    (hosts.next()? == addr && hosts.next().is_none()).then(|| query.into())
}

/// A single entry in the system credential store. Never part of a server row.
#[derive(Serialize, Deserialize)]
pub struct Grant {
    registration: Registration,
    access: Access,
    refresh: Option<String>,
    until: Option<u64>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

impl Registration {
    async fn exchange(&self, grant: &[(&str, &str)]) -> Result<Option<Value>> {
        let pages = Pages::new(&self.service)?;
        let resource = Some(("resource", &*self.resource)).filter(|it| !it.1.is_empty());
        let form = form_urlencoded::Serializer::new(String::new())
            .extend_pairs(grant)
            .extend_pairs(resource)
            .append_pair("client_id", &self.client)
            .finish();
        let reply = client::sent(
            pages
                .http
                .post(pages.url(&self.token, "token_endpoint")?)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(form),
        )
        .await
        .map_err(|_| at(AWAY, format!("{CODE}: no answer")))?;
        let status = reply.status();
        if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
            return Err(at(AWAY, format!("{CODE}: status {}", status.as_u16())));
        }
        let token = page(reply, CODE).await?;
        if status.is_success() {
            return if is_slack(&self.service) { of_slack(token) } else { Ok(Some(token)) };
        }
        if matches!(token["error"].as_str(), Some("invalid_grant" | "invalid_client" | "unauthorized_client")) {
            return Ok(None);
        }
        let step =
            format!("{CODE}: status {}, {}", status.as_u16(), named(token["error"].as_str().unwrap_or_default()));
        Err(at(UNFINISHED, step))
    }

    fn grant(self, token: Value, previous: Option<String>) -> Result<Grant> {
        let kind = field(&token, "token_type", CODE)?;
        // Slack calls it by whose it is, and takes it as any other.
        if !kind.eq_ignore_ascii_case("bearer") && !(kind == "user" && is_slack(&self.service)) {
            return Err(at(INVALID, format!("{CODE}: token_type is not bearer")));
        }
        let bearer = field(&token, "access_token", CODE)?;
        // It goes into one line of a request, so nothing may end that. The standard names fewer signs, but Linear and all others
        // on Cloudflare's kit have colons in theirs.
        if !bearer.bytes().all(|ch| ch.is_ascii_graphic()) {
            return Err(at(INVALID, format!("{CODE}: signs in access_token that no request can carry")));
        }
        let access = Access { grant: Uuid::now_v7(), bearer: bearer.into() };
        let refresh = field(&token, "refresh_token", CODE).ok().map(String::from).or(previous);
        let until = token["expires_in"].as_u64().map(|secs| now().saturating_add(secs));
        Ok(Grant { registration: self, access, refresh, until })
    }
}

impl Grant {
    pub fn saved(value: &str, address: &str) -> Result<Self> {
        let grant: Self = serde_json::from_str(value).map_err(|_| NOT_SAVED)?;
        if grant.registration.service != address || grant.access.bearer.is_empty() {
            return Err(NOT_SAVED.into());
        }
        Ok(grant)
    }

    pub fn encode(&self) -> Result<String> {
        Ok(serde_json::to_string(self).map_err(|_| NOT_SAVED)?)
    }

    pub fn access(&self) -> Access {
        self.access.clone()
    }

    pub fn expired(&self) -> bool {
        self.until.is_some_and(|until| until <= now())
    }

    /// None means the person needs to come back. A temporary failure leaves the saved sign-in intact.
    pub async fn renew(self) -> Result<Option<Self>> {
        let Some(refresh) = self.refresh else { return Ok(None) };
        let form = [("grant_type", "refresh_token"), ("refresh_token", &refresh)];
        let Some(token) = self.registration.exchange(&form).await? else { return Ok(None) };
        self.registration.grant(token, Some(refresh)).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_links_need_a_public_service_or_the_same_loopback_port() {
        let Ok(public) = Pages::new("https://fruit.invalid/mcp") else { panic!("public") };
        assert!(public.url("https://allow.fruit.invalid/authorize", "it").is_ok());
        for address in [
            "http://fruit.invalid",
            "https://127.0.0.1",
            "https://[::1]",
            "http://127.0.0.1:3050",
            "https://10.0.0.1",
            "https://localhost.",
            "https://orchard.local.",
            "https://no@fruit.invalid",
            "https://fruit.invalid/path#fragment",
        ] {
            assert!(public.url(address, "it").is_err(), "{address}");
        }
        let Ok(local) = Pages::new("http://127.0.0.1:3050/mcp") else { panic!("local") };
        assert!(local.url("http://127.0.0.1:3050/sign-in", "it").is_ok());
        assert!(local.url("http://127.0.0.1:3051/sign-in", "it").is_err());
    }

    /// As the services said it on 23 December 2026, on their public pages.
    #[test]
    fn it_asks_to_read_where_that_is_a_right_of_its_own() {
        assert_eq!(only_reads("read write", &["read", "write", "openid"]), "read");
        assert_eq!(
            only_reads(
                "org:read project:write event:write dashboard:read dashboard:write",
                &["org:read", "event:write"]
            ),
            "org:read dashboard:read"
        );
        // Only the sign-in itself knows of the reading one.
        let offered = ["openid", "group.setup:read", "group.setup:write", "user:write"];
        assert_eq!(only_reads("openid group.setup:write user:write", &offered), "openid group.setup:read");
        // One right for all: then it is that one, and what Nova lets agents do there is Nova's own switch.
        for one in ["default", "mcp:connect", "mcp", "openid", ""] {
            assert_eq!(only_reads(one, &[]), one);
        }
        assert_eq!(only_reads("items:write", &["items:write"]), "items:write");
        // Microsoft and others write them large.
        let offered = ["Files.Read", "Files.ReadWrite", "Mail.Read"];
        assert_eq!(only_reads("Files.Read Files.ReadWrite offline_access", &offered), "Files.Read offline_access");
        assert_eq!(only_reads("Files.ReadWrite Mail.ReadWrite", &offered), "Files.Read Mail.Read");
        assert_eq!(only_reads("READ WRITE", &["READ", "WRITE"]), "READ");
    }

    #[test]
    fn sign_in_reads_one_bearer_challenge_with_a_quoted_comma() {
        let line = r#"Basic realm="garden", bEaReR realm="a, b", resource_metadata="https://fruit.invalid/m,a", scope="read list""#;
        let Ok(Some(ask)) = challenge(line) else { panic!("missing challenge") };
        assert_eq!(ask.page.as_deref(), Some("https://fruit.invalid/m,a"));
        assert_eq!(ask.scope.as_deref(), Some("read list"));
        assert!(challenge(r#"Bearer resource_metadata="a", resource_metadata="b""#).is_err());
        assert!(challenge(r#"Basic realm="orchard""#).is_ok_and(|c| c.is_none()));
    }

    /// One sentence stands for many causes, and the log says which. Nothing that the service sent stands in it.
    #[test]
    fn the_log_says_at_which_step_a_sign_in_ended_and_nothing_that_the_service_sent() {
        let grant = |token: Value| {
            let it = || String::from("https://fruit.invalid/token?key=apple");
            Registration { client: it(), resource: it(), service: it(), token: it() }.grant(token, None).err()
        };
        assert!(grant(json!({"token_type": "Bearer", "access_token": "me:grant:pear"})).is_none());
        let steps = [
            json!({"access_token": "pear"}),
            json!({"token_type": "pear", "access_token": "pear"}),
            json!({"token_type": "bearer", "code": "pear"}),
            json!({"token_type": "bearer", "access_token": "pear\nHost: x"}),
        ]
        .map(|token| grant(token).expect("it is refused"));
        assert!(steps.iter().all(|it| it.says == INVALID && !it.step.contains("pear") && !it.step.contains("apple")));
        assert_eq!(
            steps.map(|it| it.step),
            [
                "the exchange of the code: no token_type",
                "the exchange of the code: token_type is not bearer",
                "the exchange of the code: no access_token",
                "the exchange of the code: signs in access_token that no request can carry",
            ]
        );
        let Ok(pages) = Pages::new("https://fruit.invalid/mcp") else { panic!("public") };
        let step = pages.url("http://pear.invalid/allow?state=apple", "token_endpoint").unwrap_err().step;
        assert_eq!(step, "token_endpoint: an address that Nova does not go to");
        assert_eq!([named("access_denied"), named("Code pear:1")], ["access_denied", "another error"]);
    }
}
