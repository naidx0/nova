//! The socket as messages. One task always reads, so a slow moment here never makes the engine drop this window.
use crate::engine::Socket;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::Message;

/// A reply longer than this is read on another thread, and what follows it does not wait.
const LONG: usize = 64 << 10;
/// The engine was full and ran nothing: the call may be sent again.
const BUSY: i64 = -32001;

#[derive(Debug, PartialEq)]
pub enum Heard {
    Reply {
        id: u64,
        result: Result<Value, Fault>,
    },
    Event {
        topic: String,
        payload: Value,
    },
}

#[derive(Debug, PartialEq)]
pub struct Fault {
    pub busy: bool,
    pub why: String,
}

/// `heard` ends when the connection does. Dropping this closes it.
pub struct Wire {
    pub say: UnboundedSender<String>,
    pub heard: UnboundedReceiver<Heard>,
}

impl Wire {
    pub fn new(socket: Socket) -> Wire {
        let (mut sink, mut stream) = socket.split();
        let (say, mut said) = unbounded_channel::<String>();
        let (tx, heard) = unbounded_channel();
        let reader = tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                let Message::Text(text) = message else {
                    continue;
                };
                // Events keep their order, whatever their size.
                if text.len() > LONG && text.starts_with(r#"{"jsonrpc":"2.0","id""#) {
                    let tx = tx.clone();
                    tokio::task::spawn_blocking(move || tell(&tx, &text));
                } else {
                    tell(&tx, &text);
                }
            }
        });
        tokio::spawn(async move {
            while let Some(text) = said.recv().await {
                if sink.send(Message::text(text)).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
            reader.abort();
        });
        Wire { say, heard }
    }
}

fn tell(tx: &UnboundedSender<Heard>, text: &str) {
    match parse(text) {
        Some(heard) => {
            let _ = tx.send(heard);
        }
        None => eprintln!(
            "nova-link: ignored a message of {} bytes it does not know",
            text.len()
        ),
    }
}

pub fn parse(text: &str) -> Option<Heard> {
    let mut message: Value = serde_json::from_str(text).ok()?;
    if message["method"] == "event" {
        let params = message.get_mut("params")?;
        return Some(Heard::Event {
            topic: params["topic"].as_str()?.to_owned(),
            payload: params["payload"].take(),
        });
    }
    let id = message["id"].as_u64()?;
    if let Some(error) = message.get("error") {
        let why = error["message"]
            .as_str()
            .unwrap_or("Nova could not do that.");
        return Some(Heard::Reply {
            id,
            result: Err(Fault {
                busy: error["code"] == BUSY,
                why: why.to_owned(),
            }),
        });
    }
    let result = Ok(message.get_mut("result")?.take());
    Some(Heard::Reply { id, result })
}

/// The result of the first call on a new socket. Events before it are for a window that has read nothing yet.
pub async fn first_reply(socket: &mut Socket) -> Option<Result<Value, Fault>> {
    loop {
        if let Message::Text(text) = socket.next().await?.ok()? {
            if let Some(Heard::Reply { result, .. }) = parse(&text) {
                return Some(result);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_message_is_read_or_ignored_whole() {
        let reply = |result| Some(Heard::Reply { id: 7, result });
        let fault = |busy, why: &str| {
            Err(Fault {
                busy,
                why: why.into(),
            })
        };
        let cases = [
            (
                r#"{"jsonrpc":"2.0","id":7,"result":[1]}"#,
                reply(Ok(json!([1]))),
            ),
            (
                r#"{"jsonrpc":"2.0","id":7,"result":null}"#,
                reply(Ok(Value::Null)),
            ),
            (
                r#"{"id":7,"error":{"code":-32001,"message":"Full"}}"#,
                reply(fault(true, "Full")),
            ),
            (
                r#"{"id":7,"error":{"code":-32000,"message":"No"}}"#,
                reply(fault(false, "No")),
            ),
            (
                r#"{"method":"event","params":{"topic":"a://b","payload":{"n":1}}}"#,
                Some(Heard::Event {
                    topic: "a://b".into(),
                    payload: json!({"n":1}),
                }),
            ),
            (r#"{"method":"event","params":{}}"#, None),
            (r#"{"method":"other","params":{"topic":"a"}}"#, None),
            (r#"{"id":null,"result":1}"#, None),
            (r#"{"id":7}"#, None),
            ("[]", None),
            ("not json", None),
        ];
        for (text, want) in cases {
            assert_eq!(parse(text), want, "{text}");
        }
    }
}
