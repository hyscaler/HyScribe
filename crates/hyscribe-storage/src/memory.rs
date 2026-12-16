// SPDX-License-Identifier: AGPL-3.0-or-later

//! A store in memory for tests of what sits above [`Objects`]: it keeps
//! objects in a map and can be told to fail a call, as a store that is
//! down, slow or refusing does.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::xml::Entry;
use crate::{Condition, Error, Key, Meta, Object, Objects, PutOptions, Stored};

/// The calls of [`Objects`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// `put`.
    Put,
    /// `get`.
    Get,
    /// `head`.
    Head,
    /// `list`.
    List,
    /// `delete`.
    Delete,
}

/// Decides whether a call fails, from the call and the key or prefix.
type Fault = Arc<dyn Fn(Call, &str) -> bool + Send + Sync>;

/// An object kept in memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    /// The bytes.
    pub bytes: Vec<u8>,
    /// How the object was put.
    pub options: PutOptions,
}

/// Objects in a map.
#[derive(Default)]
pub struct Memory {
    objects: Mutex<BTreeMap<String, Held>>,
    calls: Mutex<Vec<(Call, String)>>,
    fault: Mutex<Option<Fault>>,
}

impl Memory {
    /// An empty store.
    pub fn new() -> Memory {
        Memory::default()
    }

    /// Makes every call for which `fault` holds fail as a store that is down.
    pub fn fail_when(&self, fault: impl Fn(Call, &str) -> bool + Send + Sync + 'static) {
        self.set_fault(Some(Arc::new(fault)));
    }

    /// Stops failing.
    pub fn recover(&self) {
        self.set_fault(None);
    }

    fn set_fault(&self, fault: Option<Fault>) {
        if let Ok(mut held) = self.fault.lock() {
            *held = fault;
        }
    }

    /// Puts an object as if it was there already.
    pub fn insert(&self, key: &str, bytes: &[u8]) {
        let stored = Held {
            bytes: bytes.to_vec(),
            options: PutOptions::default(),
        };
        if let Ok(mut objects) = self.objects.lock() {
            objects.insert(key.to_string(), stored);
        }
    }

    /// What is stored, by key.
    pub fn objects(&self) -> BTreeMap<String, Held> {
        self.objects
            .lock()
            .map(|objects| objects.clone())
            .unwrap_or_default()
    }

    /// The calls made so far, in order, with their keys or prefixes.
    pub fn calls(&self) -> Vec<(Call, String)> {
        self.calls
            .lock()
            .map(|calls| calls.clone())
            .unwrap_or_default()
    }

    /// Records a call and fails it when told to.
    fn enter(&self, call: Call, key: &str) -> Result<(), Error> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push((call, key.to_string()));
        }
        let fault = self.fault.lock().ok().and_then(|held| held.clone());
        match fault.is_some_and(|fault| fault(call, key)) {
            true => Err(Error::Transport(crate::http::Error::Timeout)),
            false => Ok(()),
        }
    }
}

impl Objects for Memory {
    fn put(
        &self,
        key: &Key,
        bytes: &[u8],
        options: &PutOptions,
        condition: Condition,
    ) -> Result<Stored, Error> {
        self.enter(Call::Put, key.as_str())?;
        let mut objects = self.objects.lock().map_err(|_| Error::Malformed)?;
        if condition == Condition::Absent && objects.contains_key(key.as_str()) {
            return Ok(Stored::Taken);
        }
        let stored = Held {
            bytes: bytes.to_vec(),
            options: options.clone(),
        };
        objects.insert(key.as_str().to_string(), stored);
        Ok(Stored::Done)
    }

    fn get(
        &self,
        key: &Key,
        range: Option<(u64, u64)>,
        max: usize,
    ) -> Result<Option<Object>, Error> {
        self.enter(Call::Get, key.as_str())?;
        let objects = self.objects.lock().map_err(|_| Error::Malformed)?;
        let Some(found) = objects.get(key.as_str()) else {
            return Ok(None);
        };
        let size = found.bytes.len() as u64;
        let (first, last) = range.unwrap_or((0, size.saturating_sub(1)));
        let last = last.min(size.saturating_sub(1));
        let part = found
            .bytes
            .get(usize::try_from(first).unwrap_or(usize::MAX)..=usize::try_from(last).unwrap_or(0))
            .unwrap_or_default();
        if part.len() > max {
            return Err(Error::Transport(crate::http::Error::TooLarge));
        }
        Ok(Some(Object {
            meta: Meta {
                size,
                etag: None,
                modified: None,
            },
            bytes: part.to_vec(),
        }))
    }

    fn head(&self, key: &Key) -> Result<Option<Meta>, Error> {
        self.enter(Call::Head, key.as_str())?;
        let objects = self.objects.lock().map_err(|_| Error::Malformed)?;
        Ok(objects.get(key.as_str()).map(|found| Meta {
            size: found.bytes.len() as u64,
            etag: None,
            modified: None,
        }))
    }

    fn list(&self, prefix: &str, max: usize) -> Result<Vec<Entry>, Error> {
        self.enter(Call::List, prefix)?;
        let objects = self.objects.lock().map_err(|_| Error::Malformed)?;
        let found: Vec<Entry> = objects
            .range(prefix.to_string()..)
            .take_while(|(key, _)| key.starts_with(prefix))
            .map(|(key, stored)| Entry {
                key: key.clone(),
                size: stored.bytes.len() as u64,
            })
            .collect();
        match found.len() > max {
            true => Err(Error::TooMany),
            false => Ok(found),
        }
    }

    fn delete(&self, key: &Key) -> Result<(), Error> {
        self.enter(Call::Delete, key.as_str())?;
        let mut objects = self.objects.lock().map_err(|_| Error::Malformed)?;
        objects.remove(key.as_str());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
