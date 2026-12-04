use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use piron_json_file as json_file;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use webauthn_rs::prelude::{AuthenticationResult, CredentialID, Passkey};

pub const SESSION_TTL: Duration = Duration::from_secs(30 * 24 * 3600);

#[derive(Clone, Default, Serialize)]
struct Data {
    users: Vec<UserRecord>,
    sessions: Vec<SessionRecord>,
    machines: Vec<MachineRecord>,
}

#[derive(Default, Deserialize)]
struct StoredData {
    #[serde(default)]
    users: Vec<UserRecord>,
    #[serde(default)]
    sessions: Vec<StoredSessionRecord>,
    #[serde(default)]
    machines: Vec<StoredMachineRecord>,
    /// Legacy single-tenant fields, migrated on first load.
    user: Option<Uuid>,
    #[serde(default)]
    passkeys: Vec<Passkey>,
}

#[derive(Clone, Serialize, Deserialize)]
struct UserRecord {
    id: Uuid,
    #[serde(default)]
    passkeys: Vec<Passkey>,
}

#[derive(Clone, Serialize, Deserialize)]
struct SessionRecord {
    hash: String,
    user: Uuid,
    expires: u64,
}

#[derive(Deserialize)]
struct StoredSessionRecord {
    hash: String,
    user: Option<Uuid>,
    expires: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct MachineRecord {
    id: String,
    user: Uuid,
    name: String,
    token_hash: String,
}

#[derive(Deserialize)]
struct StoredMachineRecord {
    id: String,
    user: Option<Uuid>,
    name: String,
    token_hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Machine {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing)]
    pub user: Uuid,
}

impl From<&MachineRecord> for Machine {
    fn from(record: &MachineRecord) -> Self {
        Self {
            id: record.id.clone(),
            name: record.name.clone(),
            user: record.user,
        }
    }
}

