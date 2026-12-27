use arch_update_center::session::{self, Event};
use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::Path, process::Command, thread};

const BIN: &str = env!("CARGO_BIN_EXE_arch-update-center");

fn auth(accept: bool) {
    let mut cmd = Command::new("sh");
    cmd.args([
        "-c",
        r#"
        test -t 0 || exit 30
        test "$(stat -c %a "$ARCH_UPDATE_ASKPASS_SOCKET")" = 600 || exit 31
        stty echo
        secret=$("$SUDO_ASKPASS") || { echo cancelled; exit 42; }
        test "$secret" = test-only-credential || exit 43
        echo completed
    "#,
    ]);
    let (tx, rx) = async_channel::bounded(8);
    let worker = thread::spawn(move || session::run(cmd, &tx, Path::new(BIN)).unwrap());
    let mut output = Vec::new();
    let mut requests = 0;
    while let Ok(event) = rx.recv_blocking() {
        match event {
            Event::Password(mut socket) => {
                requests += 1;
                if accept {
                    socket.write_all(b"test-only-credential\n").unwrap();
                }
            }
            Event::Output(data) => output.extend(data),
            Event::Exit(_) => unreachable!(),
        }
    }
    assert_eq!(worker.join().unwrap(), accept);
    assert_eq!(requests, 1);
    let log = String::from_utf8(output).unwrap();
    assert!(!log.contains("test-only-credential"));
    assert!(log.contains(if accept { "completed" } else { "cancelled" }));
}
#[test]
fn private_askpass_with_echo() {
    auth(true)
}
#[test]
fn cancelled_askpass() {
    auth(false)
}

#[test]
fn isolated_check_and_lock() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("system/local")).unwrap();
    for (name, body) in [
        ("pacman-conf", "echo \"$PWD/system\""),
        ("fakeroot", "exec \"$@\""),
        (
            "pacman",
            r#"case "$1" in
         -Syy) test "$4" = "$PWD/arch-update-center/checkupdates-db" && test -L "$4/local" ;;
         -Qu) echo 'linux 1 -> 2' ;;
         -Sl) echo 'core linux 2' ;;
         *) exit 99 ;;
        esac"#,
        ),
        ("yay", "test \"$1\" = -Qua && echo 'widget 2 -> 3'"),
    ] {
        let path = root.join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut cmd = Command::new(BIN);
    cmd.current_dir(root)
        .args(["--check", "--force"])
        .env("XDG_CACHE_HOME", root)
        .env("PATH", format!("{}:/usr/bin", root.display()));
    let output = cmd.output().unwrap();
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success(), "{json}");
    assert_eq!(json["updates"][0]["source"], "Core");
    assert_eq!(json["updates"][1]["source"], "AUR");
    assert_eq!(json["updates"][1]["newVersion"], "3");
    fs::write(root.join("system/db.lck"), "busy").unwrap();
    assert!(!cmd.output().unwrap().status.success());
    assert_eq!(
        fs::read_to_string(root.join("system/db.lck")).unwrap(),
        "busy"
    );
}
