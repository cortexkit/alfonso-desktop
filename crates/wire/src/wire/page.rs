//! An agent's HTML page, which the app shows in a web view, as the iPhone app
//! does. Prefrontal seals the page (`page.bundle`): it stores the page and
//! every relative file it references as artifacts that can no longer change,
//! and records them in a manifest, itself such an artifact: each file's path
//! relative to the page, its artifact, size, SHA-256 and type, plus whether
//! the agent that wrote it may use the network.
//!
//! The app reads the manifest and every file it names, checks each file
//! against the size and SHA-256 the manifest records, and holds them all in
//! memory before the page loads ([`fetch`]). So nothing a page does later
//! reaches the daemon: the web view's scheme handler only looks a path up in
//! the files held ([`Bundle::serve`]). Scripts run only when the agent may
//! use the network or it isn't known ([`Bundle::scripts`]), as on the phone.
//!
//! A page is named either by a file of an agent's session
//! ([`Source::Path`]), by a file attached to a question ([`Source::Ask`]),
//! or by an artifact from the person's Artifacts list ([`Source::Artifact`]).
//! The contract is Prefrontal's `test-vectors/page-bundle-v1`,
//! `page-bundle-ask-v1.1` and `artifacts-list-v1` in CortexKit's prefrontal
//! repository, pinned at the tags of those names.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use subc_client_rs::{CallError, CallOptions};

use super::Op;
use super::artifacts::{self, Address, Content};
use super::conn::Conn;

/// The most files a page may hold, the most bytes one file may have and the
/// most bytes all of them together may have: Prefrontal's own limits for a
/// bundle, so a manifest past them didn't come from Prefrontal as this
/// app knows it. They are far above the reader's limit for a file's text,
/// because a page often carries its pictures inside the HTML file itself.
pub const MAX_FILES: usize = 64;
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;

/// The manifest version this app reads.
const VERSION: u64 = 1;

/// How long Prefrontal may take to seal a page. It asks the agent's file
/// provider to collect the page (up to 5 s), then reads and stores every file.
const SEAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Which page to seal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The HTML file at `path` in the session `session` of harness `harness`,
    /// as a link in that session's transcript names it.
    Path {
        harness: String,
        session: String,
        path: String,
    },
    /// The HTML file attached to question `ask`: `artifact` is the artifact
    /// id of an attachment stored as an artifact, or the attachment's place
    /// among the question's attachments as decimal text for one carried in
    /// the question itself.
    Ask { ask: String, artifact: String },
    /// The HTML artifact `artifact`, as the person's own artifact list names
    /// it. Prefrontal seals the artifact's own bytes, with the files beside
    /// the file it was published from when that file still holds the same
    /// bytes; otherwise each file the page refers to is listed as omitted.
    Artifact { artifact: String },
}

impl Source {
    fn params(&self) -> Value {
        match self {
            Source::Path {
                harness,
                session,
                path,
            } => json!({ "harness": harness, "path": path, "session": session }),
            Source::Ask { ask, artifact } => json!({ "artifact": artifact, "ask": ask }),
            Source::Artifact { artifact } => json!({ "artifact": artifact }),
        }
    }
}

/// A reference in the page that Prefrontal left out of the bundle, and why, in
/// the file provider's own words (`remote`, `not_relative`, ...).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Omitted {
    pub path: String,
    pub reason: String,
}

/// Prefrontal's answer to `page.bundle`: the manifest's artifact id.
#[derive(Debug, Deserialize)]
struct Sealed {
    bundle: String,
}

/// The manifest's artifact id in a `page.bundle` success body, as the
/// page's read takes it, for tests of recorded replies.
#[cfg(test)]
pub(super) fn sealed_bundle(reply: &[u8]) -> Result<String, String> {
    super::decode::<Sealed>(reply)
        .map(|sealed| sealed.bundle)
        .map_err(|error| error.to_string())
}

/// Whether the agent that wrote the page may use the network, as Prefrontal
/// recorded when it sealed the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    Yes,
    No,
    Unknown,
}

impl Network {
    /// A value this app doesn't know counts as no network, so a newer
    /// Prefrontal's word never turns scripts on.
    fn of(word: &str) -> Network {
        match word {
            "yes" => Network::Yes,
            "unknown" => Network::Unknown,
            _ => Network::No,
        }
    }
}

