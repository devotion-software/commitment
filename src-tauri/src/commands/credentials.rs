//! Credentials / accounts / SSH Tauri commands.

use tauri::State;

use crate::credentials::accounts::{Account, AuthType, Provider};
use crate::credentials::identity::Identity;
use crate::credentials::keychain::{AppStore, Keychain, SecretKind};
use crate::credentials::oauth::{DeviceCodeResponse, PollResult};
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

/// Link an account: persist its metadata and store its token in the keychain.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn link_account(
    config: State<'_, ConfigStore>,
    keychain: State<'_, AppKeychain>,
    provider: String,
    host: String,
    username: String,
    display_name: Option<String>,
    email: Option<String>,
    auth_type: String,
    token: String,
    // From an OAuth sign-in whose token expires (GitLab): what renewing it needs.
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    client_id: Option<String>,
    base_url: Option<String>,
) -> AppResult<Account> {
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
    if !token.is_empty() {
        keychain.store(SecretKind::Token, &account.id, &token)?;
    }
    let renewal = tokens::renewal_for(
        refresh_token,
        expires_in,
        client_id.as_deref().unwrap_or_default(),
        base_url.as_deref(),
    )
    .filter(|r| !r.client_id.is_empty());
    tokens::save_renewal(&keychain, &account.id, renewal.as_ref())?;
    Ok(account)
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
    id: String,
    token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    client_id: Option<String>,
    base_url: Option<String>,
) -> AppResult<()> {
    keychain.store(SecretKind::Token, &id, &token)?;
    let renewal = tokens::renewal_for(
        refresh_token,
        expires_in,
        client_id.as_deref().unwrap_or_default(),
        base_url.as_deref(),
    )
    .filter(|r| !r.client_id.is_empty());
    tokens::save_renewal(&keychain, &id, renewal.as_ref())?;
    Ok(())
}

/// Whether a token is stored for an account (never returns the token itself).
#[tauri::command(async)]
pub fn has_account_token(keychain: State<AppKeychain>, id: String) -> AppResult<bool> {
    Ok(keychain.get(SecretKind::Token, &id)?.is_some())
}

// ── OAuth device flow ─────────────────────────────────────────────────────────

#[tauri::command]
pub async fn oauth_device_flow_start(
    provider: String,
    base_url: Option<String>,
    client_id: String,
    scope: String,
) -> AppResult<DeviceCodeResponse> {
    Ok(oauth::start(
        Provider::from_str(&provider),
        base_url.as_deref(),
        &client_id,
        &scope,
    )
    .await?)
}

#[tauri::command]
pub async fn oauth_device_flow_poll(
    provider: String,
    base_url: Option<String>,
    client_id: String,
    device_code: String,
) -> AppResult<PollResult> {
    Ok(oauth::poll(
        Provider::from_str(&provider),
        base_url.as_deref(),
        &client_id,
        &device_code,
    )
    .await?)
}

/// Fetch the authenticated user's identity (login/name/email) from the forge,
/// used after an OAuth sign-in to populate the linked account.
#[tauri::command]
pub async fn fetch_account_identity(
    provider: String,
    host: String,
    token: String,
) -> AppResult<Identity> {
    Ok(identity::fetch_identity(Provider::from_str(&provider), &host, &token).await?)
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
