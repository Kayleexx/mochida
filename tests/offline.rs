use mochida::model::Sample;
use std::{error::Error, path::Path, process::Command};
type Test = Result<(), Box<dyn Error>>;
fn cli(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mochida"));
    cmd.env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_DATA_HOME", dir);
    cmd
}
#[test]
fn bounded_headless_history_and_export() -> Test {
    let tmp = tempfile::tempdir()?;
    let d = tmp.path();
    let data = cli(d)
        .args(["--headless", "--no-history", "--samples", "1"])
        .output()?;
    assert!(data.status.success());
    let sample: Sample = serde_json::from_slice(&data.stdout)?;
    assert!(sample.procs.iter().any(|p| p.kind == 7 && p.cpu.is_none()));
    assert!(!d.join("mochida").exists());
    let record = cli(d).args(["--headless", "--samples", "2"]).output()?;
    assert!(record.status.success());
    let path = d.join("export.jsonl");
    assert!(
        cli(d)
            .args(["history", "export"])
            .arg(&path)
            .status()?
            .success()
    );
    let text = std::fs::read_to_string(path)?;
    assert_eq!(text.lines().count(), 2);
    assert!(!text.contains("cmdline"));
    assert!(!cli(d).args(["history", "clear"]).output()?.status.success());
    assert!(
        cli(d)
            .args(["history", "clear", "--yes"])
            .status()?
            .success()
    );
    Ok(())
}
#[test]
fn manage_local_examples() -> Test {
    let tmp = tempfile::tempdir()?;
    let d = tmp.path();
    assert!(
        cli(d)
            .args(["packs", "install", "packs/lagoon.toml"])
            .status()?
            .success()
    );
    for _ in 0..4 {
        assert!(
            cli(d)
                .args(["packs", "activate", "lagoon"])
                .status()?
                .success()
        );
        let list = cli(d).args(["packs", "list"]).output()?;
        assert!(String::from_utf8(list.stdout)?.contains("* lagoon"));
        assert!(cli(d).args(["packs", "reset"]).status()?.success());
    }
    assert!(
        cli(d)
            .args(["packs", "export", "lagoon"])
            .arg(d.join("out.toml"))
            .status()?
            .success()
    );
    assert!(
        cli(d)
            .args(["packs", "remove", "lagoon"])
            .status()?
            .success()
    );
    Ok(())
}
