//! A double of the shell's shared store.
use super::*;

/// A web view's cookie store that records what Core asked of it. A write
/// waits at its gate while the gate is shut.
pub struct WebStore {
    pub calls: Mutex<Vec<String>>,
    pub writes: Mutex<Vec<Vec<WebCookie>>>,
    pub clears: Mutex<usize>,
    gate: tokio::sync::Semaphore,
}

impl WebStore {
    pub fn open() -> Arc<Self> {
        let store = Self::shut();
        store.release();
        store
    }

    pub fn shut() -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::default(),
            writes: Mutex::default(),
            clears: Mutex::default(),
            gate: tokio::sync::Semaphore::new(0),
        })
    }

    /// Lets every write through from now on.
    pub fn release(&self) {
        self.gate
            .add_permits(tokio::sync::Semaphore::MAX_PERMITS / 2);
    }
}

impl SharedStore for WebStore {
    fn write(&self, cookies: Vec<WebCookie>) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            let _pass = self
                .gate
                .acquire()
                .await
                .map_err(|error| error.to_string())?;
            self.calls.lock().unwrap().push("write".into());
            self.writes.lock().unwrap().push(cookies);
            Ok(())
        })
    }

    fn clear(&self) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            self.calls.lock().unwrap().push("clear".into());
            *self.clears.lock().unwrap() += 1;
            Ok(())
        })
    }
}
