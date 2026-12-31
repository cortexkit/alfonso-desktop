//! Single-request client for CortexKit account sign-in: the ordinary sign-in
//! that joins this app to the account, and the fresh sign-in the account
//! service asks for before it deletes the account.

use std::{
    fmt,
    time::{Duration, Instant},
};

use reqwest::{
    Client, Method, RequestBuilder, Response, StatusCode, Url,
    header::{ACCEPT_LANGUAGE, HeaderValue, RETRY_AFTER},
};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use zeroize::Zeroizing;

use crate::deletion::DeletionSignIn;

pub const ACCOUNT_ORIGIN: &str = "https://account.cortexkit.io";
const SIGNIN_CONTEXT_LIFETIME: Duration = Duration::from_secs(5 * 60);

#[derive(Clone)]
pub struct LoginClient {
    http: Client,
    origin: Url,
    /// Sent as `intent` with every start; `None` for an ordinary sign-in.
    intent: Option<&'static str>,
    start_language: fn() -> Option<HeaderValue>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceProvider {
    GitHub,
    Google,
}

/// A way to sign in to an account, as a refusal that names them spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginMethod {
    GitHub,
    Google,
    Apple,
    Passkey,
    Email,
}

impl LoginMethod {
    fn from_wire(name: &str) -> Option<Self> {
        match name {
            "github" => Some(Self::GitHub),
            "google" => Some(Self::Google),
            "apple" => Some(Self::Apple),
            "passkey" => Some(Self::Passkey),
            "email" => Some(Self::Email),
            _ => None,
        }
    }
}

/// Whether an ordinary sign-in may open a second account for an address that
/// already has one. Deletion sign-ins never carry this, whatever they are given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SecondAccount {
    #[default]
    No,
    Yes,
}

#[derive(Debug, Deserialize)]
pub struct DeviceStart {
    pub login_handle: String,
    pub user_code: String,
    pub verification_uri: String,
    /// Wait at least this long before the first poll, or if a poll gives no new wait.
    #[serde(deserialize_with = "seconds")]
    pub interval: Duration,
    #[serde(deserialize_with = "seconds")]
    pub expires_in: Duration,
}

#[derive(Debug, Deserialize)]
pub struct EmailStart {
    pub login_handle: String,
    pub status: EmailStatus,
    /// Code lifetime, not a wait to use when the address is rate limited.
    #[serde(deserialize_with = "seconds")]
    pub expires_in: Duration,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EmailStatus {
    Sent,
    RateLimited,
}

#[derive(Debug, Deserialize)]
pub struct AppleStart {
    pub login_handle: String,
    pub authorize_url: String,
}

#[derive(Debug, Deserialize)]
pub struct PasskeyStart {
    pub login_handle: String,
    /// Open this URL with its fragment intact so the browser uses the same handle.
    pub browser_url: String,
    pub mode: PasskeyMode,
    #[serde(deserialize_with = "seconds")]
    pub expires_in: Duration,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PasskeyMode {
    Authenticate,
}

/// One poll or verify reply. `C` is what a completed sign-in carries: the
/// join credentials by default, or a [`DeletionSignIn`] for a deletion
/// sign-in.
#[derive(Debug)]
pub struct LoginOutcome<C = SignIn> {
    pub status: LoginStatus<C>,
    /// A wait sent by the service. The caller owns the poll schedule.
    pub retry_after: Option<Duration>,
}

#[derive(Debug)]
pub enum LoginStatus<C = SignIn> {
    Pending,
    SlowDown,
    Complete(C),
    Expired,
    Denied,
    ProviderError,
    Invalid,
    TooManyAttempts,
    Unknown(String),
}

impl<C> LoginOutcome<C> {
    /// The same reply with a completed sign-in's credentials passed through `f`.
    pub fn map<D>(self, f: impl FnOnce(C) -> D) -> LoginOutcome<D> {
        use LoginStatus::*;
        LoginOutcome {
            status: match self.status {
                Pending => Pending,
                SlowDown => SlowDown,
                Complete(completed) => Complete(f(completed)),
                Expired => Expired,
                Denied => Denied,
                ProviderError => ProviderError,
                Invalid => Invalid,
                TooManyAttempts => TooManyAttempts,
                Unknown(status) => Unknown(status),
            },
            retry_after: self.retry_after,
        }
    }
}

/// In-memory credentials issued together by the account service.
pub struct SignIn {
    secrets: SignInSecrets,
    received_at: Instant,
}

impl SignIn {
    pub fn account_jwt(&self) -> &str {
        &self.secrets.account_jwt
    }

    pub fn signin_context(&self) -> &str {
        &self.secrets.signin_context
    }

