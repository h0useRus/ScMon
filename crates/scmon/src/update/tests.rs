use super::*;

fn release(tag: &str, prerelease: bool) -> GhRelease {
    GhRelease {
        tag_name: tag.into(),
        prerelease,
        draft: false,
        assets: vec![GhAsset {
            name: format!("ScMon-{}-setup.exe", tag.trim_start_matches('v')),
            browser_download_url: String::new(),
            digest: None,
        }],
    }
}

fn pick(list: Vec<GhRelease>, current: &str, which: UpdateChannel) -> Option<String> {
    newest(list, &Version::parse(current).unwrap(), "-setup.exe", which)
        .map(|r| r.version.to_string())
}

#[test]
fn channels_pick_the_newest_release_they_take() {
    let list = || {
        vec![
            release("v1.0.1-alpha.120", true),
            release("v1.0.0", false),
            release("v1.0.0-alpha.112", true),
        ]
    };
    // Release channel: finals only, also when an alpha is newer.
    assert_eq!(
        pick(list(), "0.15.3", UpdateChannel::Release).as_deref(),
        Some("1.0.0")
    );
    assert_eq!(pick(list(), "1.0.0", UpdateChannel::Release), None);
    // Alpha channel: whatever is newest.
    assert_eq!(
        pick(list(), "1.0.0", UpdateChannel::Alpha).as_deref(),
        Some("1.0.1-alpha.120")
    );
    assert_eq!(
        pick(list(), "1.0.0-alpha.112", UpdateChannel::Alpha).as_deref(),
        Some("1.0.1-alpha.120")
    );
    // An alpha on the release channel waits for the next final release.
    assert_eq!(
        pick(list(), "1.0.1-alpha.120", UpdateChannel::Release),
        None
    );
    let mut with_final = list();
    with_final.insert(0, release("v1.0.1", false));
    assert_eq!(
        pick(with_final, "1.0.1-alpha.120", UpdateChannel::Release).as_deref(),
        Some("1.0.1")
    );
    // The newest build is still uploading its files: the next newest that has them.
    let mut uploading = list();
    let mut bare = release("v1.0.1-alpha.121", true);
    bare.assets.clear();
    uploading.insert(0, bare);
    assert_eq!(
        pick(uploading, "1.0.0", UpdateChannel::Alpha).as_deref(),
        Some("1.0.1-alpha.120")
    );
}

