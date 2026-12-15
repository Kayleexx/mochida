use super::*;

fn sample(count: u32) -> Sample {
    Sample {
        boot: "test".into(),
        time: 500,
        procs: (1..=count)
            .map(|pid| Proc {
                id: Id {
                    pid,
                    start: pid as u64,
                },
                parent: pid.saturating_sub(1),
                kind: if pid == 1 { 7 } else { 0 },
                name: format!("guest-{pid}"),
                state: 'S',
                ..Proc::default()
            })
            .collect(),
        ..Sample::default()
    }
}
fn scene(path: PathBuf) -> Result<Stage> {
    let mut s = initial_stage(
        Config {
            history: false,
            reduced_motion: true,
            ..Config::default()
        },
        path,
        false,
        true,
    )?;
    s.apply(Arc::new(sample(100)), true);
    Ok(s)
}
#[test]
fn contextual_panels_fit_and_link_real_identities() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut ui = scene(temp.path().into())?;
    let mut s = sample(4);
    s.procs[2].cpu = Some(120.);
    let id = s.procs[2].id;
    s.procs[2].app = Some(crate::identity::AppId {
        key: "editor".into(),
        label: "Editor".into(),
        ..Default::default()
    });
    ui.apply(Arc::new(s), true);
    let mut b = Canvas::new(450, 285);
    for key in ['2', 'b', 'b', '8', '9', 'e', 'z'] {
        ui.key(key);
        ui.draw(&mut b);
        for hit in &ui.hits {
            assert!(hit.i >= 0 && hit.j >= 0 && hit.i + hit.w <= b.w && hit.j + hit.h <= b.h);
        }
    }
    ui.key('e');
    ui.activate();
    assert_eq!(ui.selected, Some(id));
    ui.key('v');
    ui.key('y');
    assert_eq!(ui.cfg.watch.lifetimes, vec![("test".into(), id)]);
    assert_eq!(ui.cfg.watch.families, ["editor"]);
    ui.replay = true;
    ui.key('v');
    assert_eq!(ui.cfg.watch.lifetimes.len(), 1);
    Ok(())
}
#[test]
fn inspector_navigation_and_hit_testing() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut ui = scene(temp.path().into())?;
    let mut b = Canvas::new(640, 360);
    ui.draw(&mut b);
    let select = ui
        .hits
        .iter()
        .find(|h| matches!(h.action,Action::Select(id) if id.pid==1))
        .ok_or("no mascot")?
        .action;
    ui.action(select);
    ui.draw(&mut b);
    assert!(!ui.advanced);
    ui.key('i');
    assert!(ui.advanced);
    ui.draw(&mut b);
    ui.escape();
    assert!(!ui.advanced && ui.selected.is_some());
    ui.key('g');
    assert!(ui.tab == Tab::Tree);
    assert_eq!(ui.members.len(), 100);
    ui.escape();
    ui.draw(&mut b);
    let group = ui
        .hits
        .iter()
        .find(|h| matches!(h.action, Action::Group(_)))
        .ok_or("no group")?
        .action;
    ui.action(group);
    assert!(ui.members.len() > 1);
    assert_eq!(ui.rows().len(), ui.members.len());
    ui.key('1');
    ui.action(Action::Landmark(2));
    assert_eq!(ui.filter, 3);
    ui.key('/');
    ui.query = "guest-78".into();
    ui.activate();
    assert_eq!(ui.selected.map(|id| id.pid), Some(78));
    ui.key('c');
    assert!(ui.companion);
    assert_eq!(ui.selected, ui.pinned);
    ui.escape();
    ui.escape();
    assert!(ui.selected.is_none() && !ui.companion);
    Ok(())
}
#[test]
fn narrow_panels_and_static_motion() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut ui = scene(temp.path().into())?;
    let mut b = Canvas::new(450, 285);
    for k in "12345y67u?".chars() {
        ui.key(k);
        ui.draw(&mut b);
        for h in &ui.hits {
            if matches!(
                h.action,
                Action::Key(_) | Action::Open(_) | Action::Close | Action::Filter(_)
            ) {
                assert!(
                    h.i >= 0 && h.i + h.w <= b.w && h.j >= 0 && h.j + h.h <= b.h,
                    "panel {k} hit {} {} {} {}",
                    h.i,
                    h.j,
                    h.w,
                    h.h
                )
            }
        }
    }
    ui.key('1');
    ui.key('+');
    assert_eq!(ui.zoom, 2);
    ui.key('0');
    assert_eq!(ui.zoom, 1);
    ui.draw(&mut b);
    let first = b.data.clone();
    ui.boot -= Duration::from_secs(5);
    ui.draw(&mut b);
    assert_eq!(first, b.data);
    Ok(())
}
#[test]
fn no_departures_across_seeks_and_no_false_live_links() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut ui = scene(temp.path().into())?;
    let mut latest = sample(1);
    latest.time = 900;
    ui.replay = true;
    ui.apply(Arc::new(latest), true);
    assert!(ui.world.display(0, false).iter().all(|a| a.kind != 8));
    let p = ui.sample.procs.first().ok_or("missing test subject")?;
    let event = Activity::new(500, Some(p), Evidence::FirstSeen);
    ui.feed.push(&Sample {
        boot: "older".into(),
        activity: vec![event],
        time: 500,
        ..Sample::default()
    });
    ui.key('4');
    ui.activate();
    ui.follow_story();
    assert!(ui.selected.is_none());
    assert!(ui.notice.contains("disabled"));
    ui.history = vec![(10, 900, true), (11, 970, false)];
    ui.playing = true;
    ui.schedule();
    assert!(!ui.playing);
    Ok(())
}
