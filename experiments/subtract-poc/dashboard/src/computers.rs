use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::axum::Form;
use laravel::db::{self, AnyRow};
use laravel::prelude::*;
use laravel::{Result, abort, abort_with};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{accounts, settings::Settings, ui};

#[derive(Debug)]
pub(crate) struct Computer {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) size: String,
    pub(crate) desired: String,
    pub(crate) observed: String,
    pub(crate) observed_size: Option<String>,
    pub(crate) message: Option<String>,
    pub(crate) current: bool,
    pub(crate) address: Option<String>,
    pub(crate) revision: i64,
    pub(crate) applied: i64,
}

impl Computer {
    fn from_row(row: &AnyRow) -> Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            size: row.try_get("desired_size")?,
            desired: row.try_get("desired_state")?,
            observed: row.try_get("observed_state")?,
            observed_size: row.try_get("observed_size")?,
            message: row.try_get("observed_message")?,
            current: row.try_get::<i64>("generation")?
                == row.try_get::<i64>("observed_generation")?,
            address: row.try_get("tailcat_address")?,
            revision: row.try_get("connection_revision")?,
            applied: row.try_get("applied_connection_revision")?,
        })
    }

    pub(crate) fn activation_ready(&self, revision: i64) -> bool {
        self.current
            && self.desired == "running"
            && self.observed == "running"
            && self.address.as_deref().is_some_and(valid_tailcat_address)
            && self.applied >= self.revision.max(revision)
    }
}