fn temp(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("scmon-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("new")).unwrap();
    std::fs::create_dir_all(root.join("old")).unwrap();
    root
}

fn zip_with(dir: &Path, names: &[&str]) -> PathBuf {
    use std::io::Write;
    let path = dir.join("test.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for name in names {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"x").unwrap();
    }
    zip.finish().unwrap();
    path
}

#[test]
fn unpacks_a_portable_zip_and_refuses_paths_outside_the_folder() {
    let root = temp("unzip");
    let good = zip_with(&root, &["ScMon/ScCoPilot.exe"]);
    unpack_zip(&good, &root.join("new")).unwrap();
    assert!(root.join("new/ScMon/ScCoPilot.exe").is_file());
    let bad = zip_with(&root, &["../evil.txt"]);
    assert!(unpack_zip(&bad, &root.join("new")).is_err());
    assert!(!root.join("evil.txt").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// The zip's empty settings.toml (it makes the copy portable) never replaces the user's.
#[test]
fn a_portable_update_keeps_the_settings_and_the_log() {
    let root = temp("settings");
    let (new, old) = (root.join("new"), root.join("old"));
    let exe = crate::platform::EXE_NAME;
    for name in [exe, "ScCoPilot.exe", "LICENSE", "settings.toml"] {
        std::fs::write(new.join(name), "new").unwrap();
    }
    for name in [exe, "ScCoPilot.exe", "settings.toml", "ScMon.log"] {
        std::fs::write(old.join(name), "old").unwrap();
    }
    // Without a manifest: every file of the new version but the user's own.
    copy_portable(&new, &old).unwrap();
    for name in [exe, "ScCoPilot.exe", "LICENSE"] {
        assert_eq!(std::fs::read_to_string(old.join(name)).unwrap(), "new");
    }
    for name in ["settings.toml", "ScMon.log"] {
        assert_eq!(std::fs::read_to_string(old.join(name)).unwrap(), "old");
        assert!(!old.join(format!("{name}.old")).exists());
    }
    // A manifest naming the settings does not change that.
    std::fs::write(
        new.join(MANIFEST),
        format!("files = [\"{exe}\", \"settings.toml\"]\n"),
    )
    .unwrap();
    copy_portable(&new, &old).unwrap();
    assert_eq!(
        std::fs::read_to_string(old.join("settings.toml")).unwrap(),
        "old"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_failed_portable_update_puts_every_file_back() {
    let root = temp("rollback");
    let (new, old) = (root.join("new"), root.join("old"));
    for name in ["ScMon.exe", "LICENSE", "NEW.txt", "ScCoPilot.exe"] {
        std::fs::write(new.join(name), "new").unwrap();
    }
    for name in ["ScMon.exe", "LICENSE", "ScCoPilot.exe"] {
        std::fs::write(old.join(name), "old").unwrap();
    }
    std::fs::write(
        new.join(MANIFEST),
        "files = [\"ScMon.exe\", \"LICENSE\", \"NEW.txt\", \"ScCoPilot.exe\"]\n",
    )
    .unwrap();
    // The last file fails, as when it cannot be written.
    let failing = |from: &Path, to: &Path| {
        if from.ends_with("ScCoPilot.exe") {
            Err(std::io::Error::other("locked"))
        } else {
            std::fs::copy(from, to).map(drop)
        }
    };
    assert!(copy_portable_with(&new, &old, failing).is_err());
    let mut left: Vec<String> = std::fs::read_dir(&old)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort_unstable();
    assert_eq!(
        left,
        ["LICENSE", "ScCoPilot.exe", "ScMon.exe"],
        "nothing new, nothing aside"
    );
    for name in ["ScMon.exe", "LICENSE", "ScCoPilot.exe"] {
        assert_eq!(std::fs::read_to_string(old.join(name)).unwrap(), "old");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_portable_update_follows_the_manifest() {
    let root = temp("manifest");
    let (new, old) = (root.join("new"), root.join("old"));
    let exe = crate::platform::EXE_NAME;
    std::fs::write(
        new.join(MANIFEST),
        format!("files = [\"{exe}\", \"ScCoPilot.exe\", \"docs/readme.txt\"]\n"),
    )
    .unwrap();
    std::fs::create_dir_all(new.join("docs")).unwrap();
    for name in [exe, "ScCoPilot.exe", "docs/readme.txt", "stray.txt"] {
        std::fs::write(new.join(name), "new").unwrap();
    }
    std::fs::write(
        old.join(MANIFEST),
        format!("files = [\"{exe}\", \"gone.dll\"]\n"),
    )
    .unwrap();
    for name in [exe, "gone.dll", "mine.txt"] {
        std::fs::write(old.join(name), "old").unwrap();
    }
    copy_portable(&new, &old).unwrap();
    for name in [exe, "ScCoPilot.exe", "docs/readme.txt"] {
        assert_eq!(std::fs::read_to_string(old.join(name)).unwrap(), "new");
    }
    assert!(old.join(MANIFEST).exists(), "the new manifest comes along");
    assert!(!old.join("stray.txt").exists(), "only listed files");
    assert!(!old.join("gone.dll").exists(), "no longer listed: removed");
    assert!(
        old.join("gone.dll.old").exists(),
        "set aside until the next start"
    );
    assert_eq!(
        std::fs::read_to_string(old.join("mine.txt")).unwrap(),
        "old",
        "the user's own file stays"
    );
    cleanup_in(&old);
    assert!(!old.join("gone.dll.old").exists());
    assert!(!old.join(format!("{exe}.old")).exists());
    assert!(!old.join(ASIDE).exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_manifest_never_leaves_the_folder() {
    let root = temp("bad-manifest");
    let dir = root.join("new");
    for bad in [
        "../evil.dll",
        "C:/Windows/evil.dll",
        "/etc/evil",
        "docs\\..\\..\\evil.dll",
        "a/./b",
        "ScMon.exe.old",
        "",
    ] {
        std::fs::write(dir.join(MANIFEST), format!("files = [{bad:?}]\n")).unwrap();
        assert!(manifest(&dir).is_err(), "{bad}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_portable_version_must_list_its_exe() {
    let root = temp("exe");
    let new = root.join("new");
    let exe = crate::platform::EXE_NAME;
    std::fs::write(new.join(exe), "new").unwrap();
    std::fs::write(new.join("a.dll"), "new").unwrap();
    std::fs::write(new.join(MANIFEST), "files = [\"a.dll\"]\n").unwrap();
    assert!(check_portable(&new).is_err());
    std::fs::write(
        new.join(MANIFEST),
        format!("files = [\"a.dll\", \"{exe}\"]\n"),
    )
    .unwrap();
    check_portable(&new).unwrap();
    std::fs::write(
        new.join(MANIFEST),
        format!("files = [\"b.dll\", \"{exe}\"]\n"),
    )
    .unwrap();
    assert!(check_portable(&new).is_err(), "a listed file is missing");
    let _ = std::fs::remove_dir_all(&root);
}

/// A file still in use stays listed, and goes at a later start.
#[test]
fn cleanup_keeps_what_it_could_not_remove_listed() {
    let root = temp("cleanup");
    let old = root.join("old");
    std::fs::create_dir_all(old.join("busy.exe.old")).unwrap();
    std::fs::write(old.join("a.dll.old"), "x").unwrap();
    std::fs::write(
        old.join(ASIDE),
        "files = [\"a.dll.old\", \"busy.exe.old\"]\n",
    )
    .unwrap();
    // A folder in place of the file: remove_file fails, as for a file still open.
    cleanup_in(&old);
    assert!(!old.join("a.dll.old").exists());
    let list = std::fs::read_to_string(old.join(ASIDE)).unwrap();
    assert!(list.contains("busy.exe.old") && !list.contains("a.dll.old"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn release_pages_name_their_tags() {
    assert_eq!(
        tag_in("https://github.com/o/r/releases/tag/v1.1.0").as_deref(),
        Some("v1.1.0")
    );
    assert_eq!(tag_in("https://github.com/o/r/releases"), None);
    let feed = r#"<feed><entry><link rel="alternate" href="https://github.com/o/r/releases/tag/v1.1.0"/>
        <id>tag:github.com,2008:Repository/1/v1.1.0</id></entry>
        <entry><link rel="alternate" href="https://github.com/o/r/releases/tag/v1.1.0-alpha.135"/></entry>
        <entry><link href="https://github.com/o/r/releases/tag/v1.1.0"/></entry></feed>"#;
    assert_eq!(feed_tags(feed), ["v1.1.0", "v1.1.0-alpha.135"]);
    let a = "5223cda2dc51548bbc4c2562116851c7d40f14a65dc788ac3fe863f0ca44cc3c";
    let b = "477c0c317391c57f597963c7771e72b0cd82ad1b512c4482fbee9b67d3271785";
    let page = format!(
        r#"<span>sha256:{a}</span>
        <clipboard-copy id="clipboard-button-sha256:{a}" aria-label="Copy to clipboard digest for S-1.1.0-portable.zip" value="sha256:{a}">
        <span>sha256:{b}</span>
        <clipboard-copy id="clipboard-button-sha256:{b}" aria-label="Copy to clipboard digest for S-1.1.0-setup.exe" value="sha256:{b}">"#
    );
    assert_eq!(page_digest(&page, "S-1.1.0-setup.exe").as_deref(), Some(b));
    assert_eq!(
        page_digest(&page, "S-1.1.0-portable.zip").as_deref(),
        Some(a)
    );
    assert_eq!(page_digest(&page, "S-1.1.0-x86_64.AppImage"), None);
}

#[test]
fn versions_and_digests() {
    let v = |s: &str| Version::parse(s).unwrap();
    assert!(v("0.4.1") > v("0.4.0"));
    // An alpha of the same version is older than its release.
    assert!(v("0.4.1") > v("0.4.1-alpha.12"));
    assert!(v("0.4.0") < v("0.4.1-alpha.12"));
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn waits_only_for_a_given_process() {
    let started = std::time::Instant::now();
    wait_for_previous(&["--minimized".into()]);
    wait_for_previous(&[WAIT_PID.into(), "not-a-pid".into()]);
    assert!(started.elapsed() < Duration::from_secs(1));
}

/// Network: `cargo test -p scmon -- --ignored`. The request, TLS and JSON work (an answer, or
/// none when there is no release yet).
#[test]
#[ignore]
fn asks_github_for_the_latest_release() {
    latest(UpdateChannel::Release).unwrap();
    latest(UpdateChannel::Alpha).unwrap();
}
