//! Never infer availability or manufacture a reset from a missing window.
use crate::{credential::txt, model::*};
use serde_json::Value;
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| txt(v).parse().ok())
        .filter(|x| x.is_finite())
}
fn timestamp(v: &Value) -> Option<i64> {
    let n = number(v)? as i64;
    let seconds = if n >= 1_000_000_000_000 { n / 1000 } else { n };
    (1..=253402300799).contains(&seconds).then_some(seconds)
}
fn percent(n: f64) -> u8 {
    n.round().clamp(0., 100.) as u8
}

pub fn codex(account: &Value, limits: &Value, expected: &Identity) -> Result<Usage> {
    let a = &account["account"];
    let email = txt(&a["email"]);
    if txt(&a["type"]) != "chatgpt"
        || (!email.is_empty()
            && !expected.email.is_empty()
            && !email.eq_ignore_ascii_case(&expected.email))
    {
        return Err(Error::Mismatch);
    }
    for id in [
        &a["accountId"],
        &a["workspaceRouting"]["chatgptAccountId"],
        &account["workspaceRouting"]["chatgptAccountId"],
        &limits["accountId"],
    ] {
        if !txt(id).is_empty() && txt(id) != expected.workspace {
            return Err(Error::Mismatch);
        }
    }
    let b = limits["rateLimitsByLimitId"]
        .get("codex")
        .filter(|x| x.is_object())
        .unwrap_or(&limits["rateLimits"]);
    let mut g = Group::default();
    for row in [&b["primary"], &b["secondary"]] {
        let Some(used) = number(&row["usedPercent"]) else {
            continue;
        };
        if used < 0. {
            return Err(Error::Quota);
        }
        // A rounded display value must never trigger a switch while quota remains.
        let window = Some(Window {
            left: if used < 100. {
                percent(100. - used).max(1)
            } else {
                0
            },
            reset: timestamp(&row["resetsAt"]),
        });
        match row["windowDurationMins"]
            .as_i64()
            .or_else(|| row["durationMinutes"].as_i64())
        {
            Some(300) => g.short = window,
            Some(8640..=11520) => g.week = window,
            _ => {}
        }
    }
    if g.week.is_none() && g.short.is_none() {
        return Err(Error::Quota);
    }
    let c = &limits["rateLimitResetCredits"];
    let plan = if txt(&b["planType"]).is_empty() {
        txt(&a["planType"])
    } else {
        txt(&b["planType"])
    };
    Ok(Usage {
        groups: vec![g],
        checked: now(),
        allowed: limits["ordinaryUsageAllowed"].as_bool(),
        plan: clean(plan, 40),
        workspace: clean(txt(&a["workspaceName"]), 64),
        credits: c["availableCount"].as_u64().and_then(|n| n.try_into().ok()),
        expires: c["credits"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| {
                txt(&r["status"]) == "available" && txt(&r["resetType"]) == "codexRateLimits"
            })
            .filter_map(|r| timestamp(&r["expiresAt"]))
            .min(),
    })
}

pub fn antigravity(root: &Value) -> Result<Usage> {
    if !matches!(
        txt(&root["status"]).to_ascii_lowercase().as_str(),
        "success" | ""
    ) {
        return Err(Error::Quota);
    }
    let groups = root["command"]["data"]["groups"]
        .as_array()
        .ok_or(Error::Quota)?;
    let mut usage = Usage {
        checked: now(),
        ..Default::default()
    };
    for item in groups.iter().take(32) {
        let mut g = Group {
            name: clean(txt(&item["name"]), 48),
            ..Default::default()
        };
        for bucket in item["buckets"].as_array().into_iter().flatten() {
            let Some(f) = number(&bucket["remaining_fraction"]) else {
                continue;
            };
            let s = txt(&bucket["reset_time"]);
            let reset = parse_date(s);
            if !s.is_empty() && reset.is_none() {
                continue;
            }
            let window = Some(Window {
                left: percent(f * 100.),
                reset,
            });
            let kind =
                format!("{} {}", txt(&bucket["window"]), txt(&bucket["id"])).to_ascii_lowercase();
            if kind.contains("weekly") {
                g.week = window
            } else if kind.contains("5h") {
                g.short = window
            }
        }
        if g.week.is_some() || g.short.is_some() {
            usage.groups.push(g)
        }
    }
    if usage.groups.is_empty() {
        Err(Error::Quota)
    } else {
        Ok(usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn weekly_only_reversed_and_missing_reset() {
        let a = json!({"account":{"type":"chatgpt"}});
        let e = Identity {
            workspace: "w".into(),
            ..Default::default()
        };
        let mut r = json!({"accountId":"w","rateLimits":{"primary":{"usedPercent":17.5,"windowDurationMins":10080,"resetsAt":1900000000000i64}}});
        let g = codex(&a, &r, &e).unwrap().groups.remove(0);
        assert_eq!(
            g.week,
            Some(Window {
                left: 83,
                reset: Some(1900000000)
            })
        );
        assert_eq!(g.short, None);
        r["rateLimits"]["secondary"] = json!({"durationMinutes":300,"usedPercent":120});
        assert_eq!(
            codex(&a, &r, &e).unwrap().groups[0].short,
            Some(Window {
                left: 0,
                reset: None
            })
        );
        r["accountId"] = "x".into();
        assert_eq!(codex(&a, &r, &e).unwrap_err(), Error::Mismatch);
    }
    #[test]
    fn partial_percent_does_not_trigger_rotation() {
        let a = json!({"account":{"type":"chatgpt"}});
        let r = json!({"rateLimits":{"primary":{"usedPercent":99.99,"windowDurationMins":300}}});
        assert_eq!(
            codex(&a, &r, &Identity::default()).unwrap().groups[0]
                .short
                .unwrap()
                .left,
            1
        );
    }
    #[test]
    fn group_no_fake_weekly() {
        let data = json!({"command":{"data":{"groups":[{"name":"Gemini","buckets":[{"id":"model_5h","remaining_fraction":"0.21"}]}]}}});
        let g = antigravity(&data).unwrap().groups.remove(0);
        assert_eq!(g.week, None);
        assert_eq!(g.short.unwrap().left, 21);
    }
}
