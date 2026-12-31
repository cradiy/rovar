use anyhow::{Context, Result, ensure};
use futures_util::StreamExt;
use rovar_i18n::t;
use serde::de::DeserializeOwned;
pub mod account;
pub mod catalog;
mod device;
mod download;
mod media;
#[cfg(any(unix, windows))]
pub mod release;
#[cfg(any(unix, windows))]
pub mod skill;

fn http_builder() -> Result<reqwest::ClientBuilder> {
    let builder = reqwest::Client::builder();
    // Solor's Activity doesn't package the Java runtime used by reqwest's
    // platform verifier. Use the Mozilla root store for all Android clients.
    #[cfg(target_os = "android")]
    let builder = {
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = rustls::ClientConfig::builder_with_provider(
            rustls::crypto::aws_lc_rs::default_provider().into(),
        )
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
        builder.tls_backend_preconfigured(tls)
    };
    Ok(builder)
}

fn now() -> u64 {
    web_time::SystemTime::now()
        .duration_since(web_time::SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Debug)]
pub struct HttpError {
    pub status: u16,
    code: String,
    message: String,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for HttpError {}

#[derive(Clone, PartialEq, Eq)]
pub enum UserMessage {
    Key(&'static str),
    Text(String),
}

impl UserMessage {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Key(key) => t(key),
            Self::Text(message) => message,
        }
    }

    /// Keep status codes and transport diagnostics in the error chain for logs.
    pub fn from_error(error: &anyhow::Error) -> Self {
        if error.is::<reqwest::Error>() {
            log::debug!("Server request failed: {error:#}");
            return Self::Key("server-login-unavailable");
        }
        // Preserve any more specific explanation already supplied by a form.
        let Some(http) = error
            .chain()
            .next()
            .and_then(|e| e.downcast_ref::<HttpError>())
        else {
            return Self::Text(error.to_string());
        };
        log::debug!("Server returned {}: {http}", http.status);
        match http.status {
            401 if http.code == "unauthorized" => Self::Key("server-session-expired"),
            429 => Self::Key("server-login-rate-limited"),
            500.. => Self::Key("server-login-unavailable"),
            _ => Self::Text(http.message.clone()),
        }
    }
}

impl HttpError {
    pub fn user_message(error: &anyhow::Error) -> String {
        match UserMessage::from_error(error) {
            UserMessage::Key(key) => t(key).into(),
            UserMessage::Text(text) => text,
        }
    }

    pub fn retryable(error: &anyhow::Error) -> bool {
        error.downcast_ref::<reqwest::Error>().is_some()
            || error
                .downcast_ref::<Self>()
                .is_some_and(|e| e.status == 429 || e.status >= 500)
    }

    pub fn account_changed() -> Self {
        Self {
            status: 401,
            code: "account_changed".into(),
            message: rovar_i18n::t("server-account-mismatch").into(),
        }
    }
    fn from_response(status: reqwest::StatusCode, bytes: &[u8]) -> Self {
        let error = serde_json::from_slice::<rovar_api::ApiError>(bytes).unwrap_or_else(|_| {
            rovar_api::ApiError {
                code: "http_error".into(),
                message: format!("Server returned {status}"),
            }
        });
        Self {
            status: status.as_u16(),
            code: error.code,
            message: error.message,
        }
    }

    pub fn is_conflict(&self) -> bool {
        self.status == 409 && self.code == "revision_conflict"
    }

    pub fn rejects_delta(&self) -> bool {
        matches!(
            (self.status, self.code.as_str()),
            (409, "delta_base_mismatch") | (400, "invalid_request")
        )
    }
}

#[derive(Clone)]
pub struct Client {
    pub url: String,
    pub token: String,
}
impl Client {
    pub async fn server_info(&self) -> Result<rovar_api::ServerInfo> {
        let info = self
            .json::<rovar_api::ServerInfo>("GET", "info", None)
            .await?;
        ensure!(
            info.api_version == rovar_api::VERSION,
            "Unsupported server API version"
        );
        Ok(info)
    }

