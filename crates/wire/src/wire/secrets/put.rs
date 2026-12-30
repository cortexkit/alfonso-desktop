use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use subc_protocol::{BindIdentity, RouteTarget};
use zeroize::Zeroizing;

use super::super::secret_rule::{self, Port};
use super::super::{Op, request_route};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct HostRule {
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_prefix: Option<String>,
    #[serde(
        default,
        deserialize_with = "Port::member",
        skip_serializing_if = "Option::is_none"
    )]
    pub port: Option<Port>,
}

impl HostRule {
    fn prefix(&self) -> &str {
        self.path_prefix.as_deref().unwrap_or_default()
    }

    pub fn address(&self) -> String {
        secret_rule::address(&self.host, self.port)
    }

    pub fn text(&self) -> String {
        secret_rule::text(&self.host, self.port, self.prefix())
    }
}

/// A checked form may keep its name and scope, but never the values it will store.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Put {
    pub name: String,
    pub scope: PutScope,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PutScope {
    AgentApiKey {
        rules: Vec<HostRule>,
        location: String,
    },
    SiteLogin {
        origin: String,
    },
    Sudo,
}

/// The form moves its values here only after the person confirms the store.
pub struct PutValues {
    value: Zeroizing<String>,
    user: Zeroizing<String>,
    code: Zeroizing<String>,
}

impl PutValues {
    pub fn new(value: String, user: String, code: String) -> Self {
        Self {
            value: Zeroizing::new(value),
            user: Zeroizing::new(user),
            code: Zeroizing::new(code),
        }
    }
}

pub type PutRequest = (RouteTarget, BindIdentity, PutBody);

/// Only the transport may read the serialized value; logging it is never useful.
pub struct PutBody(Zeroizing<Vec<u8>>);

impl AsRef<[u8]> for PutBody {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for PutBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PutBody([redacted])")
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Scope<'a> {
    AgentApiKey {
        #[serde(flatten, skip_serializing_if = "Option::is_none")]
        host: Option<&'a HostRule>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rules: Option<&'a [HostRule]>,
        location: &'a str,
    },
    SiteLogin {
        origin: &'a str,
    },
    LocalProgram {
        program: &'static str,
        #[serde(rename = "use")]
        purpose: &'static str,
        targets: [Target; 1],
    },
}

#[derive(Serialize)]
struct Target {
    user: &'static str,
}

impl Put {
    fn wire_scope(&self) -> Scope<'_> {
        match &self.scope {
            PutScope::AgentApiKey { rules, location } => {
                // The vault takes a wildcard, and a port, only in a list of
                // rules, also where it is the only one.
                let host = match rules.as_slice() {
                    [only] if !only.host.starts_with("*.") && only.port.is_none() => Some(only),
                    _ => None,
                };
                Scope::AgentApiKey {
                    host,
                    rules: host.is_none().then_some(rules),
                    location,
                }
            }
            PutScope::SiteLogin { origin } => Scope::SiteLogin { origin },
            PutScope::Sudo => Scope::LocalProgram {
                program: "sudo",
                purpose: "sudo_password",
                targets: [Target { user: "root" }],
            },
        }
    }

    /// Name the scope the person authorizes without holding any secret values.
    pub fn choice(&self) -> String {
        serde_json::to_string(&self.wire_scope()).expect("fixed scope fields encode")
    }

    pub fn request(&self, values: PutValues) -> PutRequest {
        #[derive(Serialize)]
        struct Envelope<'a> {
            method: &'static str,
            params: Params<'a>,
        }

        #[derive(Serialize)]
        struct Params<'a> {
            op: &'static str,
            v: u8,
            name: &'a str,
            #[serde(flatten)]
            scope: Scope<'a>,
            material_b64url: &'a str,
        }

        let fields = self.fields(&values.value, &values.user, &values.code);
        let material = encode_material(&fields);
        drop(values);

        let op = Op::VaultOperator;
        let message = Envelope {
            method: op.name(),
            params: Params {
                op: "admin.secret_put",
                v: 2,
                name: &self.name,
                scope: self.wire_scope(),
                material_b64url: &material,
            },
        };

        sensitive_request(op, &message)
    }

    fn fields<'a>(&self, value: &'a str, user: &'a str, code: &'a str) -> Fields<'a> {
        let login = matches!(self.scope, PutScope::SiteLogin { .. });
        if login {
            Fields::login(user, value, code)
        } else {
            Fields::key(value)
        }
    }

    pub fn material_len(&self, value: &str, user: &str, code: &str) -> usize {
        self.fields(value, user, code).len()
    }
}

pub(super) fn sensitive_request(op: Op, message: &impl Serialize) -> PutRequest {
    #[derive(Default)]
    struct Size(usize);
    impl std::io::Write for Size {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    // Avoid reallocating after any part of the material has been written.
    let mut size = Size::default();
    serde_json::to_writer(&mut size, message).expect("fixed request fields encode");
    let mut body = Zeroizing::new(Vec::with_capacity(size.0));
    serde_json::to_writer(&mut *body, message).expect("fixed request fields encode");
    let (target, identity) = request_route(op);
    (target, identity, PutBody(body))
}

pub(super) fn encode_material(fields: &Fields<'_>) -> Zeroizing<String> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(fields.len()));
    for field in fields.iter() {
        bytes.extend_from_slice(&(field.len() as u64).to_le_bytes());
        bytes.extend_from_slice(field.as_bytes());
    }
    let mut material = Zeroizing::new(String::with_capacity(bytes.len().div_ceil(3) * 4));
    URL_SAFE_NO_PAD.encode_string(&bytes, &mut material);
    material
}

const MATERIAL_TAG: &str = "ck-secret-deposit-plaintext/v1";

pub(super) struct Fields<'a> {
    parts: [&'a str; 4],
    count: usize,
}

impl<'a> Fields<'a> {
    pub(super) fn login(user: &'a str, value: &'a str, code: &'a str) -> Self {
        Self {
            parts: [MATERIAL_TAG, user, value, code],
            count: 4,
        }
    }

    pub(super) fn key(value: &'a str) -> Self {
        Self {
            parts: [MATERIAL_TAG, value, "", ""],
            count: 2,
        }
    }

    fn iter(&self) -> impl Iterator<Item = &'a str> {
        self.parts[..self.count].iter().copied()
    }

    fn len(&self) -> usize {
        self.iter().map(|field| 8 + field.len()).sum()
    }
}
