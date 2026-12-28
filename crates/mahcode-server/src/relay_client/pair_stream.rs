//! The pair-purpose stream: pairing request, approval wait, device creation
//! (design §7.4).

use tokio::sync::oneshot;

use super::pairing::{Decision, PairState};
use super::session::{Channel, Incoming, StreamCtx, next_message};
use crate::byte_queue::ByteReceiver;
use crate::db::RelayDeviceRecord;
use crate::relay_proto::control::Control;
use crate::relay_proto::ids::{constant_time_eq, new_secret, new_short_id, sha256_hex, unix_now};
use crate::relay_proto::inner::Inner;
use crate::relay_proto::noise::{fingerprint, sas};
use crate::relay_proto::pairing::{PLATFORMS, sanitize_device_name};

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

async fn recv_message(channel: &mut Channel, rx: &mut ByteReceiver<Vec<u8>>) -> Option<Inner> {
    loop {
        let ciphertext = next_message(rx).await?;
        match channel.receive(&ciphertext).ok()? {
            Incoming::Message(message) => return Some(message),
            Incoming::Partial => {}
            Incoming::Malformed => return None,
        }
    }
}

fn result(status: &str) -> Inner {
    Inner::PairResult {
        status: status.into(),
        device_id: None,
        client_token: None,
        machine_id: None,
        machine_name: None,
    }
}

/// Serve a pair-purpose stream after the handshake.
pub(crate) async fn run_pair_stream(
    ctx: StreamCtx,
    mut channel: Channel,
    mut rx: ByteReceiver<Vec<u8>>,
    pairing_id: String,
    remote: [u8; 32],
    hash: [u8; 32],
) {
    let handle = ctx.handle.clone();
    let request = tokio::time::timeout(REQUEST_TIMEOUT, recv_message(&mut channel, &mut rx)).await;
    let Ok(Some(Inner::PairRequest {
        v: 1,
        code,
        device_name,
        platform,
    })) = request
    else {
        return ctx.close(4400, "bad_pair_request");
    };
    let name = sanitize_device_name(&device_name);
    let fp = fingerprint(&remote);
    let (tx, decision) = oneshot::channel();
    let admitted = handle.inner.pairings.update(&pairing_id, |p| {
        if p.state == PairState::Expired || p.expires_at <= unix_now() {
            return Err("expired");
        }
        if p.state != PairState::Waiting {
            return Err("busy");
        }
        if !constant_time_eq(p.code.as_bytes(), code.as_bytes()) {
            return Err("bad_code");
        }
        if !PLATFORMS.contains(&platform.as_str()) {
            return Err("error");
        }
        p.state = PairState::PendingApproval;
        p.device = Some((name.clone(), platform.clone(), fp.clone()));
        p.sas = Some(sas(&hash));
        p.decision = Some(tx);
        Ok(())
    });
    if let Err(status) = admitted.unwrap_or(Err("expired")) {
        let _ = channel.send(&ctx, &result(status)).await;
        return ctx.close(1000, status);
    }
    tracing::info!(%pairing_id, device = %name, %platform, fingerprint = %fp, "relay: pairing request awaiting approval");
    let status = Inner::PairStatus {
        status: "waiting_approval".into(),
    };
    if channel.send(&ctx, &status).await.is_err() {
        return ctx.close(4400, "encrypt_failed");
    }
    let outcome = tokio::select! {
        decision = decision => decision.ok(),
        () = drain_until_closed(&mut rx) => None,
    };
    match outcome {
        Some(Decision::Approve) => {
            approve(&ctx, &mut channel, &pairing_id, remote, name, platform).await
        }
        Some(Decision::Reject) => {
            let _ = channel.send(&ctx, &result("rejected")).await;
            ctx.close(1000, "rejected");
            handle
                .finish_pairing(&pairing_id, PairState::Rejected, None)
                .await;
        }
        Some(Decision::Expire) => {
            let _ = channel.send(&ctx, &result("expired")).await;
            ctx.close(1000, "expired");
        }
        None => {
            handle
                .finish_pairing(&pairing_id, PairState::Failed, None)
                .await
        }
    }
}

async fn drain_until_closed(rx: &mut ByteReceiver<Vec<u8>>) {
    while next_message(rx).await.is_some() {}
}

async fn approve(
    ctx: &StreamCtx,
    channel: &mut Channel,
    pairing_id: &str,
    remote: [u8; 32],
    name: String,
    platform: String,
) {
    let handle = &ctx.handle;
    let Some(runtime) = handle.runtime() else {
        return;
    };
    if let Err(status) = handle.check_pairing_active(pairing_id) {
        let _ = channel.send(ctx, &result(status)).await;
        ctx.close(1000, status);
        return;
    }
    let file = runtime.files.state();
    let (token_id, device_id, token) = (new_short_id(), new_short_id(), new_secret());
    let (tid, hash, label) = (token_id.clone(), sha256_hex(&token), name.clone());
    let added = ctx
        .link
        .request(|req| Control::AddClientToken {
            req,
            token_id: tid,
            token_hash: hash,
            label,
        })
        .await;
    let record = RelayDeviceRecord {
        id: device_id.clone(),
        name: name.clone(),
        platform,
        public_key: remote.to_vec(),
        token_id: token_id.clone(),
        created_at: chrono::Utc::now().to_rfc3339(),
        last_seen_at: None,
    };
    let committed = if added.is_ok() {
        handle.commit_approved_device(pairing_id, &runtime.db, &record)
    } else {
        Err("error")
    };
    if let Err(status) = committed {
        if added.is_ok() {
            let _ = ctx
                .link
                .request(|req| Control::RevokeClientToken { req, token_id })
                .await;
        }
        let _ = channel.send(ctx, &result(status)).await;
        ctx.close(1000, status);
        handle
            .finish_pairing(pairing_id, PairState::Failed, None)
            .await;
        return;
    }
    tracing::info!(%device_id, device = %name, fingerprint = %fingerprint(&remote), "relay: device paired");
    let message = Inner::PairResult {
        status: "approved".into(),
        device_id: Some(device_id),
        client_token: Some(token),
        machine_id: file.as_ref().map(|f| f.machine_id.clone()),
        machine_name: file.map(|f| f.machine_name),
    };
    let _ = channel.send(ctx, &message).await;
    ctx.close(1000, "approved");
    handle
        .finish_pairing(pairing_id, PairState::Approved, None)
        .await;
}
