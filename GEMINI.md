# Rules for AI assistants working on AntonCut

Read this before building, testing or copying AntonCut. Other assistants (Claude
sessions) work in this folder at the same time, so these rules keep everyone's
work and the PC intact.

## Building

- **Never build into this folder.** Drive C: is almost full. The file
  `.cargo/config.toml` sends every build to `D:/retrocut-build-cache/target`.
  Do not pass `--target-dir`, and clear `CARGO_TARGET_DIR` first
  (PowerShell: `$env:CARGO_TARGET_DIR = $null`). If a `target` folder appears
  here, you built in the wrong place.
- **Build the release version for Anthony:** `cargo build --release -p retrocut-app -j 2`.
  The program is then at `D:/retrocut-build-cache/target/release/AntonCut.exe`.
  A debug build (`target/debug`) is several times slower: never give it to him.
- Use `-j 2`. The PC is short of memory, and other sessions build at the same
  time. If `cargo` or `rustc` is already running, wait for it.

## Giving Anthony the program

- He runs `C:\Users\Anthony\Downloads\AntonCut.exe`. Copy the **release** build
  there, and only after the tests pass.
- Windows locks the file while AntonCut is open: ask him to close it first.
  Never force-close it, because he may have unsaved work.

## Before saying something is fixed

- Run `cargo test --workspace --no-fail-fast --lib --tests --bins -j 2`.
- One test is known to fail and is not yours:
  `windowless::tests::sound_dragged_onto_the_main_sound_row_goes_underneath`.
  Any other failure is real; fix it or report it.
- Say what you checked and what you did not try by hand.

## Version numbers

- The version only moves on when a release is published. Check the latest
  published one first: `gh release list -R antonretro/AntonCut-releases`.
  Unreleased work keeps the next number after that, however many builds it
  goes through.
- Add what changed to that version's list in `crates/retrocut-app/src/updates.rs`
  (a test fails if the version has no list).

## Working alongside other sessions

- Don't revert or rewrite changes you didn't make. If a file changed under you,
  read it again before editing.
- Don't commit, push or publish a release unless Anthony asks.
