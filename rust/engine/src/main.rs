//! The engine's front. It listens on this computer only and answers only calls that carry the secret made at each start.
//!
//! The Python engine starts it (harness/studio3d/app/front.py) and stays behind it: every route that has not moved to
//! Rust is passed on, unchanged and piece by piece.

mod moved;
mod pass;

use axum::{Router, body::Body, extract::State, http::Request, response::Response};
use std::{env, error::Error, net::Ipv4Addr, sync::Arc};
use tokio::io::AsyncReadExt;

struct App {
    secret: String,
    python: pass::Python,
    places: Option<moved::Places>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let port: u16 = need("ENGINE_PORT")?.parse()?;
    let app = Arc::new(App {
        secret: need("ENGINE_SECRET")?,
        python: pass::Python::new(&need("PYTHON_ENGINE")?)?,
        places: moved::places(),
    });
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    let router = Router::new().fallback(any).with_state(app);
    tokio::select! {
        done = async { axum::serve(listener, router).await } => done?,
        () = parent_gone() => {}
    }
    Ok(())
}

fn need(name: &str) -> Result<String, String> {
    env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or(format!("{name} is not set. The app starts this program itself."))
}

/// The Python engine holds our input open. It closes when that program ends, however it ends.
async fn parent_gone() {
    let mut input = tokio::io::stdin();
    let mut b = [0; 64];
    while matches!(input.read(&mut b).await, Ok(n) if n > 0) {}
}

async fn any(State(app): State<Arc<App>>, request: Request<Body>) -> Response {
    let given = request
        .headers()
        .get("x-engine-secret")
        .map_or(&b""[..], |v| v.as_bytes());
    if request.uri().path() != "/health" && !bool::from(subtle::ConstantTimeEq::ct_eq(given, app.secret.as_bytes())) {
        return pass::error(403, "not allowed");
    }
    match &app.places {
        Some(places) if moved::ours(places, &request) => moved::answer(places.clone(), &app.python, request).await,
        _ => app.python.ask(request).await,
    }
}
