//! OAuth device flows in progress. Neither the device code nor the tokens it
//! earns go to the webview: the page holds only a flow id, and the token goes
//! from here straight to the keychain when the account is linked.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::credentials::accounts::Provider;

/// A flow waiting for the user to approve it in the browser.
#[derive(Debug, Clone)]
pub struct Pending {
    pub provider: Provider,
    pub base_url: Option<String>,
    pub client_id: String,
    pub device_code: String,
}

/// What an approved flow earned, and what renewing its token needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Grant {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
    pub client_id: String,
    pub base_url: Option<String>,
}

#[derive(Debug)]
enum Flow {
    Pending(Pending),
    Granted(Grant),
}

/// Managed state: the flows this run has started, by id.
#[derive(Debug, Default)]
pub struct DeviceFlows {
    flows: Mutex<HashMap<String, Flow>>,
}

impl DeviceFlows {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Flow>> {
        self.flows.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keep a flow that's just started; returns its id.
    pub fn begin(&self, pending: Pending) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        self.lock().insert(id.clone(), Flow::Pending(pending));
        id
    }

    /// The flow still waiting for approval, to poll.
    pub fn pending(&self, id: &str) -> Option<Pending> {
        match self.lock().get(id) {
            Some(Flow::Pending(p)) => Some(p.clone()),
            _ => None,
        }
    }

    /// The flow was approved: keep what it earned in place of its device code.
    pub fn grant(&self, id: &str, grant: Grant) {
        self.lock().insert(id.to_string(), Flow::Granted(grant));
    }

    /// An approved flow's grant, left in place (to look up who signed in).
    pub fn granted(&self, id: &str) -> Option<Grant> {
        match self.lock().get(id) {
            Some(Flow::Granted(g)) => Some(g.clone()),
            _ => None,
        }
    }

    /// An approved flow's grant, removed: it's used once, by the account.
    pub fn take(&self, id: &str) -> Option<Grant> {
        let mut flows = self.lock();
        match flows.get(id) {
            Some(Flow::Granted(_)) => match flows.remove(id) {
                Some(Flow::Granted(g)) => Some(g),
                _ => None,
            },
            _ => None,
        }
    }

    /// Forget a flow, whatever state it's in (failed, cancelled, done).
    pub fn end(&self, id: &str) {
        self.lock().remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> Pending {
        Pending {
            provider: Provider::Github,
            base_url: None,
            client_id: "cid".into(),
            device_code: "dev".into(),
        }
    }

    fn grant() -> Grant {
        Grant {
            access_token: "gho_x".into(),
            refresh_token: None,
            expires_in: None,
            client_id: "cid".into(),
            base_url: None,
        }
    }

    #[test]
    fn a_flow_is_polled_then_granted_then_used_once() {
        let flows = DeviceFlows::new();
        let id = flows.begin(pending());
        assert_eq!(flows.pending(&id).unwrap().device_code, "dev");
        assert!(flows.granted(&id).is_none());
        assert!(flows.take(&id).is_none(), "nothing to take before approval");

        flows.grant(&id, grant());
        assert!(flows.pending(&id).is_none());
        assert_eq!(flows.granted(&id), Some(grant()));
        assert_eq!(flows.take(&id), Some(grant()));
        assert!(flows.take(&id).is_none(), "a grant is used once");
    }

    #[test]
    fn ending_forgets_it_and_unknown_ids_have_nothing() {
        let flows = DeviceFlows::new();
        let id = flows.begin(pending());
        flows.end(&id);
        assert!(flows.pending(&id).is_none());
        assert!(flows.granted("nope").is_none());
    }
}
