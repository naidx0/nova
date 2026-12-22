//! What the browser page calls. The page keeps the device key and the host's address; this holds one connection.
use crate::ticket::{address, hex, unhex};
use crate::wire::{read, write, Hello, TO_CLIENT, TO_HOST, VERSION};
use crate::{client, dial, Ticket, UNREACHABLE};
use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId, SecretKey};
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

fn err(e: impl ToString) -> JsError {
    JsError::new(&e.to_string())
}

/// A new device key, as hex. The page stores it; it never leaves the device.
#[wasm_bindgen]
pub fn device_key() -> Result<String, JsError> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(err)?;
    Ok(hex(&b))
}

/// A scanned code as `{host, relay, secret}`.
#[wasm_bindgen]
pub fn read_code(code: &str) -> Result<String, JsError> {
    let t: Ticket = code.parse().map_err(|e: String| err(e))?;
    Ok(serde_json::json!({
        "host": hex(t.host.as_bytes()),
        "relay": t.relay.map(|r| r.to_string()),
        "secret": hex(&t.secret),
    })
    .to_string())
}

#[wasm_bindgen]
pub struct Remote {
    // Each half is taken for the length of one await, so a send never waits for a receive.
    send: Rc<RefCell<Option<SendStream>>>,
    recv: Rc<RefCell<Option<RecvStream>>>,
    conn: Connection,
    ep: Endpoint,
    welcome: String,
    digits: Option<String>,
}

#[wasm_bindgen]
impl Remote {
    pub async fn connect(
        key: String,
        host: String,
        relay: Option<String>,
        name: String,
        secret: Option<String>,
    ) -> Result<Remote, JsError> {
        let key = unhex::<32>(&key).ok_or_else(|| err("This device's key is damaged."))?;
        let host = unhex::<32>(&host)
            .and_then(|b| EndpointId::from_bytes(&b).ok())
            .ok_or_else(|| err("That computer's address is damaged."))?;
        let relay = relay.and_then(|r| r.parse().ok());
        let ep = client(SecretKey::from_bytes(&key))
            .bind()
            .await
            .map_err(err)?;
        let hello = Hello {
            v: VERSION,
            name,
            pair: secret,
            ..Hello::default()
        };
        match dial(&ep, address(host, relay), &hello).await {
            Ok(link) => Ok(Remote {
                digits: link.digits,
                welcome: serde_json::to_string(&link.welcome).map_err(err)?,
                send: Rc::new(RefCell::new(Some(link.send))),
                recv: Rc::new(RefCell::new(Some(link.recv))),
                conn: link.conn,
                ep,
            }),
            Err(why) => {
                let relay_down = why == UNREACHABLE && ep.addr().relay_urls().next().is_none();
                ep.close().await;
                if relay_down {
                    return Err(err("relay unavailable"));
                }
                // The page keeps trying a computer that is away, and stops at one that said no.
                Err(err(if why == UNREACHABLE {
                    why
                } else {
                    format!("refused: {why}")
                }))
            }
        }
    }

    #[wasm_bindgen(getter)]
    pub fn welcome(&self) -> String {
        self.welcome.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn digits(&self) -> Option<String> {
        self.digits.clone()
    }

    pub async fn finish(&self) -> Result<String, JsError> {
        let mut r = self
            .recv
            .borrow_mut()
            .take()
            .ok_or_else(|| err("A read is under way."))?;
        let welcome = crate::finish(&mut r, crate::wire::Role::Phone)
            .await
            .map_err(|why| {
                if why == UNREACHABLE {
                    err(why)
                } else {
                    err(format!("refused: {why}"))
                }
            })?;
        *self.recv.borrow_mut() = Some(r);
        serde_json::to_string(&welcome).map_err(err)
    }

    /// Send one frame. The page sends one at a time.
    pub async fn send(&self, text: String) -> Result<(), JsError> {
        if text.len() > TO_HOST {
            return Err(err("That message is too long to send."));
        }
        let mut s = self
            .send
            .borrow_mut()
            .take()
            .ok_or_else(|| err("A send is under way."))?;
        let r = write(&mut s, text.as_bytes()).await;
        *self.send.borrow_mut() = Some(s);
        r.map_err(err)
    }

    /// The next frame, or `undefined` once the computer closed the connection.
    pub async fn next(&self) -> Result<Option<String>, JsError> {
        let mut r = self
            .recv
            .borrow_mut()
            .take()
            .ok_or_else(|| err("A read is under way."))?;
        let got = read(&mut r, TO_CLIENT).await;
        *self.recv.borrow_mut() = Some(r);
        got.map_err(err)?
            .map(|b| String::from_utf8(b).map_err(err))
            .transpose()
    }

    /// The person cancelled before this link was used: a computer that allowed it forgets this device.
    pub async fn cancel(&self) {
        self.conn
            .close(VarInt::from_u32(crate::CANCELLED), b"cancelled");
        self.ep.close().await;
    }

    /// End the connection. A read under way ends with it, so this must not need the object to itself.
    pub async fn close(&self) {
        self.conn.close(VarInt::from_u32(0), b"done");
        self.ep.close().await;
    }
}
