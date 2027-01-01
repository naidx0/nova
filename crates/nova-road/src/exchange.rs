//! OPAQUE runs once, inside the authenticated QUIC connection. The digits never go on the wire.
use iroh::{EndpointId, endpoint::Connection};
use opaque_ke::{
    CipherSuite, ClientLogin, ClientLoginFinishParameters, CredentialResponse, Ristretto255, TripleDh, argon2::Argon2,
    errors::ProtocolError,
};
#[cfg(not(target_arch = "wasm32"))]
use opaque_ke::{
    ClientRegistration, CredentialFinalization, CredentialRequest, ServerLogin, ServerLoginParameters,
    ServerRegistration, ServerSetup,
};
#[cfg(not(target_arch = "wasm32"))]
use rand::RngExt;
use rand::{rand_core::UnwrapErr, rngs::SysRng};
use std::io;
use zeroize::Zeroizing;

pub(crate) type Handle = [u8; 16];
pub(crate) type Binding = Zeroizing<[u8; 32]>;

struct Suite;
impl CipherSuite for Suite {
    type OprfCs = Ristretto255;
    type KeyExchange = TripleDh<Ristretto255, sha2::Sha512>;
    type Ksf = Argon2<'static>;
}

/// Why two devices did not come together, as far as this side can know it. Whether the other one sleeps, is off or has no
/// internet nobody can tell from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Unpaired {
    /// This side finds out by itself, before it tells the other one anything that it could use.
    Digits,
    /// The link was used, is too old, was taken back, or had three wrong tries.
    Spent,
    /// Nobody answers there.
    Silent,
    /// Nothing goes out from here.
    Offline,
    /// Nobody shows these words now.
    Words,
}

impl std::fmt::Display for Unpaired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Digits => "These are not the right digits",
            Self::Spent => "This link works no more. Ask for a new one",
            Self::Silent => "The other computer does not answer",
            Self::Offline => "This computer has no internet",
            Self::Words => "No computer shows these words now",
        })
    }
}

impl std::error::Error for Unpaired {}

impl Unpaired {
    pub fn of(error: &io::Error) -> Option<Self> {
        error.get_ref()?.downcast_ref().copied()
    }
}

impl From<Unpaired> for io::Error {
    fn from(why: Unpaired) -> Self {
        let kind = match why {
            Unpaired::Digits | Unpaired::Spent => io::ErrorKind::PermissionDenied,
            Unpaired::Silent | Unpaired::Offline | Unpaired::Words => io::ErrorKind::TimedOut,
        };
        Self::new(kind, why)
    }
}

pub(crate) fn refused<E>(_: E) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "Nova could not pair these devices.")
}

