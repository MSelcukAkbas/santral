use santral::{istemci, mcp, sunucu};
use std::process::ExitCode;

const KULLANIM: &str = "Kullanım: santral <serve|mcp|hook|bekle>";

fn main() -> ExitCode {
    let sonuc = match std::env::args().nth(1).as_deref() {
        Some("serve") => sunucu::calistir(),
        Some("mcp") => mcp::calistir(),
        Some("hook") => istemci::hook(),
        Some("bekle") => return istemci::bekle(),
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
