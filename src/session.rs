use anyhow::{Context, Result, ensure};
use async_channel::Sender;
use nix::{
    libc,
    poll::{PollFd, PollFlags, poll},
    pty::{Winsize, openpty},
    sys::{
        socket::{getsockopt, sockopt::PeerCredentials},
        termios::{self, LocalFlags, SetArg},
    },
    unistd::Uid,
};
use std::{
    env,
    fs::{self, File, Permissions},
    io::{self, Read, Write},
    os::{
        fd::AsFd,
        unix::{
            fs::{PermissionsExt, symlink},
            net::{UnixListener, UnixStream},
            process::CommandExt,
        },
    },
    process::Command,
    time::Duration,
};

pub const ASKPASS: &str = "arch-update-askpass";
const SOCKET: &str = "ARCH_UPDATE_ASKPASS_SOCKET";
const HELLO: &[u8] = b"arch-update-askpass\n";

pub enum Event {
    Output(Vec<u8>),
    Password(UnixStream),
    Exit(Result<bool>),
}

pub fn askpass() -> Result<()> {
    let mut socket = UnixStream::connect(env::var_os(SOCKET).context("socket")?)?;
    socket.write_all(HELLO)?;
    let mut bytes = Vec::new();
    socket.take(65537).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 65536
            && bytes.ends_with(b"\n")
            && !bytes[..bytes.len() - 1]
                .iter()
                .any(|c| matches!(c, b'\r' | b'\n')),
        "cancelled"
    );
    io::stdout().write_all(&bytes)?;
    Ok(())
}

fn authenticate(listener: &UnixListener, tx: &Sender<Event>) -> Result<()> {
    let (mut socket, _) = listener.accept()?;
    ensure!(
        getsockopt(&socket, PeerCredentials)?.uid() == Uid::current().as_raw(),
        "uid"
    );
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    socket.set_write_timeout(Some(Duration::from_secs(1)))?;
    let mut hello = [0; HELLO.len()];
    socket.read_exact(&mut hello)?;
    ensure!(hello == HELLO, "protocol");
    tx.send_blocking(Event::Password(socket))?;
    Ok(())
}

#[derive(Clone, Debug)]
pub enum Operation {
    Upgrade,
    Install { repo: String, name: String },
    Remove { name: String },
}

fn command(op: &Operation, sudo: &std::path::Path) -> Result<Command> {
    use crate::catalog::valid_id;
    let mut cmd = Command::new("yay");
    let target = match op {
        Operation::Upgrade => {
            cmd.arg("-Syyu");
            None
        }
        Operation::Install { repo, name } => {
            ensure!(
                valid_id(repo) && repo != "local" && valid_id(name),
                "Pacote inválido"
            );
            cmd.args(["-S", "--needed"]);
            Some(format!("{repo}/{name}"))
        }
        Operation::Remove { name } => {
            ensure!(valid_id(name), "Pacote inválido");
            cmd.arg("-R");
            Some(name.clone())
        }
    };
    cmd.arg("--sudo").arg(sudo).args([
        "--sudoflags=-A",
        "--sudoloop=false",
        "--noconfirm",
        "--answerupgrade",
        "None",
        "--answerclean",
        "None",
        "--answerdiff",
        "None",
        "--answeredit",
        "None",
        "--cleanmenu=false",
        "--diffmenu=false",
        "--editmenu=false",
        "--noremovemake",
        "--combinedupgrade=false",
        "--useask=false",
        "--color=never",
        "--noprogressbar",
    ]);
    if let Some(target) = target {
        cmd.arg("--").arg(target);
    }
    Ok(cmd)
}

pub fn execute(op: &Operation, tx: &Sender<Event>) -> Result<bool> {
    let sudo = gtk::glib::find_program_in_path("sudo").context("sudo não encontrado")?;
    run(command(op, &sudo)?, tx, &env::current_exe()?)
}