/// The exporter is unique to this TLS connection, even between the same two devices.
pub(crate) fn binding(peer: &Connection, host: EndpointId, window: EndpointId, id: Handle) -> io::Result<Binding> {
    let mut both = [0u8; 80];
    both[..32].copy_from_slice(host.as_bytes());
    both[32..64].copy_from_slice(window.as_bytes());
    both[64..].copy_from_slice(&id);
    let mut context = Binding::default();
    peer.export_keying_material(&mut *context, b"EXPORTER-Nova-pair-v1", &both).map_err(refused)?;
    Ok(context)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Verifier {
    pub id: Handle,
    setup: ServerSetup<Suite>,
    record: ServerRegistration<Suite>,
}

pub(crate) struct Client(ClientLogin<Suite>);
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Reply(ServerLogin<Suite>);

#[cfg(not(target_arch = "wasm32"))]
impl Verifier {
    pub fn register() -> io::Result<(Self, Zeroizing<[u8; 6]>)> {
        let mut rng = UnwrapErr(SysRng);
        let id: Handle = rng.random();
        let mut digits = Zeroizing::new([0u8; 6]);
        for byte in &mut *digits {
            *byte = rng.random_range(b'0'..=b'9');
        }
        let setup = ServerSetup::<Suite>::new(&mut rng);
        let request = ClientRegistration::<Suite>::start(&mut rng, &digits[..]).map_err(refused)?;
        let response = ServerRegistration::start(&setup, request.message, &id).map_err(refused)?;
        let finish =
            request.state.finish(&mut rng, &digits[..], response.message, Default::default()).map_err(refused)?;
        let record = ServerRegistration::finish(finish.message);
        Ok((Self { id, setup, record }, digits))
    }

    pub fn respond(&self, bytes: &[u8], context: &Binding) -> io::Result<(Reply, Vec<u8>)> {
        let request = CredentialRequest::deserialize(bytes).map_err(refused)?;
        let params = ServerLoginParameters { context: Some(&context[..]), ..Default::default() };
        let answer = ServerLogin::start(
            &mut UnwrapErr(SysRng),
            &self.setup,
            Some(self.record.clone()),
            request,
            &self.id,
            params,
        )
        .map_err(refused)?;
        Ok((Reply(answer.state), answer.message.serialize().to_vec()))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Reply {
    pub fn verify(self, bytes: &[u8], context: &Binding) -> io::Result<()> {
        let final_message = CredentialFinalization::deserialize(bytes).map_err(refused)?;
        let params = ServerLoginParameters { context: Some(&context[..]), ..Default::default() };
        self.0.finish(final_message, params).map_err(refused)?;
        Ok(())
    }
}

impl Client {
    pub fn start(digits: &[u8]) -> io::Result<(Self, Vec<u8>)> {
        if digits.len() != 6 || !digits.iter().all(u8::is_ascii_digit) {
            return Err(refused(()));
        }
        let request = ClientLogin::<Suite>::start(&mut UnwrapErr(SysRng), digits).map_err(refused)?;
        Ok((Self(request.state), request.message.serialize().to_vec()))
    }

    pub fn prove(self, digits: &[u8], bytes: &[u8], context: &Binding) -> io::Result<Vec<u8>> {
        let answer = CredentialResponse::deserialize(bytes).map_err(refused)?;
        let params = ClientLoginFinishParameters { context: Some(&context[..]), ..Default::default() };
        let proof = self.0.finish(&mut UnwrapErr(SysRng), digits, answer, params).map_err(|error| match error {
            ProtocolError::InvalidLoginError => io::Error::from(Unpaired::Digits),
            other => refused(other),
        })?;
        Ok(proof.message.serialize().to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_digits_belong_only_to_the_connection_that_proved_them() {
        let (host, digits) = Verifier::register().expect("register");
        assert!(digits.iter().all(u8::is_ascii_digit));
        let context = Zeroizing::new(UnwrapErr(SysRng).random());
        let (window, first) = Client::start(&digits[..]).expect("begin");
        let (pending, reply) = host.respond(&first, &context).expect("answer");
        let proof = window.prove(&digits[..], &reply, &context).expect("prove");
        pending.verify(&proof, &context).expect("finish");

        let (window, first) = Client::start(&digits[..]).expect("begin");
        let (_, reply) = host.respond(&first, &context).expect("answer");
        let other = Zeroizing::new(UnwrapErr(SysRng).random());
        assert!(window.prove(&digits[..], &reply, &other).is_err());

        let mut wrong = digits;
        wrong[0] = b'0' + (wrong[0] - b'0' + 1) % 10;
        let (window, first) = Client::start(&wrong[..]).expect("begin");
        let (_, reply) = host.respond(&first, &context).expect("answer");
        let error = window.prove(&wrong[..], &reply, &context).expect_err("wrong");
        assert_eq!(Unpaired::of(&error), Some(Unpaired::Digits));
        let (window, _) = Client::start(&wrong[..]).expect("begin");
        let error = window.prove(&wrong[..], &[1], &context).expect_err("no answer at all");
        assert_eq!(Unpaired::of(&error), None, "nobody has looked at the digits");
        assert!(Client::start(&[]).is_err());
        assert!(host.respond(&[], &context).is_err());
    }
}
