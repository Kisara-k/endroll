//! Windows Credential Manager, the only place keys live.
use super::{Error, Result, SecretStore};

const SERVICE: &str = "agentic-models";

pub(super) struct Keyring;

fn entry(account: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, account).map_err(failed)
}

// The keyring error is not passed on: some variants carry the stored bytes.
fn failed(_: keyring::Error) -> Error {
    Error::Config("Windows Credential Manager could not be used.".into())
}

impl SecretStore for Keyring {
    fn get(&self, account: &str) -> Result<Option<String>> {
        match entry(account)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }

    fn set(&self, account: &str, value: &str) -> Result<()> {
        entry(account)?.set_password(value).map_err(failed)
    }

    fn delete(&self, account: &str) -> Result<()> {
        match entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(failed(e)),
        }
    }
}
