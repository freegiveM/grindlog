//! Device token and vault key, kept in the OS credential store (Windows
//! Credential Manager), never in the database or a config file.

use crate::error::{AppError, AppResult};

pub const SERVICE: &str = "com.freegivem.grindlog.sync";

pub trait Secrets {
    fn get(&self, name: &str) -> AppResult<Option<String>>;
    fn set(&self, name: &str, value: &str) -> AppResult<()>;
    fn delete(&self, name: &str) -> AppResult<()>;
}

pub struct Keyring;

fn err(e: keyring::Error) -> AppError {
    AppError::Sync(format!("Windows 凭据管理器：{e}"))
}

fn entry(name: &str) -> AppResult<keyring::Entry> {
    keyring::Entry::new(SERVICE, name).map_err(err)
}

impl Secrets for Keyring {
    fn get(&self, name: &str) -> AppResult<Option<String>> {
        match entry(name)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(err(e)),
        }
    }

    fn set(&self, name: &str, value: &str) -> AppResult<()> {
        entry(name)?.set_password(value).map_err(err)
    }

    fn delete(&self, name: &str) -> AppResult<()> {
        match entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(err(e)),
        }
    }
}

/// In-memory store for tests.
#[cfg(test)]
#[derive(Default)]
pub struct Memory(std::sync::Mutex<std::collections::HashMap<String, String>>);

#[cfg(test)]
impl Secrets for Memory {
    fn get(&self, name: &str) -> AppResult<Option<String>> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }

    fn set(&self, name: &str, value: &str) -> AppResult<()> {
        self.0.lock().unwrap().insert(name.into(), value.into());
        Ok(())
    }

    fn delete(&self, name: &str) -> AppResult<()> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}
