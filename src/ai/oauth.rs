use crate::ai::store::{AccountSlot, AiAccountStore, AiProvider};
use crate::ai::winhttp;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::TcpListener;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const CLAUDE_CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
pub const CODEX_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";

const CLAUDE_SCOPES: &str = "org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload user:plugins";

/// Keeps a sign-in started here from colliding with the exclusive handle of a token renewal.
static CREDENTIAL_WRITES: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone)]
pub struct AuthToastEvent {
    pub title: String,
    pub subtitle: String,
    pub provider: AiProvider,
}

pub fn start_sign_in(
    provider: AiProvider,
    slot: AccountSlot,
    on_done: std::sync::mpsc::Sender<AuthToastEvent>,
) {
    thread::spawn(move || match provider {
        AiProvider::Claude => run_claude_pkce(slot, on_done),
        AiProvider::Codex => run_codex_login(slot, on_done),
    });
}

fn run_claude_pkce(slot: AccountSlot, on_done: std::sync::mpsc::Sender<AuthToastEvent>) {
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return;
    };
    let Ok(addr) = listener.local_addr() else {
        return;
    };
    let redirect_uri = format!("http://localhost:{}/callback", addr.port());
    let (verifier, challenge, state) = gen_pkce();

    let auth_url = format!(
        "https://claude.com/cai/oauth/authorize?code=true&client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge={}&code_challenge_method=S256&state={}",
        url_encode(CLAUDE_CLIENT_ID),
        url_encode(&redirect_uri),
        url_encode(CLAUDE_SCOPES),
        url_encode(&challenge),
        url_encode(&state),
    );
    open_browser(&auth_url);

    let Some((code, ret_state)) = wait_loopback_code(&listener, "/callback", "Claude Code Connected") else {
        return;
    };
    if ret_state != state {
        return;
    }

    let body = json!({
        "grant_type": "authorization_code",
        "code": code,
        "redirect_uri": redirect_uri,
        "client_id": CLAUDE_CLIENT_ID,
        "code_verifier": verifier,
        "state": state,
    })
    .to_string();
    let Ok(resp) = winhttp::request(
        "POST",
        "https://platform.claude.com/v1/oauth/token",
        &[("Content-Type", "application/json")],
        Some(body.as_bytes()),
    ) else {
        return;
    };
    if resp.status < 200 || resp.status >= 300 {
        return;
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp.body) else {
        return;
    };
    let Some(access) = v.get("access_token").and_then(|x| x.as_str()) else {
        return;
    };
    let refresh = v
        .get("refresh_token")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    let expires_in = v.get("expires_in").and_then(|x| x.as_i64()).unwrap_or(28800);
    let expires_at_ms = now_ms() + expires_in * 1000;
    let (email, plan) = fetch_claude_profile(access);

    let path = AiAccountStore::credential_file_path(AiProvider::Claude, &slot);
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let payload = json!({
        "claudeAiOauth": {
            "accessToken": access,
            "refreshToken": refresh,
            "expiresAt": expires_at_ms,
            "subscriptionType": plan.unwrap_or_else(|| "pro".into()),
        }
    });
    {
        let _writing = CREDENTIAL_WRITES.lock().unwrap_or_else(|e| e.into_inner());
        let _ = fs::write(&path, serde_json::to_string_pretty(&payload).unwrap_or_default());
    }

    if let Some(ref em) = email {
        AiAccountStore::update_slot_label_from_email(AiProvider::Claude, &slot.id, em);
    }

    let sub = if AiAccountStore::is_blur_enabled() {
        crate::i18n::tr("toast.ai.account_signed_in").to_string()
    } else {
        email.unwrap_or_else(|| crate::i18n::tr("toast.ai.account_signed_in").to_string())
    };
    let _ = on_done.send(AuthToastEvent {
        title: crate::i18n::tr("toast.ai.claude_connected").into(),
        subtitle: sub,
        provider: AiProvider::Claude,
    });
}

