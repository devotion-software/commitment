//! Credentials / accounts / SSH Tauri commands.

use tauri::State;

use crate::credentials::accounts::{Account, AuthType, Provider};
use crate::credentials::flows::{DeviceFlows, Grant, Pending};
use crate::credentials::identity::Identity;
use crate::credentials::keychain::{AppStore, Keychain, SecretKind};
use crate::credentials::oauth::{DeviceFlowStarted, PollResult, PollStatus};
use crate::credentials::ssh::SshKeyInfo;
use crate::credentials::{accounts, identity, oauth, ssh, tokens, upload};
use crate::db::ConfigStore;
use crate::error::{AppError, AppResult};

/// Managed keychain handle.
pub type AppKeychain = Keychain<AppStore>;

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// ── Accounts ──────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn list_accounts(config: State<'_, ConfigStore>) -> AppResult<Vec<Account>> {
    Ok(config.list_accounts().await?)
}

fn no_grant() -> AppError {
    AppError::new(
        "SIGN_IN_EXPIRED",
        "that sign-in is no longer waiting here: sign in again",
    )
}

/// Link an account: persist its metadata and store its token in the keychain.
/// The token is either a personal access token you typed (`token`), or the one
/// an approved OAuth sign-in earned (`flow_id`), which never leaves Rust.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn link_account(
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    flows: State<'_, DeviceFlows>,
    provider: String,
    host: String,
    username: String,
    display_name: Option<String>,
    email: Option<String>,
    auth_type: String,
    token: Option<String>,
    // Bitbucket API token / app password: who signs in with it (your Atlassian
    // email / your username). Kept with the token as `user:token`.
    basic_user: Option<String>,
    flow_id: Option<String>,
) -> AppResult<Account> {
    let grant = match flow_id.as_deref() {
        Some(id) => Some(flows.take(id).ok_or_else(no_grant)?),
        None => None,
    };
    let account = Account {
        id: uuid::Uuid::new_v4().to_string(),
        provider: Provider::from_str(&provider),
        host: crate::credentials::accounts::normalise_account_host(&host),
        username,
        display_name,
        email,
        auth_type: AuthType::from_str(&auth_type),
        created_at: now_secs(),
        label: None,
    };
    config.add_account(&account).await?;
    match grant {
        Some(grant) => store_grant(&keychain, &account.id, grant)?,
        None => {
            let token = token.unwrap_or_default();
            let token = match basic_user.as_deref().map(str::trim) {
                Some(user) if !user.is_empty() && !token.is_empty() => format!("{user}:{token}"),
                _ => token,
            };
            if !token.is_empty() {
                keychain.store(SecretKind::Token, &account.id, &token)?;
            }
            tokens::save_renewal(&keychain, &account.id, None)?;
        }
    }
    Ok(account)
}

/// Put an OAuth grant's token in the keychain, with what renewing it needs (a
/// GitLab token expires).
fn store_grant(keychain: &AppKeychain, id: &str, grant: Grant) -> AppResult<()> {
    keychain.store(SecretKind::Token, id, &grant.access_token)?;
    let renewal = tokens::renewal_for(
        grant.refresh_token,
        grant.expires_in,
        &grant.client_id,
        grant.base_url.as_deref(),
    )
    .filter(|r| !r.client_id.is_empty());
    tokens::save_renewal(keychain, id, renewal.as_ref())?;
    Ok(())
}

/// Set what kind of account this is ("Work", "Personal"; empty clears it).
#[tauri::command]
pub async fn set_account_label(
    config: State<'_, ConfigStore>,
    id: String,
    label: String,
) -> AppResult<()> {
    let label = label.trim();
    config
        .set_account_label(&id, (!label.is_empty()).then_some(label))
        .await?;
    Ok(())
}

/// The organisations / groups / workspaces the account belongs to (lowercase).
#[tauri::command]
pub async fn account_orgs(
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    id: String,
) -> AppResult<Vec<String>> {
    let account = config
        .list_accounts()
        .await?
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| AppError::new("ACCOUNT_NOT_FOUND", "no such account"))?;
    let token = tokens::access_token(&keychain, &account)
        .await?
        .ok_or_else(|| AppError::new("NO_TOKEN", "no token stored for this account"))?;
    Ok(identity::fetch_orgs(account.provider, &account.host, &token).await?)
}

/// Unlink an account: remove its metadata and every stored secret.
#[tauri::command]
pub async fn unlink_account(
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    id: String,
) -> AppResult<()> {
    keychain.delete_all(&id)?;
    config.remove_account(&id).await?;
    Ok(())
}

/// Resolve which linked account applies to a remote URL.
#[tauri::command]
pub async fn resolve_account(
    config: State<'_, ConfigStore>,
    remote_url: String,
    preferred_id: Option<String>,
) -> AppResult<Option<Account>> {
    let list = config.list_accounts().await?;
    Ok(accounts::resolve(&list, &remote_url, preferred_id.as_deref()).cloned())
}