    /// The id of the account the person signed in to, or none when the token
    /// doesn't say it readably. It is no credential.
    pub fn account_id(&self) -> Option<String> {
        crate::runtime::account_of(&self.secrets.account_jwt)
    }

    pub fn received_at(&self) -> Instant {
        self.received_at
    }

    /// Local upper bound based on receipt. The service may expire the context earlier.
    pub fn signin_context_deadline(&self) -> Instant {
        self.received_at + SIGNIN_CONTEXT_LIFETIME
    }
}

impl fmt::Debug for SignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignIn")
            .field("received_at", &self.received_at)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum LoginError {
    Transport,
    InvalidReply,
    RateLimited {
        code: Option<String>,
        retry_after: Option<Duration>,
    },
    Refused {
        status: StatusCode,
        code: Option<String>,
        retry_after: Option<Duration>,
    },
    /// HTTP 409 `address_has_account`: the address already belongs to an
    /// account, and this sign-in is over. `methods` names the ways that reach
    /// that account, without ones this app doesn't know, and is empty when the
    /// reply left them out or sent them unreadably.
    AddressHasAccount {
        methods: Vec<LoginMethod>,
    },
    /// What the person typed can't be an email address.
    NotAnAddress,
}

impl fmt::Display for LoginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport => f.write_str("Could not reach the account service."),
            Self::InvalidReply => f.write_str("The account service sent an unreadable reply."),
            Self::RateLimited { .. } => f.write_str("Too many sign-in requests. Try again later."),
            Self::Refused { .. } => f.write_str("The account service refused the sign-in request."),
            Self::AddressHasAccount { .. } => {
                f.write_str("This address already has a CortexKit account.")
            }
            Self::NotAnAddress => f.write_str("That isn’t an email address."),
        }
    }
}

impl std::error::Error for LoginError {}

/// One @ with something on both sides, and no spaces. Anything finer is the
/// service's to say.
fn looks_like_an_address(typed: &str) -> bool {
    typed
        .split_once('@')
        .is_some_and(|(name, host)| !name.is_empty() && !host.is_empty() && !host.contains('@'))
        && !typed.contains(char::is_whitespace)
}

impl LoginClient {
    pub fn new() -> Result<Self, LoginError> {
        let origin = Url::parse(ACCOUNT_ORIGIN).map_err(|_| LoginError::Transport)?;
        Self::with_origin(origin)
    }

    /// A client whose sign-ins ask for the account service's deletion
    /// attestation. Complete one with [`Self::poll_deletion`] or
    /// [`Self::verify_deletion`]: its reply carries no join credentials.
    pub fn for_account_deletion() -> Result<Self, LoginError> {
        Ok(Self {
            intent: Some(crate::deletion::ACCOUNT_DELETE_INTENT),
            ..Self::new()?
        })
    }