/// One file as the manifest records it.
#[derive(Clone, Debug, Deserialize)]
struct Listed {
    artifact: String,
    sha256: String,
    size: u64,
    mime: String,
}

/// The sealed manifest, as Prefrontal stores it.
#[derive(Debug, Deserialize)]
struct Manifest {
    version: u64,
    entry: String,
    files: BTreeMap<String, Listed>,
    omitted: Vec<Omitted>,
    network: String,
}

/// A file of the page, held to be served.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub mime: String,
    pub bytes: Arc<Vec<u8>>,
}

/// A page and every file it may load, read and checked.
#[derive(Clone, Debug)]
pub struct Bundle {
    /// The manifest's artifact id, which names this exact bundle.
    pub id: String,
    /// The page's own path among the files.
    pub entry: String,
    pub network: Network,
    pub omitted: Vec<Omitted>,
    files: HashMap<String, Served>,
}

impl Bundle {
    /// The file a request for `path` gets: `path` as the web view's address
    /// names it, percent-encoded, with or without a leading slash. It is
    /// decoded once and must then equal a file's path exactly. A path with an
    /// empty segment, a segment starting with a dot (`.`, `..`, a hidden
    /// file) or a backslash gets nothing, nor does a path the bundle doesn't
    /// hold.
    pub fn serve(&self, path: &str) -> Option<&Served> {
        let path = path.strip_prefix('/').unwrap_or(path);
        let decoded = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .ok()?;
        if !acceptable(&decoded) {
            return None;
        }
        self.files.get(decoded.as_ref())
    }

    /// Whether the page's scripts run: only when its agent may use the
    /// network or that isn't known, as on the phone. A page whose agent has
    /// no network shows without scripts.
    pub fn scripts(&self) -> bool {
        matches!(self.network, Network::Yes | Network::Unknown)
    }

    /// How many files the page holds, itself included.
    pub fn files(&self) -> usize {
        self.files.len()
    }

    /// The checked files, to transfer to the renderer without any disk paths.
    pub fn checked_files(&self) -> impl Iterator<Item = (&str, &Served)> {
        self.files.iter().map(|(path, file)| (path.as_str(), file))
    }

    /// Reassembles the bytes sent by the app over the renderer's private pipe.
    /// The app has already checked their hashes; reject any shape the bundle
    /// reader would not allow before serving them to the web view.
    pub fn from_renderer_pipe(
        entry: String,
        network: Network,
        files: Vec<(String, String, Vec<u8>)>,
    ) -> Option<Self> {
        if files.len() > MAX_FILES || !acceptable(&entry) {
            return None;
        }
        let mut total = 0;
        let mut served = HashMap::new();
        for (path, mime, bytes) in files {
            let size = bytes.len() as u64;
            total += size;
            if !acceptable(&path) || size > MAX_FILE_BYTES || total > MAX_TOTAL_BYTES {
                return None;
            }
            if served
                .insert(
                    path,
                    Served {
                        mime,
                        bytes: Arc::new(bytes),
                    },
                )
                .is_some()
            {
                return None;
            }
        }
        served.contains_key(&entry).then_some(Self {
            id: String::new(),
            entry,
            network,
            omitted: Vec::new(),
            files: served,
        })
    }

    /// A page of `files`, each a path, a type and its bytes, entered at
    /// `entry`, built directly rather than read from Prefrontal, which
    /// [`fetch`] does by reading Prefrontal's manifest of the page and
    /// checking every file's size and SHA-256 against it. For tests, and for
    /// the page view's measurement program, which has no daemon to ask.
    #[cfg(any(test, feature = "test-support", feature = "page-samples"))]
    pub fn from_files(
        entry: &str,
        network: Network,
        files: impl IntoIterator<Item = (String, String, Vec<u8>)>,
    ) -> Self {
        Self {
            id: "local".into(),
            entry: entry.into(),
            network,
            omitted: Vec::new(),
            files: files
                .into_iter()
                .map(|(path, mime, bytes)| {
                    let bytes = Arc::new(bytes);
                    (path, Served { mime, bytes })
                })
                .collect(),
        }
    }
}

