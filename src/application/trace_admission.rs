//! CTR-STS-002/003. Pure pre-parse routing for NEW creations only.
//! Inputs come from trusted deployment, catalog, handoff verification and
//! reservation lookup, never from deserializing a request. This module neither
//! verifies signatures nor grants business authority. Existing roots require
//! their own durable mode check, including after a policy is switched off.

use crate::domain::{
    definition::owner_obligation::valid_digest,
    ids::{DefinitionVersionId, DomainId, PrincipalId},
};
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const CREATE: &str = "POST /internal/v1/workflow-instances";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Target<'a> {
    pub deployment: &'a str,
    pub tenant: &'a str,
    pub environment: &'a str,
    pub domain: DomainId,
    pub version_id: DefinitionVersionId,
    pub key: &'a str,
    pub version: i32,
    pub digest: Option<&'a str>,
}

fn exact(value: &str) -> bool {
    !value.is_empty()
        && !value.eq_ignore_ascii_case("latest")
        && !value.contains(['*', ',', '[', ']'])
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
}

impl Target<'_> {
    fn identified(self) -> bool {
        // Catalog keys are literal text under migration 0002. They have no
        // selector syntax and can legitimately contain spaces or commas.
        [self.deployment, self.tenant, self.environment]
            .into_iter()
            .all(exact)
            && (1..=128).contains(&self.key.chars().count())
            && !self.domain.as_uuid().is_nil()
            && !self.version_id.as_uuid().is_nil()
            && self.version > 0
    }

    // A changed digest or inconsistent lookup for the same immutable ID
    // or the same domain/key/version tuple is drift, never a native escape.
    fn disjoint(self, selected: Self) -> bool {
        self.identified()
            && self.deployment == selected.deployment
            && self.tenant == selected.tenant
            && self.environment == selected.environment
            && self.version_id != selected.version_id
            && (self.domain, self.key, self.version)
                != (selected.domain, selected.key, selected.version)
    }
}

/// Native request commitment from the trusted ingress verifier. The caller
/// supplies the already verified canonical signed packet and authenticated
/// identity. Never retain the native idempotency key or any credential here.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct NativeBinding<'a> {
    principal: PrincipalId,
    client_id: &'a str,
    handoff_hash: [u8; 32],
    input_hash: [u8; 32],
    binding_hash: [u8; 32],
}

impl<'a> NativeBinding<'a> {
    /// The isolated host has a separate pre-authorized control descriptor.
    /// Only its digests, never a native key, cross that boundary.
    #[cfg(feature = "wti-isolated")]
    pub(crate) fn isolated_commitment(
        principal: PrincipalId,
        client_id: &'a str,
        packet: &str,
        input: &str,
        binding: &str,
    ) -> Option<Self> {
        if principal.as_uuid().is_nil()
            || client_id.trim().is_empty()
            || ![packet, input, binding].into_iter().all(valid_digest)
        {
            return None;
        }
        Some(Self {
            principal,
            client_id,
            handoff_hash: hex::decode(packet).ok()?.try_into().ok()?,
            input_hash: hex::decode(input).ok()?.try_into().ok()?,
            binding_hash: hex::decode(binding).ok()?.try_into().ok()?,
        })
    }