    fn with_origin(origin: Url) -> Result<Self, LoginError> {
        // A redirect or a protocol retry could resend a start or consume a code twice.
        let http = crate::tls::internet_http()
            .map_err(|_| LoginError::Transport)?
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| LoginError::Transport)?;
        Ok(Self {
            http,
            origin,
            intent: None,
            start_language: || accept_language(sys_locale::get_locales()),
        })
    }

    /// A start request's body, naming the client's intent when it has one.
    fn start_body(&self, mut body: serde_json::Value) -> serde_json::Value {
        if let Some(intent) = self.intent {
            body["intent"] = intent.into();
        }
        body
    }

    pub async fn start_device(&self, method: DeviceProvider) -> Result<DeviceStart, LoginError> {
        self.read_json(
            self.post_start("/v1/login/start")
                .json(&self.start_body(serde_json::json!({ "method": method }))),
        )
        .await
    }

    pub async fn poll(
        &self,
        login_handle: &str,
        second_account: SecondAccount,
    ) -> Result<LoginOutcome, LoginError> {
        self.read_outcome(self.poll_request(login_handle, second_account))
            .await
    }

    /// Poll a deletion sign-in started by [`Self::for_account_deletion`].
    pub async fn poll_deletion(
        &self,
        login_handle: &str,
    ) -> Result<LoginOutcome<DeletionSignIn>, LoginError> {
        self.read_outcome(self.poll_request(login_handle, SecondAccount::No))
            .await
    }

    fn poll_request(&self, login_handle: &str, second_account: SecondAccount) -> RequestBuilder {
        let mut body = serde_json::json!({ "login_handle": login_handle });
        if let Some(flag) = self.second_account_flag(second_account) {
            body["second_account"] = flag.into();
        }
        self.post("/v1/login/poll").json(&body)
    }

    /// `second_account` only for an ordinary sign-in that asked to open one.
    fn second_account_flag(&self, second_account: SecondAccount) -> Option<bool> {
        (self.intent.is_none() && second_account == SecondAccount::Yes).then_some(true)
    }

    pub async fn start_email(&self, email: &str) -> Result<EmailStart, LoginError> {
        self.read_json(
            self.post_start("/v1/login/email/start")
                .json(&self.start_body(serde_json::json!({ "email": email }))),
        )
        .await
    }

    /// [`Self::start_email`] with the address as the person typed it. One
    /// that can't be an address isn't sent, and the service's 400 means the
    /// same: the address is the only part of this request that can be wrong.
    pub async fn start_typed_email(&self, typed: &str) -> Result<EmailStart, LoginError> {
        let email = typed.trim();
        if !looks_like_an_address(email) {
            return Err(LoginError::NotAnAddress);
        }
        self.start_email(email).await.map_err(|error| match error {
            LoginError::Refused { status, .. } if status == StatusCode::BAD_REQUEST => {
                LoginError::NotAnAddress
            }
            error => error,
        })
    }

    pub async fn start_apple(&self) -> Result<AppleStart, LoginError> {
        let request = self.post_start("/v1/login/apple/start");
        // An ordinary Apple start has no body; only an intent needs one.
        let request = match self.intent {
            Some(_) => request.json(&self.start_body(serde_json::json!({}))),
            None => request,
        };
        self.read_json(request).await
    }

    /// Prepare a ceremony for an existing passkey. Registration happens on the account site,
    /// not in the desktop app. Keep the returned handle to verify the code the browser shows.
    pub async fn start_passkey_authentication(&self) -> Result<PasskeyStart, LoginError> {
        self.read_json(
            self.post_start("/v1/login/passkey/prepare")
                .json(&self.start_body(serde_json::json!({ "mode": PasskeyMode::Authenticate }))),
        )
        .await
    }

    pub async fn verify(
        &self,
        login_handle: &str,
        code: &str,
        second_account: SecondAccount,
    ) -> Result<LoginOutcome, LoginError> {
        self.verify_request(login_handle, code, second_account)
            .await
    }

    /// Verify the code of a deletion sign-in started by
    /// [`Self::for_account_deletion`].
    pub async fn verify_deletion(
        &self,
        login_handle: &str,
        code: &str,
    ) -> Result<LoginOutcome<DeletionSignIn>, LoginError> {
        self.verify_request(login_handle, code, SecondAccount::No)
            .await
    }

    async fn verify_request<C: Completion>(
        &self,
        login_handle: &str,
        code: &str,
        second_account: SecondAccount,
    ) -> Result<LoginOutcome<C>, LoginError> {
        self.read_outcome(self.post("/v1/login/verify").json(&VerifyRequest {
            login_handle,
            code,
            second_account: self.second_account_flag(second_account),
        }))
        .await
    }

    fn post_start(&self, path: &str) -> RequestBuilder {
        let request = self.post(path);
        // The account site only needs the languages when choosing how to show this sign-in.
        match (self.start_language)() {
            Some(value) => request.header(ACCEPT_LANGUAGE, value),
            None => request,
        }
    }

    fn post(&self, path: &str) -> RequestBuilder {
        self.request(Method::POST, path)
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let mut url = self.origin.clone();
        url.set_path(path);
        self.http.request(method, url)
    }

    async fn send(&self, request: RequestBuilder) -> Result<Response, LoginError> {
        let response = request.send().await.map_err(|_| LoginError::Transport)?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }

        // Refusals can come from an intermediary without the service's JSON body.
        // Keep the HTTP status and any wait even if the body does not decode.
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .map(Duration::from_secs);
        let body = response.bytes().await.ok();
        // Only 409 with this exact code is this answer; its `methods` never
        // turns it into another error. A deletion's sign-in gets it too.
        if status == StatusCode::CONFLICT
            && let Some(methods) = body.as_deref().and_then(address_has_account_methods)
        {
            return Err(LoginError::AddressHasAccount { methods });
        }
        let code = body
            .as_deref()
            .and_then(|body| serde_json::from_slice::<Refusal>(body).ok())
            .map(|body| body.error);
        Err(if status == StatusCode::TOO_MANY_REQUESTS {
            LoginError::RateLimited { code, retry_after }
        } else {
            LoginError::Refused {
                status,
                code,
                retry_after,
            }
        })
    }

    async fn read_json<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, LoginError> {
        self.send(request).await?.json().await.map_err(|error| {
            if error.is_decode() {
                LoginError::InvalidReply
            } else {
                LoginError::Transport
            }
        })
    }

    async fn read_outcome<C: Completion>(
        &self,
        request: RequestBuilder,
    ) -> Result<LoginOutcome<C>, LoginError> {
        let bytes = self
            .send(request)
            .await?
            .bytes()
            .await
            .map_err(|_| LoginError::Transport)?;
        let received_at = Instant::now();
        // The raw reply can contain both credentials. Wipe the owned decoding buffer too.
        let body = Zeroizing::new(Vec::from(bytes));
        let reply: StatusReply =
            serde_json::from_slice(&body).map_err(|_| LoginError::InvalidReply)?;
        let status = match reply.status.as_str() {
            "pending" => LoginStatus::Pending,
            "slow_down" => LoginStatus::SlowDown,
            "complete" => {
                // Only a complete reply has the credentials. Other statuses can add
                // fields without being held to the shape of a completed sign-in.
                LoginStatus::Complete(C::complete(&body, received_at)?)
            }
            "expired" => LoginStatus::Expired,
            "denied" => LoginStatus::Denied,
            "provider_error" => LoginStatus::ProviderError,
            "invalid" => LoginStatus::Invalid,
            "too_many_attempts" => LoginStatus::TooManyAttempts,
            other => LoginStatus::Unknown(other.to_owned()),
        };
        Ok(LoginOutcome {
            status,
            retry_after: reply.retry_after.map(Duration::from_secs),
        })
    }
}

