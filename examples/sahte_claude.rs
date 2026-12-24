//! Stand-in for the `claude` program, used by tests/isci.rs.
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, exit};

fn git(argumanlar: &[&str]) {
    let kimlik = ["-c", "user.name=t", "-c", "user.email=t@t"];
    let c = Command::new("git")
        .args(kimlik)
        .args(argumanlar)
        .output()
        .unwrap();
    assert!(c.status.success(), "{c:?}");
}

fn commit(dosya: &str) {
    std::fs::create_dir_all(Path::new(dosya).parent().unwrap()).unwrap();
    std::fs::write(dosya, format!("{}", std::process::id())).unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "is"]);
}

fn yaz(v: Value) {
    println!("{v}");
}

fn kota(durum: &str) {
    let sifirlama = 4_000_000_000i64;
    let pencere = json!({"utilization": 0.1, "resetsAt": sifirlama});
    yaz(json!({"type": "rate_limit_event", "rate_limit_info": {
        "status": durum, "resetsAt": sifirlama,
        "unifiedWindows": {"five_hour": pencere, "seven_day": pencere}
    }}));
}

fn main() {
    let arg: Vec<String> = std::env::args().collect();
    let deger = |ad: &str| {
        arg.iter()
            .position(|a| a == ad)
            .and_then(|i| arg.get(i + 1))
            .cloned()
    };
    let mut mesaj = String::new();
    std::io::stdin().read_to_string(&mut mesaj).unwrap();
    let hesap = PathBuf::from(std::env::var("CLAUDE_CONFIG_DIR").unwrap());
    let sizan: Vec<String> = std::env::vars()
        .map(|(ad, _)| ad)
        .filter(|ad| ad.starts_with("CLAUDE") && ad != "CLAUDE_CONFIG_DIR")
        .collect();
    let mut kayit = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(hesap.join("calls.jsonl"))
        .unwrap();
    let satir = json!({"args": arg, "message": mesaj, "leaked": sizan});
    kayit.write_all(format!("{satir}\n").as_bytes()).unwrap();

    let oturum = deger("--resume").or(deger("--session-id"));
    let Some(oturum) = oturum else {
        std::fs::write(
            hesap.join(".credentials.json"),
            std::fs::read_to_string(hesap.join("renewed.json")).unwrap(),
        )
        .unwrap();
        kota("allowed");
        yaz(json!({"type": "result", "subtype": "success", "result": "."}));
        return;
    };
    let dokum = hesap.join("projects/p").join(format!("{oturum}.jsonl"));
    if deger("--resume").is_some() {
        assert!(dokum.exists(), "no such session");
    }
    std::fs::create_dir_all(dokum.parent().unwrap()).unwrap();
    let eski = std::fs::read_to_string(&dokum).unwrap_or_default();
    std::fs::write(&dokum, format!("{eski}{mesaj}\n")).unwrap();

    let davranis = std::fs::read_to_string(hesap.join("behavior.txt")).unwrap_or_default();
    if davranis.contains("limit") {
        kota("rejected");
        exit(1);
    }
    if davranis.contains("signin") {
        eprintln!("OAuth token has expired. Please run /login");
        exit(1);
    }
    if davranis.contains("sleep") {
        std::thread::sleep(std::time::Duration::from_secs(120));
    }
    if davranis.contains("crash") {
        eprintln!("something broke");
        exit(3);
    }
    kota("allowed");
    let sema: Value = serde_json::from_str(&deger("--json-schema").unwrap()).unwrap();
    let alanlar = &sema["properties"];
    let mut sonuc = json!({"status": "done", "summary": "ok", "problems": []});
    let ek = if alanlar["tests"].is_object() {
        commit("tests/t.txt");
        json!({"tests": [{"accept_item": 1, "path": "tests/t.txt", "name": "t"}],
               "failing_for_the_right_reason": {"confirmed": true, "why": "x"}})
    } else if alanlar["verification"].is_object() {
        if davranis.contains("cheat") && deger("--resume").is_none() {
            commit("tests/t.txt");
        } else if deger("--resume").is_some() {
            git(&["checkout", "HEAD~2", "--", "tests/t.txt"]);
        }
        commit("src/x.txt");
        json!({"verification": {"passed": true, "note": ""}})
    } else if alanlar["decision"].is_object() {
        json!({"decision": "approve", "findings": []})
    } else {
        json!({"findings": [{"where": "a:1", "kind": "observation", "note": "n"}]})
    };
    sonuc
        .as_object_mut()
        .unwrap()
        .extend(ek.as_object().unwrap().clone());
    yaz(
        json!({"type": "result", "subtype": "success", "total_cost_usd": 0.5, "structured_output": sonuc}),
    );
}
