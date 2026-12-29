//! Use the same per-connection keys as the existing desktop application.
use anyhow::Result;

pub(super) enum Action {
    Read,
    Store { username: String, token: String },
    Delete,
}

#[cfg(target_os = "linux")]
pub(super) async fn access(id: &str, action: Action) -> Result<Option<String>> {
    const LABEL: &str = "zed-github-account";
    let key = format!("rovar-server/{id}");
    let keyring = oo7::Keyring::new().await?;
    keyring.unlock().await?;
    if let Action::Store { username, token } = action {
        keyring
            .create_item(
                LABEL,
                &vec![("url", &key), ("username", &username)],
                token.into_bytes(),
                true,
            )
            .await?;
        return Ok(None);
    }
    for item in keyring.search_items(&vec![("url", &key)]).await? {
        if item.label().await? != LABEL {
            continue;
        }
        if matches!(action, Action::Delete) {
            item.delete().await?;
        } else {
            item.unlock().await?;
            return Ok(Some(String::from_utf8(item.secret().await?.to_vec())?));
        }
    }
    Ok(None)
}

#[cfg(any(target_os = "macos", windows))]
pub(super) async fn access(id: &str, action: Action) -> Result<Option<String>> {
    let key = format!("rovar-server/{id}");
    solor_io::run_blocking_when_ready(move || perform(&key, action)).await?
}

#[cfg(windows)]
fn perform(key: &str, action: Action) -> Result<Option<String>> {
    use windows_sys::Win32::{
        Foundation::ERROR_NOT_FOUND,
        Security::Credentials::{
            CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
            CredReadW, CredWriteW,
        },
    };
    let mut key = format!("zed:url={key}")
        .encode_utf16()
        .chain([0])
        .collect::<Vec<_>>();
    // The UTF-16 keys and password buffer stay alive for each synchronous call.
    let success = match action {
        Action::Store { username, token } => {
            let mut user = username.encode_utf16().chain([0]).collect::<Vec<_>>();
            let mut bytes = token.into_bytes();
            let value = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: key.as_mut_ptr(),
                CredentialBlobSize: bytes.len().try_into()?,
                CredentialBlob: bytes.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                UserName: user.as_mut_ptr(),
                ..Default::default()
            };
            unsafe { CredWriteW(&value, 0) }
        }
        Action::Read => {
            let mut value = std::ptr::null_mut();
            let found = unsafe { CredReadW(key.as_ptr(), CRED_TYPE_GENERIC, 0, &mut value) };
            if found != 0 {
                // CredRead owns the blob until the single CredFree below.
                let bytes = unsafe {
                    let len = (*value).CredentialBlobSize as usize;
                    let bytes = (len > 0)
                        .then(|| std::slice::from_raw_parts((*value).CredentialBlob, len).to_vec());
                    CredFree(value.cast());
                    bytes
                };
                return Ok(bytes.map(String::from_utf8).transpose()?);
            }
            found
        }
        Action::Delete => unsafe { CredDeleteW(key.as_ptr(), CRED_TYPE_GENERIC, 0) },
    };
    if success == 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_NOT_FOUND as i32) {
            return Err(error.into());
        }
    }
    Ok(None)
}

#[cfg(target_os = "macos")]
fn perform(key: &str, action: Action) -> Result<Option<String>> {
    use core_foundation::{
        base::TCFType, boolean::CFBoolean, data::CFData, dictionary::CFDictionary, string::CFString,
    };
    use security_framework_sys::{base::errSecItemNotFound, item::*, keychain_item::*};
    // Security.framework exports immutable CFString constants. Only the
    // successful CopyMatching call returns an owned object.
    unsafe {
        let mut attrs = vec![
            (
                CFString::wrap_under_get_rule(kSecClass),
                CFString::wrap_under_get_rule(kSecClassInternetPassword).into_CFType(),
            ),
            (
                CFString::wrap_under_get_rule(kSecAttrServer),
                CFString::from(key).into_CFType(),
            ),
        ];
        let query = CFDictionary::from_CFType_pairs(&attrs);
        let status = match action {
            Action::Read => {
                attrs.push((
                    CFString::wrap_under_get_rule(kSecReturnData),
                    CFBoolean::true_value().into_CFType(),
                ));
                let query = CFDictionary::from_CFType_pairs(&attrs);
                let mut result = std::ptr::null();
                let status = SecItemCopyMatching(query.as_concrete_TypeRef(), &mut result);
                if status == 0 {
                    let data = CFData::wrap_under_create_rule(result.cast());
                    return Ok(Some(String::from_utf8(data.bytes().to_vec())?));
                }
                status
            }
            Action::Store { username, token } => {
                let values = [
                    (
                        CFString::wrap_under_get_rule(kSecAttrAccount),
                        CFString::from(username.as_str()).into_CFType(),
                    ),
                    (
                        CFString::wrap_under_get_rule(kSecValueData),
                        CFData::from_buffer(token.as_bytes()).into_CFType(),
                    ),
                ];
                let update = CFDictionary::from_CFType_pairs(&values);
                let status =
                    SecItemUpdate(query.as_concrete_TypeRef(), update.as_concrete_TypeRef());
                if status == errSecItemNotFound {
                    attrs.extend(values);
                    let create = CFDictionary::from_CFType_pairs(&attrs);
                    SecItemAdd(create.as_concrete_TypeRef(), std::ptr::null_mut())
                } else {
                    status
                }
            }
            Action::Delete => SecItemDelete(query.as_concrete_TypeRef()),
        };
        anyhow::ensure!(
            status == 0 || status == errSecItemNotFound,
            "Keychain error {status}"
        );
    }
    Ok(None)
}
