//! Makes a recovery passkey, or opens a passkey file with the passkey it
//! names, in AuthenticationServices, anchored to the key window.

use std::cell::{Cell, RefCell};
use std::ptr;
use std::sync::OnceLock;

use alfonso_core::sign_ins::key_import::Open;
use alfonso_core::sign_ins::passkey_file::{Ask, Made, user_handle};
use alfonso_core::wire::recovery::passkey::PrfOutput;
use dispatch2::DispatchQueue;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSWindow};
use objc2_authentication_services::{
    ASAuthorization, ASAuthorizationController, ASAuthorizationControllerDelegate,
    ASAuthorizationControllerPresentationContextProviding, ASAuthorizationError,
    ASAuthorizationErrorDomain, ASAuthorizationPlatformPublicKeyCredentialAssertion,
    ASAuthorizationPlatformPublicKeyCredentialDescriptor,
    ASAuthorizationPlatformPublicKeyCredentialProvider,
    ASAuthorizationPlatformPublicKeyCredentialRegistration,
    ASAuthorizationPublicKeyCredentialAssertionRequest,
    ASAuthorizationPublicKeyCredentialPRFAssertionInput,
    ASAuthorizationPublicKeyCredentialPRFAssertionInputValues,
    ASAuthorizationPublicKeyCredentialPRFRegistrationInput,
    ASAuthorizationPublicKeyCredentialRegistrationRequest,
    ASAuthorizationPublicKeyCredentialUserVerificationPreferenceRequired, ASAuthorizationRequest,
    ASPublicKeyCredential,
};
use objc2_core_foundation::{CFArray, CFString, CFType};
use objc2_foundation::{NSArray, NSData, NSError, NSProcessInfo, NSString};
use objc2_security::SecTask;

use super::decision::{self, Credential, Failure, Registration};
use super::{Answer, SystemPasskey};

pub(super) fn offered() -> bool {
    static OFFERED: OnceLock<bool> = OnceLock::new();
    *OFFERED.get_or_init(|| {
        autoreleasepool(|_| {
            let os_major = NSProcessInfo::processInfo()
                .operatingSystemVersion()
                .majorVersion;
            let domains = signed_domains().unwrap_or_default();
            let domains: Vec<&str> = domains.iter().map(String::as_str).collect();
            decision::can_offer(os_major, &domains)
        })
    })
}

fn signed_domains() -> Option<Vec<String>> {
    let name = CFString::from_str("com.apple.developer.associated-domains");
    // Both calls return owned CF objects; the null error argument discards
    // details because an unreadable entitlement must be treated as absent.
    let value = unsafe { SecTask::from_self(None)?.value_for_entitlement(&name, ptr::null_mut()) }?;
    let array = value.downcast_ref::<CFArray>()?;
    // Security returns an entitlement as a property list, so every array
    // element is a CF object. Check each element's type before using it.
    let array = unsafe { array.cast_unchecked::<CFType>() };
    array
        .iter()
        .map(|value| value.downcast_ref::<CFString>().map(ToString::to_string))
        .collect()
}

pub(super) struct Mac;

impl SystemPasskey for Mac {
    fn make(&self, ask: Ask, answer: Answer) {
        on_main(move |mtm| begin(ask, answer, mtm));
    }

    fn open(&self, open: Open, answer: Answer) {
        on_main(move |mtm| begin_open(open, answer, mtm));
    }
}

/// Runs `run` on the main thread, where AppKit and AuthenticationServices
/// must be used: at once from it, or queued from any other.
fn on_main(run: impl FnOnce(MainThreadMarker) + Send + 'static) {
    if let Some(mtm) = MainThreadMarker::new() {
        run(mtm);
    } else {
        DispatchQueue::main().exec_async(move || {
            run(MainThreadMarker::new().expect("main queue runs on the main thread"));
        });
    }
}

// The controller's delegate and presentation provider are weak references.
// Keep the sheet and controller alive on the main thread until the reply.
thread_local! {
    static ACTIVE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
}

fn begin(ask: Ask, answer: Answer, mtm: MainThreadMarker) {
    let Some((flow, anchor)) = Flow::new(ask.rp_id, &ask.prf_input, answer, mtm) else {
        return;
    };
    let challenge = match challenge() {
        Ok(challenge) => challenge,
        Err(made) => return flow.finish(made),
    };
    // The OS guard in System::default guarantees these PRF APIs exist.
    let request = unsafe {
        let request = flow
            .provider
            .createCredentialRegistrationRequestWithChallenge_name_userID(
                &challenge,
                &NSString::from_str(&ask.name),
                &NSData::with_bytes(&ask.user_handle),
            );
        request.setUserVerificationPreference(flow.verification);
        let prf = ASAuthorizationPublicKeyCredentialPRFRegistrationInput::initWithInputValues(
            ASAuthorizationPublicKeyCredentialPRFRegistrationInput::alloc(),
            Some(&flow.input),
        );
        request.setPrf(Some(&prf));
        request
    };
    flow.present(anchor, &request, Stage::Register, mtm);
}