pub fn run(mut cmd: Command, tx: &Sender<Event>, executable: &std::path::Path) -> Result<bool> {
    let dir = tempfile::Builder::new()
        .prefix("arch-update-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in(gtk::glib::user_runtime_dir())
        .or_else(|_| tempfile::tempdir())?;
    let path = dir.path().join("askpass.sock");
    let helper = dir.path().join(ASKPASS);
    symlink(executable, &helper)?;
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, Permissions::from_mode(0o600))?;
    let pty = openpty(
        Some(&Winsize {
            ws_row: 24,
            ws_col: 100,
            ws_xpixel: 0,
            ws_ypixel: 0,
        }),
        None,
    )?;
    let mut attrs = termios::tcgetattr(&pty.slave)?;
    attrs
        .local_flags
        .remove(LocalFlags::ECHO | LocalFlags::ECHONL);
    termios::tcsetattr(&pty.slave, SetArg::TCSANOW, &attrs)?;
    let mut master = File::from(pty.master);
    nix::fcntl::fcntl(
        &master,
        nix::fcntl::FcntlArg::F_SETFD(nix::fcntl::FdFlag::FD_CLOEXEC),
    )?;
    cmd.env("SUDO_ASKPASS", helper)
        .env(SOCKET, path)
        .env("TERM", "dumb")
        .env("PAGER", "cat")
        .env("LC_ALL", "C")
        .env("NO_COLOR", "1")
        .stdin(pty.slave.try_clone()?)
        .stdout(pty.slave.try_clone()?)
        .stderr(pty.slave);
    // Only async-signal-safe system calls between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn().context("Não foi possível iniciar o yay")?;
    drop(cmd);
    let result = drain(&mut master, &listener, tx, &mut child);
    let status = child.wait()?;
    result?;
    Ok(status.success())
}

fn drain(
    master: &mut File,
    listener: &UnixListener,
    tx: &Sender<Event>,
    child: &mut std::process::Child,
) -> Result<()> {
    let mut buf = [0; 8192];
    loop {
        let mut fds = [
            PollFd::new(master.as_fd(), PollFlags::POLLIN),
            PollFd::new(listener.as_fd(), PollFlags::POLLIN),
        ];
        match poll(&mut fds, 300u16) {
            Err(nix::errno::Errno::EINTR) => continue,
            Err(e) => return Err(e.into()),
            Ok(0) if child.try_wait()?.is_some() => break,
            _ => {}
        }
        if fds[1].any() == Some(true) {
            let _ = authenticate(listener, tx);
        }
        if fds[0].any() == Some(true) {
            match master.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => tx.send_blocking(Event::Output(buf[..n].to_vec()))?,
                Err(e) if e.raw_os_error() == Some(libc::EIO) => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(())
}

pub fn action(line: &str) -> Option<(&str, &'static str)> {
    let mut words = line.split_whitespace().rev();
    let name = words.next()?.trim_end_matches("...");
    let state = match words.next()?.to_ascii_lowercase().as_str() {
        "installing" => "Instalando",
        "upgrading" => "Atualizando",
        "reinstalling" => "Reinstalando",
        "downgrading" => "Revertendo",
        "removing" => "Removendo",
        _ => return None,
    };
    Some((name, state))
}

#[test]
fn progress() {
    assert_eq!(
        action("( 1/12) upgrading linux..."),
        Some(("linux", "Atualizando"))
    );
    assert_eq!(action("installing x"), Some(("x", "Instalando")));
    assert_eq!(action("checking keys..."), None);
}

#[test]
fn transaction_targets() {
    let sudo = std::path::Path::new("/usr/bin/sudo");
    for (op, first, target) in [
        (Operation::Upgrade, "-Syyu", "--noprogressbar"),
        (
            Operation::Install {
                repo: "aur".into(),
                name: "tool-git".into(),
            },
            "-S",
            "aur/tool-git",
        ),
        (
            Operation::Install {
                repo: "extra".into(),
                name: "tool".into(),
            },
            "-S",
            "extra/tool",
        ),
        (
            Operation::Remove {
                name: "tool".into(),
            },
            "-R",
            "tool",
        ),
    ] {
        let cmd = command(&op, sudo).unwrap();
        let args: Vec<_> = cmd.get_args().map(|v| v.to_str().unwrap()).collect();
        assert_eq!(args[0], first);
        assert_eq!(args.last(), Some(&target));
        assert_eq!(args.contains(&"--needed"), first == "-S");
        assert!(args.contains(&"--sudoflags=-A"));
    }
    for name in ["--help", "two words", "../foo", "foo;echo", ""] {
        assert!(command(&Operation::Remove { name: name.into() }, sudo).is_err());
    }
}
