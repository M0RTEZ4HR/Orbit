//! Parse identity hints only. Issuers and their CLIs authenticate the login.
use crate::model::*;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use serde_json::Value;

pub const MAX: usize = 256 * 1024;
const AUTH: &str = "https://api.openai.com/auth";
const PROFILE: &str = "https://api.openai.com/profile";

pub fn txt(v: &Value) -> &str {
    v.as_str().unwrap_or("").trim()
}
fn payload(token: &str) -> Value {
    token
        .split('.')
        .nth(1)
        .and_then(|p| URL_SAFE_NO_PAD.decode(p.trim_end_matches('=')).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn first<'a>(items: &[&'a Value]) -> &'a str {
    items
        .iter()
        .map(|x| txt(x))
        .find(|x| !x.is_empty())
        .unwrap_or("")
}

pub fn decode_keyring(bytes: Vec<u8>) -> Result<Vec<u8>> {
    if let Some(s) = bytes.strip_prefix(b"go-keyring-base64:") {
        STANDARD.decode(s).map_err(|_| Error::Invalid)
    } else {
        Ok(bytes)
    }
}

pub fn parse(provider: Provider, raw: &[u8]) -> Result<Identity> {
    if raw.is_empty() || raw.len() > MAX {
        return Err(Error::Invalid);
    }
    let v: Value = serde_json::from_slice(raw).map_err(|_| Error::Invalid)?;
    if provider == Provider::Antigravity {
        let email = clean(txt(&v["id_token_email"]), 254);
        if email.is_empty()
            || first(&[&v["token"]["access_token"], &v["token"]["refresh_token"]]).is_empty()
        {
            return Err(Error::Invalid);
        }
        return Ok(Identity {
            workspace: email.to_ascii_lowercase(),
            email,
            plan: clean(txt(&v["auth_method"]), 32),
            ..Default::default()
        });
    }
    if !txt(&v["OPENAI_API_KEY"]).is_empty() || !matches!(txt(&v["auth_mode"]), "" | "chatgpt") {
        return Err(Error::Unsupported);
    }
    let tok = &v["tokens"];
    let access = txt(&tok["access_token"]);
    if access.is_empty()
        || txt(&tok["refresh_token"]).is_empty()
        || txt(&tok["id_token"]).is_empty()
    {
        return Err(Error::Invalid);
    }
    let id = payload(txt(&tok["id_token"]));
    let api = payload(access);
    let workspace = first(&[
        &tok["account_id"],
        &id[AUTH]["chatgpt_account_id"],
        &api[AUTH]["chatgpt_account_id"],
    ]);
    let actual = txt(&api[AUTH]["chatgpt_account_id"]);
    if !actual.is_empty() && workspace != actual {
        return Err(Error::Reverted);
    }
    let email = first(&[&id["email"], &api[PROFILE]["email"], &api["email"]]);
    let user = first(&[
        &id[AUTH]["chatgpt_user_id"],
        &id[AUTH]["user_id"],
        &api[AUTH]["chatgpt_user_id"],
        &api[AUTH]["user_id"],
    ]);
    let api_user = first(&[&api[AUTH]["chatgpt_user_id"], &api[AUTH]["user_id"]]);
    if !api_user.is_empty() && user != api_user {
        return Err(Error::Mismatch);
    }
    if workspace.is_empty()
        || (email.is_empty() && user.is_empty())
        || workspace.len() > 512
        || user.len() > 512
        || email.len() > 320
    {
        return Err(Error::Invalid);
    }
    let same = matches!(txt(&id[AUTH]["chatgpt_account_id"]), "")
        || txt(&id[AUTH]["chatgpt_account_id"]) == workspace;
    Ok(Identity {
        email: clean(email, 320),
        workspace: workspace.into(),
        user: user.into(),
        name: clean(txt(&id["name"]), 80),
        plan: clean(
            first(&[
                &api[AUTH]["chatgpt_plan_type"],
                &id[AUTH]["chatgpt_plan_type"],
            ]),
            40,
        ),
        until: if same {
            parse_date(txt(&id[AUTH]["chatgpt_subscription_active_until"]))
        } else {
            None
        },
        checked: if same {
            parse_date(txt(&id[AUTH]["chatgpt_subscription_last_checked"]))
        } else {
            None
        },
    })
}

pub fn refresh(raw: &str) -> Option<String> {
    let v: Value = serde_json::from_str(raw).ok()?;
    v["tokens"]["refresh_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(String::from)
}

#[cfg(test)]
pub fn fixture(name: &str) -> Vec<u8> {
    use serde_json::json;
    let claims = json!({"email":format!("{name}@example.test"),AUTH:{"chatgpt_account_id":name,"chatgpt_user_id":format!("person-{name}")}});
    let id = format!(
        "fixture.{}.local",
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    json!({"tokens":{"account_id":name,"access_token":id,"id_token":id,"refresh_token":format!("test-{name}")}}).to_string().into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverted_workspace_and_invalid_are_rejected() {
        let mut data: Value = serde_json::from_slice(&fixture("solo")).unwrap();
        let id = parse(Provider::Codex, &fixture("solo")).unwrap();
        assert_eq!(id.workspace, "solo");
        data["tokens"]["account_id"] = "different".into();
        assert_eq!(
            parse(Provider::Codex, data.to_string().as_bytes()).err(),
            Some(Error::Reverted)
        );
        assert!(parse(Provider::Codex, b"{}").is_err());
        assert!(parse(Provider::Antigravity, b"{}").is_err());
        assert!(!id.same(&parse(Provider::Codex, &fixture("next")).unwrap()));
    }
}