/// Opens a passkey file: an assertion by the one passkey the file names,
/// with its PRF run over the file's input. Nothing is registered.
fn begin_open(open: Open, answer: Answer, mtm: MainThreadMarker) {
    let Some((flow, anchor)) = Flow::new(open.rp_id, &open.prf_input, answer, mtm) else {
        return;
    };
    flow.assert(anchor, open.credential_id, mtm);
}

fn challenge() -> Result<Retained<NSData>, Made> {
    user_handle()
        .map(|bytes| NSData::with_bytes(&bytes))
        .map_err(|error| Made::Failed(format!("Couldn’t generate a passkey challenge: {error}")))
}

struct Flow {
    provider: Retained<ASAuthorizationPlatformPublicKeyCredentialProvider>,
    input: Retained<ASAuthorizationPublicKeyCredentialPRFAssertionInputValues>,
    verification: &'static NSString,
    answer: Answer,
}

enum Stage {
    Register,
    Assert(Vec<u8>),
}

impl Flow {
    /// What every sheet needs: the window it is anchored to, and the
    /// provider for `rp_id` with its PRF run over `prf_input`, unchanged.
    /// Answers a failure instead when a sheet is already open, there is no
    /// key window, or user verification can't be required.
    fn new(
        rp_id: &str,
        prf_input: &[u8],
        answer: Answer,
        mtm: MainThreadMarker,
    ) -> Option<(Self, Retained<NSWindow>)> {
        if ACTIVE.with_borrow(Option::is_some) {
            answer(Made::Failed("A passkey sheet is already open".into()));
            return None;
        }
        let Some(anchor) = NSApplication::sharedApplication(mtm).keyWindow() else {
            answer(Made::Failed(
                "There’s no key window for the passkey sheet".into(),
            ));
            return None;
        };
        let Some(verification) =
            (unsafe { ASAuthorizationPublicKeyCredentialUserVerificationPreferenceRequired })
        else {
            answer(Made::Failed(
                "AuthenticationServices does not provide required user verification".into(),
            ));
            return None;
        };
        // The OS guard in System::default guarantees these PRF APIs exist.
        // Pass the input unchanged; AuthenticationServices handles PRF salting.
        let (provider, input) = unsafe {
            let provider =
                ASAuthorizationPlatformPublicKeyCredentialProvider::initWithRelyingPartyIdentifier(
                    ASAuthorizationPlatformPublicKeyCredentialProvider::alloc(),
                    &NSString::from_str(rp_id),
                );
            let input = ASAuthorizationPublicKeyCredentialPRFAssertionInputValues::initWithSaltInput1_saltInput2(
                ASAuthorizationPublicKeyCredentialPRFAssertionInputValues::alloc(),
                &NSData::with_bytes(prf_input),
                None,
            );
            (provider, input)
        };
        Some((
            Self {
                provider,
                input,
                verification,
                answer,
            },
            anchor,
        ))
    }

    fn assert(self, anchor: Retained<NSWindow>, id: Vec<u8>, mtm: MainThreadMarker) {
        let challenge = match challenge() {
            Ok(challenge) => challenge,
            Err(made) => return self.finish(made),
        };
        // Only the named credential can supply the PRF: the one just made,
        // or the one a passkey file was sealed for.
        let request = unsafe {
            let request = self
                .provider
                .createCredentialAssertionRequestWithChallenge(&challenge);
            let descriptor =
                ASAuthorizationPlatformPublicKeyCredentialDescriptor::initWithCredentialID(
                    ASAuthorizationPlatformPublicKeyCredentialDescriptor::alloc(),
                    &NSData::with_bytes(&id),
                );
            request.setAllowedCredentials(&NSArray::from_slice(&[&*descriptor]));
            request.setUserVerificationPreference(self.verification);
            let prf = ASAuthorizationPublicKeyCredentialPRFAssertionInput::initWithInputValues_perCredentialInputValues(
                ASAuthorizationPublicKeyCredentialPRFAssertionInput::alloc(), Some(&self.input), None,
            );
            request.setPrf(Some(&prf));
            request
        };
        self.present(anchor, &request, Stage::Assert(id), mtm);
    }

