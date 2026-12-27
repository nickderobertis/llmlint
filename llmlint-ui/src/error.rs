//! Why a question was not answered, as every route words it.

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::json;

/// The kind of an [`ApiError`]: its `code` on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    /// A filter the route does not take, or a value it cannot hold.
    BadQuery,
    /// A cursor no list gave.
    BadCursor,
    /// No such run, rule, conversation, suite run, case or route.
    NotFound,
    /// The route answers another method.
    BadMethod,
    /// Nothing may be removed here.
    RemovalRefused,
    /// A page of another site asked for a removal.
    ForeignOrigin,
    /// The request names a host that is not the one served.
    ForeignHost,
    /// llmlint-test answered in documents this version cannot read.
    Unreadable,
    /// llmlint-test took longer than a request may.
    TimedOut,
    /// Anything else: a history that cannot be read, a program that failed.
    Failed,
}

/// A question that was not answered.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub code: ErrorCode,
    /// What is wrong and what to do, as a sentence for a person.
    pub message: String,
}

impl ApiError {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        ApiError {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn query(name: &str, why: impl std::fmt::Display) -> Self {
        Self::new(ErrorCode::BadQuery, format!("{name}: {why}"))
    }

    fn status(&self) -> StatusCode {
        match self.code {
            ErrorCode::BadQuery | ErrorCode::BadCursor => StatusCode::BAD_REQUEST,
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::BadMethod => StatusCode::METHOD_NOT_ALLOWED,
            ErrorCode::RemovalRefused | ErrorCode::ForeignOrigin => StatusCode::FORBIDDEN,
            ErrorCode::ForeignHost => StatusCode::MISDIRECTED_REQUEST,
            ErrorCode::Unreadable => StatusCode::BAD_GATEWAY,
            ErrorCode::TimedOut => StatusCode::GATEWAY_TIMEOUT,
            ErrorCode::Failed => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl From<llmlint::errors::Error> for ApiError {
    fn from(error: llmlint::errors::Error) -> Self {
        let code = match &error {
            llmlint::errors::Error::NotRecorded(_) => ErrorCode::NotFound,
            _ => ErrorCode::Failed,
        };
        Self::new(code, error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({"error": {"code": self.code, "message": self.message}});
        let headers = [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ];
        (self.status(), headers, body.to_string()).into_response()
    }
}
