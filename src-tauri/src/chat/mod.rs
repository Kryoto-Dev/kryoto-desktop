//! End-to-end encrypted chat: this PC as a chat device.
//!
//! The cryptography is kryoto-messaging's (km-core); keys never reach a web
//! view. The shell's own view (`main`) may call the commands below
//! (permissions/chat.toml, capabilities/chat.json); the Store's pages may not.
//! The shell only ever sees plaintext for display.
//!
//! See FRIENDS-AND-CHAT.md at the top of the workspace.

pub(crate) mod auth;
mod engine;
mod history;
mod identity;
mod messaging;
mod secrets;
mod types;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use zeroize::Zeroizing;

use crate::{logging, settings};
use engine::{Chat, Engine};
use messaging::{GifBody, GroupView, InviteBody, Target};
pub use types::ChatStatus;
use types::{ChatEvent, Person, Settings};

#[derive(Default)]
pub struct ChatState {
    status: Mutex<Option<ChatStatus>>,
    task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    chat: Mutex<Option<Arc<Chat>>>,
    /// The shell's latest people context, kept so a restart of chat gets it.
    people: Mutex<(Vec<Person>, bool)>,
    /// One enable/remove at a time.
    busy: tokio::sync::Mutex<()>,
}

fn set_status<R: Runtime>(app: &AppHandle<R>, status: ChatStatus) {
    if let Some(state) = app.try_state::<ChatState>() {
        *state.status.lock().expect("chat state") = Some(status.clone());
    }
    let _ = app.emit_to("main", "chat-status", &status);
}

/// The account id chat was last turned on for. Not a secret; lets chat start
/// at launch without asking kryo.to first.
#[derive(Serialize, Deserialize)]
struct Account {
    user_id: u64,
}

fn chat_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("chat"))
}

fn account_file<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    Ok(chat_dir(app)?.join("account.json"))
}

fn api_base<R: Runtime>(app: &AppHandle<R>) -> String {
    settings::catalog_endpoint(&settings::load(app)).trim_end_matches('/').to_string()
}

/// Where the gateway is. Production: ws.kryo.to. A debug build pointed at
/// another catalog endpoint can name its own with KRYOTO_GATEWAY_URL.
fn gateway_url() -> String {
    if cfg!(debug_assertions) {
        if let Ok(url) = std::env::var("KRYOTO_GATEWAY_URL") {
            return url;
        }
    }
    "wss://ws.kryo.to/v1/ws".to_string()
}

/// The gateway's https origin (attachments), from its WebSocket address.
fn gateway_http() -> String {
    let ws = gateway_url();
    let base = ws.strip_suffix("/v1/ws").unwrap_or(&ws);
    if let Some(rest) = base.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = base.strip_prefix("ws://") {
        format!("http://{rest}")
    } else {
        base.to_string()
    }
}

/// A native file dialog (built on the main thread, awaited off it).
async fn file_dialog(window: &tauri::Window, save_as: Option<String>) -> Result<Option<PathBuf>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            let dialog = rfd::AsyncFileDialog::new().set_parent(&parent);
            type Picked = std::pin::Pin<Box<dyn std::future::Future<Output = Option<rfd::FileHandle>> + Send>>;
            let picked: Picked = match save_as {
                Some(name) => Box::pin(dialog.set_title("Save file").set_file_name(name).save_file()),
                None => Box::pin(dialog.set_title("Send a file (up to 25 MB)").pick_file()),
            };
            std::thread::spawn(move || {
                let _ = tx.send(tauri::async_runtime::block_on(picked).map(|h| h.path().to_path_buf()));
            });
        })
        .map_err(|e| e.to_string())?;
    rx.await.map_err(|_| "The file dialog closed unexpectedly.".to_string())
}

/// What the engine reports, turned into app events and notifications.
fn emitter(app: AppHandle) -> types::Emit {
    Arc::new(move |event: ChatEvent| match event {
        // The chat sign-in ran out or was ended: signed in to kryo.to in the
        // Store as the same account, chat signs in again by itself (KB-0409).
        ChatEvent::Status(ChatStatus::SignInNeeded { why }) => {
            if renew_allowed(why.as_deref()) {
                set_status(&app, ChatStatus::Connecting);
                renew(&app, why);
            } else {
                set_status(&app, ChatStatus::SignInNeeded { why });
            }
        }
        ChatEvent::Status(s) => set_status(&app, s),
        ChatEvent::Message(m) => {
            let _ = app.emit_to("main", "chat-message", &m);
            if !m.outgoing {
                refresh_badge(&app);
            }
        }
        ChatEvent::Updated(m) => {
            let _ = app.emit_to("main", "chat-updated", &m);
        }
        ChatEvent::Typing { conversation_id, user_id, active } => {
            let _ = app.emit_to(
                "main",
                "chat-typing",
                serde_json::json!({ "conversationId": conversation_id, "userId": user_id, "active": active }),
            );
        }
        ChatEvent::ReadElsewhere { conversation_id } => {
            let _ = app.emit_to("main", "chat-read", serde_json::json!({ "conversationId": conversation_id }));
            refresh_badge(&app);
        }
        ChatEvent::IdentityChanged { user_id } => {
            let _ = app.emit_to("main", "chat-identity-changed", serde_json::json!({ "userId": user_id }));
        }
        ChatEvent::GroupChanged { group_id } => {
            let _ = app.emit_to("main", "chat-group-changed", serde_json::json!({ "groupId": group_id }));
        }
        ChatEvent::Call { user_id, call_id, kind, payload } => {
            // Once per call: one ringing call is one notice, however many
            // offers it takes to connect.
            if kind == "offer" && first_ring(&call_id) {
                // Ring: bring the window up, and tell the person if it was hidden.
                // Read focus from the event-tracked atomic (never blocking a
                // background thread on a sync event-loop query, KB-0419).
                let focused = crate::system::main_focused();
                if !focused {
                    let state = app.state::<ChatState>();
                    let name = state.people.lock().expect("people").0.iter().find(|p| p.id == user_id).map(|p| p.name.clone());
                    // Over a game, with the overlay's notices on: the notice
                    // says how to answer there, and the game keeps the screen.
                    let over_game = crate::system::notify_system(&app, format!("{} is calling", name.unwrap_or_else(|| "Someone".into())), None, "call", None, Some(user_id.to_string()));
                    if !over_game {
                        let a = app.clone();
                        crate::system::later(&app, move || crate::system::show_main(&a));
                    }
                }
            }
            let _ = app.emit_to(
                "main",
                "chat-call",
                serde_json::json!({ "userId": user_id, "callId": call_id, "kind": kind, "payload": payload }),
            );
        }
        ChatEvent::History(view) => {
            let _ = app.emit_to("main", "chat-history", &view);
        }
        ChatEvent::HistoryMerged { conversations } => {
            let _ = app.emit_to("main", "chat-history-merged", serde_json::json!({ "conversations": conversations }));
            refresh_badge(&app);
        }
        ChatEvent::HistoryAsk { device_name } => {
            // The question waits in Friends; say so when the window is not in front.
            let focused = crate::system::main_focused();
            if !focused {
                crate::system::notify_system(&app, format!("Send your chat history to {device_name}?"), Some("Open Friends in Kryoto to answer.".into()), "other", None, None);
            }
        }
        ChatEvent::Notify { conversation_id, sender_user, preview, group_name } => {
            // Not while the window is in front: the message is on screen.
            let focused = crate::system::main_focused();
            let _ = app.emit_to("main", "chat-unread", serde_json::json!({ "conversationId": conversation_id }));
            if focused {
                return;
            }
            let state = app.state::<ChatState>();
            let name = state.people.lock().expect("people").0.iter().find(|p| p.id == sender_user).map(|p| p.name.clone());
            let chat = state.chat.lock().expect("chat").clone();
            let app2 = app.clone();
            // What a click on it opens (friends/FriendsPage.tsx): the group, or the person.
            let about = group_of_conversation(&conversation_id).map_or_else(|| sender_user.clone(), |g| format!("g:{g}"));
            tauri::async_runtime::spawn(async move {
                let mode = match &chat {
                    Some(c) => c.settings().await.notification_content,
                    None => "name".into(),
                };
                let who = name.unwrap_or_else(|| "New message".into());
                let title = match (mode.as_str(), group_name) {
                    ("none", _) => "New message on Kryoto".to_string(),
                    (_, Some(group)) => format!("{who} in {group}"),
                    (_, None) => who,
                };
                let body = if mode == "full" { preview } else { None };
                crate::system::notify_system(&app2, title, body, "message", Some("message".into()), Some(about));
            });
        }
    })
}

