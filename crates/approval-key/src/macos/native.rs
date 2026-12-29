use std::ptr::{NonNull, null_mut};

use objc2::rc::{Retained, autoreleasepool};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFData, CFDictionary, CFError, CFMutableDictionary, CFNumber, CFRetained,
    CFString, CFType, ConcreteType, kCFAllocatorNull, kCFErrorDomainOSStatus,
};
use objc2_foundation::NSString;
use objc2_local_authentication::{LAContext, LAError, LAErrorDomain, LAPolicy};
use objc2_security::*;
use sha2::{Digest, Sha256};

use super::{
    ApprovalPublic, CreateApproval, DepositPublic, GuardKind, KeyError, KeyKind, Keychain,
};
use crate::{
    Slot,
    store::{Record, Signatures, SlotId},
};

pub(super) struct Security;

type Query = CFRetained<CFMutableDictionary<CFString, CFType>>;
const BIOMETRY_LABEL: &str = "Approval key v1: biometry or password";
const PASSWORD_LABEL: &str = "Approval key v1: password";

impl Keychain for Security {
    fn can_use_group(&self, group: &str) -> bool {
        let group = CFString::from_str(group);
        // SAFETY: SecTask supplies the current executable's signed entitlements.
        let Some(task) = (unsafe { SecTask::from_self(None) }) else {
            return false;
        };
        let entitlement = |name| {
            // SAFETY: The entitlement name is a CFString; diagnostics are not needed.
            unsafe { task.value_for_entitlement(&CFString::from_str(name), null_mut()) }
        };
        let app_id = entitlement("com.apple.application-identifier");
        if app_id.as_deref().and_then(CFType::downcast_ref::<CFString>) == Some(&*group) {
            return true;
        }
        let groups = entitlement("keychain-access-groups");
        let Some(groups) = groups.as_deref().and_then(CFType::downcast_ref::<CFArray>) else {
            return false;
        };
        // SAFETY: The entitlement is a property list, so every element is a CF object.
        let groups = unsafe { groups.cast_unchecked::<CFType>() };
        groups
            .iter()
            .any(|value| value.downcast_ref::<CFString>() == Some(&*group))
    }

