# Releasing an update

Installed copies of Lightsper check for updates when they open and every 30 minutes. The user chooses when to install, and the installer runs silently. They read `latest.json` from the latest release of the public repo [kazu00001/lightsper](https://github.com/kazu00001/lightsper). The code stays in the private repo `kazu00001/lightsper-app`.

## Publish a version

```powershell
npm run release -- 0.2.0 "What changed, in one or two lines"
```

The script:

1. Sets the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.
2. Builds the signed installer (`npx tauri build`).
3. Uploads the installer, a fixed-name copy (`Lightsper-setup.exe`, for the README download button), its signature and `latest.json` as release `v0.2.0` in the public repo.
4. Commits the version bump and tags it. Push it with `git push --follow-tags`.

The version must be higher than the one already installed, or apps will not see it as an update.

## Signing key

- Private key: `%USERPROFILE%\.tauri\captiontool.key`. It has no password.
- Public key: in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).

Back up the private key. If it is lost, installed apps cannot accept new updates, and everyone has to reinstall by hand. Never commit it.