/// The group a conversation id (hex) stands for: "grp:" and the group's id,
/// big-endian, as `groupConversationId` (src/lib/chat.ts) builds it.
fn group_of_conversation(id: &str) -> Option<u64> {
    let rest = id.strip_prefix("6772703a").filter(|r| r.len() == 16)?;
    u64::from_str_radix(rest, 16).ok()
}

/// Whether this call has not rung here before (and remember it).
fn first_ring(call_id: &str) -> bool {
    static RUNG: std::sync::Mutex<std::collections::VecDeque<String>> = std::sync::Mutex::new(std::collections::VecDeque::new());
    let Ok(mut rung) = RUNG.lock() else { return true };
    if rung.iter().any(|c| c == call_id) {
        return false;
    }
    rung.push_back(call_id.to_string());
    if rung.len() > 64 {
        rung.pop_front();
    }
    true
}

/// Count unread messages (people you muted left out) onto the tray and
/// taskbar badge.
fn refresh_badge<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let Some(chat) = app.state::<ChatState>().chat.lock().expect("chat state").clone() else {
        crate::system::set_unread_badge(&app, 0);
        return;
    };
    tauri::async_runtime::spawn(async move {
        let muted: std::collections::HashSet<String> = {
            let ctx = chat.context.lock().expect("context");
            ctx.people.values().filter(|p| p.muted).map(|p| p.id.clone()).collect()
        };
        let total: u64 = chat
            .conversations()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|c| c.peer_user_id.as_ref().is_none_or(|p| !muted.contains(p)))
            .map(|c| c.unread)
            .sum();
        crate::system::set_unread_badge(&app, total.min(u64::from(u32::MAX)) as u32);
    });
}

fn stop_task(state: &ChatState) {
    if let Some(task) = state.task.lock().expect("chat state").take() {
        task.abort();
    }
    *state.chat.lock().expect("chat state") = None;
}

/// Open the account's chat store and stay connected in the background.
fn start(app: &AppHandle, token: Zeroizing<String>, user_id: u64) -> Result<(), String> {
    let state = app.state::<ChatState>();
    stop_task(&state);
    let key = secrets::db_key(user_id)?;
    let chat = Chat::new(Engine::open(&chat_dir(app)?, user_id, &key)?, emitter(app.clone()));
    {
        let (people, me_supporter) = state.people.lock().expect("people").clone();
        let mut ctx = chat.context.lock().expect("context");
        ctx.people = people.into_iter().filter_map(|p| Some((p.id.parse().ok()?, p))).collect();
        ctx.me_supporter = me_supporter;
    }
    *state.chat.lock().expect("chat state") = Some(chat.clone());
    let handle = tauri::async_runtime::spawn(engine::run(chat, token, gateway_url()));
    *state.task.lock().expect("chat state") = Some(handle);
    Ok(())
}

/// What chat does about who the Store says is signed in.
#[derive(Debug, PartialEq)]
enum Follow {
    Nothing,
    /// Somebody else's chat is connected: it stops.
    Pause,
    /// Its account is back: it carries on.
    Resume,
}

/// `chat_user` is the account chat is on, `store_user` the one signed in to
/// kryo.to (`None` when nobody is). Pure, for the tests.
fn follow(chat_user: u64, store_user: Option<u64>, connected: bool, paused: bool) -> Follow {
    match (store_user == Some(chat_user), connected, paused) {
        (false, true, _) => Follow::Pause,
        (true, false, true) => Follow::Resume,
        _ => Follow::Nothing,
    }
}

/// The account the Store last named, once it has said (`Some(None)`: nobody).
static STORE_USER: std::sync::Mutex<Option<Option<u64>>> = std::sync::Mutex::new(None);
/// Chat stopped because of `follow_account`, and comes back with its account.
static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// An expired chat session noticed at cold start before the Store reported who
/// is signed in: retried as soon as `follow_account` delivers the account.
static PENDING_RENEW: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);

#[derive(Debug, PartialEq, Eq)]
enum RenewDecision {
    /// Store confirmed the same account: mint a fresh chat token now.
    Proceed,
    /// Store has not reported yet (cold start): wait for `follow_account`.
    Defer,
    /// Store reported signed out or a different account: stop and ask to sign in.
    Stop,
}

fn decide_renew(account_user: Option<u64>, store_user: Option<Option<u64>>) -> RenewDecision {
    match (account_user, store_user) {
        (Some(u), Some(Some(s))) if u == s => RenewDecision::Proceed,
        (Some(_), None) => RenewDecision::Defer,
        _ => RenewDecision::Stop,
    }
}

