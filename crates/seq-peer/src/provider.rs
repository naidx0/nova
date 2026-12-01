//! Extension point for agents that live in a cloud subscription rather than on a member's machine (a GPT cloud
//! chat, a Grok bot): several people can drive the same agent at once, and its tools run on the vendor's side.
//!
//! Not built: there is no cloud now. The app ships [`NoRemoteProviders`], which refuses everything. A future
//! provider plugs in here and nowhere else, and must keep three rules:
//! - it bills the person whose subscription it is (`billed_to`), never the person typing;
//! - it attaches by that vendor's own supported client or API flow, started by that person; no token is read,
//!   copied or sent by Sequence;
//! - whether other members may drive it is that person's decision, per chat (see the plan's open decisions).
use crate::prompt::PeerPrompt;
use sequence_core::AgentEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RemoteCaps {
    /// Several people can prompt one conversation at the same time.
    pub multi_driver: bool,
    /// Output arrives as deltas, not only whole messages.
    pub streaming: bool,
    /// Tools run on the vendor's side, so no local approval sees them.
    pub tools_run_remotely: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteThread {
    pub provider: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// No provider of that kind is set up on this machine.
    NotConfigured,
    Unsupported(String),
    /// The subscription's owner has not allowed this.
    Denied(String),
}

pub trait RemoteAgentProvider: Send {
    /// Stable id ("gpt-cloud", "grok-bot").
    fn id(&self) -> &str;
    fn caps(&self) -> RemoteCaps;
    /// The member id of the person who pays.
    fn billed_to(&self) -> &str;
    fn open(&mut self, chat_id: &str) -> Result<RemoteThread, ProviderError>;
    fn prompt(&mut self, thread: &RemoteThread, prompt: &PeerPrompt) -> Result<(), ProviderError>;
    /// Events since the last poll, in order.
    fn poll(&mut self, thread: &RemoteThread) -> Vec<AgentEvent>;
    fn close(&mut self, thread: RemoteThread);
}

/// What the app uses until a cloud provider exists: refuses to open anything.
#[derive(Debug, Default)]
pub struct NoRemoteProviders;

impl RemoteAgentProvider for NoRemoteProviders {
    fn id(&self) -> &str {
        "none"
    }
    fn caps(&self) -> RemoteCaps {
        RemoteCaps::default()
    }
    fn billed_to(&self) -> &str {
        ""
    }
    fn open(&mut self, _chat_id: &str) -> Result<RemoteThread, ProviderError> {
        Err(ProviderError::NotConfigured)
    }
    fn prompt(&mut self, _: &RemoteThread, _: &PeerPrompt) -> Result<(), ProviderError> {
        Err(ProviderError::NotConfigured)
    }
    fn poll(&mut self, _: &RemoteThread) -> Vec<AgentEvent> {
        vec![]
    }
    fn close(&mut self, _: RemoteThread) {}
}

/// A remote provider may only be used when its payer is the person asking for it, or that payer has said
/// others may drive it. Fails closed on an empty payer.
pub fn may_drive(
    provider: &dyn RemoteAgentProvider,
    person: &str,
    payer_allows_others: bool,
) -> bool {
    let payer = provider.billed_to();
    !payer.is_empty() && (payer == person || payer_allows_others)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_provider_refuses_everything() {
        let mut p = NoRemoteProviders;
        assert_eq!(p.open("c1"), Err(ProviderError::NotConfigured));
        let t = RemoteThread {
            provider: "none".into(),
            id: "x".into(),
        };
        assert!(p.poll(&t).is_empty());
        assert!(!may_drive(&p, "alex", true));
    }

    struct Fake;
    impl RemoteAgentProvider for Fake {
        fn id(&self) -> &str {
            "fake"
        }
        fn caps(&self) -> RemoteCaps {
            RemoteCaps {
                multi_driver: true,
                ..RemoteCaps::default()
            }
        }
        fn billed_to(&self) -> &str {
            "alex"
        }
        fn open(&mut self, chat_id: &str) -> Result<RemoteThread, ProviderError> {
            Ok(RemoteThread {
                provider: "fake".into(),
                id: chat_id.into(),
            })
        }
        fn prompt(&mut self, _: &RemoteThread, _: &PeerPrompt) -> Result<(), ProviderError> {
            Ok(())
        }
        fn poll(&mut self, _: &RemoteThread) -> Vec<AgentEvent> {
            vec![]
        }
        fn close(&mut self, _: RemoteThread) {}
    }

    #[test]
    fn only_the_payer_drives_unless_the_payer_allows_others() {
        assert!(may_drive(&Fake, "alex", false));
        assert!(!may_drive(&Fake, "ana", false));
        assert!(may_drive(&Fake, "ana", true));
        assert!(Fake.caps().multi_driver);
    }
}