    pub(crate) fn capture(
        principal: PrincipalId,
        client_id: &'a str,
        packet: &[u8],
        input: &[u8],
        key: &str,
        content_type: &str,
    ) -> Option<Self> {
        if principal.as_uuid().is_nil()
            || client_id.trim().is_empty()
            || packet.is_empty()
            || input.is_empty()
            || !(1..=128).contains(&key.len())
            || !key.bytes().all(|b| (0x21..=0x7e).contains(&b))
            || content_type != "application/json"
        {
            return None;
        }
        let handoff_hash: [u8; 32] = Sha256::digest(packet).into();
        let input_hash: [u8; 32] = Sha256::digest(input).into();
        // Same seven-string tuple as wti/ingress.rs and wti/retry.rs.
        // String tuples have identical compact JSON and WTI canonical bytes.
        // Stream into the hasher, avoiding any stored copy of the raw key.
        let mut hash = Sha256::new();
        serde_json::to_writer(
            &mut hash,
            &(
                hex::encode(handoff_hash),
                hex::encode(input_hash),
                principal,
                client_id,
                CREATE,
                key,
                content_type,
            ),
        )
        .ok()?;
        Some(Self {
            principal,
            client_id,
            handoff_hash,
            input_hash,
            binding_hash: hash.finalize().into(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pin<'a> {
    pub approved: NativeBinding<'a>,
    pub target: Target<'a>,
    pub policy_epoch: u64,
    pub writer_epoch: u64,
    pub writer: &'a str,
    pub sender: &'a str,
    pub recipient: &'a str,
    pub purpose: &'a str,
    pub intent: &'a str,
    pub launch: Uuid,
    pub input_digest: &'a str,
    pub deadline: DateTime<Utc>,
}

impl Pin<'_> {
    fn valid(self) -> bool {
        self.target.identified()
            && exact(self.target.key)
            && self.target.digest.is_some_and(valid_digest)
            && self.policy_epoch > 0
            && self.writer_epoch > 0
            && exact(self.writer)
            && self.sender == "core"
            && self.recipient == "svc"
            && exact(self.purpose)
            && exact(self.intent)
            && !self.launch.is_nil()
            && hex::encode(self.approved.input_hash) == self.input_digest
    }
}

#[derive(Default)]
pub(crate) enum Policy<'a> {
    /// Authoritatively empty configuration. Never use as an error fallback.
    #[default]
    Off,
    Unknown,
    Single(&'a Pin<'a>),
}

/// Normalized facts only after independent signature, lineage, actor, route,
/// and exact payload verification. Recheck the byte digest at this boundary.
/// Preserve complete identity and exact authorized bytes for replay equality.
/// Never log or serialize this value.
#[derive(PartialEq, Eq)]
pub(crate) struct VerifiedCreate<'a> {
    pub observed: NativeBinding<'a>,
    pub binding: Pin<'a>,
    pub route: &'a str,
    pub valid_from: DateTime<Utc>,
    pub valid_until: DateTime<Utc>,
    pub signed_envelope: &'a [u8],
    pub input: &'a [u8],
}

pub(crate) enum Ingress<'a> {
    Ordinary,
    /// Includes denied, missing, malformed or unverifiable protected claims.
    Unverified,
    Verified(&'a VerifiedCreate<'a>),
}

/// Independently verified, current scoped authorization and fenced writer.
/// Absence, expiry, denial or incomplete inventory must never synthesize Current.
pub(crate) enum Authority<'a> {
    /// Only for ordinary traffic without any request for protection.
    NotRequested,
    Unknown,
    Denied,
    Current(&'a Pin<'a>),
}

/// Lookup the matched policy slot plus any previous intent/launch binding.
/// Unrelated traffic does not share that slot. Unknown
/// business outcomes retain the occupied slot. Unavailable lookup is not free.
pub(crate) enum Reservation<'a> {
    Clear,
    Occupied(&'a VerifiedCreate<'a>),
    Unknown,
}

#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub(crate) enum Decision {
    ContinueNativeChecks,
    /// Requires independent durable CAS and in-transaction revalidation.
    RequireReservation,
    ReconcileOnly,
    Conflict,
    Stop,
}

pub(crate) fn decide(
    policy: Policy<'_>,
    target: Option<Target<'_>>,
    ingress: Ingress<'_>,
    authority: Authority<'_>,
    reservation: Reservation<'_>,
    now: DateTime<Utc>,
) -> Decision {
    use Decision::*;
    let ordinary = matches!(ingress, Ingress::Ordinary)
        && matches!(authority, Authority::NotRequested)
        && matches!(reservation, Reservation::Clear);
    let pin = match policy {
        Policy::Off if ordinary => return ContinueNativeChecks,
        Policy::Single(pin) if pin.valid() => pin,
        _ => return Stop,
    };
    let Some(actual) = target else { return Stop };
    if ordinary && actual.disjoint(pin.target) {
        return ContinueNativeChecks;
    }
    let Ingress::Verified(proof) = ingress else {
        return Stop;
    };
    if !matches!(authority, Authority::Current(bound) if bound == pin)
        || actual != pin.target
        || proof.route != CREATE
        || now >= pin.deadline
        || now < proof.valid_from
        || now >= proof.valid_until
        || proof.signed_envelope.is_empty()
        || proof.input.is_empty()
        || <[u8; 32]>::from(Sha256::digest(proof.input)) != proof.observed.input_hash
        || <[u8; 32]>::from(Sha256::digest(proof.signed_envelope)) != proof.observed.handoff_hash
    {
        return Stop;
    }
    match reservation {
        Reservation::Occupied(previous) if previous != proof => Conflict,
        _ if proof.binding != *pin || proof.observed != pin.approved => Stop,
        Reservation::Clear => RequireReservation,
        Reservation::Occupied(_) => ReconcileOnly,
        Reservation::Unknown => Stop,
    }
}

#[cfg(test)]
mod tests;
