use super::*;

#[test]
fn preference_levels_reach_the_same_worker_immediately() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let cfg = Config {
        history: false,
        ambient: 30,
        effects: 50,
        low_power: true,
        ..Config::default()
    };
    let mut ui = initial_stage(cfg, temp.path().into(), false, false)?;
    let (audio, levels) = crate::audio::Audio::with_probe();
    ui.audio = audio;
    Arc::make_mut(&mut ui.sample).weather = "Rain".into();
    ui.key('s');
    assert_eq!(levels(), [30, 50, 1, 0]);
    ui.open(Tab::Options);
    ui.key('w');
    assert_eq!(levels(), [30, 50, 0, 0]);
    ui.key('w');
    assert_eq!(levels(), [30, 50, 1, 0]);
    ui.open(Tab::Preferences);
    ui.row = 8;
    ui.activate();
    let after_ambient = levels();
    ui.action(Action::Preference(9));
    assert_eq!([after_ambient, levels()], [[40, 50, 1, 0], [40, 60, 1, 0]]);
    for _ in 0..100 {
        ui.preference(8);
        assert_eq!(
            levels(),
            [ui.cfg.ambient, 60, u8::from(ui.cfg.ambient != 0), 0]
        );
    }
    Ok(())
}

#[test]
fn effects_only_preferences_respect_mute_and_pause() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let cfg = Config {
        history: false,
        ambient: 0,
        effects: 90,
        ..Config::default()
    };
    let mut ui = initial_stage(cfg, temp.path().into(), false, false)?;
    ui.preference(9);
    assert!(!ui.audio.has_worker());
    ui.key('s');
    assert!(ui.audio.has_worker());
    ui.preference(9);
    assert!(!ui.audio.has_worker());
    ui.preference(9);
    assert!(ui.audio.has_worker());
    ui.audio_update(true);
    ui.preference(9);
    assert!(!ui.audio.has_worker());
    ui.audio_update(false);
    assert!(ui.audio.has_worker());
    ui.key('s');
    assert!(!ui.audio.has_worker());
    Ok(())
}
