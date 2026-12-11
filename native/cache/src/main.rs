use axum::{
    extract::{Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};
use rusqlite::{params, types::ValueRef, Connection, OpenFlags};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{env, path::PathBuf, time::Duration};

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

fn read(db: PathBuf, q: History) -> rusqlite::Result<Vec<Map<String, Value>>> {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    let mut statement = conn.prepare(
        "SELECT * FROM bars WHERE scope=? AND symbol=? AND period=? AND mode=? AND time>=?
         ORDER BY time DESC LIMIT ?",
    )?;
    let names: Vec<_> = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut rows = statement.query(params![
        q.scope, q.symbol, q.period, q.mode, q.since, q.limit
    ])?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        let mut bar = Map::new();
        for (index, name) in names.iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(i) => Value::from(i),
                ValueRef::Real(v) if v.is_finite() => Value::from(v),
                ValueRef::Text(_) => Value::String(row.get(index)?),
                other => {
                    return Err(rusqlite::Error::InvalidColumnType(
                        index,
                        name.clone(),
                        other.data_type(),
                    ))
                }
            };
            bar.insert(name.clone(), value);
        }
        result.push(bar);
    }
    result.reverse();
    Ok(result)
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
