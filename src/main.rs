use santral::{istemci, koruma, mcp, sunucu};
use std::process::ExitCode;

const KULLANIM: &str = "Usage: santral <serve|stop|page|mcp|hook|wait|guard>";

fn main() -> ExitCode {
    let sonuc = match std::env::args().nth(1).as_deref() {
        Some("serve") => sunucu::calistir(),
        Some("stop") => istemci::dur(),
        Some("page") => istemci::sayfa(),
        Some("guard") => return koruma::calistir(),
        Some("mcp") => mcp::calistir(),
        Some("hook") => istemci::hook(),
        Some("wait") => return istemci::bekle(),
        _ => Err(KULLANIM.into()),
    };
    match sonuc {
        Ok(()) => ExitCode::SUCCESS,
        Err(hata) => {
            eprintln!("{hata}");
            ExitCode::FAILURE
        }
    }
}