/// Who is signed in to kryo.to, as the Store reports it: an account's id, or
/// `None` when nobody is. Chat has a sign-in of its own, so signing out of
/// kryo.to left it connected: messages and calls kept coming for the account
/// that had left, and the next person to sign in here was shown them. It stops
/// while the Store is anyone else's, keeps its keys and messages, and carries
/// on when that account is back.
pub fn follow_account(app: &AppHandle, id: Option<&str>) {
    use std::sync::atomic::Ordering;
    let store_user = match id {
        Some(id) => match id.parse::<u64>() {
            Ok(user) => Some(user),
            // Signed in, but the page did not say who.
            Err(_) => return,
        },
        None => None,
    };
    *STORE_USER.lock().unwrap_or_else(|e| e.into_inner()) = Some(store_user);
    let Some(account) = account_file(app).ok().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<Account>(&t).ok()) else { return };
    // Cold-start auto-renew was waiting for the Store to report who is signed in.
    if let Some(why) = PENDING_RENEW.lock().unwrap_or_else(|e| e.into_inner()).take() {
        if store_user == Some(account.user_id) && renew_allowed(why.as_deref()) {
            set_status(app, ChatStatus::Connecting);
            renew(app, why);
            return;
        }
        let state = app.state::<ChatState>();
        stop_task(&state);
        set_status(app, ChatStatus::SignInNeeded { why });
        return;
    }
    let state = app.state::<ChatState>();
    let connected = state.chat.lock().expect("chat state").is_some();
    match follow(account.user_id, store_user, connected, PAUSED.load(Ordering::SeqCst)) {
        Follow::Nothing => {}
        Follow::Pause => {
            PAUSED.store(true, Ordering::SeqCst);
            stop_task(&state);
            crate::system::set_unread_badge(app, 0);
            let why = if store_user.is_none() { "storeSignedOut" } else { "otherAccount" };
            set_status(app, ChatStatus::SignInNeeded { why: Some(why.into()) });
            logging::info("chat", "stopped: another account, or none, is signed in to kryo.to");
        }
        Follow::Resume => {
            PAUSED.store(false, Ordering::SeqCst);
            autostart(app);
        }
    }
}

/// At launch: if chat was turned on here before, connect again.
pub fn autostart(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        locate_secrets(&app);
        let Ok(path) = account_file(&app) else { return };
        let Ok(text) = std::fs::read_to_string(path) else {
            set_status(&app, ChatStatus::Off);
            return;
        };
        let Ok(account) = serde_json::from_str::<Account>(&text) else { return };
        // No secure store here: wait for the passphrase (chat_unlock starts it).
        if let secrets::Backend::Passphrase { exists, unlocked: false } = secrets::backend() {
            set_status(&app, if exists { ChatStatus::Locked { creating: false } } else { ChatStatus::SignInNeeded { why: None } });
            return;
        }
        match secrets::read(secrets::SESSION) {
            Ok(Some(token)) => {
                if let Err(e) = start(&app, token, account.user_id) {
                    logging::error("chat", &e);
                    set_status(&app, ChatStatus::Unavailable { reason: e });
                }
            }
            Ok(None) => set_status(&app, ChatStatus::SignInNeeded { why: None }),
            Err(e) => set_status(&app, ChatStatus::Unavailable { reason: e }),
        }
    });
}

fn locate_secrets<R: Runtime>(app: &AppHandle<R>) {
    if let Ok(dir) = chat_dir(app) {
        secrets::set_file_location(dir.join("secrets.sealed"));
    }
}

/// Type the chat passphrase (systems with no secure store): unlocks the
/// sealed secrets, or sets the passphrase the first time. Chat that was on
/// here before connects again; otherwise the shell goes on to turn it on.
#[tauri::command]
pub async fn chat_unlock(app: AppHandle, passphrase: String) -> Result<ChatStatus, String> {
    locate_secrets(&app);
    let passphrase = Zeroizing::new(passphrase);
    // Argon2id takes a moment on purpose: not on the async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || secrets::unlock(&passphrase)).await.map_err(|e| e.to_string())??;
    let account = std::fs::read_to_string(account_file(&app)?).ok().and_then(|t| serde_json::from_str::<Account>(&t).ok());
    match (account, secrets::read(secrets::SESSION)?) {
        (Some(a), Some(token)) => {
            start(&app, token, a.user_id)?;
            Ok(ChatStatus::Connecting)
        }
        _ => {
            set_status(&app, ChatStatus::Off);
            Ok(ChatStatus::Off)
        }
    }
}

fn current(state: &State<'_, ChatState>) -> Result<Arc<Chat>, String> {
    state.chat.lock().expect("chat state").clone().ok_or_else(|| "Chat is not on.".to_string())
}

fn user_id(s: &str) -> Result<u64, String> {
    s.parse().map_err(|_| "Not an account id.".to_string())
}

/// A conversation as the shell names it: "123" (a person) or "g:123" (a group).
fn target(s: &str) -> Result<Target, String> {
    Target::parse(s).ok_or_else(|| "Not a conversation.".to_string())
}

fn msg_id(s: &str) -> Result<Vec<u8>, String> {
    hex::decode(s).ok().filter(|b| b.len() == 16).ok_or_else(|| "Not a message id.".to_string())
}

#[tauri::command]
pub fn chat_status(state: State<'_, ChatState>) -> ChatStatus {
    state.status.lock().expect("chat state").clone().unwrap_or(ChatStatus::Off)
}

/// Turn chat on for this PC (the shell asks the person first).
///
/// Reuses a still-valid sign-in; otherwise starts kryo.to's device sign-in and
/// has the Store page, which is signed in, approve exactly that code.
#[tauri::command]
pub async fn chat_enable(app: AppHandle) -> Result<ChatStatus, String> {
    let state = app.state::<ChatState>();
    let _guard = state.busy.lock().await;
    locate_secrets(&app);
    // No OS secure store (Linux without GNOME Keyring/KWallet): a passphrase
    // protects chat's keys instead. Ask for it first.
    if let secrets::Backend::Passphrase { exists, unlocked: false } = secrets::backend() {
        set_status(&app, ChatStatus::Locked { creating: !exists });
        return Err(secrets::LOCKED.into());
    }
    let base = api_base(&app);

    let existing = secrets::read(secrets::SESSION)?;
    // Another account's session stays out of it: this is who the Store says is here.
    let store_user = *STORE_USER.lock().unwrap_or_else(|e| e.into_inner());
    let checked = match &existing {
        Some(t) => Some(auth::me(&base, t).await),
        None => None,
    };
    // kryo.to busy or out of reach (a 429, a 5xx, no network after sleep):
    // the sign-in this PC has is used as it is, never thrown away for it.
    if let (Some(t), Some(Err(e))) = (&existing, &checked) {
        if let Some(account) = account_file(&app).ok().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<Account>(&t).ok()) {
            logging::warn("chat", &format!("kryo.to could not check chat's sign-in ({e}); connecting with it"));
            start(&app, t.clone(), account.user_id)?;
            PAUSED.store(false, std::sync::atomic::Ordering::SeqCst);
            return Ok(ChatStatus::Connecting);
        }
    }
    let valid = matches!(&checked, Some(Ok(Some(me))) if store_user.is_none_or(|user| user == Some(me.id)));
    let token = match existing {
        Some(t) if valid => t,
        _ => mint_token(&app, &base).await?,
    };

    let me = auth::me(&base, &token).await?.ok_or_else(|| "kryo.to did not accept the new sign-in.".to_string())?;
    if me.anonymous {
        set_status(&app, ChatStatus::AnonymousMode);
        return Err("You need to turn off anonymous mode to use this feature.".into());
    }
    let dir = chat_dir(&app)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(account_file(&app)?, serde_json::to_string(&Account { user_id: me.id }).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    start(&app, token, me.id)?;
    PAUSED.store(false, std::sync::atomic::Ordering::SeqCst);
    logging::info("chat", "turned on for this PC");
    Ok(ChatStatus::Connecting)
}