pub struct Store {
    path: PathBuf,
    data: Mutex<Data>,
    rng: SystemRandom,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let path = dir.join("state.json");
        let stored: StoredData = json_file::load(&path)?.unwrap_or_default();
        let (data, migrated) = migrate(stored);
        let store = Self {
            path,
            data: Mutex::new(data),
            rng: SystemRandom::new(),
        };
        if migrated {
            store.save(&store.lock())?;
        }
        Ok(store)
    }

    pub fn has_any_passkey(&self) -> bool {
        self.lock().users.iter().any(|u| !u.passkeys.is_empty())
    }

    pub fn credential_ids_for(&self, user: Uuid) -> Vec<CredentialID> {
        self.lock()
            .users
            .iter()
            .find(|u| u.id == user)
            .map(|u| u.passkeys.iter().map(|p| p.cred_id().clone()).collect())
            .unwrap_or_default()
    }

    pub fn find_passkey(&self, user: Option<Uuid>, cred_id: &[u8]) -> Option<(Uuid, Passkey)> {
        let data = self.lock();
        if let Some(uid) = user {
            let record = data.users.iter().find(|u| u.id == uid)?;
            let passkey = record
                .passkeys
                .iter()
                .find(|p| p.cred_id().as_slice() == cred_id)?
                .clone();
            return Some((uid, passkey));
        }
        data.users.iter().find_map(|u| {
            u.passkeys
                .iter()
                .find(|p| p.cred_id().as_slice() == cred_id)
                .map(|p| (u.id, p.clone()))
        })
    }

    pub fn add_passkey(&self, user: Uuid, passkey: Passkey) -> Result<()> {
        self.update(|data| {
            let record = match data.users.iter_mut().find(|u| u.id == user) {
                Some(record) => record,
                None => {
                    data.users.push(UserRecord {
                        id: user,
                        passkeys: Vec::new(),
                    });
                    data.users.last_mut().expect("just pushed")
                }
            };
            record.passkeys.retain(|p| p.cred_id() != passkey.cred_id());
            record.passkeys.push(passkey);
        })
    }

    pub fn update_passkey(&self, user: Uuid, result: &AuthenticationResult) -> Result<()> {
        self.update(|data| {
            if let Some(record) = data.users.iter_mut().find(|u| u.id == user) {
                for passkey in &mut record.passkeys {
                    passkey.update_credential(result);
                }
            }
        })
    }

    pub fn new_session(&self, user: Uuid) -> Result<String> {
        let token = self.token()?;
        let now = now();
        self.update(|data| {
            data.sessions.retain(|s| s.expires > now);
            data.sessions.push(SessionRecord {
                hash: hash(&token),
                user,
                expires: now + SESSION_TTL.as_secs(),
            });
        })?;
        Ok(token)
    }

    pub fn session_user(&self, token: &str) -> Option<Uuid> {
        let hash = hash(token);
        let now = now();
        self.lock()
            .sessions
            .iter()
            .find(|s| s.hash == hash && s.expires > now)
            .map(|s| s.user)
    }

    pub fn end_session(&self, token: &str) -> Result<()> {
        let hash = hash(token);
        self.update(|data| data.sessions.retain(|s| s.hash != hash))
    }

    pub fn machines_for(&self, user: Uuid) -> Vec<Machine> {
        self.lock()
            .machines
            .iter()
            .filter(|m| m.user == user)
            .map(Machine::from)
            .collect()
    }

    pub fn machine_count_for(&self, user: Uuid) -> usize {
        self.lock()
            .machines
            .iter()
            .filter(|m| m.user == user)
            .count()
    }

    pub fn add_machine(&self, user: Uuid, name: &str) -> Result<(Machine, String)> {
        let token = self.token()?;
        let machine = Machine {
            id: Uuid::new_v4().to_string(),
            name: name.to_owned(),
            user,
        };
        self.update(|data| {
            data.machines.push(MachineRecord {
                id: machine.id.clone(),
                user,
                name: machine.name.clone(),
                token_hash: hash(&token),
            });
        })?;
        Ok((machine, token))
    }

    pub fn remove_machine(&self, id: &str) -> Result<()> {
        self.update(|data| data.machines.retain(|m| m.id != id))
    }

    pub fn remove_machine_for(&self, user: Uuid, id: &str) -> Result<bool> {
        self.update(|data| {
            let before = data.machines.len();
            data.machines.retain(|m| !(m.id == id && m.user == user));
            data.machines.len() != before
        })
    }

    pub fn has_machine(&self, id: &str) -> bool {
        self.lock().machines.iter().any(|m| m.id == id)
    }

    pub fn machine_owned_by(&self, user: Uuid, id: &str) -> bool {
        self.lock()
            .machines
            .iter()
            .any(|m| m.id == id && m.user == user)
    }

    pub fn machine_for_token(&self, token: &str) -> Option<Machine> {
        let hash = hash(token);
        self.lock()
            .machines
            .iter()
            .find(|m| m.token_hash == hash)
            .map(Machine::from)
    }

    fn token(&self) -> Result<String> {
        let mut bytes = [0u8; 32];
        self.rng
            .fill(&mut bytes)
            .map_err(|_| anyhow!("generating a token"))?;
        Ok(B64.encode(bytes))
    }

    fn lock(&self) -> MutexGuard<'_, Data> {
        self.data.lock().expect("the store lock is poisoned")
    }

    /// Publish state changes only after saving their copy succeeds.
    fn update<R>(&self, change: impl FnOnce(&mut Data) -> R) -> Result<R> {
        let mut data = self.lock();
        let mut next = data.clone();
        let result = change(&mut next);
        self.save(&next)?;
        *data = next;
        Ok(result)
    }

    fn save(&self, data: &Data) -> Result<()> {
        blocking(|| json_file::save(&self.path, data))
    }
}

