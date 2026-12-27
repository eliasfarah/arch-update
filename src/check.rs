use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File, Permissions},
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::Command,
};

#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub name: String,
    pub old_version: String,
    pub new_version: String,
    pub group: String,
    pub source: String,
}

impl Package {
    pub fn restart(&self) -> bool {
        matches!(
            self.name.as_str(),
            "linux"
                | "linux-lts"
                | "linux-zen"
                | "linux-hardened"
                | "linux-cachyos"
                | "linux-xanmod"
                | "linux-tkg"
                | "amd-ucode"
                | "intel-ucode"
        )
    }
}

pub fn cache() -> PathBuf {
    gtk::glib::user_cache_dir().join("arch-update-center")
}

fn run(program: &str, args: &[&str], allow_empty: bool) -> Result<String> {
    let output = Command::new("timeout")
        .args(["--kill-after=5", "300", program])
        .args(args)
        .env("LC_ALL", "C")
        .env("NO_COLOR", "1")
        .env("PAGER", "cat")
        .env("TERM", "dumb")
        .output()
        .with_context(|| format!("Falha ao executar {program}"))?;
    let err = String::from_utf8_lossy(&output.stderr);
    ensure!(
        (output.status.success()
            || (allow_empty && output.status.code() == Some(1) && err.trim().is_empty()))
            && (program != "yay" || err.trim().is_empty()),
        "{program} ({}): {}",
        output.status,
        err.trim()
    );
    Ok(String::from_utf8(output.stdout)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

fn parse(text: &str, aur: bool) -> Vec<Package> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let name = parts.next()?;
            let old = parts.next()?;
            if parts.next()? != "->" {
                return None;
            }
            let new = parts.next()?;
            Some(Package {
                name: name.into(),
                old_version: old.into(),
                new_version: new.into(),
                group: if aur { "aur" } else { "other" }.into(),
                source: if aur { "AUR" } else { "Outros" }.into(),
            })
        })
        .collect()
}

fn rank(repo: &str) -> u8 {
    match repo {
        "core" => 0,
        "extra" => 1,
        "multilib" => 2,
        "aur" => 3,
        _ => 4,
    }
}

fn sources(pkgs: &mut [Package], list: &str) {
    let mut wanted: HashMap<_, _> = pkgs.iter_mut().map(|p| (p.name.clone(), p)).collect();
    for line in list.lines() {
        let mut fields = line.split_whitespace();
        if let (Some(repo), Some(name)) = (fields.next(), fields.next())
            && let Some(pkg) = wanted.get_mut(name)
            && (pkg.source == "Outros" || rank(repo) < rank(&pkg.group))
        {
            if rank(repo) < 3 {
                pkg.group = repo.into();
                pkg.source = repo.into();
                pkg.source[..1].make_ascii_uppercase();
            } else {
                pkg.source = repo.into();
            }
        }
    }
}

pub fn check(force: bool) -> Result<Vec<Package>> {
    let root = cache();
    fs::create_dir_all(&root)?;
    fs::set_permissions(&root, Permissions::from_mode(0o700))?;
    let lock = File::create(root.join("checkupdates.lock"))?;
    lock.lock()?;
    let real = fs::canonicalize(run("pacman-conf", &["DBPath"], false)?.trim())?;
    let local = real.join("local");
    ensure!(local.is_dir(), "Base local do pacman indisponível.");
    let db = root.join("checkupdates-db");
    fs::create_dir_all(&db)?;
    ensure!(
        !db.is_symlink() && db.canonicalize()? != real,
        "Base temporária inválida."
    );
    let link = db.join("local");
    if link.is_symlink() && fs::read_link(&link)? != local {
        fs::remove_file(&link)?;
    }
    if !link.is_symlink() {
        symlink(&local, &link)?;
    }
    ensure_unlocked(&real)?;
    let stale = db.join("db.lck");
    if stale.exists() {
        fs::remove_file(stale)?;
    }
    let path = db.to_str().context("Caminho da base inválido")?;
    run(
        "fakeroot",
        &[
            "pacman",
            if force { "-Syy" } else { "-Sy" },
            "--disable-sandbox",
            "--dbpath",
            path,
            "--logfile",
            "/dev/null",
            "--noconfirm",
        ],
        false,
    )?;
    ensure_unlocked(&real)?;
    let mut packages = parse(&run("pacman", &["-Qu", "--dbpath", path], true)?, false);
    if !packages.is_empty() {
        sources(
            &mut packages,
            &run("pacman", &["-Sl", "--dbpath", path], false)?,
        );
    }
    drop(lock);
    packages.extend(parse(&run("yay", &["-Qua"], true)?, true));
    packages.sort_by_cached_key(|p| (rank(&p.group), p.source.clone(), p.name.to_lowercase()));
    Ok(packages)
}

fn ensure_unlocked(real: &std::path::Path) -> Result<()> {
    ensure!(
        !real.join("db.lck").exists(),
        "O pacman está em execução. Tente novamente ao terminar."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repositories_and_versions() {
        let mut p = parse(
            "linux 1:6.1-2 -> 1:6.2-1 [ignored]\nwidget 1 -> 2\nnoise",
            false,
        );
        sources(&mut p, "local linux 1\ncore linux 2\nother widget 2");
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].source, "Core");
        assert_eq!(p[0].new_version, "1:6.2-1");
        assert!(p[0].restart());
        assert_eq!(p[1].source, "other");
        assert_eq!(parse("abc 3 -> 4", true)[0].source, "AUR");
    }
}
