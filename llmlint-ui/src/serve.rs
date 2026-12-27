//! The page and the API on one address of this machine, for whoever sits at it: a page of
//! another site can neither read an answer nor have anything removed.

use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, ToSocketAddrs};
use std::str::FromStr;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::uri::Authority;
use axum::http::{header, HeaderValue, Method, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;

use crate::routes::foreign_origin;
use crate::{end_programs, page, ApiError, ErrorCode, LlmlintApi};

/// Where to serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Bind {
    host: Host,
    port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Host {
    Number(IpAddr),
    Name(HostName),
}

/// A name as a resolver takes one: labels of letters, digits, `-` and `_`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HostName(String);

impl HostName {
    fn new(text: &str) -> Option<HostName> {
        let label = |label: &str| {
            let letter = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
            (1..=63).contains(&label.len()) && label.chars().all(letter)
        };
        (text.len() <= 253 && text.split('.').all(label)).then(|| HostName(text.to_string()))
    }
}

impl FromStr for Host {
    type Err = ();

    /// An IPv6 number stands in brackets, apart from the port after it.
    fn from_str(text: &str) -> Result<Self, ()> {
        let bracketed = text.strip_prefix('[').and_then(|t| t.strip_suffix(']'));
        if let Some(number) = bracketed {
            return number
                .parse()
                .map(|ip| Host::Number(IpAddr::V6(ip)))
                .map_err(drop);
        }
        match text.parse() {
            Ok(number) => Ok(Host::Number(IpAddr::V4(number))),
            Err(_) => HostName::new(text).map(Host::Name).ok_or(()),
        }
    }
}

impl Default for Bind {
    fn default() -> Self {
        Bind {
            host: Host::Number(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            port: 8474,
        }
    }
}

impl FromStr for Bind {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let (host, port) = text.rsplit_once(':').unwrap_or_default();
        match (host.parse(), port.parse()) {
            (Ok(host), Ok(port)) => Ok(Bind { host, port }),
            _ => Err(format!(
                "{text:?} is no address: give a host and a port, such as 127.0.0.1:8474, or port \
                 0 for any free one"
            )),
        }
    }
}

impl std::fmt::Display for Bind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.host {
            Host::Number(ip) => SocketAddr::new(*ip, self.port).fmt(f),
            Host::Name(name) => write!(f, "{}:{}", name.0, self.port),
        }
    }
}

/// The address served, as a request may name it.
struct Served {
    /// The host asked for by name, where it was.
    name: Option<HostName>,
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
                self.name.as_ref().is_some_and(|name| named(&name.0))
                    || (named("localhost") && (served.is_loopback() || served.is_unspecified()))
            }
        }
    }
}

fn refused(bind: &Bind, why: impl std::fmt::Display) -> ApiError {
    ApiError::new(
        ErrorCode::Failed,
        format!(
            "cannot serve on {bind}: {why}; give another address with --bind, such as \
             127.0.0.1:0 for any free port"
        ),
    )
}

/// Serve `api` and the page on `bind` until this process is told to end.
pub(crate) fn serve(api: LlmlintApi, bind: &Bind) -> Result<(), ApiError> {
    let (addresses, name) = match &bind.host {
        Host::Number(ip) => (vec![SocketAddr::new(*ip, bind.port)], None),
        Host::Name(name) => {
            let found = (name.0.as_str(), bind.port).to_socket_addrs();
            let found = found.map_err(|why| refused(bind, why))?;
            (found.collect(), Some(name.clone()))
        }
    };
    let listener = TcpListener::bind(&*addresses).map_err(|why| refused(bind, why))?;
    let address = listener.local_addr().map_err(|why| refused(bind, why))?;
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
    let own = |origin: &HeaderValue| origin.as_bytes() == format!("http://{host}").as_bytes();
    let foreign =
        request.method() == Method::POST && !request.headers().get(header::ORIGIN).is_none_or(own);
    let mut response = match served.is(host) {
        true if foreign => foreign_origin().into_response(),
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
