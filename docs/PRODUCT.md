# Lightsper product principles

Read this before you add, change or remove a feature. It says what Lightsper is
for and which trade-offs are already decided. How it looks is in
[DESIGN.md](DESIGN.md); how modules talk is in [contracts.md](contracts.md).

## What it is

Lightsper puts four tools one shortcut away on Windows: dictation into any app,
screenshots, screen recording and clipboard history. It lives in the tray, has no
account and is free and open source.

People use it while they work in another app. The best version of Lightsper is the
one they never have to think about.

## Principles, in order

When two of them pull apart, the higher one wins.

1. **Never lose the user's work.** A dictation, recording or capture survives an
   error, a crash, a lost connection and an update. If the text cannot be pasted
   or transcribed, keep the audio and say how to try again.
2. **It answers at once.** Windows opened by a shortcut are ready before the
   shortcut is pressed. Nothing on the way to the first visible response waits
   for the disk or the network.
3. **What stays on the computer, stays.** No telemetry. Data leaves only for what
   the user turned on (see below).
4. **Do not get in the way.** Never steal the focus from the app the user is in.
   When Lightsper has nothing to do, nothing of it is on the screen.
5. **Say what happened and what to do.** Failures are visible, in plain words,
   with the next step. A tool that fails silently is broken.

## Decisions already made

| Topic | Decision |
| --- | --- |
| New features | Optional and off by default, in Settings › Funciones opcionales. Each one says how it is used, which shortcut it has and whether anything leaves the computer. |
| Existing behaviour | An update never changes how something the user already relies on works, unless that is the point of the change. |
| Dictation engine | Two: Groq with the user's own key, and Lightsper Model on the computer. A dictation feature says which of them it works with. |
| Memory against speed | Saving memory never adds a wait the user can feel. |
| Suggestions | The dictionary may suggest rules and words. It never adds one by itself. |
| What's new cards | Only for new features, never for fixes. |
| Language | The interface is in Rioplatense Spanish with voseo. |
| Platform | Windows 10 and 11. Code for other systems stays behind `platform/` and is not a goal today. |

## Data

| Data | Where it lives | Leaves the computer? |
| --- | --- | --- |
| Dictated audio | App data, deleted after 48 h | Only to Groq, if that engine is chosen |
| Transcripts | Local database, 48 h unless the user picks another time | Only to Groq, for AI polish, if turned on |
| Text selected in another app | Not stored | Only to Groq, when the user edits it by voice |
| Clipboard history | Local database, with a limit and an expiry | No |
| Captures and recordings | The user's Pictures and Videos folders | Only a recording's audio, to Groq, if its transcript is on with that engine |
| Groq key | Windows Credential Manager | Only to Groq. Never in settings, exports or logs |

- Logs never hold dictated or copied text.
- Clipboard history respects apps that ask not to be recorded, the user's excluded
  apps and incognito mode.
- Tests and agents never record, keep or play the owner's voice. Use a synthetic
  Windows voice.
- A new destination for user data is a product decision: ask the owner first, and
  update [CODE_SIGNING_POLICY.md](../CODE_SIGNING_POLICY.md), which is the public
  privacy promise.

## Out of scope unless the owner asks

Accounts, cloud sync, analytics, ads, and features that need Lightsper to run a
server.

## Before you call a feature done

- [ ] It is off by default, or it improves something that was already on.
- [ ] It works, or explains itself, with no internet, no microphone and no Groq key.
- [ ] It adds no wait to a shortcut.
- [ ] Its error messages say what to do next.
- [ ] You used it in the browser preview (`verify` skill), and listed what only the
      real app can show.