/// The type a video named `name` plays as. A file read from this computer
/// arrives as `application/octet-stream`, which a web view refuses to play
/// with `nosniff` on, so the name's extension decides when `mime` isn't a
/// video type. None when neither says it is a video.
pub fn video_type(name: &str, mime: Option<&str>) -> Option<String> {
    let mime = mime
        .and_then(|m| m.split(';').next())
        .map(|m| m.trim().to_ascii_lowercase())
        .filter(|m| m.starts_with("video/"));
    if mime.is_some() {
        return mime;
    }
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(
        match extension.as_str() {
            "mp4" | "m4v" => "video/mp4",
            "mov" => "video/quicktime",
            "webm" => "video/webm",
            _ => return None,
        }
        .to_string(),
    )
}

impl Bundle {
    /// A page this app writes itself to play `bytes`, a video of type
    /// `mime`, in the web view's own player and its native controls. It
    /// holds only itself and the video, and, with no network, runs no
    /// script and loads nothing else.
    pub fn video(mime: &str, bytes: Vec<u8>) -> Self {
        const PAGE: &str = "<!doctype html><html><head><meta charset=\"utf-8\"><style>\
            html,body{margin:0;height:100%;background:#000}\
            video{display:block;width:100%;height:100%;object-fit:contain}\
            </style></head><body><video src=\"video\" controls autofocus playsinline \
            preload=\"metadata\"></video></body></html>";
        let files = [
            (
                "index.html",
                "text/html; charset=utf-8",
                PAGE.as_bytes().to_vec(),
            ),
            ("video", mime, bytes),
        ];
        Self {
            id: "video".into(),
            entry: "index.html".into(),
            network: Network::No,
            omitted: Vec::new(),
            files: files
                .into_iter()
                .map(|(path, mime, bytes)| {
                    let served = Served {
                        mime: mime.into(),
                        bytes: Arc::new(bytes),
                    };
                    (path.to_string(), served)
                })
                .collect(),
        }
    }
}

/// Whether `path` names a file a page may hold: relative, with no empty
/// segment, no segment starting with a dot and no backslash.
fn acceptable(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\\')
        && path
            .split('/')
            .all(|segment| !segment.is_empty() && !segment.starts_with('.'))
}

/// Reads the manifest in `bytes`, refusing one this app can't trust to be
/// Prefrontal's: another version, an entry it doesn't list, a path a page can't
/// hold, or more files or bytes than Prefrontal seals.
fn manifest(bytes: &[u8]) -> Result<Manifest, String> {
    let manifest: Manifest = serde_json::from_slice(bytes)
        .map_err(|error| format!("The page\u{2019}s manifest could not be read: {error}"))?;
    if manifest.version != VERSION {
        return Err(concat!(
            "This page was sealed by a newer ",
            crate::module_name!(PREFRONTAL),
            " than this app knows. Update the app."
        )
        .into());
    }
    if !manifest.files.contains_key(&manifest.entry) {
        return Err("The page\u{2019}s manifest doesn\u{2019}t list the page itself.".into());
    }
    if let Some(path) = manifest.files.keys().find(|path| !acceptable(path)) {
        return Err(format!(
            "The page\u{2019}s manifest names a file no page may hold: {path}"
        ));
    }
    let total: u64 = manifest.files.values().map(|file| file.size).sum();
    if manifest.files.len() > MAX_FILES
        || manifest
            .files
            .values()
            .any(|file| file.size > MAX_FILE_BYTES)
        || total > MAX_TOTAL_BYTES
    {
        return Err("This page is larger than a page may be.".into());
    }
    Ok(manifest)
}

/// Why Prefrontal didn't seal the page, in words for the person.
fn refusal(error: &CallError) -> String {
    match error {
        CallError::Module(refusal) => match refusal.code.as_str() {
            "session_unknown" => concat!(
                crate::module_name!(PREFRONTAL),
                " no longer knows the session this page came from."
            )
            .into(),
            "entry_not_html" => "This file isn\u{2019}t an HTML page.".into(),
            "entry_too_large" => "This page is too large to show.".into(),
            "ask_not_found" => concat!(
                crate::module_name!(PREFRONTAL),
                " no longer knows this question."
            )
            .into(),
            "artifact_not_on_ask" => "This file isn\u{2019}t attached to the question.".into(),
            "artifact_not_byte_backed" => "This attachment is a link, not a page.".into(),
            "operator_carrier_required" => concat!(
                crate::module_name!(PREFRONTAL),
                " doesn\u{2019}t let this app open pages."
            )
            .into(),
            _ => format!(
                concat!(
                    crate::module_name!(PREFRONTAL),
                    " couldn\u{2019}t prepare this page: {} ({})"
                ),
                refusal.message, refusal.code
            ),
        },
        other => super::out_of_reach("prefrontal", other),
    }
}

