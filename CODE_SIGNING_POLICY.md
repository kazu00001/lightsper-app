# Code signing policy

Windows releases of Lightsper are built from this repository by GitHub Actions
(`.github/workflows/build.yml`). Free code signing is requested from
[SignPath.io](https://signpath.io), with the certificate by
[SignPath Foundation](https://signpath.org).

## Team roles

| Role | Members |
|---|---|
| Committers and reviewers | [kazu00001](https://github.com/kazu00001) |
| Approvers | [kazu00001](https://github.com/kazu00001) |

Every signing request is approved by hand. Only binaries built by the workflow
from a commit in this repository are submitted for signing.

## Privacy policy

Lightsper does not collect telemetry and does not send data to its authors.
It connects to other services only in these cases:

- **Dictation with Groq** (optional): the recorded audio is sent to
  `api.groq.com` with the API key the user enters. The key is stored in the
  Windows Credential Manager.
- **Updates**: the app reads `latest.json` from the
  [kazu00001/lightsper](https://github.com/kazu00001/lightsper) releases and
  downloads new installers from there.
- **Optional downloads** the user starts from Settings: local Whisper models
  from `huggingface.co`, the Whisper runtime and ffmpeg from GitHub or
  `gyan.dev`.

Captures, recordings, dictation history and the clipboard history stay on the
user's computer.
