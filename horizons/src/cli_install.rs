//! Optional per-user command. Never overwrite another executable or edit shell startup files.
use std::{
    env, fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
};

pub(crate) enum Status {
    Available,
    Installed,
    Unavailable(String),
}

impl Status {
    pub(crate) fn check(install: bool) -> Self {
        let result = env::current_exe().and_then(|exe| {
            let home =
                dirs::home_dir().ok_or_else(|| io::Error::other("Cannot locate home folder"))?;
            configure(&exe, &home, install)
        });
        result.unwrap_or_else(|e| {
            Self::Unavailable(format!("Could not set up ~/.local/bin/bearing. {e}"))
        })
    }
}

fn configure(exe: &Path, home: &Path, install: bool) -> io::Result<Status> {
    let cli = exe.with_file_name("bearing-cli");
    if !exe.ends_with("Contents/MacOS/Bearing")
        || !cli.is_file()
        || fs::metadata(&cli)?.permissions().mode() & 0o111 == 0
    {
        return Ok(Status::Unavailable(
            "Open the bundled Bearing.app to install the command line tool.".into(),
        ));
    }
    if exe.starts_with("/Volumes")
        || exe
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation")
    {
        return Ok(Status::Unavailable(
            "Move Bearing to Applications and reopen it before installing the command.".into(),
        ));
    }
    let bin = home.join(".local/bin");
    let link = bin.join("bearing");
    match fs::symlink_metadata(&link) {
        Ok(metadata) if metadata.is_symlink() && fs::read_link(&link)? == cli => return Ok(Status::Installed),
        Ok(_) => return Ok(Status::Unavailable("Another file or link already exists at ~/.local/bin/bearing. Move it first to install this command.".into())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    if !install {
        return Ok(Status::Available);
    }
    fs::create_dir_all(bin)?;
    symlink(cli, link)?;
    Ok(Status::Installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_tracks_the_app_and_preserves_other_commands() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let exe = home.join("Bearing.app/Contents/MacOS/Bearing");
        let cli = exe.with_file_name("bearing-cli");
        let link = home.join(".local/bin/bearing");
        assert!(matches!(
            configure(&exe, home, true).unwrap(),
            Status::Unavailable(_)
        ));
        fs::create_dir_all(cli.parent().unwrap()).unwrap();
        fs::write(&cli, "#!/bin/sh\necho ok\n").unwrap();
        fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(
            configure(&exe, home, false).unwrap(),
            Status::Available
        ));
        assert!(!link.exists());
        for install in [true, true, false] {
            assert!(matches!(
                configure(&exe, home, install).unwrap(),
                Status::Installed
            ));
            assert_eq!(fs::read_link(&link).unwrap(), cli);
        }
        fs::remove_file(&link).unwrap();
        fs::write(&link, "keep").unwrap();
        assert!(matches!(
            configure(&exe, home, true).unwrap(),
            Status::Unavailable(_)
        ));
        assert_eq!(fs::read_to_string(&link).unwrap(), "keep");
        fs::remove_file(&link).unwrap();
        symlink("missing", &link).unwrap();
        assert!(matches!(
            configure(&exe, home, true).unwrap(),
            Status::Unavailable(_)
        ));
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("missing"));
    }
}