    fn biometry_available(&self) -> bool {
        autoreleasepool(|_| {
            // SAFETY: The policy check does not show UI or authenticate the caller.
            unsafe {
                LAContext::new()
                    .canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthenticationWithBiometrics)
            }
            .is_ok()
        })
    }

    fn find_approval(&self, slot: &Slot, group: &str) -> Result<Record, KeyError> {
        autoreleasepool(|_| {
            // SAFETY: The fresh context is local to this lookup and cannot prompt.
            let context = unsafe { LAContext::new() };
            unsafe { context.setInteractionNotAllowed(true) };
            let (key, guard) = load_approval(slot, group, &context, false)?;
            Ok(Record::Approval {
                public: public_half(&key)?,
                guard,
            })
        })
    }

    fn create_approval(
        &self,
        slot: &Slot,
        request: CreateApproval<'_>,
    ) -> Result<Record, KeyError> {
        let label = match request.guard {
            GuardKind::BiometryOrPassword => BIOMETRY_LABEL,
            GuardKind::PasswordOnly => PASSWORD_LABEL,
            GuardKind::WindowsHello => return Err(KeyError::Backend),
        };
        let mut error = null_mut();
        // SAFETY: The protection constant, flag type and writable output follow SecAccessControl.h.
        let acl = unsafe {
            SecAccessControl::with_flags(
                None,
                kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
                request.flags,
                &mut error,
            )
        };
        let acl = cf_result(acl, error, false)?;

        let params = base_query(request.access_group);
        let private = CFMutableDictionary::<CFString, CFType>::empty();
        // SAFETY: These Security constants are valid for their dictionary positions.
        unsafe {
            params.set(kSecAttrTokenID, request.token);
            params.set(kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom);
            params.set(kSecAttrKeySizeInBits, &*CFNumber::new_i32(256));
            private.set(kSecAttrApplicationTag, &*application_tag(slot));
            private.set(kSecAttrIsPermanent, CFBoolean::new(true));
            private.set(kSecAttrLabel, &*CFString::from_str(label));
            private.set(
                kSecAttrAccessGroup,
                &*CFString::from_str(request.access_group),
            );
            private.set(kSecAttrAccessControl, &*acl);
            params.set(kSecPrivateKeyAttrs, &*private);
        }

        let mut error = null_mut();
        // SAFETY: The parameters are typed for SecKeyCreateRandomKey.
        let key = unsafe { SecKey::new_random_key(params.as_opaque(), &mut error) };
        let key = cf_result(key, error, false)?;
        match public_half(&key) {
            Ok(public) => Ok(Record::Approval {
                public,
                guard: request.guard,
            }),
            Err(error) => {
                // Roll back only the exact key just created, not a query by slot.
                let query = approval_query(slot, request.access_group);
                let keys = CFArray::from_objects(&[&*key]);
                // SAFETY: macOS takes a list of SecKey references to narrow a deletion.
                unsafe { query.set(kSecMatchItemList, &*keys) };
                delete_query(&query)?;
                Err(error)
            }
        }
    }

    fn find_deposit(&self, slot: &Slot, group: &str) -> Result<DepositPublic, KeyError> {
        let query = deposit_query(slot, group);
        // The public bytes are an attribute, not the item's secret data.
        // SAFETY: kSecReturnAttributes takes a CFBoolean.
        unsafe { query.set(kSecReturnAttributes, CFBoolean::new(true)) };
        let item = copy_item(&query, KeyKind::Deposit, false)?;
        // SAFETY: A successful attributes query only returns a dictionary with CFString keys and CFType values.
        let public = unsafe { attribute::<CFData>(&item, kSecAttrGeneric) }?;
        let public = public.to_vec().try_into().map_err(|_| KeyError::Backend)?;
        Ok(DepositPublic::new(public))
    }

    fn create_deposit(
        &self,
        slot: &Slot,
        group: &str,
        public: &DepositPublic,
        private: &[u8; 32],
    ) -> Result<(), KeyError> {
        // SAFETY: The borrowed secret remains live until after both CFData and the
        // dictionary holding it are dropped. SecItemAdd synchronously copies the data.
        let secret =
            unsafe { CFData::with_bytes_no_copy(None, private.as_ptr(), 32, kCFAllocatorNull) }
                .ok_or(KeyError::Backend)?;
        let query = deposit_query(slot, group);
        // SAFETY: SecItemAdd takes the class's documented attributes and a null result pointer.
        let status = unsafe {
            query.set(
                kSecAttrAccessible,
                kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            );
            query.set(kSecAttrGeneric, &*CFData::from_bytes(public.as_bytes()));
            query.set(kSecValueData, &*secret);
            SecItemAdd(query.as_opaque(), null_mut())
        };
        status_result(status, false)
    }

    fn delete(&self, slot: &SlotId, group: &str) -> Result<(), KeyError> {
        let query = match slot.kind {
            KeyKind::Approval => approval_query(&slot.namespace, group),
            KeyKind::Deposit => deposit_query(&slot.namespace, group),
        };
        delete_query(&query)
    }

    fn sign(
        &self,
        slot: &Slot,
        group: &str,
        expected: &ApprovalPublic,
        bytes: &[u8],
        also: &[&[u8]],
        reason: &str,
    ) -> Result<Signatures, KeyError> {
        autoreleasepool(|_| {
            // Use one fresh context per check of the person, never an authenticated
            // context from an earlier request or a recent unlock.
            // SAFETY: The fresh context takes a copied NSString and zero reuse duration.
            let context = unsafe { LAContext::new() };
            unsafe {
                context.setLocalizedReason(&NSString::from_str(reason));
                context.setTouchIDAuthenticationAllowableReuseDuration(0.0);
            }
            let (key, _) = load_approval(slot, group, &context, true)?;
            if &public_half(&key)? != expected {
                return Err(KeyError::Backend);
            }
            let sign = |bytes: &[u8]| {
                let mut error = null_mut();
                // SAFETY: The Enclave key handle, message algorithm and data are valid
                // for SecKeyCreateSignature; it enforces the key's access control.
                let signature = unsafe {
                    key.signature(
                        kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
                        &CFData::from_bytes(bytes),
                        &mut error,
                    )
                };
                Ok::<_, KeyError>(cf_result(signature, error, true)?.to_vec())
            };
            let signature = sign(bytes)?;
            if !also.is_empty() {
                // The person has just passed this context's check, which covers the
                // key's next uses through it. Should the system want to ask again all
                // the same, it may not: the text stays unsigned.
                // SAFETY: A plain property of the live context.
                unsafe { context.setInteractionNotAllowed(true) };
            }
            let others = also.iter().map(|text| sign(text).ok()).collect();
            Ok((signature, others))
        })
    }
}