/// A new chat sign-in, approved by the Store's own kryo.to session (no
/// typing: the Store page approves the code), kept in the secure store.
async fn mint_token(app: &AppHandle, base: &str) -> Result<Zeroizing<String>, String> {
    let view = crate::store(app).map_err(|_| "Open the Store and sign in to kryo.to first.".to_string())?;
    let base_url = url::Url::parse(base).map_err(|e| e.to_string())?;
    let signed_in_here = crate::system::view_url(&view).map(|u| u.origin() == base_url.origin()).unwrap_or(false);
    if !signed_in_here {
        return Err("Open kryo.to in the Store and sign in first.".into());
    }
    let started = auth::start(base, &format!("Chat on {}", whoami())).await?;
    view.eval(auth::approve_script(&started.user_code)?).map_err(|e| e.to_string())?;
    let token = auth::wait_for_token(base, &started).await?;
    secrets::write(secrets::SESSION, &token)?;
    Ok(token)
}

/// Unix seconds of the last time chat signed itself in again.
static LAST_RENEW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const RENEW_EVERY_SECS: u64 = 15 * 60;

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Whether chat may sign itself in again for this refusal: its own sign-in
/// ran out or was ended, never a pause for another account.
fn renew_allowed(why: Option<&str>) -> bool {
    matches!(why, Some("expired" | "signedOut")) && unix_now().saturating_sub(LAST_RENEW.load(std::sync::atomic::Ordering::SeqCst)) >= RENEW_EVERY_SECS
}

/// Only the chat sign-in lapsed while kryo.to in the Store is still signed in
/// as the same account: a new chat sign-in from that session, the same keys
/// and messages, without a word to the person. When it cannot (the Store is
/// signed out too, or another account), chat says why and waits.
fn renew(app: &AppHandle, why: Option<String>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<ChatState>();
        let _guard = state.busy.lock().await;
        let account = account_file(&app).ok().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<Account>(&t).ok());
        let store_user = *STORE_USER.lock().unwrap_or_else(|e| e.into_inner());
        match decide_renew(account.as_ref().map(|a| a.user_id), store_user) {
            RenewDecision::Defer => {
                // Store hasn't finished loading yet at cold start: wait for
                // `follow_account` without consuming the 15-min cooldown.
                *PENDING_RENEW.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
                return;
            }
            RenewDecision::Stop => {
                logging::warn("chat", "could not sign in again by itself: kryo.to is not signed in as chat's account in the Store");
                stop_task(&state);
                set_status(&app, ChatStatus::SignInNeeded { why });
                return;
            }
            RenewDecision::Proceed => {}
        }
        let Some(a) = account else { return };
        LAST_RENEW.store(unix_now(), std::sync::atomic::Ordering::SeqCst);
        let base = api_base(&app);
        let result = match mint_token(&app, &base).await {
            Ok(token) => match auth::me(&base, &token).await {
                Ok(Some(me)) if me.id == a.user_id => start(&app, token, a.user_id),
                Ok(_) => Err("kryo.to did not accept the new sign-in.".into()),
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        };
        match result {
            Ok(()) => logging::info("chat", &format!("signed in again by itself ({})", why.as_deref().unwrap_or("?"))),
            Err(e) => {
                logging::warn("chat", &format!("could not sign in again by itself: {e}"));
                stop_task(&state);
                set_status(&app, ChatStatus::SignInNeeded { why });
            }
        }
    });
}

/// Take this PC out of chat: revoke the device on the server, sign its
/// session out, delete its keys and encrypted database. Message history on
/// this PC is gone afterwards; the shell says so before calling this.
#[tauri::command]
pub async fn chat_remove_device(app: AppHandle) -> Result<(), String> {
    let state = app.state::<ChatState>();
    let _guard = state.busy.lock().await;
    let base = api_base(&app);
    let token = secrets::read(secrets::SESSION)?;
    let chat = state.chat.lock().expect("chat state").clone();
    // Wait for the connection task to really end: on Windows an open handle
    // to the database would stop the folder from being deleted below.
    let task = state.task.lock().expect("chat state").take();
    if let Some(task) = task {
        task.abort();
        let _ = task.await;
    }
    stop_task(&state);

    if let (Some(token), Some(chat)) = (&token, &chat) {
        if let Err(e) = engine::revoke_self(&chat.engine, token, &gateway_url()).await {
            logging::warn("chat", &format!("could not revoke this device on the server: {e}"));
        }
    }
    if let Some(token) = &token {
        auth::sign_out(&base, token).await;
    }
    let user_id = match &chat {
        Some(c) => Some(c.engine.lock().await.user_id),
        None => std::fs::read_to_string(account_file(&app)?)
            .ok()
            .and_then(|t| serde_json::from_str::<Account>(&t).ok())
            .map(|a| a.user_id),
    };
    drop(chat);
    secrets::remove(secrets::SESSION)?;
    if let Some(uid) = user_id {
        secrets::remove(&secrets::db_key_name(uid))?;
    }
    secrets::wipe_file();
    let dir = chat_dir(&app)?;
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("Could not delete the chat folder: {e}"))?;
    }
    set_status(&app, ChatStatus::Off);
    logging::info("chat", "removed from this PC");
    Ok(())
}

/// The shell's people context: names, supporter status and mutes from the
/// friends list, and whether this account is a supporter.
#[tauri::command]
pub fn chat_set_context(state: State<'_, ChatState>, people: Vec<Person>, me_supporter: bool) {
    *state.people.lock().expect("people") = (people.clone(), me_supporter);
    if let Some(chat) = state.chat.lock().expect("chat state").clone() {
        let mut ctx = chat.context.lock().expect("context");
        ctx.people = people.into_iter().filter_map(|p| Some((p.id.parse().ok()?, p))).collect();
        ctx.me_supporter = me_supporter;
    }
}

#[tauri::command]
pub async fn chat_conversations(state: State<'_, ChatState>) -> Result<Vec<km_store_sqlcipher::ConversationRow>, String> {
    current(&state)?.conversations().await
}

/// Messages with someone, oldest first; `before` (ms) pages back.
#[tauri::command]
pub async fn chat_messages(
    state: State<'_, ChatState>,
    peer: String,
    before: Option<u64>,
) -> Result<Vec<km_store_sqlcipher::MessageRow>, String> {
    current(&state)?.messages_with(target(&peer)?, before).await
}