/// Store a personal access token for an existing account.
#[tauri::command(async)]
pub fn set_account_token(keychain: State<AppKeychain>, id: String, token: String) -> AppResult<()> {
    keychain.store(SecretKind::Token, &id, &token)?;
    // A token set by hand doesn't expire on a schedule.
    tokens::save_renewal(&keychain, &id, None)?;
    Ok(())
}

/// Put a fresh OAuth sign-in's token on an existing account ("Sign in
/// again"), keeping the account — its label and the repositories that use it.
#[tauri::command(async)]
pub fn reauthorize_account(
    keychain: State<AppKeychain>,
    flows: State<DeviceFlows>,
    id: String,
    flow_id: String,
) -> AppResult<()> {
    let grant = flows.take(&flow_id).ok_or_else(no_grant)?;
    store_grant(&keychain, &id, grant)
}

/// Whether a token is stored for an account (never returns the token itself).
#[tauri::command(async)]
pub fn has_account_token(keychain: State<AppKeychain>, id: String) -> AppResult<bool> {
    Ok(keychain.get(SecretKind::Token, &id)?.is_some())
}

// ── OAuth device flow ─────────────────────────────────────────────────────────

/// Start a device flow. The device code stays here; the page gets the code to
/// show the user and a flow id to poll with.
#[tauri::command]
pub async fn oauth_device_flow_start(
    flows: State<'_, DeviceFlows>,
    provider: String,
    base_url: Option<String>,
    client_id: String,
    scope: String,
) -> AppResult<DeviceFlowStarted> {
    let provider = Provider::from_str(&provider);
    let device = oauth::start(provider, base_url.as_deref(), &client_id, &scope).await?;
    let flow_id = flows.begin(Pending {
        provider,
        base_url,
        client_id,
        device_code: device.device_code,
    });
    Ok(DeviceFlowStarted {
        flow_id,
        user_code: device.user_code,
        verification_uri: device.verification_uri,
        verification_uri_complete: device.verification_uri_complete,
        expires_in: device.expires_in,
        interval: device.interval,
    })
}

/// Poll a device flow once. Once approved, its tokens are kept here for the
/// account (`link_account` / `reauthorize_account`): the page hears only that
/// it was authorized.
#[tauri::command]
pub async fn oauth_device_flow_poll(
    flows: State<'_, DeviceFlows>,
    flow_id: String,
) -> AppResult<PollStatus> {
    let pending = flows.pending(&flow_id).ok_or_else(no_grant)?;
    let result = oauth::poll(
        pending.provider,
        pending.base_url.as_deref(),
        &pending.client_id,
        &pending.device_code,
    )
    .await?;
    Ok(match result {
        PollResult::Pending => PollStatus::Pending,
        PollResult::SlowDown => PollStatus::SlowDown,
        PollResult::Authorized {
            access_token,
            refresh_token,
            expires_in,
        } => {
            flows.grant(
                &flow_id,
                Grant {
                    access_token,
                    refresh_token,
                    expires_in,
                    client_id: pending.client_id,
                    base_url: pending.base_url,
                },
            );
            PollStatus::Authorized
        }
        PollResult::Failed { message } => {
            flows.end(&flow_id);
            PollStatus::Failed { message }
        }
    })
}

/// Forget a device flow (cancelled, failed, or done with), and any token it
/// earned that no account took.
#[tauri::command(async)]
pub fn oauth_device_flow_end(flows: State<DeviceFlows>, flow_id: String) {
    flows.end(&flow_id);
}

/// Fetch who signed in (login/name/email) with an approved device flow's
/// token, to fill in the linked account.
#[tauri::command]
pub async fn fetch_account_identity(
    flows: State<'_, DeviceFlows>,
    provider: String,
    host: String,
    flow_id: String,
) -> AppResult<Identity> {
    let grant = flows.granted(&flow_id).ok_or_else(no_grant)?;
    Ok(identity::fetch_identity(Provider::from_str(&provider), &host, &grant.access_token).await?)
}

// ── SSH keys ──────────────────────────────────────────────────────────────────

#[tauri::command(async)]
pub fn list_ssh_keys() -> AppResult<Vec<SshKeyInfo>> {
    Ok(ssh::detect_keys()?)
}

#[tauri::command(async)]
pub fn generate_ssh_key(name: String, comment: String) -> AppResult<SshKeyInfo> {
    let dir = ssh::ssh_dir()?;
    let info = ssh::generate_ed25519(&dir, &name, &comment)?;
    // Best-effort agent registration; ignore failure (agent may be absent).
    let _ = ssh::add_to_agent(&info.path);
    Ok(info)
}

/// Upload an SSH public key to the forge for the given account.
#[tauri::command]
pub async fn upload_ssh_key_to_forge(
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    account_id: String,
    title: String,
    public_key: String,
) -> AppResult<()> {
    let list = config.list_accounts().await?;
    let account = list
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| AppError::new("ACCOUNT_NOT_FOUND", "no such account"))?;
    let token = tokens::access_token(&keychain, &account)
        .await?
        .ok_or_else(|| AppError::new("NO_TOKEN", "no token stored for this account"))?;
    upload::upload_key(account.provider, &account.host, &token, &title, &public_key).await?;
    Ok(())
}
