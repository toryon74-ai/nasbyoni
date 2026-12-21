//! Météo du widget horloge (comme ZimaOS), via Open-Meteo (gratuit, sans compte ni clé).
//! Le NAS fait la requête lui-même : le navigateur ne parle qu'au NAS.

use crate::{auth::AuthUser, error::{ApiError, ApiResult}, state::AppState};
use axum::{extract::Query, routing::get, Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

fn cache() -> &'static Mutex<HashMap<String, (Instant, Value)>> {
    static C: std::sync::OnceLock<Mutex<HashMap<String, (Instant, Value)>>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}
fn client() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(10)).build().unwrap()
}

#[derive(Deserialize)]
struct WQ {
    lat: f64,
    lon: f64,
}

async fn weather(_u: AuthUser, Query(q): Query<WQ>) -> ApiResult<Json<Value>> {
    if !(-90.0..=90.0).contains(&q.lat) || !(-180.0..=180.0).contains(&q.lon) {
        return Err(ApiError::bad("position invalide"));
    }
    let key = format!("{:.2},{:.2}", q.lat, q.lon);
    if let Some((t, v)) = cache().lock().unwrap().get(&key) {
        if t.elapsed() < Duration::from_secs(1800) {
            return Ok(Json(v.clone()));
        }
    }
    let r: Value = client()
        .get("https://api.open-meteo.com/v1/forecast")
        .query(&[
            ("latitude", format!("{}", q.lat)), ("longitude", format!("{}", q.lon)),
            ("current", "temperature_2m,weather_code,is_day,wind_speed_10m,relative_humidity_2m".into()),
            ("daily", "temperature_2m_max,temperature_2m_min,weather_code".into()),
            ("timezone", "auto".into()), ("forecast_days", "4".into()),
        ])
        .send().await.map_err(|e| ApiError::bad(format!("météo injoignable : {e}")))?
        .json().await.map_err(|e| ApiError::bad(e.to_string()))?;
    let v = json!({
        "temp": r["current"]["temperature_2m"], "code": r["current"]["weather_code"], "day": r["current"]["is_day"],
        "wind": r["current"]["wind_speed_10m"], "humidity": r["current"]["relative_humidity_2m"],
        "daily": (0..4).map(|i| json!({
            "date": r["daily"]["time"][i], "max": r["daily"]["temperature_2m_max"][i],
            "min": r["daily"]["temperature_2m_min"][i], "code": r["daily"]["weather_code"][i],
        })).collect::<Vec<_>>(),
    });
    cache().lock().unwrap().insert(key, (Instant::now(), v.clone()));
    Ok(Json(v))
}

#[derive(Deserialize)]
struct SQ {
    q: String,
}

/// Recherche de ville (« Lyon » → coordonnées).
async fn search(_u: AuthUser, Query(q): Query<SQ>) -> ApiResult<Json<Value>> {
    let name = q.q.trim();
    if name.chars().count() < 2 {
        return Ok(Json(json!([])));
    }
    let r: Value = client()
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[("name", name), ("count", "6"), ("language", "fr"), ("format", "json")])
        .send().await.map_err(|e| ApiError::bad(format!("recherche injoignable : {e}")))?
        .json().await.map_err(|e| ApiError::bad(e.to_string()))?;
    let list: Vec<Value> = r["results"].as_array().cloned().unwrap_or_default().iter().map(|c| json!({
        "name": c["name"], "region": c["admin1"], "country": c["country"], "lat": c["latitude"], "lon": c["longitude"],
    })).collect();
    Ok(Json(json!(list)))
}

pub fn routes() -> Router<crate::state::AppState> {
    let _ = std::marker::PhantomData::<AppState>;
    Router::new().route("/weather", get(weather)).route("/weather/search", get(search))
}