fn base_query(group: &str) -> Query {
    let query: Query = CFMutableDictionary::empty();
    // SAFETY: Security provides CFString keys; these values match SecItem.h.
    unsafe {
        query.set(kSecUseDataProtectionKeychain, CFBoolean::new(true));
        query.set(kSecAttrAccessGroup, &*CFString::from_str(group));
    }
    query
}

fn application_tag(slot: &Slot) -> CFRetained<CFData> {
    let mut tag = Sha256::new();
    tag.update(b"dev.cortexkit.alfonso.approval-key/v1\0");
    tag.update(slot.service.len().to_be_bytes());
    tag.update(slot.service.as_bytes());
    tag.update(slot.account.as_bytes());
    CFData::from_bytes(&tag.finalize())
}

fn approval_query(slot: &Slot, group: &str) -> Query {
    let query = base_query(group);
    // SAFETY: These Security constants are valid for their dictionary positions.
    unsafe {
        query.set(kSecClass, kSecClassKey);
        query.set(kSecAttrApplicationTag, &*application_tag(slot));
        query.set(kSecAttrKeyClass, kSecAttrKeyClassPrivate);
        query.set(kSecAttrTokenID, kSecAttrTokenIDSecureEnclave);
    }
    query
}

fn deposit_query(slot: &Slot, group: &str) -> Query {
    let query = base_query(group);
    let service = CFString::from_str(&format!("{}.deposit-key-v1", slot.service));
    let account = CFString::from_str(&slot.account);
    // SAFETY: The service and account are CFStrings for the generic password class.
    unsafe {
        query.set(kSecClass, kSecClassGenericPassword);
        query.set(kSecAttrService, &*service);
        query.set(kSecAttrAccount, &*account);
    }
    query
}

fn load_approval(
    slot: &Slot,
    group: &str,
    context: &Retained<LAContext>,
    signing: bool,
) -> Result<(CFRetained<SecKey>, GuardKind), KeyError> {
    let query = approval_query(slot, group);
    // SAFETY: Security documents an Objective-C LAContext as the value for this
    // key. CFDictionary's object callbacks retain/release it as an ObjC object.
    unsafe {
        query.set(
            kSecUseAuthenticationContext,
            &*Retained::as_ptr(context).cast::<CFType>(),
        );
        query.set(kSecReturnAttributes, CFBoolean::new(true));
        query.set(kSecReturnRef, CFBoolean::new(true));
    }
    let item = copy_item(&query, KeyKind::Approval, signing)?;
    // SAFETY: When more than one result type is requested, SecItem returns a
    // dictionary of the attributes plus the requested references.
    let (label, key) = unsafe {
        (
            attribute::<CFString>(&item, kSecAttrLabel)?,
            attribute::<SecKey>(&item, kSecValueRef)?,
        )
    };
    let guard = match label.to_string().as_str() {
        BIOMETRY_LABEL => GuardKind::BiometryOrPassword,
        PASSWORD_LABEL => GuardKind::PasswordOnly,
        _ => return Err(KeyError::Backend),
    };
    Ok((key, guard))
}

fn public_half(private: &SecKey) -> Result<ApprovalPublic, KeyError> {
    // SAFETY: Copy the public key for the handle, never its private representation.
    let public = unsafe { private.public_key() }.ok_or(KeyError::Backend)?;
    let mut error = null_mut();
    // SAFETY: `public` is a public SecKey and `error` is valid for writing.
    let bytes = unsafe { public.external_representation(&mut error) };
    let sec1 = cf_result(bytes, error, false)?
        .to_vec()
        .try_into()
        .map_err(|_| KeyError::Backend)?;
    ApprovalPublic::from_sec1(sec1)
}

