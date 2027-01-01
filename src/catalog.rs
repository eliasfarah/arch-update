use anyhow::{Context, Result, ensure};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct Entry {
    pub repo: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub installed: Option<String>,
}

#[derive(Default)]
pub struct Results {
    pub entries: Vec<Entry>,
    pub warning: String,
}

// yay accepts options and group targets. Only pass individual package identifiers
// obtained from the catalog to a transaction.
pub(crate) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with(['-', '.'])
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"@._+-".contains(&c))
}

fn parse(text: &str, local: bool) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with(char::is_whitespace) {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some((repo, name)) = parts.next().and_then(|s| s.split_once('/')) else {
            continue;
        };
        let Some(version) = parts.next() else {
            continue;
        };
        if !valid_id(repo) || !valid_id(name) || local != (repo == "local") {
            continue;
        }
        let installed = if local || line.contains("(Installed)") {
            Some(version.to_owned())
        } else {
            line.split_once("(Installed: ")
                .and_then(|(_, s)| s.split_once(')'))
                .map(|(v, _)| v.to_owned())
        };
        let mut description = String::new();
        while let Some(detail) = lines.next_if(|s| s.starts_with(char::is_whitespace)) {
            if !description.is_empty() {
                description.push(' ');
            }
            description.push_str(detail.trim());
        }
        entries.push(Entry {
            repo: repo.into(),
            name: name.into(),
            version: version.into(),
            description,
            installed,
        });
    }
    entries
}

/// None lists the local database, including foreign and locally built packages.
pub fn query(search: Option<&str>) -> Result<Results> {
    let mut cmd = Command::new("timeout");
    cmd.args(["--kill-after=3", "35", "yay"]);
    if let Some(query) = search {
        let terms = query.split_whitespace();
        ensure!(
            !query.trim().is_empty() && !terms.clone().any(|s| s.starts_with('-')),
            "Digite um nome ou uma descrição sem opções de comando."
        );
        cmd.args([
            "-Ss",
            "--color=never",
            "--doublelineresults",
            "--topdown",
            "--",
        ])
        .args(terms);
    } else {
        cmd.args(["-Qs", "--color=never"]);
    }
    let output = cmd
        .env("LC_ALL", "C")
        .env("NO_COLOR", "1")
        .env("PAGER", "cat")
        .env("TERM", "dumb")
        .output()
        .context("Não foi possível consultar o yay")?;
    ensure!(
        output.status.code() != Some(124),
        "A consulta demorou demais. Tente novamente."
    );
    let warning = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let mut entries = parse(&String::from_utf8_lossy(&output.stdout), search.is_none());
    // yay can return useful repository matches even when the AUR is unavailable.
    if entries.is_empty() {
        ensure!(warning.is_empty(), "{warning}");
        ensure!(
            output.status.success() || output.status.code() == Some(1),
            "Falha ao consultar o yay ({}).",
            output.status
        );
        ensure!(
            output.stdout.is_empty(),
            "Não foi possível ler a resposta do yay."
        );
    }
    if let Some(query) = search {
        let key = query.trim().to_lowercase();
        entries.sort_by_key(|p| (p.name != key, !p.name.starts_with(&key), p.repo == "aur"));
    }
    Ok(Results { entries, warning })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_versions_and_descriptions() {
        let items = parse(
            "extra/firefox 1:99-2 (12 MiB) (Installed: 1:98-1)\n    Browser\n    with tabs\naur/foo-git r2-1 (+2 0.1) (Installed)\n    A <tool>\ncore/bar 2-1\n    Another tool",
            false,
        );
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].installed.as_deref(), Some("1:98-1"));
        assert_eq!(items[0].description, "Browser with tabs");
        assert_eq!(items[1].installed.as_deref(), Some("r2-1"));
        assert_eq!(items[2].installed, None);
    }

    #[test]
    fn local_and_invalid_entries() {
        let items = parse(
            "local/c++-tool 2-1\n    extra/other 1\nlocal/--help 1\nlocal/a/b 2\nextra/tool 1",
            true,
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "c++-tool");
        assert_eq!(items[0].installed.as_deref(), Some("2-1"));
        assert!(query(Some("test --save")).is_err());
        assert!(query(Some("  ")).is_err());
    }
}
