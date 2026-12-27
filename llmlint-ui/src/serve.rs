//! The page and the API on one address of this machine, for whoever sits at it: a page of
//! another site can neither read an answer nor have anything removed.

use std::io::Write;
use std::net::{IpAddr, SocketAddr, TcpListener, ToSocketAddrs};
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::uri::Authority;
use axum::http::{header, HeaderValue, Method, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;

use crate::{end_programs, page, ApiError, ErrorCode, LlmlintApi};

/// The address served, as a request may name it.
struct Served {
    /// The host asked for by name, where it was.
    name: Option<String>,
    address: SocketAddr,
}

impl Served {
    /// Whether `host`, a request's `Host`, is this address: a site that points a name of
    /// its own here sends that name.
    fn is(&self, host: &str) -> bool {
        let Ok(host) = host.parse::<Authority>() else {
            return false;
        };
        if host.port_u16().unwrap_or(80) != self.address.port() {
            return false;
        }
        let name = host.host().trim_start_matches('[').trim_end_matches(']');
        let served = self.address.ip();
        let named = |known: &str| name.eq_ignore_ascii_case(known);
        match name.parse::<IpAddr>() {
            Ok(ip) => ip == served || served.is_unspecified(),
            Err(_) => {
                self.name.as_deref().is_some_and(named)
                    || (named("localhost") && (served.is_loopback() || served.is_unspecified()))
            }
        }
    }
}

fn refused(bind: &str, why: impl std::fmt::Display) -> ApiError {
    ApiError::new(
        ErrorCode::Failed,
        format!(
            "cannot serve on {bind}: {why}; give another address with --bind, such as \
             127.0.0.1:0 for any free port"
        ),
    )
}

/// Serve `api` and the page on `bind` until this process is told to end.
pub(crate) fn serve(api: LlmlintApi, bind: &str) -> Result<(), ApiError> {
    let addresses: Vec<SocketAddr> = bind
        .to_socket_addrs()
        .map_err(|why| refused(bind, why))?
        .collect();
    let listener = TcpListener::bind(&*addresses).map_err(|why| refused(bind, why))?;
    let address = listener.local_addr().map_err(|why| refused(bind, why))?;
    let name = bind.rsplit_once(':').map(|(name, _)| name.to_string());
    let name = name.filter(|name| name.trim_matches(['[', ']']).parse::<IpAddr>().is_err());
    let runtime = tokio::runtime::Runtime::new().map_err(|why| refused(bind, why))?;
    let served = Arc::new(Served { name, address });
    let app = app(api, served);
    let ended = runtime.block_on(async move {
        listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(listener)?;
        // A caller that stopped reading does not end what it started.
        let _ = writeln!(std::io::stdout(), "llmlint-ui: http://{address}/");
        tokio::select! {
            ended = async { axum::serve(listener, app).await } => ended,
            () = told_to_end() => Ok(()),
        }
    });
    end_programs();
    // A question still being answered holds up nothing.
    runtime.shutdown_background();
    ended.map_err(|why| refused(bind, why))
}

#[cfg(unix)]
async fn told_to_end() {
    use tokio::signal::unix::{signal, SignalKind};
    let kinds = [
        SignalKind::interrupt(),
        SignalKind::terminate(),
        SignalKind::hangup(),
    ];
    let [Ok(mut interrupt), Ok(mut terminate), Ok(mut hangup)] = kinds.map(signal) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = interrupt.recv() => {}
        _ = terminate.recv() => {}
        _ = hangup.recv() => {}
    }
}

#[cfg(not(unix))]
async fn told_to_end() {
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending().await
    }
}

fn app(api: LlmlintApi, served: Arc<Served>) -> Router {
    Router::new()
        .nest("/api", api.router())
        .fallback(the_page)
        .layer(middleware::from_fn_with_state(served, for_this_host))
}

async fn the_page(method: Method, uri: Uri) -> Response {
    match method {
        Method::GET | Method::HEAD => page::answer(uri.path()),
        _ => ApiError::new(ErrorCode::BadMethod, "the page answers GET alone").into_response(),
    }
}

async fn for_this_host(
    State(served): State<Arc<Served>>,
    request: Request,
    next: Next,
) -> Response {
    let host = request.headers().get(header::HOST);
    let host = host.and_then(|host| host.to_str().ok()).unwrap_or_default();
    let mut response = match served.is(host) {
        true => next.run(request).await,
        false => ApiError::new(
            ErrorCode::ForeignHost,
            format!("this is http://{}/, and not {host:?}", served.address),
        )
        .into_response(),
    };
    let headers = response.headers_mut();
    let guards = [
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
             frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    for (name, value) in guards {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}
