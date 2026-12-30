//! Passing a request on to the Python engine.

use axum::{
    body::Body,
    http::{HeaderMap, HeaderName, HeaderValue, Request, StatusCode, Uri, header, uri},
    response::Response,
};
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::TokioExecutor,
};

/// These belong to one connection, so they are not passed on.
const ONE_HOP: [HeaderName; 6] = [
    header::CONNECTION,
    header::TE,
    header::TRAILER,
    header::TRANSFER_ENCODING,
    header::UPGRADE,
    HeaderName::from_static("keep-alive"),
];

pub struct Python {
    at: uri::Authority,
    client: Client<HttpConnector, Body>,
}

impl Python {
    /// `at` is host:port.
    pub fn new(at: &str) -> Result<Self, uri::InvalidUri> {
        // Python answers one request per connection
        let client = Client::builder(TokioExecutor::new())
            .pool_max_idle_per_host(0)
            .build_http();
        Ok(Self {
            at: at.parse()?,
            client,
        })
    }

    pub async fn ask(&self, mut request: Request<Body>) -> Response {
        let mut to = std::mem::take(request.uri_mut()).into_parts();
        to.scheme = Some(uri::Scheme::HTTP);
        to.authority = Some(self.at.clone());
        to.path_and_query.get_or_insert(uri::PathAndQuery::from_static("/"));
        let Ok(to) = Uri::from_parts(to) else {
            return error(400, "bad request");
        };
        *request.uri_mut() = to;
        strip(request.headers_mut());
        match self.client.request(request).await {
            Ok(answer) => {
                let mut answer = answer.map(Body::new);
                *answer.version_mut() = Default::default();
                strip(answer.headers_mut());
                answer
            }
            Err(e) => {
                eprintln!("the Python engine did not answer: {e:?}");
                error(503, "The app is still starting. Try again in a moment.")
            }
        }
    }
}

fn strip(h: &mut HeaderMap) {
    for name in ONE_HOP {
        h.remove(name);
    }
}

/// `message` is shown to the person.
pub fn error(status: u16, message: &str) -> Response {
    json(status, &serde_json::json!({"error": message}))
}

pub fn json(status: u16, v: &serde_json::Value) -> Response {
    let mut r = Response::new(Body::from(v.to_string()));
    *r.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    r.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    r.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}
