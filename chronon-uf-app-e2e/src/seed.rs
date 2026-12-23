//! Harness-only seed endpoint for Playwright.

use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;

use crate::e2e_valence::e2e_fixtures;
use crate::gate_demos::{write_e2e_auth_kind, E2eAuthKind};

#[derive(Debug, Deserialize)]
pub struct SeedRequest {
    /// `anonymous` | `admin` | `outsider` | `unverified` | `member` | `kenji` | `ada` | `ines`
    #[serde(default = "default_auth")]
    pub auth: String,
}

fn default_auth() -> String {
    E2eAuthKind::Anonymous.as_str().to_string()
}

pub async fn seed_data(
    session: tower_sessions::Session,
    Json(body): Json<SeedRequest>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let kind = E2eAuthKind::parse(&body.auth);

    // A test that timed out can leave these switched on; every seed starts with the coordinator up.
    crate::e2e_valence::set_fail_coordinator(false);
    crate::e2e_valence::set_hold_runs(false);
    write_e2e_auth_kind(&session, kind)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    // Lab seam: skip lepton-auth Backend for job CRUD server fns.
    match kind {
        E2eAuthKind::Anonymous => chronon_app::e2e_lab::set_email_verified_override(None),
        E2eAuthKind::Admin
        | E2eAuthKind::Outsider
        | E2eAuthKind::Member
        | E2eAuthKind::Kenji
        | E2eAuthKind::Ada
        | E2eAuthKind::Ines => {
            chronon_app::e2e_lab::set_email_verified_override(Some(true));
        }
        E2eAuthKind::Unverified => {
            chronon_app::e2e_lab::set_email_verified_override(Some(false));
        }
    }

    let fixtures = e2e_fixtures();
    Ok(Json(serde_json::json!({
        "ok": true,
        "auth": kind.as_str(),
        "fixtures": {
            "script_name": fixtures.script_name,
            "job_id": fixtures.job_id,
            "job_name": fixtures.job_name,
            "run_id": fixtures.run_id,
            "purge_job_id": fixtures.purge_job_id,
            "purge_job_name": fixtures.purge_job_name,
            "purge_run_id": fixtures.purge_run_id,
            "params_job_id": fixtures.params_job_id,
            "params_job_name": fixtures.params_job_name,
            "access_job_id": fixtures.access_job_id,
            "access_job_name": fixtures.access_job_name,
            "request_job_id": fixtures.request_job_id,
            "request_job_name": fixtures.request_job_name,
            "refused_job_id": fixtures.refused_job_id,
            "refused_job_name": fixtures.refused_job_name,
            "ops_purge_job_id": fixtures.ops_purge_job_id,
            "ops_purge_job_name": fixtures.ops_purge_job_name,
            "thumbnails_job_id": fixtures.thumbnails_job_id,
            "thumbnails_job_name": fixtures.thumbnails_job_name,
            "rerun_job_id": fixtures.rerun_job_id,
            "rerun_job_name": fixtures.rerun_job_name,
            "rerun_run_id": fixtures.rerun_run_id,
            "busy_job_id": fixtures.busy_job_id,
            "busy_job_name": fixtures.busy_job_name,
            "queue_full_job_id": fixtures.queue_full_job_id,
            "queue_full_job_name": fixtures.queue_full_job_name,
            "reindex_job_id": fixtures.reindex_job_id,
            "reindex_job_name": fixtures.reindex_job_name,
            "reindex_part_job_id": fixtures.reindex_part_job_id,
            "reindex_part_job_name": fixtures.reindex_part_job_name,
            "reindex_run_id": fixtures.reindex_run_id,
            "reindex_failed_run_id": fixtures.reindex_failed_run_id,
            "reindex_failed_child_run_id": fixtures.reindex_failed_child_run_id,
            "shard_job_id": fixtures.shard_job_id,
            "shard_run_id": fixtures.shard_run_id,
            "shard_toggle_run_id": fixtures.shard_toggle_run_id,
            "shard_failed_run_id": fixtures.shard_failed_run_id,
            "shard_failed_shard_run_id": fixtures.shard_failed_shard_run_id,
            "shard_broken_run_id": fixtures.shard_broken_run_id,
            "thumbnails_script_name": crate::e2e_valence::E2E_THUMBNAILS_SCRIPT_NAME,
            "media_team": crate::e2e_valence::E2E_MEDIA_NAME,
            "admins_group": crate::e2e_valence::CHRONON_ADMINS_LABEL,
            "team_name": crate::e2e_valence::E2E_TEAM_NAME,
        }
    })))
}

#[derive(Debug, Deserialize)]
pub struct CoordinatorRequest {
    pub fail: bool,
}

/// Lab only: make the coordinator fail every run read (`fail: true`) or answer again.
pub async fn fail_coordinator(Json(body): Json<CoordinatorRequest>) -> Json<serde_json::Value> {
    crate::e2e_valence::set_fail_coordinator(body.fail);
    Json(serde_json::json!({ "ok": true, "fail": body.fail }))
}

#[derive(Debug, Deserialize)]
pub struct HoldRequest {
    pub hold: bool,
}

/// Lab only: keep new runs queued (`hold: true`) or start them as they come (`false`).
pub async fn hold_runs(Json(body): Json<HoldRequest>) -> Json<serde_json::Value> {
    crate::e2e_valence::set_hold_runs(body.hold);
    Json(serde_json::json!({ "ok": true, "hold": body.hold }))
}

/// Lab only: start every held run (each one re-checks Run as the person who started it).
pub async fn release_runs() -> Json<serde_json::Value> {
    crate::e2e_valence::set_hold_runs(false);
    let started = crate::e2e_valence::release_held_runs().await;
    Json(serde_json::json!({ "ok": true, "started": started }))
}

/// Lab only: approve, in Gauge, every pending access request the signed-in person may
/// review. Runs as that person's own Valence through Gauge's request flow; nothing elevates.
pub async fn approve_requests(
    session: tower_sessions::Session,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    use gauge::types::{PermissionRequestDecision, PermissionRequestDecisionInput};

    let kind = crate::gate_demos::read_e2e_auth_kind(&session).await;
    let Some(user_id) = kind.session_user_id() else {
        return Err((StatusCode::UNAUTHORIZED, "sign in first".into()));
    };
    let reviewer = crate::e2e_valence::e2e_system_valence().with_actor(valence::Actor::User {
        user_id: user_id.trim_start_matches("user:").to_string(),
    });
    let pending = gauge::service::list_permission_requests_for_review(&reviewer)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let mut approved = Vec::new();
    for row in pending {
        gauge::service::decide_permission_request(
            PermissionRequestDecisionInput {
                request_id: row.id.clone(),
                decision: PermissionRequestDecision::Approve,
            },
            &reviewer,
        )
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        approved.push(row.target_label);
    }
    Ok(Json(
        serde_json::json!({ "ok": true, "approved": approved }),
    ))
}