#[derive(Debug)]
pub(crate) struct Device {
    pub(crate) id: Uuid,
    pub(crate) key: String,
    pub(crate) revision: i64,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Size {
    Small,
    Large,
}

impl Size {
    fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Large => "large",
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DesiredState {
    Running,
    Stopped,
}

impl DesiredState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Stopped => "stopped",
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct Create {
    name: String,
    size: Size,
    nonce: Uuid,
}

#[derive(Deserialize)]
pub(crate) struct State {
    state: DesiredState,
}

#[derive(Deserialize)]
pub(crate) struct Resize {
    size: Size,
}

#[derive(Deserialize)]
pub(crate) struct Pair {
    key: String,
}

pub(crate) async fn accepting() -> Result<bool> {
    let row = db::query!("SELECT accepting FROM poc_control WHERE singleton")
        .select_one()
        .await?;
    row.map_or(Ok(false), |row| row.try_get("accepting"))
}

pub(crate) async fn require_accepting() -> Result<()> {
    if !accepting().await? {
        return Err(abort_with(503, "The Subtract beta is paused."));
    }
    Ok(())
}

async fn lock_accepting(tx: &mut db::AnyTransaction<'_>) -> Result<()> {
    let row = db::query!(tx, "SELECT public.subtract_accepting() AS accepting")
        .select_one()
        .await?;
    if !row.map_or(Ok(false), |row| row.try_get("accepting"))? {
        return Err(abort_with(503, "The Subtract beta is paused."));
    }
    Ok(())
}

pub(crate) async fn list(account: Uuid) -> Result<Vec<Computer>> {
    db::query!("SELECT * FROM computers WHERE account_id = {account} ORDER BY created_at DESC")
        .select()
        .await?
        .iter()
        .map(Computer::from_row)
        .collect()
}

async fn one(account: Uuid, id: Uuid) -> Result<Computer> {
    let row = db::query!("SELECT * FROM computers WHERE account_id = {account} AND id = {id}")
        .select_one()
        .await?
        .ok_or_else(|| abort(404))?;
    Computer::from_row(&row)
}

pub(crate) async fn create(
    session: Session,
    settings: Inject<Settings>,
    Form(form): Form<Create>,
) -> Result<Redirect> {
    let account = accounts::require(&session, &settings).await?.id;
    let name = form.name.trim();
    if !(1..=64).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(abort_with(
            422,
            "Enter a computer name between 1 and 64 characters.",
        ));
    }
    let size = form.size.as_str();
    let nonce = form.nonce;
    let id = db::transaction(async |tx| {
        lock_accepting(tx).await?;
        db::query!(
            tx,
            "INSERT INTO computers (account_id, name, desired_size, create_nonce)
             VALUES ({account}, {name}, {size}, {nonce})
             ON CONFLICT (account_id, create_nonce) DO NOTHING"
        )
        .insert()
        .await?;
        db::query!(
            tx,
            "SELECT id FROM computers WHERE account_id = {account} AND create_nonce = {nonce}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::Error::msg("created computer returned no ID"))?
        .try_get("id")
    })
    .await?;
    Ok(go_to(id))
}

pub(crate) async fn show(
    Params(id): Params<Uuid>,
    session: Session,
    settings: Inject<Settings>,
) -> Result<Response> {
    let account = accounts::require(&session, &settings).await?;
    let computer = one(account.id, id).await?;
    let rows = db::query!(
        "SELECT id, node_key, revision FROM computer_devices WHERE computer_id = {id}
         AND revoked_at IS NULL ORDER BY created_at DESC"
    )
    .select()
    .await?;
    let devices = rows
        .iter()
        .map(|row| -> Result<Device> {
            Ok(Device {
                id: row.try_get("id")?,
                key: row.try_get("node_key")?,
                revision: row.try_get("revision")?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(ui::computer(
        &session,
        &account,
        &computer,
        &devices,
        accepting().await?,
    ))
}

pub(crate) async fn state(
    Params(id): Params<Uuid>,
    session: Session,
    settings: Inject<Settings>,
    Form(form): Form<State>,
) -> Result<Redirect> {
    let account = accounts::require(&session, &settings).await?.id;
    let state = form.state.as_str();
    db::transaction(async |tx| {
        if matches!(form.state, DesiredState::Running) {
            lock_accepting(tx).await?;
        }
        lock_computer(tx, account, id).await?;
        db::query!(
            tx,
            "UPDATE computers SET desired_state = {state}, generation = generation + 1
             WHERE account_id = {account} AND id = {id} AND desired_state <> {state}"
        )
        .update()
        .await?;
        Ok(())
    })
    .await?;
    Ok(go_to(id))
}

pub(crate) async fn resize(
    Params(id): Params<Uuid>,
    session: Session,
    settings: Inject<Settings>,
    Form(form): Form<Resize>,
) -> Result<Redirect> {
    let account = accounts::require(&session, &settings).await?.id;
    let size = form.size.as_str();
    db::transaction(async |tx| {
        lock_accepting(tx).await?;
        lock_computer(tx, account, id).await?;
        db::query!(
            tx,
            "UPDATE computers SET desired_size = {size}, generation = generation + 1
             WHERE account_id = {account} AND id = {id} AND desired_size <> {size}"
        )
        .update()
        .await?;
        Ok(())
    })
    .await?;
    Ok(go_to(id))
}

pub(crate) async fn pair(
    Params(id): Params<Uuid>,
    session: Session,
    settings: Inject<Settings>,
    Form(form): Form<Pair>,
) -> Result<Redirect> {
    let account = accounts::require(&session, &settings).await?.id;
    let key = form.key.trim();
    if !valid_node_key(key) {
        return Err(abort_with(
            422,
            "Paste the device code from the Subtract Mac app.",
        ));
    }
    db::transaction(async |tx| {
        lock_accepting(tx).await?;
        lock_computer(tx, account, id).await?;
        let active = db::query!(tx,
            "SELECT id FROM computer_devices WHERE computer_id = {id} AND node_key = {key} AND revoked_at IS NULL"
        ).select_one().await?;
        if active.is_none() {
            let revision = next_revision(tx, id).await?;
            db::query!(tx,
                "INSERT INTO computer_devices (computer_id, node_key, revision) VALUES ({id}, {key}, {revision})
                 ON CONFLICT (computer_id, node_key) DO UPDATE SET revision = EXCLUDED.revision, revoked_at = NULL"
            ).insert().await?;
        }
        Ok(())
    }).await?;
    Ok(go_to(id))
}

pub(crate) async fn revoke(
    Params((id, device)): Params<(Uuid, Uuid)>,
    session: Session,
    settings: Inject<Settings>,
) -> Result<Redirect> {
    let account = accounts::require(&session, &settings).await?.id;
    db::transaction(async |tx| {
        lock_computer(tx, account, id).await?;
        let row = db::query!(tx,
            "SELECT revoked_at IS NULL AS active FROM computer_devices WHERE computer_id = {id} AND id = {device}"
        ).select_one().await?.ok_or_else(|| abort(404))?;
        if row.try_get::<bool>("active")? {
            let revision = next_revision(tx, id).await?;
            db::query!(tx, "UPDATE computer_devices SET revoked_at = now(), revision = {revision} WHERE id = {device}")
                .update().await?;
        }
        Ok(())
    }).await?;
    Ok(go_to(id))
}

pub(crate) async fn activation(
    Params((id, device)): Params<(Uuid, Uuid)>,
    session: Session,
    settings: Inject<Settings>,
) -> Result<Response> {
    let account = accounts::require(&session, &settings).await?.id;
    require_accepting().await?;
    let row = db::query!(
        "SELECT c.*, d.revision AS device_revision, d.node_key AS device_key
         FROM computers c JOIN computer_devices d ON d.computer_id = c.id
         WHERE c.account_id = {account} AND c.id = {id} AND d.id = {device} AND d.revoked_at IS NULL"
    ).select_one().await?.ok_or_else(|| abort(404))?;
    let computer = Computer::from_row(&row)?;
    if !computer.activation_ready(row.try_get("device_revision")?) {
        return Err(abort_with(
            409,
            "Pairing is pending. Refresh when this computer is running.",
        ));
    }
    let key: String = row.try_get("device_key")?;
    let address = computer.address.as_deref().ok_or_else(|| abort(409))?;
    let activation = activation_code(id, &key, address)?;
    Ok(ui::activation(id, &activation))
}

async fn lock_computer(tx: &mut db::AnyTransaction<'_>, account: Uuid, id: Uuid) -> Result<()> {
    db::query!(
        tx,
        "SELECT id FROM computers WHERE account_id = {account} AND id = {id} FOR UPDATE"
    )
    .select_one()
    .await?
    .ok_or_else(|| abort(404))?;
    Ok(())
}

async fn next_revision(tx: &mut db::AnyTransaction<'_>, id: Uuid) -> Result<i64> {
    db::query!(tx,
        "UPDATE computers SET connection_revision = connection_revision + 1 WHERE id = {id} RETURNING connection_revision"
    ).update_returning().await?.ok_or_else(|| abort(404))?.try_get("connection_revision")
}

fn go_to(id: Uuid) -> Redirect {
    ui::redirect(format!("/computers/{id}"))
}

fn valid_node_key(key: &str) -> bool {
    key.strip_prefix("nodekey:").is_some_and(|hex| {
        hex.len() == 64
            && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            && hex.bytes().any(|b| b != b'0')
    })
}

fn valid_tailcat_address(address: &str) -> bool {
    address.starts_with("tc")
        && (16..=2048).contains(&address.len())
        && address
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

#[derive(Serialize)]
struct Activation<'a> {
    address: &'a str,
    client_public_key: &'a str,
    workspace: String,
}

fn activation_code(id: Uuid, key: &str, address: &str) -> Result<String> {
    let grant = Activation {
        address,
        client_public_key: key,
        workspace: format!("member-{}", id.simple()),
    };
    let json = serde_json::to_vec(&grant)
        .map_err(|_| laravel::Error::msg("could not encode activation"))?;
    Ok(format!("swp2_{}", URL_SAFE_NO_PAD.encode(json)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_canonical_device_codes() {
        assert!(valid_node_key(&format!("nodekey:{}", "a".repeat(64))));
        for invalid in [
            "A".repeat(64),
            "0".repeat(64),
            "a".repeat(63),
            "z".repeat(64),
        ] {
            assert!(!valid_node_key(&format!("nodekey:{invalid}")));
        }
    }

    #[test]
    fn encodes_the_mac_activation_contract() {
        let computer = Uuid::from_u128(123);
        let key = format!("nodekey:{}", "a".repeat(64));
        let address = "tc_someaddress0000000";
        let code = activation_code(computer, &key, address).unwrap();
        let json = URL_SAFE_NO_PAD
            .decode(code.strip_prefix("swp2_").unwrap())
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&json).unwrap(),
            serde_json::json!({
                "workspace": "member-0000000000000000000000000000007b",
                "client_public_key": key,
                "address": address
            })
        );
    }
}
