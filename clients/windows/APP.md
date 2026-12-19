# Freefall.exe: the Windows app

`freefall-windows` is the headless client. `Freefall.exe` is the app a person
uses: a panel, a tray icon, push to talk, an on-screen companion, settings.
This page is the contract between its parts. Change it first, then the code.

```
Freefall.exe            app/            C# 5 + WPF, .NET Framework 4.8 (part of Windows), compiled by Windows' own csc.exe
   |  one JSON object per line, UTF-8, over stdin and stdout
bin\freefall-windows.exe engine         Rust: session, safety, capture, UI Automation, input, hooks, microphone,
   |                                    the brain's process and Ollama's
   |  WebSocket on loopback, owner proof  (protocol/freefall-protocol.v1.json)
brain\python\python.exe -m freefall.cli serve      Python: plans, checks, transcribes
   |  HTTP on loopback
Ollama on this computer
```

Free and local by default. Out of the box the app uses no account, no API key
and no hosted service: the planner is a model in Ollama, the safety check is
the brain's offline checker, speech-to-text runs on this computer, replies are
spoken by Windows, hands-free is local. A hosted provider (OpenRouter, OpenAI,
Anthropic, Gemini, DeepSeek) is an option in Settings > Model: it is used only
after the user saved a key, picked it and accepted who receives data. The
engine removes every inherited `*_API_KEY` variable from the brain's
environment, so a key left in a shell never changes any of that.

Why two programs. Everything that decides or acts (what may be captured, what
may be posted, who receives data, when a confirmation counts) stays in the
Rust core next to the rules the headless client already has, and is tested
with fakes on any OS. The app only shows state and asks. WPF needs no
dependency, no download and no extra toolchain, draws crisp text, and is
accessible to screen readers without extra code. If the engine dies, the app
says so and starts it again; if the app dies, the engine sees its stdin close,
lets go of every key, stops the brain and exits.

## Rules

- Nothing is captured, recorded or sent before the user accepted the
  recipients (`consent`). The engine enforces it; the app only asks. One
  exception sees nothing: with everything on this computer, an `ask` with
  `replay` before the first yes (the welcome window) runs on a plain gray
  picture, so a command that needs no model shows what it would do.
- The microphone is open only while the talk key or button is held, or while
  hands-free is on. The app shows it.
- A confirmation that gets no answer is a no. The engine owns the clock.
- API keys, for someone who picks a hosted provider, live in Windows
  Credential Manager (`Freefall:OPENAI_API_KEY`). They never cross the pipe, a
  file, an argument or a log. The engine reads the selected provider's key
  when it starts the brain and hands it over as that process's environment.
- Esc twice stops everything, in every mode, and is never taken by a setting.
- The app's own windows never appear in frames (`WDA_EXCLUDEFROMCAPTURE`)
  unless the user lets the model see Freefall.
- Coordinates on the pipe are global physical pixels. The app converts to
  WPF units for the monitor a window is on.
- Unknown keys and unknown events are ignored by both sides, so one side can
  be newer. A line that is not JSON is ignored and logged.

## App to engine

Every line has `do`.