fn run_codex_login(slot: AccountSlot, on_done: std::sync::mpsc::Sender<AuthToastEvent>) {
    let mut cmd = Command::new("codex");
    cmd.arg("login").creation_flags(0x08000000);
    if let Some(dir) = &slot.cred_dir {
        let _ = fs::create_dir_all(dir);
        cmd.env("CODEX_HOME", dir);
    }
    if let Ok(mut child) = cmd.spawn() {
        let _ = child.wait();
        let _ = on_done.send(AuthToastEvent {
            title: crate::i18n::tr("toast.ai.codex_updated").into(),
            subtitle: crate::i18n::tr("toast.ai.session_refreshed").into(),
            provider: AiProvider::Codex,
        });
    }
}

/// Sends one HTTPS request. A parameter so tests can run the renewal flow without a network.
pub type Http<'a> =
    dyn Fn(&str, &str, &[(&str, &str)], Option<&[u8]>) -> Result<winhttp::HttpResponse, String> + 'a;

/// Tokens from a renewal. Holds secrets, so it has no `Debug`.
pub struct RenewedTokens {
    pub access: String,
    refresh: String,
    id: Option<String>,
    expires_at_ms: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Persisted {
    Saved,
    /// The file is gone or holds other credentials. The renewal belongs to neither.
    Superseded,
    /// The credentials are still the original ones but could not be rewritten.
    Failed,
}

pub fn request_renewal(
    http: &Http,
    provider: AiProvider,
    refresh_token: &str,
) -> Option<RenewedTokens> {
    let (url, client_id) = match provider {
        AiProvider::Claude => ("https://api.anthropic.com/v1/oauth/token", CLAUDE_CLIENT_ID),
        AiProvider::Codex => ("https://auth.openai.com/oauth/token", CODEX_CLIENT_ID),
    };
    let body = json!({
        "grant_type": "refresh_token",
        "refresh_token": refresh_token,
        "client_id": client_id,
    })
    .to_string();
    let resp = http(
        "POST",
        url,
        &[("Content-Type", "application/json")],
        Some(body.as_bytes()),
    )
    .ok()?;
    if resp.status < 200 || resp.status >= 300 {
        return None;
    }
    let v: Value = serde_json::from_str(&resp.body).ok()?;
    let field = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    let expires_in = v.get("expires_in").and_then(|x| x.as_i64()).unwrap_or(28800);
    Some(RenewedTokens {
        access: field("access_token")?,
        refresh: field("refresh_token").unwrap_or_else(|| refresh_token.to_string()),
        id: field("id_token"),
        expires_at_ms: now_ms() + expires_in * 1000,
    })
}

/// The part of a credential document that signs the account in.
pub fn sign_in_part(provider: AiProvider, doc: &Value) -> Option<&Value> {
    match provider {
        AiProvider::Codex => doc.get("tokens"),
        AiProvider::Claude => Some(doc.get("claudeAiOauth").unwrap_or(doc)),
    }
}

/// `doc` with the renewed tokens in place and every other field untouched.
pub fn with_renewal(provider: AiProvider, doc: &Value, tokens: &RenewedTokens) -> Option<Value> {
    let mut doc = doc.clone();
    match provider {
        AiProvider::Codex => {
            let part = doc.get_mut("tokens")?.as_object_mut()?;
            part.insert("access_token".into(), json!(tokens.access));
            part.insert("refresh_token".into(), json!(tokens.refresh));
            if let Some(id) = &tokens.id {
                part.insert("id_token".into(), json!(id));
            }
        }
        AiProvider::Claude => {
            let part = if doc.get("claudeAiOauth").is_some() {
                doc.get_mut("claudeAiOauth")?
            } else {
                &mut doc
            }
            .as_object_mut()?;
            for (camel, snake, token) in [
                ("accessToken", "access_token", &tokens.access),
                ("refreshToken", "refresh_token", &tokens.refresh),
            ] {
                let old_style = part.contains_key(snake) && !part.contains_key(camel);
                part.insert(if old_style { snake } else { camel }.into(), json!(token));
            }
            part.insert("expiresAt".into(), json!(tokens.expires_at_ms));
        }
    }
    Some(doc)
}

/// Saves a renewal only if the file still signs in with exactly the credentials in `snapshot`.
/// One exclusive handle covers the comparison and the write, so no other program can replace,
/// delete or rewrite the file in between.
pub fn persist_renewal(
    provider: AiProvider,
    path: &Path,
    snapshot: &Value,
    tokens: &RenewedTokens,
) -> Persisted {
    const SHARING_VIOLATION: i32 = 32;
    let _writing = CREDENTIAL_WRITES.lock().unwrap_or_else(|e| e.into_inner());
    for _ in 0..40 {
        match OpenOptions::new().read(true).write(true).share_mode(0).open(path) {
            Ok(mut file) => return write_renewal(&mut file, provider, snapshot, tokens),
            Err(e) if e.kind() == ErrorKind::NotFound => return Persisted::Superseded,
            // Someone is reading or writing it right now.
            Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return Persisted::Failed,
        }
    }
    Persisted::Failed
}

fn write_renewal(
    file: &mut File,
    provider: AiProvider,
    snapshot: &Value,
    tokens: &RenewedTokens,
) -> Persisted {
    let mut original = Vec::new();
    if file.read_to_end(&mut original).is_err() {
        return Persisted::Failed;
    }
    let Ok(doc) = serde_json::from_slice::<Value>(&original) else {
        return Persisted::Superseded;
    };
    let part = sign_in_part(provider, &doc);
    if part.is_none() || part != sign_in_part(provider, snapshot) {
        return Persisted::Superseded;
    }
    let Some(json) = with_renewal(provider, &doc, tokens)
        .and_then(|doc| serde_json::to_vec_pretty(&doc).ok())
    else {
        return Persisted::Failed;
    };
    if overwrite(file, &json).is_err() {
        let _ = overwrite(file, &original);
        return Persisted::Failed;
    }
    Persisted::Saved
}

/// Grows the file before touching its content, so a full disk fails with the old content intact.
fn overwrite(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    let len = bytes.len() as u64;
    if file.metadata()?.len() < len {
        file.set_len(len)?;
    }
    file.seek(SeekFrom::Start(0))?;
    file.write_all(bytes)?;
    file.set_len(len)?;
    file.sync_all()
}

fn fetch_claude_profile(access_token: &str) -> (Option<String>, Option<String>) {
    let auth = format!("Bearer {access_token}");
    let Ok(resp) = winhttp::request(
        "GET",
        "https://api.anthropic.com/api/oauth/profile",
        &[
            ("Authorization", &auth),
            ("anthropic-beta", "oauth-2025-04-20"),
        ],
        None,
    ) else {
        return (None, None);
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp.body) else {
        return (None, None);
    };
    let email = v
        .get("account")
        .and_then(|a| a.get("email").or_else(|| a.get("display_name")))
        .and_then(|x| x.as_str())
        .map(str::to_string);
    let plan = v
        .get("organization")
        .and_then(|o| o.get("organization_type"))
        .and_then(|x| x.as_str())
        .map(str::to_string);
    (email, plan)
}

pub fn extract_jwt_email(jwt: &str) -> Option<String> {
    let payload = jwt.split('.').nth(1)?;
    let decoded = URL_SAFE_NO_PAD.decode(payload).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    v.get("email")
        .or_else(|| v.get("preferred_username"))
        .and_then(|x| x.as_str())
        .map(str::to_string)
}

fn wait_loopback_code(
    listener: &TcpListener,
    expected_path: &str,
    title: &str,
) -> Option<(String, String)> {
    let _ = listener.set_nonblocking(false);
    let deadline = SystemTime::now() + Duration::from_secs(240);
    while SystemTime::now() < deadline {
        let Ok((mut stream, _)) = listener.accept() else {
            break;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = [0u8; 4096];
        let Ok(n) = stream.read(&mut buf) else {
            continue;
        };
        let req = String::from_utf8_lossy(&buf[..n]);
        let first = req.lines().next().unwrap_or("");
        let target = first.split_whitespace().nth(1).unwrap_or("");
        if !target.starts_with(expected_path) {
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            continue;
        }
        let mut code = String::new();
        let mut state = String::new();
        if let Some((_, query)) = target.split_once('?') {
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k == "code" {
                        code = url_decode(v);
                    } else if k == "state" {
                        state = url_decode(v);
                    }
                }
            }
        }
        let html = format!(
            "<!doctype html><html><body style='margin:0;height:100vh;display:flex;align-items:center;justify-content:center;background:#0b0c10;color:#eef1f6;font-family:Segoe UI,sans-serif'><div style='padding:26px 32px;border-radius:16px;background:#14161c;border:1px solid rgba(255,255,255,.1);text-align:center'><h2 style='margin:0 0 8px'>{title}</h2><p style='margin:0;color:#9aa3b2;font-size:13px'>You can close this tab and return to ChalzDock.</p></div></body></html>"
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
            html.len(),
            html
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
        if !code.is_empty() {
            return Some((code, state));
        }
    }
    None
}

fn gen_pkce() -> (String, String, String) {
    let mut ver_bytes = [0u8; 32];
    let mut state_bytes = [0u8; 16];
    let _ = getrandom::getrandom(&mut ver_bytes);
    let _ = getrandom::getrandom(&mut state_bytes);
    let verifier = URL_SAFE_NO_PAD.encode(ver_bytes);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state: String = state_bytes.iter().map(|b| format!("{:02x}", b)).collect();
    (verifier, challenge, state)
}

fn open_browser(url: &str) {
    let _ = Command::new("cmd")
        .args(["/c", "start", "", url])
        .creation_flags(0x08000000)
        .spawn();
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(hex);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempFile(std::path::PathBuf);

    impl TempFile {
        fn new(doc: &Value) -> Self {
            let mut random = [0; 16];
            getrandom::getrandom(&mut random).unwrap();
            let name = format!("chalzdock-renewal-{:032x}.json", u128::from_le_bytes(random));
            let file = Self(std::env::temp_dir().join(name));
            fs::write(&file.0, doc.to_string()).unwrap();
            file
        }

        fn read(&self) -> Value {
            serde_json::from_slice(&fs::read(&self.0).unwrap()).unwrap()
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn tokens() -> RenewedTokens {
        RenewedTokens {
            access: "a2".into(),
            refresh: "r2".into(),
            id: Some("i2".into()),
            expires_at_ms: 99,
        }
    }

    fn codex(workspace: &str, refresh: &str) -> Value {
        json!({"OPENAI_API_KEY": null, "last_refresh": "x", "tokens": {
            "access_token": "a1", "refresh_token": refresh, "id_token": "i1",
            "account_id": workspace, "extra": [1, 2]}})
    }

    fn claude(refresh: &str) -> Value {
        json!({"mcpOAuth": {"server": {"k": "v"}}, "claudeAiOauth": {
            "accessToken": "a1", "refreshToken": refresh, "expiresAt": 1,
            "scopes": ["user:profile"], "subscriptionType": "max"}})
    }

    #[test]
    fn a_renewal_updates_only_the_tokens() {
        let file = TempFile::new(&codex("ws", "r1"));
        let saved = persist_renewal(AiProvider::Codex, &file.0, &codex("ws", "r1"), &tokens());
        assert_eq!(saved, Persisted::Saved);
        let mut want = codex("ws", "r2");
        want["tokens"]["access_token"] = json!("a2");
        want["tokens"]["id_token"] = json!("i2");
        assert_eq!(file.read(), want);

        let file = TempFile::new(&claude("r1"));
        let saved = persist_renewal(AiProvider::Claude, &file.0, &claude("r1"), &tokens());
        assert_eq!(saved, Persisted::Saved);
        let mut want = claude("r2");
        want["claudeAiOauth"]["accessToken"] = json!("a2");
        want["claudeAiOauth"]["expiresAt"] = json!(99);
        assert_eq!(file.read(), want);

        // The older flat layout keeps its own field names.
        let flat = json!({"access_token": "a1", "refresh_token": "r1"});
        let file = TempFile::new(&flat);
        persist_renewal(AiProvider::Claude, &file.0, &flat, &tokens());
        let want = json!({"access_token": "a2", "refresh_token": "r2", "expiresAt": 99});
        assert_eq!(file.read(), want);
    }

    #[test]
    fn a_renewal_keeps_unrelated_changes_made_meanwhile_and_shrinks_the_file_cleanly() {
        let mut now = claude("r1");
        now["mcpOAuth"] = json!({"other": "y".repeat(4000)});
        // Extra whitespace makes the old content longer than the new one.
        let file = TempFile::new(&now);
        fs::write(&file.0, format!("{now}{}", " ".repeat(9000))).unwrap();
        let saved = persist_renewal(AiProvider::Claude, &file.0, &claude("r1"), &tokens());
        assert_eq!(saved, Persisted::Saved);
        assert_eq!(file.read()["mcpOAuth"], now["mcpOAuth"]);
        assert!(fs::metadata(&file.0).unwrap().len() < 9000);
    }

    #[test]
    fn replaced_credentials_are_never_overwritten() {
        let cases = [
            (AiProvider::Codex, codex("ws", "r1"), codex("ws", "other")),
            // Same tokens, other workspace.
            (AiProvider::Codex, codex("ws", "r1"), codex("ws-2", "r1")),
            (AiProvider::Codex, codex("ws", "r1"), json!({"OPENAI_API_KEY": "k"})),
            (AiProvider::Claude, claude("r1"), claude("other")),
            (AiProvider::Claude, claude("r1"), json!({"mcpOAuth": {}})),
        ];
        for (provider, before, now) in cases {
            let file = TempFile::new(&now);
            let raw = fs::read(&file.0).unwrap();
            let saved = persist_renewal(provider, &file.0, &before, &tokens());
            assert_eq!(saved, Persisted::Superseded);
            assert_eq!(fs::read(&file.0).unwrap(), raw);
        }
    }

    #[test]
    fn a_signed_out_file_is_not_recreated() {
        let file = TempFile::new(&codex("ws", "r1"));
        fs::remove_file(&file.0).unwrap();
        let saved = persist_renewal(AiProvider::Codex, &file.0, &codex("ws", "r1"), &tokens());
        assert_eq!(saved, Persisted::Superseded);
        assert!(!file.0.exists());

        // Emptied instead of deleted.
        fs::write(&file.0, "").unwrap();
        let saved = persist_renewal(AiProvider::Codex, &file.0, &codex("ws", "r1"), &tokens());
        assert_eq!(saved, Persisted::Superseded);
        assert!(fs::read(&file.0).unwrap().is_empty());
    }

    #[test]
    fn a_sign_in_that_holds_the_file_wins_over_the_waiting_renewal() {
        let file = TempFile::new(&codex("ws", "r1"));
        let mut cli = OpenOptions::new().write(true).share_mode(0).open(&file.0).unwrap();
        thread::scope(|s| {
            let renewal = s.spawn(|| {
                persist_renewal(AiProvider::Codex, &file.0, &codex("ws", "r1"), &tokens())
            });
            thread::sleep(Duration::from_millis(120));
            overwrite(&mut cli, codex("ws-b", "rb").to_string().as_bytes()).unwrap();
            drop(cli);
            assert_eq!(renewal.join().unwrap(), Persisted::Superseded);
        });
        assert_eq!(file.read(), codex("ws-b", "rb"));
    }

    #[test]
    fn a_file_that_cannot_be_written_keeps_its_content() {
        let file = TempFile::new(&codex("ws", "r1"));
        let set_read_only = |on| {
            let mut perms = fs::metadata(&file.0).unwrap().permissions();
            perms.set_readonly(on);
            fs::set_permissions(&file.0, perms).unwrap();
        };
        set_read_only(true);
        let saved = persist_renewal(AiProvider::Codex, &file.0, &codex("ws", "r1"), &tokens());
        set_read_only(false);
        assert_eq!(saved, Persisted::Failed);
        assert_eq!(file.read(), codex("ws", "r1"));
    }
}
