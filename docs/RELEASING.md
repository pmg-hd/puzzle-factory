# Releasing

GitHub Actions builds, tests and publishes everything
([build.yml](../.github/workflows/build.yml)). Nothing has to be uploaded by hand.

## Nightly build

Every push to `main` that passes the tests replaces the files of the release
[nightly](https://github.com/pmg-hd/puzzle-factory/releases/tag/nightly):

| File | Content |
| --- | --- |
| `puzzle-factory.exe` | Windows x86_64 |
| `puzzle-factory.apk` | Android arm64 |
| `title.png`, `android.png`, `logcat.txt` | What the tests saw: Linux, and an emulated phone with its log |

The notes of the release name the commit. The tag itself stays where it was created
first. Pushes to development branches and pull requests are built and tested as well,
but publish nothing; their files are attached to the workflow run.

## Tagged release

1. Set the new version in `Cargo.toml` (`workspace.package.version`),
   `android/app/build.gradle.kts` (`versionName`) and `windows/puzzle-factory.rc`
   (four places), and run `cargo build` so that `Cargo.lock` follows.
2. Run `cargo xtask licenses --check`. If the list is outdated, run it without
   `--check` and commit the result.
3. Merge to `main` and wait for the nightly build to pass. Try it on a real PC and a
   real phone.
4. Tag that commit and push the tag:

   ```sh
   git tag v0.1.0
   git push origin v0.1.0
   ```

The tag runs the same tests and then creates a release with the APK, the EXE and notes
generated from the commits.

## Signing the APK

Android installs an update only if it has the same signature as the installed app, and
only if its `versionCode` is not lower. The latter is the number of the workflow run.

Without secrets, CI creates a test key on its first run and keeps it in the cache of
the repository. That is enough for trying nightly builds, but GitHub may remove the
cache, and the next build then has another signature: players would have to uninstall
the game and lose their progress. **Set your own key before the first real release**,
and never change it afterwards.

Create the key once and keep it and its password in a safe place outside the
repository:

```sh
keytool -genkeypair -keystore puzzle.keystore -alias puzzle -keyalg RSA -keysize 4096 \
    -validity 10950 -dname "CN=Puzzle Factory"
base64 -w0 puzzle.keystore > puzzle.keystore.txt
```

Then add three secrets under Settings, Secrets and variables, Actions:

| Secret | Value |
| --- | --- |
| `PUZZLE_KEYSTORE_BASE64` | The content of `puzzle.keystore.txt` |
| `PUZZLE_KEYSTORE_PASSWORD` | The password; it is used for the store and the key |
| `PUZZLE_KEY_ALIAS` | `puzzle` |

The workflow uses the key as soon as `PUZZLE_KEYSTORE_BASE64` exists, for nightly and
tagged builds alike, and checks that the APK carries its signature. Whoever has a
nightly build with the old test key has to uninstall it once.

To sign a local build with that key, set `PUZZLE_KEYSTORE` to the file and the other two
variables as above, then run `tools/build_android.sh`.

The Windows program is not signed, so Windows may show a warning before it runs for the
first time.
