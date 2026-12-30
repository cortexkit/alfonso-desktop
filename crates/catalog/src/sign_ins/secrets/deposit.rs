use crate::wire::secrets::{Put, PutScope};

const ORIGIN: &str =
    "A site’s origin must be https:// followed by its host name, such as https://example.com.";
const OTP_URL: &str = "The one-time password link couldn’t be read as a URL.";
const OTP_KIND: &str =
    "Only TOTP one-time password links are supported, not counter-based (HOTP) ones.";
const OTP_DUPLICATE: &str = "The one-time password link names the same setting twice.";
const OTP_SEED: &str = "The one-time password link’s seed isn’t valid base32.";
const OTP_ALGORITHM: &str = "Only SHA1, SHA256 and SHA512 one-time passwords are supported.";
const OTP_DIGITS: &str = "A one-time password can have 6 or 8 digits.";
const OTP_PERIOD: &str = "A one-time password’s period must be between 15 and 120 seconds.";

pub fn site_login(
    name: &str,
    site: &str,
    user: &str,
    password: &str,
    code: &str,
) -> Result<Put, &'static str> {
    let origin = site_origin(site)?;
    if user.is_empty() {
        return Err("Enter the username.");
    }
    if user.len() > 256 {
        return Err("A username can be at most 256 bytes long.");
    }
    if password.is_empty() {
        return Err("Enter the password.");
    }
    check_password_len(password)?;
    let put = Put {
        name: name.into(),
        scope: PutScope::SiteLogin {
            origin: origin.into(),
        },
    };
    if put.material_len(password, user, code) > 16 * 1024 {
        return Err("This secret is too large to deposit (16 KB at most).");
    }
    if !code.is_empty() {
        check_otp(code)?;
    }
    Ok(put)
}

pub fn sudo_password(name: &str, password: &str) -> Result<Put, &'static str> {
    if password.is_empty() {
        return Err("Enter the sudo password.");
    }
    check_password_len(password)?;
    Ok(Put {
        name: name.into(),
        scope: PutScope::Sudo,
    })
}

pub(super) fn site_origin(site: &str) -> Result<&str, &'static str> {
    let site = site.trim();
    let origin = site.strip_suffix('/').unwrap_or(site);
    let host = origin.strip_prefix("https://").ok_or(ORIGIN)?;
    if host.contains(['/', '\\', ':', '@', '%', '?', '#']) || url::Host::parse(host).is_err() {
        return Err(ORIGIN);
    }
    Ok(origin)
}

pub(super) fn check_password_len(password: &str) -> Result<(), &'static str> {
    if password.len() > 1024 {
        Err("A password can be at most 1,024 bytes long.")
    } else {
        Ok(())
    }
}

fn check_otp(code: &str) -> Result<(), &'static str> {
    let (scheme, _) = code.split_once(':').ok_or(OTP_URL)?;
    if !scheme
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        || !scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+.-".contains(&b))
        || code.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(OTP_URL);
    }
    let rest = code.strip_prefix("otpauth://totp/").ok_or(OTP_KIND)?;
    let before_fragment = rest.split_once('#').map_or(rest, |(before, _)| before);
    let (_, query) = before_fragment.split_once('?').ok_or(OTP_SEED)?;
    let mut names: Vec<&str> = Vec::new();
    let mut seed = false;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if names
            .iter()
            .any(|old| query_bytes(old).eq(query_bytes(name)))
        {
            return Err(OTP_DUPLICATE);
        }
        names.push(name);
        let name_is = |key: &str| query_bytes(name).eq(key.bytes());
        if name_is("secret") {
            if !base32_seed(value) {
                return Err(OTP_SEED);
            }
            seed = true;
        } else if name_is("algorithm") {
            if !["SHA1", "SHA256", "SHA512"].iter().any(|algorithm| {
                query_bytes(value)
                    .map(|b| b.to_ascii_uppercase())
                    .eq(algorithm.bytes())
            }) {
                return Err(OTP_ALGORITHM);
            }
        } else if name_is("digits") {
            if !b"68".iter().any(|&digit| query_bytes(value).eq([digit])) {
                return Err(OTP_DIGITS);
            }
        } else if name_is("period") {
            let period = query_bytes(value).try_fold(0_u8, |n, b| {
                if b.is_ascii_digit() {
                    n.checked_mul(10)?.checked_add(b - b'0')
                } else {
                    None
                }
            });
            if !period.is_some_and(|n| (15..=120).contains(&n)) {
                return Err(OTP_PERIOD);
            }
        }
    }
    seed.then_some(()).ok_or(OTP_SEED)
}

