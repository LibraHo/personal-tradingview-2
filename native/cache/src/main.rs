use axum::{
    extract::{Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use nas_market_history::{self as history, Value as Cell, Window};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{env, path::PathBuf};

#[derive(Deserialize)]
struct History {
    database: PathBuf,
    scope: String,
    symbol: String,
    period: String,
    mode: String,
    since: i64,
    limit: u16,
}

fn read(db: PathBuf, q: History) -> Result<Vec<Map<String, Value>>, String> {
    let table = history::read(
        &db,
        &q.scope,
        &q.symbol,
        &q.period,
        &q.mode,
        Window::Recent {
            since: q.since,
            limit: i64::from(q.limit),
        },
    )
    .map_err(|e| e.to_string())?;
    table
        .rows
        .into_iter()
        .map(|row| {
            row.into_iter()
                .zip(&table.columns)
                .map(|(value, name)| {
                    let json = match value {
                        Cell::Null => Value::Null,
                        Cell::Integer(i) => Value::from(i),
                        Cell::Real(x) if x.is_finite() => Value::from(x),
                        Cell::Text(text) => Value::String(text),
                        _ => return Err(format!("cannot encode SQLite column {name}")),
                    };
                    Ok((name.clone(), json))
                })
                .collect()
        })
        .collect()
}

async fn bars(
    State(db): State<PathBuf>,
    Query(q): Query<History>,
) -> Result<Json<Vec<Map<String, Value>>>, StatusCode> {
    if q.database != db {
        return Err(StatusCode::CONFLICT);
    }
    if q.limit > 10000 {
        return Err(StatusCode::BAD_REQUEST);
    }
    tokio::task::spawn_blocking(move || read(db, q))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map(Json)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db = PathBuf::from(env::var("DB_PATH")?).canonicalize()?;
    let port: u16 = env::var("NAS_MARKET_CACHE_PORT")
        .unwrap_or_else(|_| "3101".into())
        .parse()?;
    let app = Router::new()
        .route("/internal/cache/bars", get(bars))
        .with_state(db);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