#[tauri::command]
pub async fn chat_send(
    state: State<'_, ChatState>,
    peer: String,
    text: String,
    reply_to: Option<String>,
) -> Result<km_store_sqlcipher::MessageRow, String> {
    let chat = current(&state)?;
    let reply = reply_to.as_deref().map(msg_id).transpose()?;
    chat.send_text(target(&peer)?, text, reply).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_send_gif(state: State<'_, ChatState>, peer: String, gif: GifBody) -> Result<km_store_sqlcipher::MessageRow, String> {
    let chat = current(&state)?;
    chat.send_gif(target(&peer)?, gif).await.map_err(|e| e.to_string())
}

/// Invite them to play a game (with the Steam lobby you are in, if known).
#[tauri::command]
pub async fn chat_send_invite(state: State<'_, ChatState>, peer: String, invite: InviteBody) -> Result<km_store_sqlcipher::MessageRow, String> {
    current(&state)?.send_invite(target(&peer)?, invite).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_edit(state: State<'_, ChatState>, msg: String, text: String) -> Result<km_store_sqlcipher::MessageRow, String> {
    let chat = current(&state)?;
    chat.edit(msg_id(&msg)?, text).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_delete(state: State<'_, ChatState>, msg: String) -> Result<(), String> {
    let chat = current(&state)?;
    chat.delete(msg_id(&msg)?).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_react(state: State<'_, ChatState>, msg: String, emoji: String, remove: bool) -> Result<(), String> {
    let chat = current(&state)?;
    chat.react(msg_id(&msg)?, emoji, remove).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_typing(state: State<'_, ChatState>, peer: String, active: bool) -> Result<(), String> {
    let chat = current(&state)?;
    chat.typing(target(&peer)?, active).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn chat_mark_read(app: AppHandle, state: State<'_, ChatState>, peer: String) -> Result<(), String> {
    let chat = current(&state)?;
    let r = chat.mark_read(target(&peer)?).await.map_err(|e| e.to_string());
    refresh_badge(&app);
    r
}

#[tauri::command]
pub async fn chat_settings_get(state: State<'_, ChatState>) -> Result<Settings, String> {
    Ok(current(&state)?.settings().await)
}

#[tauri::command]
pub async fn chat_settings_set(state: State<'_, ChatState>, settings: Settings) -> Result<(), String> {
    if !["full", "name", "none"].contains(&settings.notification_content.as_str()) {
        return Err("notificationContent must be full, name or none.".into());
    }
    current(&state)?.set_settings(&settings).await
}

/// Search GIFs through kryo.to (supporters only; kryo.to holds the GIF
/// provider's key and keeps your IP and searches from the provider).
#[tauri::command]
pub async fn chat_gif_search(app: AppHandle, query: String) -> Result<serde_json::Value, String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    auth::gif_search(&api_base(&app), &token, &query).await
}

/// Ask to message someone who is not a friend, by username.
#[tauri::command]
pub async fn chat_message_request(app: AppHandle, username: String) -> Result<serde_json::Value, String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    auth::message_request(&api_base(&app), &token, &username).await
}

/// Accept or decline a message request someone sent you.
#[tauri::command]
pub async fn chat_message_request_respond(app: AppHandle, user: String, accept: bool) -> Result<(), String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    auth::message_request_respond(&api_base(&app), &token, user_id(&user)?, accept).await
}

// ---- verification, backup, devices, identity --------------------------------

#[tauri::command]
pub async fn chat_verify_info(state: State<'_, ChatState>, peer: String) -> Result<identity::VerifyInfo, String> {
    current(&state)?.verify_info(user_id(&peer)?).await
}

#[tauri::command]
pub async fn chat_verify_mark(state: State<'_, ChatState>, peer: String, verified: bool) -> Result<(), String> {
    current(&state)?.verify_mark(user_id(&peer)?, verified).await
}

/// Accept someone's changed security key after the warning.
#[tauri::command]
pub async fn chat_identity_ack(state: State<'_, ChatState>, peer: String) -> Result<(), String> {
    current(&state)?.identity_ack(user_id(&peer)?).await
}

#[tauri::command]
pub async fn chat_backup_status(state: State<'_, ChatState>) -> Result<identity::BackupStatus, String> {
    current(&state)?.backup_status().await
}

/// Make a key backup; returns the recovery code (shown once).
#[tauri::command]
pub async fn chat_backup_create(state: State<'_, ChatState>) -> Result<String, String> {
    current(&state)?.backup_create().await
}

#[tauri::command]
pub async fn chat_backup_delete(state: State<'_, ChatState>) -> Result<(), String> {
    current(&state)?.backup_delete().await
}

#[tauri::command]
pub async fn chat_devices(state: State<'_, ChatState>) -> Result<Vec<identity::MyDevice>, String> {
    current(&state)?.my_devices().await
}

/// The gateway's own HTTP routes, with the account's session token: no chat
/// device needed (kryoto-gateway src/devices.rs).
async fn gateway_request(method: reqwest::Method, path: &str) -> Result<serde_json::Value, String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Sign in to chat first.")?;
    let r = crate::net::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?
        .request(method, format!("{}{path}", gateway_http()))
        .bearer_auth(token.as_str())
        .send()
        .await
        .map_err(|_| "Could not reach the chat server. Check your connection.".to_string())?;
    match r.status() {
        s if s == reqwest::StatusCode::NO_CONTENT => Ok(serde_json::Value::Null),
        s if s.is_success() => r.json().await.map_err(|_| "The chat server sent an unexpected answer.".to_string()),
        reqwest::StatusCode::UNAUTHORIZED => Err("Sign in again.".into()),
        reqwest::StatusCode::NOT_FOUND => Err("That device is not on your account any more.".into()),
        s => Err(format!("The chat server answered {}. Try again in a moment.", s.as_u16())),
    }
}

/// The account's chat devices, with no chat device on this PC: a PC turned
/// away at the limit makes room with this.
#[tauri::command]
pub async fn chat_account_devices() -> Result<serde_json::Value, String> {
    gateway_request(reqwest::Method::GET, "/v1/devices").await
}

#[tauri::command]
pub async fn chat_account_device_remove(id: String) -> Result<(), String> {
    let id: u64 = id.parse().map_err(|_| "Not a device.".to_string())?;
    gateway_request(reqwest::Method::DELETE, &format!("/v1/devices/{id}")).await.map(|_| ())
}

#[tauri::command]
pub async fn chat_device_revoke(state: State<'_, ChatState>, device: String) -> Result<(), String> {
    current(&state)?.revoke_device(user_id(&device)?).await
}

/// What the shell sends with a report.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportInput {
    /// The person reported.
    peer: String,
    /// Message ids, read from this PC's store.
    msgs: Vec<String>,
    reason: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    block: bool,
    /// "g:<id>" when reporting from a group; else the 1:1 conversation.
    #[serde(default)]
    conversation: Option<String>,
}

/// Report messages from a conversation to Kryoto staff. The messages are
/// read from this PC's store by id (the shell names them, it does not supply
/// their text), decrypted only here, and sent as the person chose.
#[tauri::command]
pub async fn chat_report(app: AppHandle, state: State<'_, ChatState>, report: ReportInput) -> Result<(), String> {
    let ReportInput { peer, msgs, reason, note, block, conversation } = report;
    let chat = current(&state)?;
    let peer_id = user_id(&peer)?;
    // In a group, the report is about one member: their messages and yours.
    let place = match conversation.as_deref() {
        Some(c) => target(c)?,
        None => Target::Dm(peer_id),
    };
    if msgs.is_empty() || msgs.len() > 30 {
        return Err("Pick between 1 and 30 messages.".into());
    }
    let wanted: std::collections::HashSet<String> = msgs.into_iter().collect();
    let picked: Vec<serde_json::Value> = chat
        .messages_with(place, None)
        .await?
        .into_iter()
        .filter(|m| wanted.contains(&m.msg_id) && !m.deleted && (m.outgoing || m.sender_user == peer))
        .map(|m| serde_json::json!({ "sentAt": m.sent_at, "mine": m.outgoing, "kind": m.kind, "text": m.body }))
        .collect();
    if picked.is_empty() {
        return Err("Those messages are not on this PC.".into());
    }
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    let payload = serde_json::json!({ "userId": peer, "reason": reason, "note": note, "messages": picked, "block": block });
    auth::report(&api_base(&app), &token, &payload).await
}

// ---- voice calls -----------------------------------------------------------------

/// Send call signalling (the shell's WebRTC side does the media).
#[tauri::command]
pub async fn chat_call_signal(state: State<'_, ChatState>, peer: String, call_id: String, kind: String, payload: String) -> Result<(), String> {
    use km_proto::CallKind;
    let kind = match kind.as_str() {
        "offer" => CallKind::Offer,
        "answer" => CallKind::Answer,
        "ice" => CallKind::Ice,
        "hangup" => CallKind::Hangup,
        "decline" => CallKind::Decline,
        "busy" => CallKind::Busy,
        "restart" => CallKind::Restart,
        "restarted" => CallKind::Restarted,
        "muted" => CallKind::Muted,
        "unmuted" => CallKind::Unmuted,
        _ => return Err("Not a call signal.".into()),
    };
    let id = hex::decode(&call_id).ok().filter(|b| b.len() == 16).ok_or("Not a call id.")?;
    current(&state)?.send_call(user_id(&peer)?, id, kind, payload).await.map_err(|e| e.to_string())
}

/// Put a finished call in the conversation (the caller's side sends it).
#[tauri::command]
pub async fn chat_call_log(state: State<'_, ChatState>, peer: String, call_id: String, answered: bool, seconds: u32) -> Result<(), String> {
    let id = hex::decode(&call_id).ok().filter(|b| b.len() == 16).ok_or("Not a call id.")?;
    current(&state)?.send_call_log(user_id(&peer)?, id, answered, seconds).await.map(|_| ()).map_err(|e| e.to_string())
}

/// Someone is using Kryoto here: this account's other devices keep quiet.
#[tauri::command]
pub async fn chat_active(state: State<'_, ChatState>) -> Result<(), String> {
    current(&state)?.send_active().await.map_err(|e| e.to_string())
}

/// STUN/TURN servers for calls, from kryo.to (TURN credentials are short-lived).
#[tauri::command]
pub async fn chat_ice_servers(app: AppHandle) -> Result<serde_json::Value, String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    auth::api(&api_base(&app), &token, reqwest::Method::GET, "/api/chat/ice", None).await
}