/// The bytes of artifact `id`, read through `call`.
async fn artifact<F: Future<Output = Result<Vec<u8>, CallError>>>(
    id: &str,
    call: &mut impl FnMut(Op, Value) -> F,
) -> Result<Vec<u8>, String> {
    match artifacts::read_page_file_with(&Address::Artifact(id.to_string()), &mut *call).await? {
        Content::Bytes { bytes, .. } => Ok(bytes.to_vec()),
        Content::TooLarge { size, .. } => Err(format!(
            "A file of the page is {}, larger than a page\u{2019}s file may be.",
            crate::sizes::size(size)
        )),
        Content::Failed { reason, .. } => Err(reason),
        Content::Reading => Err("A file of the page could not be read.".into()),
    }
}

/// Seals the page `source` names and reads it with every file it lists,
/// through `call`, which sends one operation with its params. Each file must
/// have the size and SHA-256 its manifest records. Pure of the daemon, so
/// tests drive it with recorded replies.
async fn fetch_with<F: Future<Output = Result<Vec<u8>, CallError>>>(
    source: &Source,
    mut call: impl FnMut(Op, Value) -> F,
) -> Result<Bundle, String> {
    let reply = call(Op::CorePageBundle, source.params())
        .await
        .map_err(|error| refusal(&error))?;
    let sealed: Sealed = super::decode(&reply).map_err(|error| {
        format!(
            "{module}\u{2019}s answer could not be read: {error}",
            module = crate::module_names::PREFRONTAL
        )
    })?;
    let listed = manifest(&artifact(&sealed.bundle, &mut call).await?)?;
    let mut files = HashMap::with_capacity(listed.files.len());
    for (path, file) in &listed.files {
        let bytes = artifact(&file.artifact, &mut call).await?;
        if bytes.len() as u64 != file.size || format!("{:x}", Sha256::digest(&bytes)) != file.sha256
        {
            return Err(format!(
                "The page\u{2019}s file {path} changed on its way to the app. Try again."
            ));
        }
        files.insert(
            path.clone(),
            Served {
                mime: file.mime.clone(),
                bytes: Arc::new(bytes),
            },
        );
    }
    Ok(Bundle {
        id: sealed.bundle,
        entry: listed.entry,
        network: Network::of(&listed.network),
        omitted: listed.omitted,
        files,
    })
}

