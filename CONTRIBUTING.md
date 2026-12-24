# Contributing

Issues and pull requests are welcome in English or Turkish. For anything larger than a small fix, open an issue first.

Türkçe ya da İngilizce yazabilirsin. Küçük düzeltmeden büyük işler için önce bir issue aç.

Before opening a pull request, run:

```powershell
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
claude plugin validate plugin
```

- Add a test with every change in behavior. Server tests in `tests/` talk to a real server over HTTP.
- Add database changes as a new step at the end of `SEMA_ADIMLARI` in `src/depo.rs`. Never edit an existing step.
- Worker tests in `tests/isci.rs` use the stand-in program `examples/sahte_claude.rs`; `cargo test` builds it.
- Identifiers are Turkish without special characters.

Contributions are licensed under AGPL-3.0, like the rest of the project.