// ---- the public room (not end-to-end encrypted) ---------------------------------

/// The path of a room read: `after` is the newest message id on screen, `since`
/// kryo.to's own clock from the last read (an ISO time it sent as `now`), which
/// asks for what was edited, reacted to or removed meanwhile. Anything that is
/// not exactly those shapes is left off.
fn room_list_path(after: Option<String>, since: Option<String>) -> String {
    let after = after.filter(|a| !a.is_empty() && a.len() <= 20 && a.bytes().all(|b| b.is_ascii_digit()));
    let since = since.filter(|s| !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b':' | b'.' | b'T' | b'Z')));
    let mut query = Vec::new();
    if let Some(a) = after {
        query.push(format!("after={a}"));
    }
    if let Some(s) = since {
        query.push(format!("since={s}"));
    }
    if query.is_empty() { "/api/chat/room".to_string() } else { format!("/api/chat/room?{}", query.join("&")) }
}

/// Messages in the public room (newest, or only those after `after`), and with
/// `since` what happened to older ones.
#[tauri::command]
pub async fn room_list(app: AppHandle, after: Option<String>, since: Option<String>) -> Result<serde_json::Value, String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    auth::api(&api_base(&app), &token, reqwest::Method::GET, &room_list_path(after, since), None).await
}

/// Change the words of your own room message (kryo.to allows it for a day).
#[tauri::command]
pub async fn room_edit(app: AppHandle, id: String, text: String) -> Result<serde_json::Value, String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    let id = user_id(&id)?;
    auth::api(&api_base(&app), &token, reqwest::Method::PATCH, &format!("/api/chat/room/{id}"), Some(serde_json::json!({ "text": text }))).await
}

/// Put a reaction on a room message or take it off: kryo.to's own reactions,
/// the same as on write-ups. Answers the message's reactions as they are now.
#[tauri::command]
pub async fn room_react(app: AppHandle, id: String, emoji: String, on: bool) -> Result<serde_json::Value, String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    let id = user_id(&id)?;
    auth::api(&api_base(&app), &token, reqwest::Method::POST, &format!("/api/chat/room/{id}/reactions"), Some(serde_json::json!({ "emoji": emoji, "on": on }))).await
}

#[tauri::command]
pub async fn room_post(app: AppHandle, text: String, reply_to: Option<String>) -> Result<serde_json::Value, String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    let reply_to = reply_to.filter(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()));
    auth::api(&api_base(&app), &token, reqwest::Method::POST, "/api/chat/room", Some(serde_json::json!({ "text": text, "replyTo": reply_to }))).await
}

#[tauri::command]
pub async fn room_delete(app: AppHandle, id: String) -> Result<(), String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    let id = user_id(&id)?;
    auth::api(&api_base(&app), &token, reqwest::Method::DELETE, &format!("/api/chat/room/{id}"), None).await.map(|_| ())
}

// ---- files ---------------------------------------------------------------------

