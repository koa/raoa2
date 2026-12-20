//! The shell script that copies every album as a bare git repository (the backup): `git clone --bare` for a new
//! album, `git fetch` for one that exists. Albums that fail are collected and listed at the end.

use crate::data::AddressProblem;
use url::Url;

/// An album as the script needs it.
pub struct SyncAlbum {
    pub id: Box<str>,
    /// the directories and the name of the album
    pub path: Box<[Box<str>]>,
}

/// The text as one word for the shell: left alone if it has only safe characters, otherwise in single quotes.
pub fn quote(text: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !text.is_empty() && text.chars().all(safe) {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// The address of the git service of the viewer with the user and the temporary password.
pub fn base_url(origin: &str, user: &str, password: &str) -> Result<Url, AddressProblem> {
    let mut url = Url::parse(&format!("{}/git", origin.trim_end_matches('/'))).map_err(AddressProblem::Invalid)?;
    url.set_username(user).map_err(|_| AddressProblem::NoUser)?;
    url.set_password(Some(password))
        .map_err(|_| AddressProblem::NoPassword)?;
    Ok(url)
}

/// The whole script for the albums, in the order given.
pub fn script(base: &Url, albums: &[SyncAlbum]) -> String {
    let mut out = String::from("errors=()\n");
    let mut made = std::collections::HashSet::new();
    for album in albums {
        let Some((name, parents)) = album.path.split_last() else {
            continue;
        };
        let parent = parents.join("/");
        // an album on the top level has no directory to make or to enter
        let enter = if parent.is_empty() {
            ".".to_string()
        } else {
            quote(&parent)
        };
        if !parent.is_empty() && made.insert(parent.clone()) {
            out += &format!("[ -d {enter} ] || mkdir -p {enter}\n");
        }
        let target = quote(&format!("{}.git", album.path.join("/")));
        let repository = quote(&format!("{base}/{}", album.id));
        let clone_name = quote(&format!("{name}.git"));
        out += &format!(
            "if [ -d {target} ] ; then\n(\n    cd {target}\n    git fetch {repository} master:master\n)\nelse\n(\n    cd {enter}\n    git clone --bare {repository} {clone_name}\n)\nfi || errors+=({target})\n"
        );
    }
    out += "if [ ${#errors[@]} -gt 0 ]; then
    echo \"---------------------------\"
    echo Error found on repositories
    echo \"---------------------------\"
    for repo in \"${errors[@]}\"; do
        echo \"  \" $repo
    done
    echo \"---------------------------\"
fi
";
    out
}

#[cfg(test)]
mod test {
    use super::*;

    fn album(id: &str, path: &[&str]) -> SyncAlbum {
        SyncAlbum {
            id: id.into(),
            path: path.iter().map(|p| Box::from(*p)).collect(),
        }
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("Ferien/2024"), "Ferien/2024");
        assert_eq!(quote(""), "''");
        assert_eq!(quote("Ferien am Meer"), "'Ferien am Meer'");
        assert_eq!(quote("it's"), "'it'\\''s'");
        assert_eq!(quote("$(rm -rf x)"), "'$(rm -rf x)'");
    }

    #[test]
    fn user_and_password_are_escaped_in_the_address() {
        let url = base_url("https://photos.example.org/", "u1", "p@ss/w:rd").unwrap();
        assert_eq!(url.to_string(), "https://u1:p%40ss%2Fw%3Ard@photos.example.org/git");
    }

    #[test]
    fn nested_and_top_level_albums() {
        let base = base_url("https://h.example", "u", "pw").unwrap();
        let text = script(
            &base,
            &[
                album("a1", &["2026", "Turnier A"]),
                album("a2", &["2026", "Turnier B"]),
                album("a3", &["Solo"]),
            ],
        );
        // the parent directory is made once, a top-level album makes none
        assert_eq!(text.matches("mkdir -p 2026").count(), 1);
        assert_eq!(text.matches("mkdir").count(), 1);
        assert!(text.contains("git clone --bare https://u:pw@h.example/git/a1 'Turnier A.git'"));
        assert!(text.contains("cd '2026/Turnier A.git'\n    git fetch https://u:pw@h.example/git/a1 master:master"));
        assert!(text.contains("cd .\n    git clone --bare https://u:pw@h.example/git/a3 Solo.git"));
        assert!(text.contains("fi || errors+=(Solo.git)"));
        assert!(text.starts_with("errors=()\n"));
        assert!(text.ends_with("fi\n"));
    }
}