fn migrate(stored: StoredData) -> (Data, bool) {
    if stored.users.is_empty()
        && let Some(legacy_user) = stored.user
    {
        let has_state = !stored.passkeys.is_empty()
            || !stored.sessions.is_empty()
            || !stored.machines.is_empty();
        let users = if has_state {
            vec![UserRecord {
                id: legacy_user,
                passkeys: stored.passkeys,
            }]
        } else {
            Vec::new()
        };
        let sessions = stored
            .sessions
            .into_iter()
            .map(|s| SessionRecord {
                hash: s.hash,
                user: s.user.unwrap_or(legacy_user),
                expires: s.expires,
            })
            .collect();
        let machines = stored
            .machines
            .into_iter()
            .map(|m| MachineRecord {
                id: m.id,
                user: m.user.unwrap_or(legacy_user),
                name: m.name,
                token_hash: m.token_hash,
            })
            .collect();
        return (
            Data {
                users,
                sessions,
                machines,
            },
            true,
        );
    }
    let sessions = stored
        .sessions
        .into_iter()
        .filter_map(|s| {
            Some(SessionRecord {
                hash: s.hash,
                user: s.user?,
                expires: s.expires,
            })
        })
        .collect();
    let machines = stored
        .machines
        .into_iter()
        .filter_map(|m| {
            Some(MachineRecord {
                id: m.id,
                user: m.user?,
                name: m.name,
                token_hash: m.token_hash,
            })
        })
        .collect();
    (
        Data {
            users: stored.users,
            sessions,
            machines,
        },
        false,
    )
}

fn hash(token: &str) -> String {
    B64.encode(digest(&SHA256, token.as_bytes()))
}

pub fn blocking<R>(work: impl FnOnce() -> R) -> R {
    use tokio::runtime::{Handle, RuntimeFlavor};
    match Handle::try_current().map(|h| h.runtime_flavor()) {
        Ok(RuntimeFlavor::MultiThread) => tokio::task::block_in_place(work),
        _ => work(),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_and_machine_tokens_stay_isolated_per_user_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let alice = Uuid::new_v4();
        let bob = Uuid::new_v4();
        let alice_session = store.new_session(alice).unwrap();
        let bob_session = store.new_session(bob).unwrap();
        let (alice_mac, alice_token) = store.add_machine(alice, "Alice Mac").unwrap();
        let (bob_mac, bob_token) = store.add_machine(bob, "Bob Mac").unwrap();

        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.session_user(&alice_session), Some(alice));
        assert_eq!(store.session_user(&bob_session), Some(bob));
        assert_eq!(store.session_user("guess"), None);
        assert_eq!(store.machines_for(alice), vec![alice_mac.clone()]);
        assert_eq!(store.machines_for(bob), vec![bob_mac.clone()]);
        assert!(store.machine_owned_by(alice, &alice_mac.id));
        assert!(!store.machine_owned_by(bob, &alice_mac.id));
        assert_eq!(
            store.machine_for_token(&alice_token),
            Some(alice_mac.clone())
        );
        assert_eq!(store.machine_for_token(&bob_token), Some(bob_mac.clone()));
        assert_eq!(store.machine_for_token("guess"), None);

        let saved = std::fs::read_to_string(dir.path().join("state.json")).unwrap();
        assert!(!saved.contains(&alice_session) && !saved.contains(&alice_token));

        // Bob cannot remove Alice's machine.
        assert!(!store.remove_machine_for(bob, &alice_mac.id).unwrap());
        assert!(store.has_machine(&alice_mac.id));
        assert!(store.remove_machine_for(alice, &alice_mac.id).unwrap());
        assert_eq!(store.machine_for_token(&alice_token), None);

        store.end_session(&alice_session).unwrap();
        assert_eq!(store.session_user(&alice_session), None);
        assert_eq!(store.session_user(&bob_session), Some(bob));
    }

    #[test]
    fn legacy_single_tenant_state_migrates_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let legacy_user = Uuid::new_v4();
        let session_token = "legacy-session-token";
        let machine_token = "legacy-machine-token";
        let legacy_json = serde_json::json!({
            "user": legacy_user,
            "passkeys": [],
            "sessions": [{ "hash": hash(session_token), "expires": now() + 3600 }],
            "machines": [{ "id": "mac-1", "name": "Work Mac", "token_hash": hash(machine_token) }],
        });
        std::fs::write(
            dir.path().join("state.json"),
            serde_json::to_vec_pretty(&legacy_json).unwrap(),
        )
        .unwrap();

        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.session_user(session_token), Some(legacy_user));
        let mac = store.machine_for_token(machine_token).unwrap();
        assert_eq!(mac.id, "mac-1");
        assert_eq!(mac.user, legacy_user);
        assert_eq!(store.machines_for(legacy_user), vec![mac]);
    }
}