/// Pick a file and send it, end-to-end encrypted. None when cancelled.
#[tauri::command]
pub async fn chat_send_file(window: tauri::Window, state: State<'_, ChatState>, peer: String) -> Result<Option<km_store_sqlcipher::MessageRow>, String> {
    let chat = current(&state)?;
    let to = target(&peer)?;
    let Some(path) = file_dialog(&window, None).await? else { return Ok(None) };
    let meta = std::fs::metadata(&path).map_err(|e| format!("Could not read the file: {e}"))?;
    if meta.len() > km_core::MAX_ATTACHMENT as u64 {
        return Err("Files can be up to 25 MB.".into());
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let bytes = tokio::fs::read(&path).await.map_err(|e| format!("Could not read the file: {e}"))?;
    let row = chat.send_file(to, &gateway_http(), name, bytes).await.map_err(|e| e.to_string())?;
    Ok(Some(chat.shown(row)))
}

/// Download a file from a message and save it where the person picks.
#[tauri::command]
pub async fn chat_file_save(window: tauri::Window, state: State<'_, ChatState>, msg: String) -> Result<Option<String>, String> {
    let chat = current(&state)?;
    let (file, bytes) = chat.fetch_file(&msg_id(&msg)?, &gateway_http()).await?;
    let Some(path) = file_dialog(&window, Some(file.name.clone())).await? else { return Ok(None) };
    tokio::fs::write(&path, bytes.as_slice()).await.map_err(|e| format!("Could not save it: {e}"))?;
    Ok(Some(path.display().to_string()))
}

/// An image from a message, decrypted, as a data: URL to show inline.
#[tauri::command]
pub async fn chat_file_preview(state: State<'_, ChatState>, msg: String) -> Result<String, String> {
    use base64::Engine as _;
    let chat = current(&state)?;
    let (file, bytes) = chat.fetch_file(&msg_id(&msg)?, &gateway_http()).await?;
    let mime = messaging::mime_of(&file.name);
    if !mime.starts_with("image/") || bytes.len() > 10 * 1024 * 1024 {
        return Err("No preview for this file.".into());
    }
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes.as_slice())))
}

// ---- groups --------------------------------------------------------------------

/// Names for people in your groups who are not your friends.
#[tauri::command]
pub async fn chat_people(app: AppHandle, ids: Vec<String>) -> Result<serde_json::Value, String> {
    let ids = ids.iter().map(|i| user_id(i)).collect::<Result<Vec<_>, _>>()?;
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    auth::people(&api_base(&app), &token, &ids).await
}

// ---- mentions (kryo.to lib/mentions.ts) -----------------------------------------

/// People to offer in the `@` list for the public room: never anonymous accounts.
#[tauri::command]
pub async fn chat_mention_search(app: AppHandle, query: String) -> Result<serde_json::Value, String> {
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    let q: String = query.chars().take(32).collect();
    let path = format!("/api/mentions?q={}", url_escape(&q));
    auth::api(&api_base(&app), &token, reqwest::Method::GET, &path, None).await
}

/// How stored mentions read now, masked by the site (anonymous people carry no name).
#[tauri::command]
pub async fn chat_mention_lookup(app: AppHandle, ids: Vec<String>) -> Result<serde_json::Value, String> {
    let ids = ids.iter().take(64).map(|i| user_id(i)).collect::<Result<Vec<_>, _>>()?;
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    let path = format!("/api/mentions?ids={}", ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","));
    auth::api(&api_base(&app), &token, reqwest::Method::GET, &path, None).await
}

/// Ask the site to tell the people an encrypted message mentions. Only the ids
/// and the message id leave this PC, never what was said.
#[tauri::command]
pub async fn chat_mention_notify(app: AppHandle, ids: Vec<String>, message: String, group: bool) -> Result<(), String> {
    let ids = ids.iter().take(20).map(|i| user_id(i)).collect::<Result<Vec<_>, _>>()?;
    if ids.is_empty() || message.is_empty() || message.len() > 80 || !message.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Ok(());
    }
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    let ids: Vec<String> = ids.iter().map(|i| i.to_string()).collect();
    let body = serde_json::json!({ "ids": ids, "message": message, "group": group });
    auth::api(&api_base(&app), &token, reqwest::Method::POST, "/api/chat/mentions", Some(body)).await.map(|_| ())
}

/// Percent-encode a query value (letters, digits and `-_.~` stay).
fn url_escape(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

#[tauri::command]
pub async fn chat_groups(state: State<'_, ChatState>) -> Result<Vec<GroupView>, String> {
    current(&state)?.groups().await
}

/// Start a group with these friends; you are its owner.
#[tauri::command]
pub async fn chat_group_create(state: State<'_, ChatState>, name: String, members: Vec<String>) -> Result<GroupView, String> {
    let ids = members.iter().map(|m| user_id(m)).collect::<Result<Vec<_>, _>>()?;
    current(&state)?.group_create(&name, ids).await
}

#[tauri::command]
pub async fn chat_group_rename(state: State<'_, ChatState>, group: String, name: String) -> Result<(), String> {
    current(&state)?.group_rename(user_id(&group)?, &name).await
}

#[tauri::command]
pub async fn chat_group_add(state: State<'_, ChatState>, group: String, members: Vec<String>) -> Result<GroupView, String> {
    let ids = members.iter().map(|m| user_id(m)).collect::<Result<Vec<_>, _>>()?;
    current(&state)?.group_add(user_id(&group)?, ids).await
}

/// Remove someone from a group (owners and admins), or `user` = you: leave.
#[tauri::command]
pub async fn chat_group_remove(state: State<'_, ChatState>, group: String, user: String) -> Result<(), String> {
    current(&state)?.group_remove(user_id(&group)?, user_id(&user)?).await
}

/// Save every conversation on this PC to a JSON file the person picks. The
/// file is plain text (not encrypted): the shell says so before calling.
/// Returns where it was saved, or None if the save dialog was cancelled.
#[tauri::command]
pub async fn chat_export_history(window: tauri::Window, state: State<'_, ChatState>) -> Result<Option<String>, String> {
    let chat = current(&state)?;
    let me = chat.engine.lock().await.user_id;
    let names: std::collections::HashMap<String, String> =
        state.people.lock().expect("people").0.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
    let mut conversations = Vec::new();
    for conv in chat.conversations().await? {
        let Some(peer) = conv.peer_user_id.as_deref().and_then(|p| p.parse::<u64>().ok()) else { continue };
        // Page back to the beginning.
        let mut all = Vec::new();
        let mut before = None;
        loop {
            let page = chat.messages_with(Target::Dm(peer), before).await?;
            let Some(oldest) = page.first().map(|m| m.sent_at) else { break };
            let full = page.len() >= 60;
            all.splice(0..0, page);
            if !full {
                break;
            }
            before = Some(oldest);
        }
        let messages: Vec<serde_json::Value> = all
            .into_iter()
            .filter(|m| !m.deleted)
            .map(|m| {
                serde_json::json!({
                    "sentAt": m.sent_at,
                    "from": if m.outgoing { "me".to_string() } else { names.get(&m.sender_user).cloned().unwrap_or_else(|| m.sender_user.clone()) },
                    "kind": m.kind,
                    "text": m.body,
                    "edited": m.edited_at.is_some(),
                })
            })
            .collect();
        conversations.push(serde_json::json!({
            "with": names.get(&peer.to_string()).cloned().unwrap_or_else(|| peer.to_string()),
            "userId": peer.to_string(),
            "messages": messages,
        }));
    }
    let doc = serde_json::json!({ "account": me.to_string(), "exportedAt": chrono_now(), "conversations": conversations });
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;

    let (tx, rx) = tokio::sync::oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            let dialog = rfd::AsyncFileDialog::new()
                .set_parent(&parent)
                .set_title("Save your chat history")
                .set_file_name("kryoto-chat-history.json")
                .add_filter("JSON", &["json"]);
            let picked = dialog.save_file();
            std::thread::spawn(move || {
                let _ = tx.send(tauri::async_runtime::block_on(picked).map(|h| h.path().to_path_buf()));
            });
        })
        .map_err(|e| e.to_string())?;
    let Some(path) = rx.await.map_err(|_| "The save dialog closed unexpectedly.".to_string())? else { return Ok(None) };
    std::fs::write(&path, text).map_err(|e| format!("Could not save it: {e}"))?;
    logging::info("chat", "exported the chat history to a file");
    Ok(Some(path.display().to_string()))
}

