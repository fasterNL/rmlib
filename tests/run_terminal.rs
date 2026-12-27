//! `run_client` between the game and the terminal. This executable also plays the
//! launcher and the game, in processes of their own: what they print is what is tested.
#![cfg(feature = "core")]

mod common;

use std::process::{Child, Command, Stdio};

use common::TempDir;
use rmlib::core::run::{LaunchExtras, LaunchOptions, run_client_with};

/// What the game does. Set in the launcher and the game, never in the tests.
const GAME: &str = "RMLIB_TEST_GAME";
const DIR: &str = "RMLIB_TEST_DIR";
const VERSION: &[u8] = br#"{"id": "1.0", "mainClass": "Main", "libraries": []}"#;
/// Sets the title and the color, clears the screen, turns the text around.
const EVIL: &str = "\u{1b}]0;title\u{7}\u{1b}[31m\u{1b}[2J\u{202e}evil\u{9b}0m\u{8}\r";

fn play(role: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", role, "--nocapture", "--"]);
    command
}

fn launch(dir: &TempDir, game: &str) -> Child {
    dir.write("versions/1.0/1.0.json", VERSION);
    play("the_launcher")
        .env(GAME, game)
        .env(DIR, dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn settings(dir: &str) -> (LaunchOptions, LaunchExtras) {
    let evil = || EVIL.to_string();
    let opts = LaunchOptions {
        version_id: "1.0".into(),
        ram_count: evil(),
        username: evil(),
        profile_name: Some(evil()),
        uuid: evil(),
        xuid: evil(),
        token: evil(),
        versions_path: format!("{dir}/versions"),
        assets_path: format!("{dir}/assets"),
        libs_path: format!("{dir}/libs"),
        game_path: dir.into(),
        java_path: Some(evil()),
        custom_jvm_args: vec![evil()],
        custom_game_args: vec![evil()],
        ..Default::default()
    };
    let mut extras = LaunchExtras::default();
    // The wrapper is the game, and does not start the Java it is given
    let game = play("the_game");
    let words = std::iter::once(game.get_program()).chain(game.get_args());
    extras.wrapper = Some(words.map(|word| word.to_str().unwrap().into()).collect());
    (opts, extras)
}

#[test]
fn the_launcher() {
    let (Ok(_), Ok(dir)) = (std::env::var(GAME), std::env::var(DIR)) else {
        return;
    };
    let (opts, extras) = settings(&dir);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let status = runtime.block_on(run_client_with(&opts, &extras)).unwrap();
    // Must not wait for the output either
    drop(runtime);
    std::process::exit(status.code().unwrap());
}

#[test]
fn the_game() {
    if std::env::var(GAME).is_ok() {
        std::process::exit(7);
    }
}

fn assert_harmless(text: &str) {
    let bad = |c: char| (c.is_control() && !matches!(c, '\n' | '\r')) || c == '\u{202e}';
    // Statuses are colored
    let rest = text.replace("\u{1b}[", "");
    assert!(!rest.contains(bad), "{text:?}");
    assert!(!text.contains("\u{1b}[2J"), "{text:?}");
    assert!(!text.contains("title"), "{text:?}");
}

#[test]
fn settings_cannot_control_the_terminal() {
    let dir = TempDir::new("terminal_settings");
    let output = launch(&dir, "ends").wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(7));
    let printed = String::from_utf8(output.stderr).unwrap();
    assert_harmless(&printed);
    for name in [
        "player",
        "profile",
        "UUID",
        "XUID",
        "RAM",
        "Java executable",
        "custom JVM arguments",
        "custom game arguments",
    ] {
        assert!(printed.contains(&format!("{name}: evil\n")), "{printed:?}");
    }
}