    #[cfg(target_family = "wasm")]
    pub async fn browser_session(
        &self,
    ) -> Result<(rovar_api::ServerInfo, Option<rovar_api::Identity>)> {
        let info = self.server_info().await?;
        let identity = match self.json("GET", "session", None).await {
            Ok(identity) => Some(identity),
            Err(error)
                if error
                    .downcast_ref::<HttpError>()
                    .is_some_and(|e| e.status == 401) =>
            {
                None
            }
            Err(error) => return Err(error),
        };
        Ok((info, identity))
    }

    pub async fn authenticate(
        &self,
        username: &str,
        password: &str,
        register: bool,
        team_name: Option<&str>,
    ) -> Result<rovar_api::Login> {
        let credentials = serde_json::json!({
            "device": device::session_device(),
            "username": username.trim(),
            "password": password,
            "team_name": team_name.map(str::trim),
        });
        let endpoint = if register { "register" } else { "login" };
        self.json("POST", endpoint, Some(credentials))
            .await
            .map_err(|error| {
                if error
                    .downcast_ref::<HttpError>()
                    .is_some_and(|e| e.status == 401)
                {
                    error.context(t("server-login-invalid"))
                } else {
                    error
                }
            })
    }

    pub async fn logout(&self) -> Result<()> {
        match self.json::<serde_json::Value>("POST", "logout", None).await {
            Ok(_) => Ok(()),
            // An expired/revoked session is already signed out on the server.
            Err(error)
                if error
                    .downcast_ref::<HttpError>()
                    .is_some_and(|e| e.status == 401) =>
            {
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
    pub fn new(url: &str) -> Result<Self> {
        let url = reqwest::Url::parse(url.trim()).context(t("server-address-invalid"))?;
        ensure!(
            url.scheme() == "https"
                || (url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
            t("server-address-https")
        );
        ensure!(
            url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.path() == "/",
            t("server-address-origin")
        );
        Ok(Self {
            url: url.as_str().trim_end_matches('/').into(),
            token: String::new(),
        })
    }
    pub async fn json<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T> {
        let client = self.clone();
        let method = method.to_owned();
        let path = path.to_owned();
        let bytes = execute(async move {
            let mut request = client.request(&method, &path)?;
            if let Some(body) = body {
                request = request.json(&body);
            }
            let response = successful(request.send().await?).await?;
            bounded_body(
                response,
                rovar_api::MAX_DOCUMENT_REQUEST_BYTES.max(rovar_api::MAX_DELTA_REQUEST_BYTES),
            )
            .await
        })
        .await?;
        Ok(serde_json::from_slice(&bytes)?)
    }
    fn request(&self, method: &str, path: &str) -> Result<reqwest::RequestBuilder> {
        let builder = http_builder()?;
        #[cfg(not(target_family = "wasm"))]
        let builder = builder
            .timeout(std::time::Duration::from_secs(120))
            .redirect(reqwest::redirect::Policy::none());
        let client = builder.build()?;
        let timeout = if path.starts_with("spaces/") { 120 } else { 30 };
        let mut request = client
            .request(method.parse()?, format!("{}/api/v1/{path}", self.url))
            .timeout(std::time::Duration::from_secs(timeout));
        if !self.token.is_empty() {
            request = request.bearer_auth(&self.token);
        }
        #[cfg(target_family = "wasm")]
        {
            request = request.fetch_credentials_same_origin();
        }
        Ok(request)
    }
}

async fn successful(response: reqwest::Response) -> Result<reqwest::Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    // Preserve authentication/conflict status even for oversized proxy errors.
    let bytes = bounded_body(response, 64 * 1024).await.unwrap_or_default();
    Err(HttpError::from_response(status, &bytes).into())
}

async fn bounded_body(response: reqwest::Response, maximum: usize) -> Result<Vec<u8>> {
    ensure!(
        response
            .content_length()
            .is_none_or(|n| n <= maximum as u64),
        "Response exceeds the size limit"
    );
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        ensure!(
            chunk.len() <= maximum.saturating_sub(bytes.len()),
            "Response exceeds the size limit"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(not(target_family = "wasm"))]
async fn execute<T: Send + 'static>(
    future: impl std::future::Future<Output = Result<T>> + Send + 'static,
) -> Result<T> {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    let runtime = RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    });
    let (sender, receiver) = futures_channel::oneshot::channel();
    runtime.spawn(async move {
        let _ = sender.send(future.await);
    });
    receiver.await?
}

#[cfg(target_family = "wasm")]
async fn execute<T>(future: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    future.await
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests;