fn accept_language<S: AsRef<str>>(languages: impl IntoIterator<Item = S>) -> Option<HeaderValue> {
    const WEIGHTS: [&str; 5] = ["", ";q=0.9", ";q=0.8", ";q=0.7", ";q=0.6"];
    let mut tags: Vec<S> = Vec::new();
    for language in languages {
        let tag = language.as_ref();
        let mut subtags = tag.split('-');
        let primary = subtags.next().unwrap_or_default();
        // sys-locale can return raw environment values on Linux. C and POSIX
        // are process locales, not language preferences.
        if !(2..=8).contains(&primary.len())
            || !primary.bytes().all(|byte| byte.is_ascii_alphabetic())
            || tag.eq_ignore_ascii_case("POSIX")
            || !subtags.all(|part| {
                (1..=8).contains(&part.len())
                    && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            })
            || tags
                .iter()
                .any(|kept| kept.as_ref().eq_ignore_ascii_case(tag))
        {
            continue;
        }
        tags.push(language);
        if tags.len() == WEIGHTS.len() {
            break;
        }
    }
    if tags.is_empty() {
        return None;
    }

    let mut header = String::new();
    for (tag, weight) in tags.iter().zip(WEIGHTS) {
        if !header.is_empty() {
            header.push(',');
        }
        header.push_str(tag.as_ref());
        header.push_str(weight);
    }
    let mut value = HeaderValue::from_str(&header).ok()?;
    value.set_sensitive(true);
    Some(value)
}

fn seconds<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    u64::deserialize(deserializer).map(Duration::from_secs)
}

/// The ways named by an `address_has_account` refusal body, if this body is
/// one: names the app doesn't know and repeats are left out, and a missing or
/// unreadable `methods` is an empty list.
fn address_has_account_methods(bytes: &[u8]) -> Option<Vec<LoginMethod>> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    if value.get("error")?.as_str()? != "address_has_account" {
        return None;
    }
    let mut methods = Vec::new();
    if let Some(names) = value.get("methods").and_then(serde_json::Value::as_array) {
        for method in names
            .iter()
            .filter_map(serde_json::Value::as_str)
            .filter_map(LoginMethod::from_wire)
        {
            if !methods.contains(&method) {
                methods.push(method);
            }
        }
    }
    Some(methods)
}

/// What a completed sign-in's reply is read as.
pub trait Completion: Sized {
    fn complete(body: &[u8], received_at: Instant) -> Result<Self, LoginError>;
}

impl Completion for SignIn {
    fn complete(body: &[u8], received_at: Instant) -> Result<Self, LoginError> {
        let secrets: SignInSecrets =
            serde_json::from_slice(body).map_err(|_| LoginError::InvalidReply)?;
        Ok(Self {
            secrets,
            received_at,
        })
    }
}

impl Completion for DeletionSignIn {
    fn complete(body: &[u8], received_at: Instant) -> Result<Self, LoginError> {
        Self::parse(body, received_at).map_err(|_| LoginError::InvalidReply)
    }
}

#[derive(Serialize)]
struct VerifyRequest<'a> {
    login_handle: &'a str,
    code: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    second_account: Option<bool>,
}

#[derive(Deserialize)]
struct StatusReply {
    status: String,
    // Only replies that advise waiting carry this field; absence is not a zero-second wait.
    retry_after: Option<u64>,
}

#[derive(Deserialize)]
struct SignInSecrets {
    account_jwt: Zeroizing<String>,
    signin_context: Zeroizing<String>,
}

#[derive(Deserialize)]
struct Refusal {
    error: String,
}

#[cfg(test)]
mod tests;
