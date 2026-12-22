//! Decides whether a host key is trusted; reads and adds to `known_hosts`.

use std::fs::{self, DirBuilder};
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use russh::Preferred;
use russh::keys::known_hosts::{known_host_keys_path, learn_known_hosts_path};
use russh::keys::{Algorithm, PublicKey};

use super::ConnectionError;

/// What to do with the key a host offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Decision {
    /// It is recorded.
    Trust,
    /// Only other keys are recorded.
    RefuseChanged,
    /// No key is recorded, and new ones are not accepted.
    RefuseUnknown,
    /// No key is recorded, and new ones are accepted: record it.
    Record,
}

/// Decides on the `offered` key of a host with these `recorded` keys. A recorded key of another
/// key type counts as another key: else a false host could get in with an unrecorded key type.
pub(super) fn decide(recorded: &[PublicKey], offered: &PublicKey, accept_new: bool) -> Decision {
    if contains(recorded, offered) {
        Decision::Trust
    } else if !recorded.is_empty() {
        Decision::RefuseChanged
    } else if accept_new {
        Decision::Record
    } else {
        Decision::RefuseUnknown
    }
}

/// Compares the key data only: a whole key includes its comment.
fn contains(recorded: &[PublicKey], key: &PublicKey) -> bool {
    recorded.iter().any(|one| one.key_data() == key.key_data())
}

/// The host key algorithms to ask for, those of the `recorded` keys first, so that a host with
/// several keys presents a recorded one.
pub(super) fn algorithms(recorded: &[PublicKey]) -> Vec<Algorithm> {
    // One RSA key serves several algorithms, which differ in the hash of the signature.
    let same = |one: &Algorithm, other: &Algorithm| {
        one == other || matches!((one, other), (Algorithm::Rsa { .. }, Algorithm::Rsa { .. }))
    };
    let (mut first, rest): (Vec<_>, Vec<_>) =
        Preferred::DEFAULT.key.iter().cloned().partition(|offer| {
            let mut recorded = recorded.iter();
            recorded.any(|key| same(offer, &key.algorithm()))
        });
    first.extend(rest);
    first
}

/// The entries of one host in a `known_hosts` file.
#[derive(Debug, Clone)]
pub(super) struct KnownHosts {
    file: PathBuf,
    /// In lower case, as `known_hosts` has it.
    name: String,
    port: u16,
}

impl KnownHosts {
    pub(super) fn new(ssh_dir: &Path, name: &str, port: u16) -> Self {
        Self {
            file: ssh_dir.join("known_hosts"),
            name: name.to_lowercase(),
            port,
        }
    }

    pub(super) fn file(&self) -> &Path {
        &self.file
    }

    /// The keys recorded for the host; none when the file is missing.
    ///
    /// With `accept_new` a host without a key is an error if the file has a line that is not
    /// evaluated: it might revoke or replace the key that would be accepted.
    pub(super) fn recorded(&self, accept_new: bool) -> Result<Vec<PublicKey>, ConnectionError> {
        // Read here first, because `known_host_keys_path` takes an unreadable file for an empty one.
        let text = match fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(self.error(error)),
        };
        let keys: Vec<PublicKey> = known_host_keys_path(&self.name, self.port, &self.file)
            .map_err(|error| self.error(error))?
            .into_iter()
            .map(|(_, key)| key)
            .collect();
        if accept_new
            && keys.is_empty()
            && let Some(index) = text.lines().position(is_not_evaluated)
        {
            return Err(self.error(format!(
                "line {} has a marker, a pattern, an upper-case host name or unusual spacing, which \
                 is not supported while new host keys are accepted",
                index + 1
            )));
        }
        Ok(keys)
    }

    /// Records `key` for the host; a missing directory is created for the user only.
    pub(super) fn record(&self, key: &PublicKey) -> Result<(), ConnectionError> {
        if let Some(directory) = self.file.parent() {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(directory)
                .map_err(|error| self.error(error))?;
        }
        learn_known_hosts_path(&self.name, self.port, key, &self.file)
            .map_err(|error| self.error(error))?;
        // `learn_known_hosts_path` reports success on a full disk too.
        if !contains(&self.recorded(false)?, key) {
            return Err(self.error(io::Error::from(ErrorKind::WriteZero)));
        }
        Ok(())
    }

    fn error(&self, cause: impl ToString) -> ConnectionError {
        ConnectionError::KnownHosts {
            file: self.file.clone(),
            cause: cause.to_string(),
        }
    }
}

/// Whether `known_host_keys_path` skips a line that means something to OpenSSH.
fn is_not_evaluated(line: &str) -> bool {
    let content = line.trim();
    if content.is_empty() || content.starts_with('#') {
        return false;
    }
    let mut fields = line.split(' ');
    let host = fields.next().unwrap_or_default();
    line.contains('\t')
        || host.is_empty()
        || host.starts_with('@')
        || host.contains(['*', '?', '!'])
        // `russh` compares names case-sensitively with the lower-cased one; a hash has any case.
        || host
            .split(',')
            .any(|name| !name.starts_with('|') && name.contains(char::is_uppercase))
        || fields.take(2).any(str::is_empty)
}

#[cfg(test)]
mod tests {
    use russh::keys::{EcdsaCurve, HashAlg, parse_public_key_base64};

    use super::*;

