# Releasing an update

Installed copies of Lightsper check for updates when they open and every 5 minutes. The user chooses when to install, and the installer runs silently. They read `latest.json` from the latest release of the public repo [kazu00001/lightsper](https://github.com/kazu00001/lightsper). The code stays in the private repo `kazu00001/lightsper-app`.

Releases ship only from `main`: tag a commit on `main`, and run the release script with `main` checked out.

Releases are always created as **drafts**: installed apps ignore drafts, so nothing reaches users until the draft is published.

## Flow A: from CI (preferred)

1. Bump the version in `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` (and `Cargo.lock`) and commit.
2. Tag and push: `git tag -a v0.2.0 -m "What changed, in one or two lines"` then `git push origin main v0.2.0`.
3. `.github/workflows/release.yml` first stops if the tag points at a commit that is not on `main`. Then it checks that the tag matches the versions, runs typecheck and tests, builds the installer **without** the signing key, signs it in a separate step, and creates a draft release in `kazu00001/lightsper`.
4. Check the draft's assets (installer, `.sig`, `Lightsper-setup.exe`, `latest.json`), then publish it: `gh release edit v0.2.0 --repo kazu00001/lightsper --draft=false`.

### Secrets to add (repo `lightsper-app` > Settings > Secrets and variables > Actions)

| Secret | Value |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | Contents of `%USERPROFILE%\.tauri\captiontool.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | The key's password (empty while the key has none) |
| `RELEASES_REPO_TOKEN` | Fine-grained PAT limited to `kazu00001/lightsper`, permission "Contents: read and write" |

If the release for the tag already exists in `kazu00001/lightsper` (Flow B published it first), the draft step skips with a notice. Without `RELEASES_REPO_TOKEN` it skips with a warning instead of failing, so the run still checks the version, tests and build.

The workflow was written without being run: expect to fix small things on the first tag. Test it first with a throwaway tag such as `v0.0.0-ci-test` (the version check will fail early, which at least proves the trigger).

## Flow B: from this machine

Run it on `main` (`git switch main`), so the tag it pushes is on `main`. The CI release run that follows the push stops for a tag outside `main`, but the script itself does not check the branch, so a release made from another branch would already be published by then.

```powershell
npm run release -- 0.2.0 ["release notes"] [--promote] [--push] [--skip-checks]
```

Before releasing a version with new features, add its entry to `src/whatsnew/changelog.json`: one short card per new feature (`title`, `body`, optional `art`). Fixes and polish never get a card, however many there are; a version with only fixes has no entry, and installed copies show the plain "updated" toast instead. Installed copies show the cards once after updating, and Settings › Actualizaciones › Novedades lists them. Without notes on the command line, the tag, the GitHub release and `latest.json` use one `- Title: body` line per card, or "Correcciones y mejoras." for a version without cards.

1. Preflight before any file changes: clean tree (only `.atl/` may be dirty), `gh` authenticated, tag and release free, version higher than the current one, key present, and, when the version has an entry in `src/whatsnew/changelog.json`, at least one card in it. Then typecheck, `npm test` and `cargo test` (`--skip-checks` skips these).
2. Sets the version in the three files, stamps today's date on the changelog entry (if any), and builds the installer without the key. The build folder comes from `cargo metadata`, so `CARGO_TARGET_DIR` and `src-tauri/.cargo/config.toml` are both honoured.
3. Signs the installer in a separate command. If the key has a password, set `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in the environment.
4. Commits the bump and creates the annotated tag locally, before publishing.
5. Creates the draft release and verifies its assets. With `--promote` it publishes; otherwise it prints the `gh release edit ... --draft=false` command.
6. Pushes the code only with `--push`; otherwise it prints `git push --follow-tags`.

If the build fails, the version files are restored.

`src-tauri/.cargo/config.toml` points `target-dir` at a personal path. Local builds need it, so it stays; CI overrides it with `CARGO_TARGET_DIR`.

## Signing key

- Private key: `%USERPROFILE%\.tauri\captiontool.key`. It currently has **no password**.
- Public key: in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).

Back up the private key. If it is lost, installed apps cannot accept new updates, and everyone has to reinstall by hand. Never commit it.

### Adding a password (not done yet)

The password cannot be added to the existing key: a new key means a new public key, and installed apps only trust the old one. The safe path:

1. Generate a new key: `npx tauri signer generate -w $env:USERPROFILE\.tauri\lightsper-v2.key` (set a password).
2. Release **one more version signed with the old key** whose `tauri.conf.json` carries the **new** public key. Installed apps accept it (old signature) and from then on trust the new key.
3. Switch the release flow (secrets above, or `KEY_FILE` in the script) to the new key for every later version.
4. Never publish a version signed with the new key before step 2 reached users, or those users are stranded.

## Rollback

A bad release cannot be recalled from installed apps, but while it is still a draft nothing is lost: delete the draft. After publishing, publish a higher version with the fix.