fn base32_seed(value: &str) -> bool {
    let mut digits = 0;
    let mut padding = 0;
    for b in query_bytes(value) {
        match b.to_ascii_uppercase() {
            b'A'..=b'Z' | b'2'..=b'7' if padding == 0 => digits += 1,
            b'=' => padding += 1,
            _ => return false,
        }
    }
    digits != 0
        && matches!(digits % 8, 0 | 2 | 4 | 5 | 7)
        && (padding == 0 || padding == (8 - digits % 8) % 8)
}

// URL-encoded query values can contain a seed. Decode one byte at a time instead of
// putting the URI or any of its settings in a second plaintext string.
fn query_bytes(text: &str) -> impl Iterator<Item = u8> + '_ {
    let mut bytes = text.as_bytes();
    std::iter::from_fn(move || {
        let (&b, rest) = bytes.split_first()?;
        bytes = rest;
        if b == b'%'
            && let [hi, lo, rest @ ..] = bytes
            && let (Some(hi), Some(lo)) =
                (char::from(*hi).to_digit(16), char::from(*lo).to_digit(16))
        {
            bytes = rest;
            return Some((hi * 16 + lo) as u8);
        }
        Some(if b == b'+' { b' ' } else { b })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_site_login_checks_origin_and_value_lengths() {
        assert_eq!(
            site_login("login", "https://example.test/", "user", "password", "")
                .unwrap()
                .scope,
            PutScope::SiteLogin {
                origin: "https://example.test".into()
            },
        );
        for site in [
            "",
            "http://example.test",
            "https://example.test/path",
            "https://someone@example.test",
        ] {
            assert_eq!(
                site_login("login", site, "user", "password", ""),
                Err(ORIGIN)
            );
        }
        let check = |user: &str, password: &str, code: &str| {
            site_login("login", "https://example.test", user, password, code)
        };
        assert_eq!(check("", "password", ""), Err("Enter the username."));
        assert_eq!(check("user", "", ""), Err("Enter the password."));
        assert_eq!(
            check(&"é".repeat(129), "password", ""),
            Err("A username can be at most 256 bytes long.")
        );
        assert_eq!(
            check("user", &"é".repeat(513), ""),
            Err("A password can be at most 1,024 bytes long.")
        );
        let code = format!(
            "otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&issuer={}",
            "a".repeat(16 * 1024)
        );
        assert_eq!(
            check("user", "password", &code),
            Err("This secret is too large to deposit (16 KB at most).")
        );
    }

    #[test]
    fn secrets_site_login_checks_otp_without_changing_the_link() {
        let check = |code: &str| {
            site_login("login", "https://example.test", "user", "password", code).map(drop)
        };
        for (code, reason) in [
            ("not a URL", OTP_URL),
            ("otpauth://hotp/Test?secret=JBSWY3DPEHPK3PXP", OTP_KIND),
            (
                "otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&%73ecret=JBSWY3DPEHPK3PXP",
                OTP_DUPLICATE,
            ),
            ("otpauth://totp/Test?issuer=Test", OTP_SEED),
            ("otpauth://totp/Test?secret=JBSWY3DPEHPK3PX1", OTP_SEED),
            (
                "otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&algorithm=MD5",
                OTP_ALGORITHM,
            ),
            (
                "otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&digits=7",
                OTP_DIGITS,
            ),
            (
                "otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&period=14",
                OTP_PERIOD,
            ),
        ] {
            assert_eq!(check(code), Err(reason));
        }
        assert!(
            check(
                "otpauth://totp/Test?secret=JBSWY3DPEHPK3PXP&algorithm=SHA512&digits=8&period=120"
            )
            .is_ok()
        );
    }

    #[test]
    fn secrets_sudo_checks_only_password_presence_and_length() {
        assert_eq!(sudo_password("sudo", ""), Err("Enter the sudo password."));
        assert_eq!(
            sudo_password("sudo", &"é".repeat(513)),
            Err("A password can be at most 1,024 bytes long.")
        );
        assert_eq!(
            sudo_password("sudo", &"é".repeat(512)).unwrap().scope,
            PutScope::Sudo
        );
    }
}