    fn present(
        self,
        anchor: Retained<NSWindow>,
        request: &ASAuthorizationRequest,
        stage: Stage,
        mtm: MainThreadMarker,
    ) {
        // The array holds exactly one platform credential request. The
        // delegate supplies its NSWindow and handles both terminal callbacks.
        let sheet = unsafe {
            let controller = ASAuthorizationController::initWithAuthorizationRequests(
                ASAuthorizationController::alloc(),
                &NSArray::from_slice(&[request]),
            );
            let sheet = Delegate::alloc(mtm).set_ivars(Sheet {
                anchor,
                controller: controller.clone(),
                pending: Cell::new(Some((self, stage))),
            });
            let sheet: Retained<Delegate> = msg_send![super(sheet), init];
            controller.setDelegate(Some(ProtocolObject::from_ref(&*sheet)));
            controller.setPresentationContextProvider(Some(ProtocolObject::from_ref(&*sheet)));
            sheet
        };
        ACTIVE.with_borrow_mut(|active| *active = Some(sheet));
        // Let the registration callback return before presenting the next
        // sheet. ACTIVE already holds the new delegate, so no other flow can
        // replace it before the main queue runs the request.
        DispatchQueue::main().exec_async(|| {
            let sheet = ACTIVE
                .with_borrow(Clone::clone)
                .expect("the queued passkey sheet is retained");
            // The delegate and key window are retained on the main thread.
            unsafe { sheet.ivars().controller.performRequests() };
        });
    }

    fn finish(self, made: Made) {
        ACTIVE.with_borrow_mut(Option::take);
        (self.answer)(made);
    }
}

struct Sheet {
    anchor: Retained<NSWindow>,
    controller: Retained<ASAuthorizationController>,
    pending: Cell<Option<(Flow, Stage)>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AlfonsoRecoveryPasskeyDelegate"]
    #[ivars = Sheet]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl ASAuthorizationControllerPresentationContextProviding for Delegate {
        #[unsafe(method_id(presentationAnchorForAuthorizationController:))]
        fn presentation_anchor(
            &self,
            _controller: &ASAuthorizationController,
        ) -> Retained<NSWindow> {
            self.ivars().anchor.clone()
        }
    }

    unsafe impl ASAuthorizationControllerDelegate for Delegate {
        #[unsafe(method(authorizationController:didCompleteWithAuthorization:))]
        fn succeeded(&self, _controller: &ASAuthorizationController, auth: &ASAuthorization) {
            self.complete(Ok(auth));
        }

        #[unsafe(method(authorizationController:didCompleteWithError:))]
        fn failed(&self, _controller: &ASAuthorizationController, error: &NSError) {
            let domain = error.domain();
            // AuthenticationServices declares cancellation by domain and code.
            let failure = if &*domain == unsafe { ASAuthorizationErrorDomain }
                && error.code() == ASAuthorizationError::Canceled.0
            {
                Failure::Cancelled
            } else {
                Failure::Failed(format!("Passkey sheet failed: {domain} ({})", error.code()))
            };
            self.complete(Err(failure));
        }
    }
);

impl Delegate {
    fn complete(&self, result: Result<&ASAuthorization, Failure>) {
        let Some((flow, stage)) = self.ivars().pending.take() else {
            return;
        };
        // Finishing or advancing can replace ACTIVE while AppKit is still
        // executing this delegate's callback.
        let _keep_alive = ACTIVE.with_borrow(Clone::clone);
        let result = result.and_then(|auth| stage.credential(auth));
        match stage {
            Stage::Register => match decision::registered(result) {
                Registration::Assert(id) => {
                    flow.assert(self.ivars().anchor.clone(), id, self.mtm())
                }
                Registration::Finish(made) => flow.finish(made),
            },
            Stage::Assert(id) => flow.finish(decision::asserted(&id, result)),
        }
    }
}

impl Stage {
    fn credential(&self, auth: &ASAuthorization) -> Result<Credential, Failure> {
        // The controller handed back a credential for the only request it
        // held. Use runtime type checks before calling platform PRF accessors.
        let (id, first) = unsafe {
            let credential = auth.credential();
            let object: &AnyObject = (*credential).as_ref();
            match self {
                Self::Register => {
                    let credential = object
                        .downcast_ref::<ASAuthorizationPlatformPublicKeyCredentialRegistration>()
                        .ok_or_else(|| {
                            Failure::Failed("Registration did not return a platform passkey".into())
                        })?;
                    (
                        credential.credentialID(),
                        credential.prf().and_then(|prf| prf.first()),
                    )
                }
                Self::Assert(_) => {
                    let credential = object
                        .downcast_ref::<ASAuthorizationPlatformPublicKeyCredentialAssertion>()
                        .ok_or_else(|| {
                            Failure::Failed("Assertion did not return a platform passkey".into())
                        })?;
                    (
                        credential.credentialID(),
                        credential.prf().map(|prf| prf.first()),
                    )
                }
            }
        };
        let id = id.to_vec();
        if id.is_empty() {
            return Err(Failure::Failed(
                "The passkey has an empty credential identifier".into(),
            ));
        }
        let first = first
            .map(|bytes| {
                PrfOutput::new(bytes.to_vec()).ok_or_else(|| {
                    Failure::Failed("The passkey returned an invalid PRF output length".into())
                })
            })
            .transpose()?;
        Ok(Credential { id, first })
    }
}