    const ED25519: &str = "AAAAC3NzaC1lZDI1NTE5AAAAILIG2T/B0l0gaqj3puu510tu9N1OkQ4znY3LYuEm5zCF";
    const OTHER_ED25519: &str =
        "AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";

    // The public halves of throw-away keys.
    const ECDSA: &str = "\
        AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBD8Anl28pTJRZCKJPTQHTnb0+j4W7DIvT14m\
        bXtJknAzBwKnNhmcZBE9XY+hA7+hUgUOSaKFFzLjxPjkEyi0cVk=";
    const RSA: &str = "\
        AAAAB3NzaC1yc2EAAAADAQABAAABAQDHp/akczj+ryHbwSXOvUv5NOwMNoKuh/eUUugwoJvwPYJqqXZwkr0mrXzh\
        I+ugcQVC/5wmm+i+IUaLx+QQB/ThxFnXZeYLVd9g8DK6iZgZsU9sG96l+i4gPZS6x3s/EDPpi3QgXw+sRF2tATCs\
        XCujCXEzfcw6BxpGHHoiYJpd2LPI2KqVwh+tjU8cO3R1h6jg4KeSrUUvLRcztsLfvUUBZ7wD6oZrTWrWeD+IwPAs\
        UvEiiLacIRUJe8XhhSJaDanDgYfgRjlxWWuKfJqF/nEWZQ38pLMEWB1Q4xTWtfRPYQ5KSqtHpx889HhykYEKaCen\
        0RQ4QGC12xhQxedwZG99";

    fn key(base64: &str) -> PublicKey {
        parse_public_key_base64(base64).expect("a public key")
    }

    #[test]
    fn a_host_key_is_trusted_only_when_recorded() {
        let offered = key(ED25519);
        let same = key(OTHER_ED25519);
        let ecdsa = key(ECDSA);
        let mut commented = offered.clone();
        commented.set_comment("a comment");
        for (recorded, accept_new, expected) in [
            (vec![], false, Decision::RefuseUnknown),
            (vec![], true, Decision::Record),
            (vec![commented.clone()], false, Decision::Trust),
            (vec![same.clone()], false, Decision::RefuseChanged),
            (vec![same.clone()], true, Decision::RefuseChanged),
            (vec![ecdsa.clone()], false, Decision::RefuseChanged),
            (vec![ecdsa.clone()], true, Decision::RefuseChanged),
            (vec![ecdsa, same, commented], true, Decision::Trust),
        ] {
            let decision = decide(&recorded, &offered, accept_new);

            assert_eq!(decision, expected, "{recorded:?} {accept_new}");
        }
    }

    #[test]
    fn recorded_algorithms_are_asked_for_first() {
        let rsa = |hash| Algorithm::Rsa { hash };
        let p256 = Algorithm::Ecdsa {
            curve: EcdsaCurve::NistP256,
        };
        let all_rsa = [
            rsa(Some(HashAlg::Sha512)),
            rsa(Some(HashAlg::Sha256)),
            rsa(None),
        ];
        for (recorded, first) in [
            (vec![], vec![Algorithm::Ed25519]),
            (vec![key(ECDSA)], vec![p256.clone(), Algorithm::Ed25519]),
            (vec![key(RSA)], all_rsa.to_vec()),
        ] {
            let order = algorithms(&recorded);

            assert_eq!(order[..first.len()], first);
            assert_eq!(order.len(), Preferred::DEFAULT.key.len());
        }
    }

    #[test]
    fn lines_that_are_not_evaluated_are_found() {
        for (line, expected) in [
            ("", false),
            ("# a comment\twith *", false),
            ("host,10.0.0.1 ssh-ed25519 AAAA some  comment!", false),
            ("|1|c2FsdA==|aGFzaA== ssh-ed25519 AAAA", false),
            ("@revoked host ssh-ed25519 AAAA", true),
            ("@cert-authority *.lab ssh-ed25519 AAAA", true),
            ("*.lab ssh-ed25519 AAAA", true),
            ("host? ssh-ed25519 AAAA", true),
            ("!host,lab ssh-ed25519 AAAA", true),
            ("Host ssh-ed25519 AAAA", true),
            ("host\tssh-ed25519 AAAA", true),
            (" host ssh-ed25519 AAAA", true),
            ("host  ssh-ed25519 AAAA", true),
            ("host ssh-ed25519  AAAA", true),
        ] {
            assert_eq!(is_not_evaluated(line), expected, "{line}");
        }
    }

    #[test]
    fn a_hashed_entry_belongs_to_its_host() {
        let directory = tempfile::tempdir().expect("temporary directory");
        // The entry of `example.com`; a server in a test has a random port, so no fixed hash.
        let entry = format!(
            "|1|O33ESRMWPVkMYIwJ1Uw+n877jTo=|nuuC5vEqXlEZ/8BXQR7m619W6Ak= ssh-ed25519 {ED25519}\n"
        );
        fs::write(directory.path().join("known_hosts"), entry).expect("writable test directory");
        for (name, port, expected) in [
            ("Example.com", 22, vec![key(ED25519)]),
            ("example.com", 2222, vec![]),
            ("example.org", 22, vec![]),
        ] {
            let known_hosts = KnownHosts::new(directory.path(), name, port);

            let recorded = known_hosts.recorded(true).expect("a readable file");

            assert_eq!(recorded, expected, "{name} {port}");
        }
    }
}