/// Now as an ISO 8601 UTC string, without pulling in a date crate.
fn chrono_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Stop the live connection, run `work` on the engine with a one-off
/// connection, then connect again (with whatever identity `work` left).
async fn with_live_stopped<F, Fut>(app: &AppHandle, work: F) -> Result<(), String>
where
    F: FnOnce(Arc<Chat>, Zeroizing<String>) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let state = app.state::<ChatState>();
    let _guard = state.busy.lock().await;
    let chat = current(&state)?;
    let token = secrets::read(secrets::SESSION)?.ok_or("Turn chat on first.")?;
    let task = state.task.lock().expect("chat state").take();
    if let Some(task) = task {
        task.abort();
        let _ = task.await;
    }
    let user_id = chat.engine.lock().await.user_id;
    let result = work(chat, token.clone()).await;
    // Connect again either way: after a failure the account is where it was.
    start(app, token, user_id)?;
    result
}

/// Past messages between this account's devices (KB-0254): where it stands.
#[tauri::command]
pub async fn chat_history(state: State<'_, ChatState>) -> Result<history::HistoryView, String> {
    Ok(current(&state)?.history_view().await)
}

/// The answer to "Send your chat history to ...?"
#[tauri::command]
pub async fn chat_history_answer(state: State<'_, ChatState>, transfer_id: String, send: bool) -> Result<(), String> {
    current(&state)?.history_answer(&transfer_id, send).await
}

#[tauri::command]
pub async fn chat_history_dismiss(state: State<'_, ChatState>, transfer_id: String) -> Result<(), String> {
    current(&state)?.history_dismiss(&transfer_id).await;
    Ok(())
}

/// On the new device, when nobody answered: a new request to every other device.
#[tauri::command]
pub async fn chat_history_ask_again(state: State<'_, ChatState>) -> Result<(), String> {
    current(&state)?.history_ask_again(&engine::host_name()).await
}

/// This account has chat on another device: take over its identity with the
/// recovery code of its key backup.
#[tauri::command]
pub async fn chat_restore(app: AppHandle, code: String) -> Result<(), String> {
    with_live_stopped(&app, |chat, token| async move { identity::restore(&chat.engine, &token, &gateway_url(), &code).await }).await
}

/// Start a new chat identity for the whole account (contacts are warned; the
/// account's other devices must be set up again).
#[tauri::command]
pub async fn chat_reset_identity(app: AppHandle) -> Result<(), String> {
    with_live_stopped(&app, |chat, token| async move { identity::reset_identity(&chat.engine, &token, &gateway_url()).await }).await
}

fn whoami() -> String {
    sysinfo::System::host_name().unwrap_or_else(|| "Kryoto Desktop".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_room_read_asks_only_for_what_it_should() {
        let some = |s: &str| Some(s.to_string());
        assert_eq!(room_list_path(None, None), "/api/chat/room");
        assert_eq!(room_list_path(some("42"), None), "/api/chat/room?after=42");
        assert_eq!(room_list_path(some("42"), some("2026-11-24T10:00:00.000Z")), "/api/chat/room?after=42&since=2026-11-24T10:00:00.000Z");
        assert_eq!(room_list_path(None, some("2026-11-24T10:00:00.000Z")), "/api/chat/room?since=2026-11-24T10:00:00.000Z");
        // Nothing else rides along in the address.
        assert_eq!(room_list_path(some("42&x=1"), some("now&after=1")), "/api/chat/room");
        assert_eq!(room_list_path(some(""), some("")), "/api/chat/room");
    }

    #[test]
    fn chat_stays_with_its_own_account() {
        // Signed out, or somebody else signed in: it stops.
        assert_eq!(follow(7, None, true, false), Follow::Pause);
        assert_eq!(follow(7, Some(8), true, false), Follow::Pause);
        // Its own account is here and it is on: nothing to do.
        assert_eq!(follow(7, Some(7), true, false), Follow::Nothing);
        // Back from signing out.
        assert_eq!(follow(7, Some(7), false, true), Follow::Resume);
        // Never stopped by this: turned off, locked, or not yet started at launch.
        assert_eq!(follow(7, Some(7), false, false), Follow::Nothing);
        assert_eq!(follow(7, None, false, true), Follow::Nothing);
    }

    #[test]
    fn export_dates_are_iso_utc() {
        let now = chrono_now();
        assert_eq!(now.len(), 20, "{now}");
        assert!(now.starts_with("20") && now.ends_with('Z') && now.as_bytes()[10] == b'T', "{now}");
    }

    #[test]
    fn status_reaches_the_shell_in_camel_case() {
        let s = serde_json::to_string(&ChatStatus::Online { user_id: "1".into(), device_id: "2".into() }).unwrap();
        assert_eq!(s, r#"{"state":"online","userId":"1","deviceId":"2"}"#);
        let s = serde_json::to_string(&ChatStatus::Offline { retry_in_secs: 4 }).unwrap();
        assert_eq!(s, r#"{"state":"offline","retryInSecs":4}"#);
        assert_eq!(serde_json::to_string(&ChatStatus::AnonymousMode).unwrap(), r#"{"state":"anonymousMode"}"#);
    }

    #[test]
    fn ids_from_the_shell_are_checked() {
        assert!(user_id("123").is_ok());
        assert!(user_id("12a").is_err());
        assert!(msg_id(&"ab".repeat(16)).is_ok());
        assert!(msg_id("abcd").is_err());
        assert!(msg_id(&"zz".repeat(16)).is_err());
    }

    #[test]
    fn cold_start_renew_defers_until_store_reports_the_account() {
        assert_eq!(decide_renew(Some(7), None), RenewDecision::Defer);
        assert_eq!(decide_renew(Some(7), Some(Some(7))), RenewDecision::Proceed);
        assert_eq!(decide_renew(Some(7), Some(Some(8))), RenewDecision::Stop);
        assert_eq!(decide_renew(Some(7), Some(None)), RenewDecision::Stop);
        assert_eq!(decide_renew(None, Some(Some(7))), RenewDecision::Stop);
    }
}
