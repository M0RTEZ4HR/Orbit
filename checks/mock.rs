//! Compile separately with rustc. Never talks to a provider or opens a real user directory.
use std::{
    env,
    io::{self, BufRead},
    path::PathBuf,
};
fn main() {
    let home = PathBuf::from(env::var_os("CODEX_HOME").unwrap());
    assert_eq!(home, env::current_dir().unwrap());
    assert!(
        home.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("session-")
    );
    assert!(env::var_os("OPENAI_API_KEY").is_none());
    assert!(env::var_os("CODEX_ACCESS_TOKEN").is_none());
    let mut read = 0;
    let mut limits = 0;
    for line in io::stdin()
        .lock()
        .lines()
        .map_while(std::result::Result::ok)
    {
        let Some((_, tail)) = line.split_once("\"id\":") else {
            continue;
        };
        let id = tail
            .split([',', '}'])
            .next()
            .unwrap()
            .parse::<u32>()
            .unwrap();
        let result = if line.contains("\"initialize\"") {
            println!(r#"{{"method":"notification","params":{{}}}}"#);
            "{}"
        } else if line.contains("account/read") {
            read += 1;
            if read == 1 {
                assert!(line.contains("\"refreshToken\":false"));
                println!(r#"{{"id":{id},"error":{{"code":-32602}}}}"#);
                continue;
            }
            assert_eq!(read, 2);
            assert!(!line.contains("params"));
            r#"{"account":{"type":"chatgpt","email":"solo@example.test","planType":"plus"}}"#
        } else if line.contains("account/rateLimits/read") {
            limits += 1;
            if limits == 1 {
                println!(r#"{{"id":{id},"error":{{"code":-32602}}}}"#);
                continue;
            }
            assert_eq!(limits, 2);
            assert!(!line.contains("params"));
            let path = home.join("auth.json");
            let content = std::fs::read_to_string(&path).unwrap();
            let repeat = content.contains("rotated-fixture");
            assert!(content.contains("test-solo") || repeat);
            std::fs::write(&path, content.replace("test-solo", "rotated-fixture")).unwrap();
            if repeat {
                println!(
                    r#"{{"id":{id},"result":{{"accountId":"solo","rateLimits":{{"primary":{{"usedPercent":39,"windowDurationMins":300,"resetsAt":2200000000}}}}}}}}"#
                );
                continue;
            }
            r#"{"accountId":"solo","rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":22,"windowDurationMins":300,"resetsAt":2200000000},"secondary":{"usedPercent":49,"windowDurationMins":10080,"resetsAt":2200000600}}},"rateLimitResetCredits":{"availableCount":3}}"#
        } else {
            panic!("unexpected request")
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let result = result
            .replace("2200000000", &(now + 9_021).to_string())
            .replace("2200000600", &(now + 380_001).to_string());
        println!(r#"{{"id":{id},"result":{result}}}"#);
    }
}
