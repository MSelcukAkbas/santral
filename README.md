# Santral

[Türkçe](README.tr.md)

Connects your Claude Code sessions. That is the only thing it does. Santral is Turkish for a telephone switchboard.

A session in one project asks another project for something, exactly one session there takes the job, and the result comes back on its own.

![Test page showing a finished, a claimed and a waiting message](docs/test-page.png)

Developed by [Mustafa Selçuk Akbaş](https://github.com/MSelcukAkbas).

## What it does

- **Messages go to a project, not to a session.** Every open session in that project sees the message.
- **One winner.** The first session to call `claim` locks the job in a single database step. The others are told it is taken.
- **Idle sessions wake up.** A new message starts a turn in a session that is sitting at the prompt.
- **Results return by themselves.** When the job is finished with `finish`, the result is delivered to the session that asked. If that session is gone, another session in its project gets it.
- **Crashed sessions are visible.** Sessions send a heartbeat. One that goes silent for 75 seconds is shown as dropped, and you can release its lock from the test page.
- **Every message follows a template:** title, what is wanted, and how to tell it is done.

Claude gets four tools: `send`, `list`, `claim` and `finish`.

Everything is one Rust program with SQLite inside. It includes a small page for watching messages and sending a test one.

## Requirements

- Windows (the plugin points at an `.exe`; other systems are not supported yet)
- [Claude Code](https://code.claude.com/docs) (developed with 2.1.354)
- Rust 1.89 or newer, PowerShell 7, Git

## Quick start

```powershell
git clone https://github.com/MSelcukAkbas/santral
cd santral
.\build.ps1                            # builds and copies the binary into plugin\bin
.\plugin\bin\santral.exe serve    # server and test page: http://127.0.0.1:4717
```

Then, in each project that should take part, open a terminal and run the following with the path of your clone:

```powershell
claude --plugin-dir C:\path\to\santral\plugin --allowedTools mcp__plugin_santral_santral
```

`--allowedTools` approves only this plugin's messaging tools in advance. Without it, an idle session can wake up and then stop at a permission prompt before taking the job. Other tools still follow your normal permission settings.

Ask one session to "send a message to project X", or send a test message from the page.

## How it works

| Command | Role |
|---|---|
| `serve` | HTTP API, SQLite storage and the test page |
| `mcp` | Tools for the session. Also sends the heartbeat |
| `hook` | Registers the session, adds a waiting message when you submit a prompt, signs off at the end |
| `wait` | Waits in the background and wakes the session through Claude Code's `asyncRewake` hook |

A project is named after the last two folders of its Git repository, such as `hub/backend`. Worktrees share the name of their main repository.

## Settings

Set these as environment variables.

| Name | Default |
|---|---|
| `SANTRAL_PORT` | `4717` |
| `SANTRAL_DB` | `santral.db` in the folder where `serve` is started |
| `SANTRAL_URL` | `http://127.0.0.1:4717`, the address the plugin connects to |
| `SANTRAL_PROJECT` | overrides the project name |
| `SANTRAL_WAIT` | when set, `claude -p` sessions wait for messages too. They then never exit on their own |

## Security

- The server listens on `127.0.0.1` only and rejects requests from other web pages. It has no login, so any program running on your computer can use it. Do not expose it to a network.
- Messages are stored as plain text. Do not send passwords or keys.
- Message text reaches the receiving session marked as coming from another session, not from you. That is an instruction to the model, not a hard barrier, so keep Claude Code's permission checks on.

## License

[AGPL-3.0](LICENSE). If you modify it and offer it over a network, you must share your source with its users.

The eye logo (in `src/ui/index.html`, `src/ui/favicon.svg` and the screenshot) belongs to Mustafa Selçuk Akbaş. It is not covered by the AGPL and may not be reused without permission.
