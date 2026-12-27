//! The routes: each reads its parameters, asks the one method for them and sends the
//! document as it is.

use std::time::Instant;

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{RawQuery, Request, State};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, MethodRouter};
use axum::Router;
use serde::Serialize;

use crate::api::{LlmlintApi, WithLinks};
use crate::error::{ApiError, ErrorCode};
use crate::links::LinkState;
use crate::query::{self, Parameters, Removal};
use crate::suites::{self, TestRoute};

/// How an answer's links stand: `ready`, `pending` or `unavailable`.
const LINKS: HeaderName = HeaderName::from_static("llmlint-links");

type Answered = Result<Response, ApiError>;

/// The largest body a removal may have.
const MOST: usize = 64 * 1024;

/// What came as a removal, or why it was not read whole: it was larger than that.
type Body = Result<Bytes, BytesRejection>;

pub(crate) fn router(api: LlmlintApi) -> Router {
    let answers = Router::new()
        .route("/overview", get(overview))
        .route("/runs", get(runs))
        .route("/run", get(run))
        .route("/diff", get(diff))
        .route("/rules", get(rules))
        .route("/rule", get(rule))
        .route("/usage", get(usage))
        .route("/conversation", get(conversation))
        .route("/prune", post(prune))
        .route("/links", get(links))
        .route("/tests", get(tests));
    TestRoute::ALL
        .into_iter()
        .fold(answers, |router, route| {
            router.route(route.path(), of_test(route))
        })
        .route("/tests/prune", post(test_prune))
        .layer(axum::extract::DefaultBodyLimit::max(MOST))
        .layer(axum::middleware::from_fn(timed))
        .fallback(no_route)
        .method_not_allowed_fallback(other_method)
        .with_state(api)
}

/// Say in each answer how long it took to make, for a browser's own tools to show:
/// `llmlint-test` where that was its program's time.
async fn timed(request: Request, next: Next) -> Response {
    let by = match request.uri().path().starts_with("/tests") {
        true => "llmlint-test",
        false => "llmlint",
    };
    let started = Instant::now();
    let mut response = next.run(request).await;
    let took = started.elapsed().as_secs_f64() * 1000.0;
    if let Ok(timing) = HeaderValue::from_str(&format!("{by};dur={took:.1}")) {
        let name = HeaderName::from_static("server-timing");
        response.headers_mut().insert(name, timing);
    }
    response
}

async fn no_route(uri: Uri) -> ApiError {
    no_such_route(&uri)
}

fn no_such_route(uri: &Uri) -> ApiError {
    ApiError::new(
        ErrorCode::NotFound,
        format!("there is no route {}", uri.path()),
    )
}

async fn other_method(uri: Uri) -> ApiError {
    ApiError::new(
        ErrorCode::BadMethod,
        format!("{} answers another method", uri.path()),
    )
}

fn send(document: Vec<u8>, links: LinkState) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "no-store"),
        (LINKS, links.as_str()),
    ];
    (headers, document).into_response()
}

fn sent(document: &impl Serialize, links: LinkState) -> Answered {
    let document = serde_json::to_vec(document)
        .map_err(|why| ApiError::new(ErrorCode::Failed, why.to_string()))?;
    Ok(send(document, links))
}

fn linked<T: Serialize>(answer: WithLinks<T>) -> Answered {
    sent(&answer.document, answer.links)
}

fn given(query: Option<String>) -> Parameters {
    Parameters::of(query.as_deref())
}

async fn overview(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    let overview = api.overview(query::overview(given(query))?).await?;
    sent(&overview, LinkState::Ready)
}

async fn runs(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    linked(api.linked_runs(query::runs(given(query))?).await?)
}

async fn run(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    linked(api.linked_run(query::run(given(query), "id")?).await?)
}

async fn diff(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    linked(api.linked_diff(query::run(given(query), "run")?).await?)
}

async fn rules(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    linked(api.linked_rules(query::rules(given(query))?).await?)
}

async fn rule(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    linked(api.linked_rule(query::rule(given(query))?).await?)
}

async fn usage(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    given(query).done()?;
    sent(&api.usage().await?, LinkState::Ready)
}

async fn conversation(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    let (run, index) = query::conversation(given(query))?;
    sent(&api.conversation(run, index).await?, LinkState::Ready)
}

async fn links(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    given(query).done()?;
    let links = api.links().await?;
    sent(&links, links.state())
}

async fn prune(State(api): State<LlmlintApi>, headers: HeaderMap, body: Body) -> Answered {
    let removal = removal(&headers, body)?;
    sent(&api.prune(removal.of_runs()?).await?, LinkState::Ready)
}

async fn tests(State(api): State<LlmlintApi>, RawQuery(query): RawQuery) -> Answered {
    given(query).done()?;
    sent(&api.tests().await?, LinkState::Ready)
}

fn of_test(route: TestRoute) -> MethodRouter<LlmlintApi> {
    get(
        move |State(api): State<LlmlintApi>, uri: Uri, RawQuery(query): RawQuery| async move {
            there(&api, &uri)?;
            let question = suites::question(route, given(query))?;
            // llmlint-test makes the links of its own answers.
            let document = api.ask_tests(question).await?;
            Ok::<_, ApiError>(send(document.into_bytes(), LinkState::Ready))
        },
    )
}

/// A route of a tool that is not there is a route there is not, in the same words.
fn there(api: &LlmlintApi, uri: &Uri) -> Result<(), ApiError> {
    match api.has_tests() {
        true => Ok(()),
        false => Err(no_such_route(uri)),
    }
}

async fn test_prune(
    State(api): State<LlmlintApi>,
    uri: Uri,
    headers: HeaderMap,
    body: Body,
) -> Answered {
    there(&api, &uri)?;
    let document = api.test_prune(removal(&headers, body)?).await?;
    Ok(send(document.into_bytes(), LinkState::Ready))
}

pub(crate) fn foreign_origin() -> ApiError {
    ApiError::new(
        ErrorCode::ForeignOrigin,
        "a page of another site may remove nothing here",
    )
}

/// The removal a body asks for, from this server's own page or no page at all: a page of
/// another site can send a request here, but not without its `Origin`, nor JSON unasked.
/// Either scheme is this server's own as far as a router can tell, since one mounted behind
/// a proxy is asked over https; `serve`, which knows, holds it to http.
fn removal(headers: &HeaderMap, body: Body) -> Result<Removal, ApiError> {
    let text = |name: HeaderName| headers.get(name).and_then(|value| value.to_str().ok());
    if let Some(origin) = headers.get(header::ORIGIN) {
        let site = origin.to_str().ok().and_then(|o| o.split_once("://"));
        let site = site.filter(|(scheme, _)| matches!(*scheme, "http" | "https"));
        // Neither an origin that names no site nor a request that names no host is ours.
        let own =
            matches!((site, text(header::HOST)), (Some((_, site)), Some(host)) if site == host);
        if !own {
            return Err(foreign_origin());
        }
    }
    let json = text(header::CONTENT_TYPE).is_some_and(|kind| {
        let kind = kind.split(';').next().unwrap_or_default();
        kind.trim().eq_ignore_ascii_case("application/json")
    });
    if !json {
        return Err(ApiError::query("content-type", "send application/json"));
    }
    let body = body.map_err(|why| ApiError::query("the body", why))?;
    Removal::read(&body)
}