fn copy_item(query: &Query, kind: KeyKind, signing: bool) -> Result<CFRetained<CFType>, KeyError> {
    let mut item = std::ptr::null();
    // SAFETY: The query contains the documented Security attributes; `item` is writable.
    let status = unsafe { SecItemCopyMatching(query.as_opaque(), &mut item) };
    if status == errSecItemNotFound {
        return Err(KeyError::Gone(kind));
    }
    status_result(status, signing)?;
    let item = NonNull::new(item.cast_mut()).ok_or(KeyError::Backend)?;
    // SAFETY: SecItemCopyMatching transfers ownership of a CF object on success.
    Ok(unsafe { CFRetained::from_raw(item) })
}

// The caller must pass a dictionary returned by SecItem with attributes requested.
unsafe fn attribute<T: ConcreteType>(
    item: &CFType,
    name: &CFString,
) -> Result<CFRetained<T>, KeyError> {
    let dict = item
        .downcast_ref::<CFDictionary>()
        .ok_or(KeyError::Backend)?;
    // SAFETY: Security's returned dictionary uses CFString keys and CFType values.
    let dict = unsafe { dict.cast_unchecked::<CFString, CFType>() };
    dict.get(name)
        .and_then(|value| value.downcast().ok())
        .ok_or(KeyError::Backend)
}

fn delete_query(query: &Query) -> Result<(), KeyError> {
    // SAFETY: `query` contains only match parameters for SecItemDelete.
    let status = unsafe { SecItemDelete(query.as_opaque()) };
    if status == errSecItemNotFound {
        Ok(())
    } else {
        status_result(status, false)
    }
}

fn cf_result<T: objc2_core_foundation::Type>(
    value: Option<CFRetained<T>>,
    error: *mut CFError,
    signing: bool,
) -> Result<CFRetained<T>, KeyError> {
    // SAFETY: Each caller supplies the owned error output of a Security create/copy function.
    let error = NonNull::new(error).map(|ptr| unsafe { CFRetained::from_raw(ptr) });
    value.ok_or_else(|| {
        error
            .as_deref()
            .map_or(KeyError::Backend, |error| cf_error(error, signing))
    })
}

fn cf_error(error: &CFError, signing: bool) -> KeyError {
    let Some(domain) = error.domain() else {
        return KeyError::Backend;
    };
    // SAFETY: CoreFoundation and LocalAuthentication supply immutable error domains.
    if Some(&*domain) == unsafe { kCFErrorDomainOSStatus } {
        return i32::try_from(error.code())
            .ok()
            .and_then(|status| status_result(status, signing).err())
            .unwrap_or(KeyError::Backend);
    }
    if signing && domain.to_string() == unsafe { LAErrorDomain }.to_string() {
        return match LAError(error.code()) {
            LAError::AuthenticationFailed
            | LAError::UserCancel
            | LAError::UserFallback
            | LAError::SystemCancel
            | LAError::AppCancel => KeyError::CancelledOrDeclined,
            LAError::PasscodeNotSet
            | LAError::BiometryNotAvailable
            | LAError::BiometryNotEnrolled
            | LAError::BiometryLockout
            | LAError::NotInteractive => KeyError::CheckUnavailable,
            _ => KeyError::Backend,
        };
    }
    KeyError::Backend
}

#[allow(
    non_upper_case_globals,
    reason = "Security names its OSStatus constants in lower camel case"
)]
fn status_result(status: i32, signing: bool) -> Result<(), KeyError> {
    match status {
        errSecSuccess => Ok(()),
        errSecUserCanceled | errSecAuthFailed if signing => Err(KeyError::CancelledOrDeclined),
        errSecInteractionNotAllowed | errSecInteractionRequired if signing => {
            Err(KeyError::CheckUnavailable)
        }
        errSecNotAvailable
        | errSecInteractionNotAllowed
        | errSecInteractionRequired
        | errSecMissingEntitlement
        | errSecAuthFailed => Err(KeyError::StoreUnavailable),
        _ => Err(KeyError::Backend),
    }
}