| `do` | Fields | Meaning |
|---|---|---|
| `configure` | `settings` (below) | First line, and again after every change. The engine applies what changed: a new model or speech setting restarts the brain; a new mode or scope reopens the session. |
| `connect` | | Start the brain and open the session now, so the first request does not wait. |
| `ask` | `text`, `replay` (false) | A typed request. `replay`: from History, always a dry run. |
| `talk` | `on` | The microphone button. The talk key does the same inside the engine. |
| `stop` | | Stop what runs, as Esc twice. |
| `confirm` | `id`, `approved` | The user's answer. |
| `consent` | `accept` (names) | The user accepted these recipients. The app saves them in its settings. |
| `insert` | `text` | Type an answer into the field the user was in. |
| `live` | `on` | Hands-free: keep listening, act on what is said to Freefall. Local by default; `live_provider` names a hosted realtime model. |
| `speaking` | `on` | The app is reading a reply out loud: hands-free does not listen to it. |
| `target` | `pid`, `started` (0, 0 to unpin) | Work in this app until unpinned. |
| `draw_event` | `kind`, `ids` | The user cleared, dismissed, paused or resumed drawings. |
| `list` | `what` | Ask for `apps`, `mics`, `models`, `speech`, `memory`, `history` or `notes`. |
| `clear` | `what` | `memory` or `history`. |
| `note` | `app`, `text` ("" removes the app's notes) | Notes for one app. |
| `speech` | `op` (`install`, `remove`, `cancel`), `id` | On-device speech models. |
| `pull` | `name` ("" cancels) | Download an Ollama model. |
| `keys_changed` | | A key was saved or deleted in Credential Manager. |
| `report` | | Build the diagnostic report. |
| `quit` | | Let go of everything, stop the brain, exit. |

### Settings

Missing keys take the default. The app stores them in
`%APPDATA%\Freefall\settings.json` with its own (window place, voice).

| Key | Default | |
|---|---|---|
| `mode` | `background` | `dry-run`, `background`, `drive`, `guide` |
| `capture` | `screen` | `app` is Private mode: only `private_app` is captured, read and acted in |
| `private_app` | `""` | executable name without `.exe` |
| `provider` | `""` | planner spec, `ollama:NAME` or a hosted one (`openrouter:...`); empty: the engine picks a local model that is installed, never a hosted one |
| `stt` | `""` | speech-to-text spec; empty: an installed on-device model, else off |
| `stt_language` | `""` | ISO 639-1, empty detects |
| `live_provider` | `local` | hands-free: `local`, or a realtime model (`gemini-live:...`) |
| `live_nameless` | `false` | local hands-free: act on a request without the name "Freefall", always, not only right after it was switched on or answered |
| `speak` | `false` | play a hosted Live model's own voice |
| `confirmations` | `true` | ask before sending, deleting, paying, passwords |
| `countdown` | `15` | seconds a confirmation waits, 3 to 60 |
| `drive_allowed` | `false` | Drive uses the real mouse and keyboard |
| `raise_apps` | `true` | an app that is opened comes to the front, unless the user goes on working elsewhere |
| `draw` | `true` | the model may draw on the screen |
| `draw_visible` | `true` | drawings are in the frames |
| `memory` | `true` | recent tasks and stated preferences |
| `microphone` | `""` | device id, empty is the system default |
| `pointer_tolerance` | `standard` | `assistive`: pointer drift is not a takeover |
| `talk_key` | `ctrl+win` | hold to talk |
| `open_key` | `ctrl+alt+space` | opens the panel, empty for none |
| `stop_key` | `""` | an extra stop key |
| `brain_url` | `ws://127.0.0.1:8765/v1/session` | |
| `start_brain` | `true` | start the bundled brain when nothing listens there |
| `start_ollama` | `true` | start Ollama when the planner runs on it |
| `ollama_dir` | `""` | folder with `ollama.exe`, empty searches the usual places |
| `consent` | `null` | recipients accepted so far, `null` before the first yes |

## Engine to app

Every line has `ev`.

| `ev` | Fields | Meaning |
|---|---|---|
| `ready` | `version`, `pid` | The engine runs and takes `configure`. |
| `brain` | `state` (`off`, `starting`, `connected`, `retrying`, `unreachable`), `note`, `provider`, `stt`, `decider`, `recipients`, `voice_local` | The connection. `recipients`: who gets data, empty when everything stays here. |
| `activity` | `state` (`idle`, `listening`, `thinking`, `working`, `waiting`, `paused`, `error`, `done`), `text` | What the companion shows. `error` and `done` return to `idle` after 4 s (the app's clock). |
| `level` | `v` (0 to 1) | Microphone level, about 20 a second while open. |
| `front` | `app`, `exe`, `pid`, `started`, `pinned` | The app Freefall would work in now. |
| `task` | `id`, `title`, `state` (`active`, `done`, `stopped`, `queued`), `origin`, `note`, `started`, `ms` | |
| `step` | `task`, `id`, `text`, `state` (`active`, `waiting`, `done`, `failed`), `ms` | One thing it did, in plain words. Same `id`: replace. |
| `say` | `text` | Read out when Speak replies is on. |
| `answer` | `text`, `problem`, `partial` (absent: false), `aloud` (absent: false) | The answer card, for every reply. `problem`: an explanation, never offered for Insert. `partial`: the model is still writing; a longer one follows, at last one without it. `aloud`: the user asked to have it read, so it is read even when Speak replies is off. |
| `confirm` | `id`, `text`, `detail`, `seconds` | Ask. |
| `confirm_end` | `id`, `approved` | Answered, timed out or stopped: take the question away. |
| `consent` | `recipients`, `new`, `text` | Needs a yes before anything is captured or sent. |
| `notice` | `kind` (`error`, `warn`, `info`), `short` (40 characters at most), `full`, `action` | `action`: `model`, `voice`, `privacy`, `safety`, `retry` or empty. |
| `fly` | `x`, `y`, `label`, `why` (`preview`, `act`, `point`) | The companion goes there. |
| `home` | | It goes back to the pointer. |
| `draw` | `op` (`add`, `erase`, `clear`, `move`), `shape` / `key` | Drawings, below. |
| `key` | `name` (`open`, `escape`) | The open key was pressed, or Esc once: stop reading aloud. |
| `live` | `on`, `detail`, `error` | `detail`: what hands-free waits for, in words; it comes again when that changes. |
| `transcript` | `role` (`user`, `agent`), `text`, `final`, `ignored` (absent: false) | What was heard, in hands-free. `ignored`: a request without the name, so nothing was done. `activity` then says how to ask. |
| `list` | `what`, `items`, and for `speech` and `models` also `note` | Answer to `list`, and again when it changed. |
| `speech` | `id`, `state` (`missing`, `installing`, `ready`, `cancelled`, `error`), `progress`, `error` | |
| `pull` | `name`, `state` (`running`, `done`, `cancelled`, `error`), `progress`, `error` | `cancelled`: by the user, or another download replaced it. |
| `timer` | `label`, `seconds` | A timer the user set is over. |
| `report` | `text` | |

Items of `list`:

- `apps`: `app` (window title's app name), `exe`, `pid`, `started`, `title`
- `mics`: `id`, `name`, `default`
- `models`: `name`, `size` (bytes), `vision`, `loaded`
- `speech`: `id`, `name`, `size_mb`, `note`, `state`
- `memory`: `kind` (`task`, `preference`), `text`, `at`
- `history`: `title`, `at` (unix seconds), `ms`, `ok`, `origin`, `note`, `mode`
- `notes`: `app`, `lines`

### Drawings

`shape`: `key` (the engine's number, for `erase` and `move`), `id` (the
model's `@id` or null), `kind`, `x`, `y`, `w`, `h`, `points` (`[[x, y], ...]`),
`text`, `label`, `n`, `color` (`#RRGGBB` or `#RRGGBBAA`), `width`, `keep`,
`straight`, `speed`.

| `kind` | Uses |
|---|---|
| `box`, `ellipse` | `x y w h`, `label` |
| `circle` | `x y` the centre, `w` the radius |
| `line`, `arrow` | two `points`, `label` |
| `stroke`, `pen`, `marker` | `points` |
| `step` | `x y`, `n`, `label` |
| `label`, `card`, `text` | `x y`, `text` |
| `answer` | `text` (Markdown), `x y` when placed |

A drawing fades after 6 s unless `keep`. `move` carries `key`, `dx`, `dy` when
the window under a drawing moved. One Esc clears them all.
