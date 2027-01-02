//! Whether gittem helps, counted from agents' work. Only a person turns it on or off.

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use super::{checkout_for, err, request_agent};
use crate::hub::state::SharedHub;

#[derive(Deserialize)]
pub(super) struct ViewQ {
    project: Option<String>,
    /// The project holding this folder.
    cwd: Option<String>,
    days: Option<u32>,
}

pub(super) async fn view(State(hub): State<SharedHub>, Query(q): Query<ViewQ>) -> Response {
    let named = q.project.filter(|p| !p.is_empty());
    let project = match (named, q.cwd.filter(|c| !c.is_empty())) {
        (None, None) => None,
        (named, cwd) => match checkout_for(&hub, named.as_deref(), cwd.as_deref()) {
            Ok((id, _)) => Some(id),
            Err(r) => return r,
        },
    };
    shown(hub, project, q.days.unwrap_or(60).clamp(1, 365), None).await
}

/// The numbers; `text` takes the place of their own.
async fn shown(hub: SharedHub, project: Option<String>, days: u32, text: Option<String>) -> Response {
    match tokio::task::spawn_blocking(move || hub.stats.view(&hub, project.as_deref(), days)).await {
        Ok(mut v) => {
            if let Some(t) = text {
                v["text"] = t.into();
            }
            Json(v).into_response()
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
pub(super) struct SetBody {
    collect: Option<bool>,
    hold_back: Option<u8>,
}

pub(super) async fn set(State(hub): State<SharedHub>, headers: HeaderMap, Json(b): Json<SetBody>) -> Response {
    if let Some(a) = request_agent(&headers) {
        return err(StatusCode::FORBIDDEN, format!("whether agents' work is counted is a person's choice ({a} asked)"));
    }
    let now = match crate::stats::set(&crate::sysdetect::gittem_dir(), b.collect, b.hold_back) {
        Ok(s) => s,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    hub.stats.setting_changed();
    hub.emit("stats", &json!({}));
    let text = b.collect.map(|_| crate::hub::stats::turned(&now));
    shown(hub, None, 60, text).await
}