/// Seals and reads the page `source` names, from the computer `conn`
/// reaches. A failure is logged.
pub async fn fetch(conn: Conn, source: &Source) -> Result<Bundle, String> {
    let result = fetch_with(source, |op, params| {
        let conn = conn.clone();
        async move {
            let options = match op {
                Op::CorePageBundle => CallOptions {
                    timeout: SEAL_TIMEOUT,
                    ..Default::default()
                },
                _ => super::call_options(),
            };
            conn.call(op, &params, options).await
        }
    })
    .await;
    if let Err(reason) = &result {
        log_line!("page: {source:?}: {reason}");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A video plays from a page of the app's own: its type from the name
    /// when the file came as plain bytes, no scripts, and only the page and
    /// the video to serve.
    #[test]
    fn a_video_plays_from_a_page_of_the_apps_own() {
        assert_eq!(
            video_type("open-close.mp4", Some("application/octet-stream")).as_deref(),
            Some("video/mp4")
        );
        assert_eq!(
            video_type("clip", Some("video/webm; codecs=vp9")).as_deref(),
            Some("video/webm")
        );
        assert_eq!(
            video_type("take.MOV", None).as_deref(),
            Some("video/quicktime")
        );
        assert_eq!(video_type("notes.md", Some("text/markdown")), None);

        let page = Bundle::video("video/mp4", b"....".to_vec());
        assert!(!page.scripts());
        assert_eq!(page.files(), 2);
        let entry = page.serve(&page.entry).expect("the page serves itself");
        let html = String::from_utf8_lossy(&entry.bytes);
        assert!(html.contains("<video src=\"video\" controls"), "{html}");
        assert!(!html.contains("<script"));
        let video = page.serve("/video").expect("the page serves the video");
        assert_eq!(video.mime, "video/mp4");
        assert_eq!(video.bytes.as_slice(), b"....");
    }

    fn vector(name: &str) -> Value {
        let text = match name {
            "bundle-with-omitted" => fixture!("page-bundle-v1/bundle-with-omitted.json"),
            "manifest-with-omitted" => fixture!("page-bundle-v1/manifest-with-omitted.json"),
            "network-yes" => fixture!("page-bundle-v1/bundle-remote-network-yes.json"),
            "network-no" => fixture!("page-bundle-v1/bundle-remote-network-no.json"),
            "reused" => fixture!("page-bundle-v1/bundle-reused.json"),
            "session-unknown" => fixture!("page-bundle-v1/refused-session-unknown.json"),
            "not-html" => fixture!("page-bundle-v1/refused-entry-not-html.json"),
            "ask" => fixture!("page-bundle-ask-v1.1/sibling-attachments.json"),
            "ask-not-found" => fixture!("page-bundle-ask-v1.1/refused-ask-not-found.json"),
            "listed-alone" => fixture!("artifacts-list-v1/bundle-entry-alone.json"),
            "listed-siblings" => fixture!("artifacts-list-v1/bundle-siblings-collected.json"),
            "listed-not-html" => fixture!("artifacts-list-v1/refused-entry-not-html.json"),
            other => panic!("no vector {other}"),
        };
        serde_json::from_str(text).unwrap()
    }

    /// The bytes of page file `path` as recorded by AFT, the module that
    /// collects a page's files for Prefrontal, which the manifest sample lists
    /// by size and SHA-256.
    fn site(path: &str) -> Vec<u8> {
        let bytes: &[u8] = match path {
            "app.js" => include_bytes!("../../../../fixtures/aft-page-collect-v1/site/app.js"),
            "css/site.css" => {
                include_bytes!("../../../../fixtures/aft-page-collect-v1/site/css/site.css")
            }
            "img/bg.png" => {
                include_bytes!("../../../../fixtures/aft-page-collect-v1/site/img/bg.png")
            }
            "img/icon.png" => {
                include_bytes!("../../../../fixtures/aft-page-collect-v1/site/img/icon.png")
            }
            "img/logo mark.png" => {
                include_bytes!("../../../../fixtures/aft-page-collect-v1/site/img/logo mark.png")
            }
            "img/logo@2x.png" => {
                include_bytes!("../../../../fixtures/aft-page-collect-v1/site/img/logo@2x.png")
            }
            "index.html" => {
                include_bytes!("../../../../fixtures/aft-page-collect-v1/site/index.html")
            }
            other => panic!("no site file {other}"),
        };
        bytes.to_vec()
    }

    /// A call answered as recorded.
    type Answers = Box<dyn FnMut(Op, Value) -> std::future::Ready<Result<Vec<u8>, CallError>>>;

    /// The calls an [`Answers`] was sent, in order.
    type Sent = std::rc::Rc<std::cell::RefCell<Vec<(Op, Value)>>>;

    /// Answers each call as Prefrontal and its artifacts would for sample
    /// `name`: `page.bundle` with the sample's reply, the manifest artifact
    /// with the sample's manifest (or, for a sample without one, the manifest
    /// sample's), and each file's artifact with AFT's bytes, one byte changed
    /// in the file `changed` names. The sample's marked-up ids stand for the
    /// real ones.
    fn core(name: &'static str, changed: Option<&'static str>) -> (Answers, Sent) {
        let sample = vector(name);
        let manifest = match sample.get("manifest") {
            Some(manifest) => serde_json::to_vec(manifest).unwrap(),
            None => serde_json::to_vec(&vector("manifest-with-omitted")["manifest"]).unwrap(),
        };
        let listed: Manifest = serde_json::from_slice(&manifest).unwrap();
        let mut content: HashMap<String, Vec<u8>> = listed
            .files
            .iter()
            .map(|(path, file)| {
                let mut bytes = site(path);
                if changed == Some(path.as_str()) {
                    bytes[0] ^= 1;
                }
                (file.artifact.clone(), bytes)
            })
            .collect();
        let bundle = sample["reply"]["result"]["bundle"]
            .as_str()
            .unwrap()
            .to_string();
        content.insert(bundle, manifest);
        answering(&sample, content)
    }

    /// Answers `page.bundle` with `sample`'s reply, and each artifact read
    /// with its bytes in `content`, by artifact id, recording every call.
    fn answering(sample: &Value, content: HashMap<String, Vec<u8>>) -> (Answers, Sent) {
        let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = sent.clone();
        let reply = serde_json::to_vec(&sample["reply"]).unwrap();
        let call = Box::new(move |op: Op, params: Value| {
            log.borrow_mut().push((op, params.clone()));
            std::future::ready(match op {
                Op::CorePageBundle => Ok(reply.clone()),
                Op::CoreArtifactStat => {
                    let bytes = &content[params["artifactId"].as_str().unwrap()];
                    Ok(serde_json::to_vec(&json!({ "result": {
                        "mime": "application/octet-stream",
                        "sealed": false,
                        "size": bytes.len(),
                    }}))
                    .unwrap())
                }
                Op::CoreArtifactRange => {
                    let bytes = &content[params["artifactId"].as_str().unwrap()];
                    let offset = params["offset"].as_u64().unwrap() as usize;
                    let length = params["length"].as_u64().unwrap() as usize;
                    Ok(bytes[offset..(offset + length).min(bytes.len())].to_vec())
                }
                other => panic!("unexpected {other:?}"),
            })
        });
        (call, sent)
    }

    /// Answers as Prefrontal would for an `artifacts-list-v1` bundle sample.
    /// That sample records each file's size and SHA-256 but not its bytes,
    /// so each file is answered with bytes of this test's own, and the
    /// manifest served records their size and SHA-256 in place of the
    /// sample's. Paths, artifacts, types, the entry, the network and what
    /// was left out stay as recorded.
    fn by_artifact(sample: &Value) -> (Answers, Sent) {
        let mut manifest = sample["manifest"].clone();
        let mut content = HashMap::new();
        for (path, file) in manifest["files"].as_object_mut().unwrap() {
            let bytes = format!("{path}, as this test holds it").into_bytes();
            file["size"] = json!(bytes.len());
            file["sha256"] = json!(format!("{:x}", Sha256::digest(&bytes)));
            content.insert(file["artifact"].as_str().unwrap().to_string(), bytes);
        }
        let bundle = sample["reply"]["result"]["bundle"].as_str().unwrap();
        content.insert(bundle.into(), serde_json::to_vec(&manifest).unwrap());
        answering(sample, content)
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[test]
    fn a_page_is_asked_for_as_core_records_it() {
        let path = &vector("bundle-with-omitted")["request"];
        let source = Source::Path {
            harness: path["params"]["harness"].as_str().unwrap().into(),
            session: path["params"]["session"].as_str().unwrap().into(),
            path: path["params"]["path"].as_str().unwrap().into(),
        };
        assert_eq!(path["method"], Op::CorePageBundle.name());
        assert_eq!(source.params(), path["params"]);
        let ask = &vector("ask")["request"];
        let source = Source::Ask {
            ask: ask["params"]["ask"].as_str().unwrap().into(),
            artifact: ask["params"]["artifact"].as_str().unwrap().into(),
        };
        assert_eq!(source.params(), ask["params"]);
        let listed = &vector("listed-alone")["request"];
        let source = Source::Artifact {
            artifact: listed["params"]["artifact"].as_str().unwrap().into(),
        };
        assert_eq!(listed["method"], Op::CorePageBundle.name());
        assert_eq!(source.params(), listed["params"]);
    }

    /// A page opened from the artifact list is sealed by its artifact id
    /// and then read as any page is: the manifest, every file it lists read
    /// whole and checked, and the files Prefrontal left out kept with why.
    #[test]
    fn a_listed_artifact_is_sealed_by_its_id_and_read_as_any_page() {
        for (name, files) in [("listed-alone", 1), ("listed-siblings", 3)] {
            let sample = vector(name);
            let params = sample["request"]["params"].clone();
            let source = Source::Artifact {
                artifact: params["artifact"].as_str().unwrap().into(),
            };
            let (call, sent) = by_artifact(&sample);
            let bundle = run(fetch_with(&source, call)).unwrap();
            let reply = &sample["reply"]["result"];
            assert_eq!(bundle.id, reply["bundle"].as_str().unwrap(), "{name}");
            assert_eq!(bundle.entry, reply["entry"].as_str().unwrap(), "{name}");
            assert_eq!(bundle.files(), files, "{name}");
            assert_eq!(bundle.network, Network::Unknown, "{name}");
            let omitted: Vec<Omitted> = serde_json::from_value(reply["omitted"].clone()).unwrap();
            assert_eq!(bundle.omitted, omitted, "{name}");
            for path in sample["manifest"]["files"].as_object().unwrap().keys() {
                let served = bundle
                    .serve(path)
                    .unwrap_or_else(|| panic!("{name}: {path}"));
                assert_eq!(
                    served.mime,
                    sample["manifest"]["files"][path]["mime"].as_str().unwrap()
                );
            }
            // One seal, by the artifact alone, then the manifest and each
            // file, nothing more.
            let sent = sent.borrow();
            assert_eq!(sent[0], (Op::CorePageBundle, params), "{name}");
            assert_eq!(
                sent.iter()
                    .filter(|(op, _)| *op == Op::CorePageBundle)
                    .count(),
                1
            );
            assert_eq!(
                sent.iter()
                    .filter(|(op, _)| *op == Op::CoreArtifactStat)
                    .count(),
                files + 1,
                "{name}"
            );
        }
        let alone = vector("listed-alone");
        let (call, _) = by_artifact(&alone);
        let source = Source::Artifact {
            artifact: "art".into(),
        };
        let bundle = run(fetch_with(&source, call)).unwrap();
        assert_eq!(
            bundle.omitted,
            [Omitted {
                path: "style.css".into(),
                reason: "source_missing".into(),
            }]
        );
    }

    #[test]
    fn a_sealed_page_is_read_whole_and_each_file_checked() {
        let source = Source::Path {
            harness: "opencode".into(),
            session: "ses".into(),
            path: "site/index.html".into(),
        };
        let (call, sent) = core("bundle-with-omitted", None);
        let bundle = run(fetch_with(&source, call)).unwrap();
        assert_eq!(bundle.id, "<bundle>");
        assert_eq!(bundle.entry, "index.html");
        assert_eq!(bundle.files(), 7);
        assert_eq!(bundle.network, Network::Unknown);
        assert!(bundle.scripts());
        assert_eq!(bundle.omitted[0].reason, "remote");
        let page = bundle.serve("/index.html").unwrap();
        assert_eq!(page.mime, "text/html");
        assert_eq!(*page.bytes, site("index.html"));
        // The page, then the manifest, then every file, nothing more.
        let ops: Vec<Op> = sent.borrow().iter().map(|(op, _)| *op).collect();
        assert_eq!(ops[0], Op::CorePageBundle);
        assert_eq!(
            ops.iter().filter(|op| **op == Op::CoreArtifactStat).count(),
            8
        );
        // A file whose bytes differ from what the manifest records is
        // refused, and so is the page.
        let (call, _) = core("bundle-with-omitted", Some("app.js"));
        let failed = run(fetch_with(&source, call)).unwrap_err();
        assert!(failed.contains("app.js changed"), "{failed}");
    }

    /// A page that carries its pictures inside its HTML file is larger than
    /// the reader's limit for a file's text, and still reaches the web view
    /// whole.
    #[test]
    fn a_page_with_its_pictures_inside_is_read_whole() {
        let mut sample = vector("listed-alone");
        let entry = sample["manifest"]["entry"].as_str().unwrap().to_string();
        let bytes = vec![b'a'; artifacts::MAX_BYTES as usize + 1];
        let file = &mut sample["manifest"]["files"][&entry];
        file["size"] = json!(bytes.len());
        file["sha256"] = json!(format!("{:x}", Sha256::digest(&bytes)));
        let content = HashMap::from([
            (
                file["artifact"].as_str().unwrap().to_string(),
                bytes.clone(),
            ),
            (
                sample["reply"]["result"]["bundle"].as_str().unwrap().into(),
                serde_json::to_vec(&sample["manifest"]).unwrap(),
            ),
        ]);
        let source = Source::Artifact {
            artifact: "art".into(),
        };
        let (call, _) = answering(&sample, content);
        let bundle = run(fetch_with(&source, call)).unwrap();
        assert_eq!(*bundle.serve(&entry).unwrap().bytes, bytes);
        // The renderer's pipe takes it as well.
        let files = vec![(entry.clone(), "text/html".into(), bytes)];
        assert!(Bundle::from_renderer_pipe(entry, Network::No, files).is_some());
    }

    #[test]
    fn scripts_run_only_where_the_agent_may_use_the_network() {
        let source = Source::Path {
            harness: "broca".into(),
            session: "ses".into(),
            path: "site/index.html".into(),
        };
        let (call, _) = core("network-yes", None);
        assert!(run(fetch_with(&source, call)).unwrap().scripts());
        let (call, _) = core("network-no", None);
        let bundle = run(fetch_with(&source, call)).unwrap();
        assert_eq!(bundle.network, Network::No);
        assert!(!bundle.scripts());
        // A word a newer Prefrontal may send turns no scripts on.
        assert_eq!(Network::of("sometimes"), Network::No);
    }

    #[test]
    fn a_page_serves_only_the_files_its_manifest_lists() {
        let source = Source::Path {
            harness: "opencode".into(),
            session: "ses".into(),
            path: "site/index.html".into(),
        };
        let (call, _) = core("bundle-with-omitted", None);
        let bundle = run(fetch_with(&source, call)).unwrap();
        // Decoded once, then compared exactly.
        assert!(bundle.serve("img/logo%20mark.png").is_some());
        assert!(bundle.serve("img/logo@2x.png").is_some());
        assert!(bundle.serve("css/site.css").is_some());
        for refused in [
            "",
            "/",
            "css/missing.css",
            "../index.html",
            "img/../index.html",
            "%2e%2e/index.html",
            "./index.html",
            ".hidden",
            "img//bg.png",
            "img\\bg.png",
            "img/logo%2520mark.png",
            "IMG/bg.png",
        ] {
            assert!(bundle.serve(refused).is_none(), "{refused} was served");
        }
    }

    #[test]
    fn a_manifest_core_wouldnt_seal_is_refused() {
        let mut sample = vector("manifest-with-omitted")["manifest"].clone();
        let read = |value: &Value| manifest(&serde_json::to_vec(value).unwrap());
        assert!(read(&sample).is_ok());
        let mut newer = sample.clone();
        newer["version"] = json!(2);
        assert!(
            read(&newer)
                .unwrap_err()
                .contains("newer Agent Coordination")
        );
        let mut no_entry = sample.clone();
        no_entry["entry"] = json!("missing.html");
        assert!(read(&no_entry).is_err());
        let mut hidden = sample.clone();
        hidden["files"][".env"] = sample["files"]["app.js"].clone();
        assert!(read(&hidden).unwrap_err().contains(".env"));
        sample["files"]["app.js"]["size"] = json!(MAX_FILE_BYTES + 1);
        assert!(read(&sample).unwrap_err().contains("larger"));
        let mut many = vector("manifest-with-omitted")["manifest"].clone();
        for i in 0..MAX_FILES {
            many["files"][format!("f{i}.js")] = many["files"]["app.js"].clone();
        }
        assert!(read(&many).unwrap_err().contains("larger"));
    }

    #[test]
    fn a_refused_page_says_why() {
        for (name, words) in [
            ("session-unknown", "no longer knows the session"),
            ("not-html", "isn\u{2019}t an HTML page"),
            ("ask-not-found", "no longer knows this question"),
            ("listed-not-html", "isn\u{2019}t an HTML page"),
        ] {
            let reply = &vector(name)["reply"];
            let error = CallError::Module(subc_protocol::ErrorBody::new(
                reply["code"].as_str().unwrap(),
                reply["message"].as_str().unwrap(),
            ));
            let said = refusal(&error);
            assert!(said.contains(words), "{name}: {said}");
        }
    }
}
