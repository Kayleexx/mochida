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

fn painted_row(ui: &Stage, n: usize) -> Result<Action> {
    ui.hits
        .iter()
        .filter(|hit| hit.w > 350 && hit.j >= 100)
        .nth(n)
        .map(|h| h.action)
        .ok_or_else(|| "missing painted row".into())
}

#[test]
fn petting_is_cosmetic_identity_bound_and_replay_safe() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let id = ui.sample.procs[3].id;
    ui.cursor = (120, 120);
    ui.care(Tool::Pet);
    assert_eq!(ui.village.tool, Tool::Pet);
    ui.select(id);
    assert!(ui.selected.is_none(), "petting must not open an inspector");
    assert!(!ui.village.motes.is_empty());
    assert_eq!(ui.village.tool, Tool::Pet);
    let before = ui.village.motes.len();
    ui.select(id);
    assert_eq!(
        ui.village.motes.len(),
        before,
        "a second pet is rate limited"
    );
    ui.key('r');
    ui.select(id);
    assert!(ui.selected.is_none());
    ui.care(Tool::Inspect);
    ui.select(id);
    assert_eq!(ui.selected, Some(id), "inspection is the default again");
    Ok(())
}

#[test]
fn treats_toys_motes_and_gathering_stay_bounded() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.cursor = (400, 340);
    for _ in 0..20 {
        ui.drop_treat();
    }
    assert!(ui.village.treats.len() <= crate::behaviour::MAX_TREATS);
    for _ in 0..5 {
        ui.place_toy();
    }
    assert_eq!(ui.village.toys.len(), 1);
    let now = ui.ms();
    for n in 0..100u64 {
        crate::behaviour::push_mote(
            &mut ui.village.motes,
            crate::behaviour::Mote {
                anchor: Default::default(),
                x: 0,
                y: 0,
                born: now + n,
                seed: n,
            },
            now + n,
        );
    }
    assert!(ui.village.motes.len() <= crate::behaviour::MAX_MOTES);
    if let Some((x, y)) = ui.world.position(ui.sample.procs[5].id) {
        ui.cursor = (x, y);
    }
    ui.ring_bell();
    let gathered = ui.village.gather.as_ref().map(|(_, _, count)| *count);
    assert!(
        gathered.is_some_and(|n| n <= 4),
        "gathering is bounded: {gathered:?}"
    );
    Ok(())
}

#[test]
fn care_of_an_unobserved_or_historical_resident_is_harmless() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let ghost = Id {
        pid: 999_999,
        start: 7,
    };
    ui.cursor = (120, 120);
    ui.care(Tool::Pet);
    ui.select(ghost);
    assert!(ui.village.motes.is_empty());
    assert!(ui.selected.is_none());
    assert!(
        ui.notice.contains("no longer observed"),
        "notice was {:?}",
        ui.notice
    );
    let id = ui.sample.procs[2].id;
    ui.replay = true;
    ui.pet(id);
    assert!(ui.village.motes.is_empty(), "replay never invents care");
    Ok(())
}

#[test]
fn exit_between_paint_and_click_does_not_select_row_zero() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.mode(Mode::Processes);
    ui.draw(&mut Canvas::new(640, 360));
    let action = painted_row(&ui, 2)?;
    assert_eq!(ui.list.rows[2].id.map(|i| i.pid), Some(3));
    let mut next = sample(100);
    next.procs.remove(2);
    ui.apply(Arc::new(next), false);
    ui.action(action);
    assert_eq!(ui.selected, None);
    assert!(ui.notice.contains("no longer"));
    Ok(())
}

#[test]
fn reuse_and_reboot_never_redirect_a_search_result() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    for reboot in [false, true] {
        let mut ui = scene(tmp.path().into())?;
        ui.key('/');
        ui.query = "guest-78".into();
        ui.draw(&mut Canvas::new(640, 360));
        let action = painted_row(&ui, 0)?;
        let mut next = sample(100);
        if reboot {
            next.boot = "other".into()
        } else {
            next.procs[77].id.start = 999
        }
        ui.apply(Arc::new(next), false);
        ui.action(action);
        assert_eq!(ui.selected, None);
    }
    Ok(())
}

#[test]
fn changing_contributors_keep_the_drawn_identity() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let mut s = sample(5);
    s.procs[2].cpu = Some(150.);
    let id = s.procs[2].id;
    ui.apply(Arc::new(s.clone()), false);
    ui.key('e');
    ui.draw(&mut Canvas::new(640, 360));
    let action = painted_row(&ui, 0)?;
    s.procs[1].cpu = Some(200.);
    ui.apply(Arc::new(s), false);
    ui.action(action);
    assert_eq!(ui.selected, Some(id));
    Ok(())
}
#[test]
fn stale_press_across_a_redraw_or_filter_is_cancelled() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let mut b = Canvas::new(640, 360);
    ui.mode(Mode::Processes);
    ui.list.sort = Sort::Cpu;
    ui.draw(&mut b);
    let old = painted_row(&ui, 2)?;
    let hit = ui
        .hits
        .iter()
        .find(|h| h.action == old)
        .ok_or("missing hit")?;
    ui.cursor = (hit.i + 3, hit.j + 3);
    ui.press();
    let mut next = sample(100);
    next.procs[4].cpu = Some(140.);
    ui.apply(Arc::new(next), false);
    ui.draw(&mut b);
    ui.release();
    assert_eq!(ui.selected, None);
    let old = painted_row(&ui, 2)?;
    ui.key('f');
    ui.action(old);
    assert_eq!(ui.selected, None);
    ui.draw(&mut b);
    let old = painted_row(&ui, 1)?;
    ui.key('4');
    ui.action(old);
    assert!(ui.tab == Tab::Feed && ui.story.is_none());
    Ok(())
}
#[test]
fn removing_a_family_never_expands_its_replacement() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let family = |key: &str| {
        let mut s = sample(2);
        for p in &mut s.procs {
            p.app = Some(crate::identity::AppId {
                key: key.into(),
                label: "Browser".into(),
                ..Default::default()
            })
        }
        Arc::new(s)
    };
    ui.apply(family("a"), false);
    ui.mode(Mode::Apps);
    ui.draw(&mut Canvas::new(640, 360));
    let old = painted_row(&ui, 0)?;
    ui.apply(family("b"), false);
    ui.action(old);
    assert!(ui.notice.contains("family"));
    assert_eq!(ui.rows().len(), 1);
    assert!(!ui.list.rows[0].expanded);
    assert!(ui.input.lost);
    Ok(())
}
#[test]
fn watch_removal_uses_the_painted_key() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.cfg.watch.families = vec!["foo".into(), "bar".into()];
    ui.cfg.watch.pressure = true;
    ui.key('9');
    ui.draw(&mut Canvas::new(640, 360));
    let first = painted_row(&ui, 0)?;
    ui.action(first);
    ui.action(first);
    assert_eq!(ui.cfg.watch.families, ["bar"]);
    Ok(())
}
#[test]
fn companion_cannot_activate_a_hidden_view() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.cfg.watch.families = vec!["kept".into()];
    ui.open(Tab::Watches);
    ui.companion = true;
    ui.key('0');
    ui.activate();
    assert_eq!(ui.cfg.watch.families, ["kept"]);
    assert!(ui.tab == Tab::Watches && !ui.companion);
    ui.companion = true;
    ui.activate();
    assert_eq!(ui.cfg.watch.families, ["kept"]);
    assert!(!ui.companion);
    Ok(())
}

#[test]
fn frozen_menu_cannot_watch_a_new_executable() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let mut s = sample(2);
    let app = |key: &str| {
        Some(crate::identity::AppId {
            key: key.into(),
            label: key.into(),
            ..Default::default()
        })
    };
    s.procs[0].app = app("first");
    ui.apply(Arc::new(s.clone()), false);
    ui.mode(Mode::Processes);
    ui.freeze();
    ui.draw(&mut Canvas::new(640, 360));
    ui.context(false);
    s.procs[0].app = app("second");
    ui.apply(Arc::new(s), false);
    ui.menu_key('y');
    assert!(ui.cfg.watch.families.is_empty());
    ui.key('y');
    assert!(ui.cfg.watch.families.is_empty());
    Ok(())
}
#[test]
fn frozen_snapshot_keeps_order_not_a_live_target() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let mut b = Canvas::new(640, 360);
    ui.mode(Mode::Processes);
    ui.key('a');
    ui.draw(&mut b);
    ui.key(' ');
    ui.draw(&mut b);
    let old = painted_row(&ui, 0)?;
    let first = ui.rows()[0].id;
    let mut s = sample(8);
    s.procs[0].id.start = 900;
    s.procs[3].cpu = Some(240.);
    ui.apply(Arc::new(s), false);
    assert_eq!(ui.sample.procs.len(), 8);
    assert_eq!(ui.rows()[0].id, first);
    ui.action(old);
    assert!(ui.selected.is_none());
    ui.key(' ');
    assert_eq!(ui.rows()[0].id.map(|id| id.pid), Some(4));
    assert!(ui.input.lost);
    ui.activate();
    assert!(ui.selected.is_none());
    Ok(())
}

#[test]
fn past_profile_uses_its_own_observation_and_cannot_watch() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let old = Arc::new(sample(3));
    let mut new = sample(2);
    new.time += 1;
    new.activity.push(Activity::new(
        new.time,
        Some(&old.procs[2]),
        Evidence::LastSeen,
    ));
    ui.trail.push_back(old.clone());
    let live = Arc::new(new);
    ui.trail.push_back(live.clone());
    ui.apply(live, false);
    ui.mode(Mode::Processes);
    ui.key('j');
    ui.activate();
    assert!(ui.replay);
    assert_eq!(ui.selected, Some(old.procs[2].id));
    ui.key('v');
    assert!(ui.cfg.watch.lifetimes.is_empty());
    assert_eq!(ui.speed, 2, "replay speed stays reachable while inspecting");
    ui.live();
    assert_eq!(ui.sample.procs.len(), 2);
    Ok(())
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
    if let Some(n) = first.iter().zip(&b.data).position(|(a, b)| a != b) {
        return Err(format!(
            "frame changed at pixel {} ({}x): {:x} -> {:x}",
            n, b.w, first[n], b.data[n]
        )
        .into());
    }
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

#[test]
fn care_panel_opens_from_the_village_and_lists_actions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Field);
    ui.key('o');
    assert!(
        ui.village.popover,
        "o opens the care popover in the village"
    );
    assert_eq!(ui.tab, Tab::Field, "the village stays on screen");
    let rows = ui.care_rows();
    assert_eq!(rows.len(), 4);
    assert!(rows[0].starts_with("Pet tool"));
    ui.key('o');
    assert!(!ui.village.popover, "o closes it again");
    Ok(())
}

#[test]
fn pet_tool_never_hijacks_inspection_outside_the_village() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.care(Tool::Pet);
    let id = ui.sample.procs[4].id;
    ui.open(Tab::Tree);
    ui.select(id);
    assert_eq!(ui.selected, Some(id), "list inspection keeps working");
    assert!(ui.village.motes.is_empty());
    ui.open(Tab::Field);
    ui.select(id);
    assert!(ui.selected.is_none(), "the village pets instead");
    Ok(())
}

#[test]
fn stationary_routines_do_not_snap_back_to_the_placement_anchor() -> Result<()> {
    let mut mind = crate::behaviour::Mind::settled(3, (120, 300), 0);
    mind.target = Some((200, 320));
    mind.from = (120, 300);
    mind.start = 1_000;
    mind.pace = 60.0;
    mind.until = 2_000;
    let walked = mind.position(9_000, (480, 320));
    assert_eq!(walked, (200, 320), "a finished walk ends on its target");
    mind.target = None;
    mind.from = walked;
    assert_eq!(
        mind.position(9_000, (480, 320)),
        walked,
        "a resting resident keeps its spot instead of jumping home"
    );
    Ok(())
}

#[test]
fn care_follows_the_live_pointer_instead_of_a_stale_aim() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Field);
    ui.village.aim = Some((420, 330));
    ui.cursor = (600, 400);
    ui.drop_treat();
    assert_eq!(ui.village.treats.len(), 1, "notice: {}", ui.notice);
    assert_eq!(
        (ui.village.treats[0].x, ui.village.treats[0].y),
        (600, 400),
        "the treat lands under the pointer, not on an earlier aim"
    );
    ui.cursor = (10, 700);
    assert_eq!(
        ui.world_cursor(),
        Some((420, 330)),
        "off the meadow the last valid point still stands"
    );
    Ok(())
}

#[test]
fn bell_cooldown_and_aim_keep_care_inside_the_village() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Field);
    ui.village.aim = Some((420, 330));
    ui.drop_treat();
    assert_eq!(ui.village.treats.len(), 1, "notice: {}", ui.notice);
    let placed = (ui.village.treats[0].x, ui.village.treats[0].y);
    assert_eq!(placed, (420, 330), "the treat lands where the pointer was");
    ui.ring_bell();
    let first = ui.village.gather.as_ref().map(|(_, at, _)| *at);
    ui.ring_bell();
    let second = ui.village.gather.as_ref().map(|(_, at, _)| *at);
    assert_eq!(
        first, second,
        "a second ring inside the cooldown is ignored"
    );
    ui.replay = true;
    let live = ui.sample.clone();
    ui.apply(live, false);
    assert!(ui.village.treats.is_empty(), "history shows no live props");
    assert!(ui.village.motes.is_empty());
    Ok(())
}

#[test]
fn the_mascot_greets_a_return_and_wakes_without_claiming_state() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Dex);
    ui.left_village = Some(Instant::now() - Duration::from_secs(120));
    ui.open(Tab::Field);
    assert!(!ui.notice.is_empty(), "a return is greeted");
    assert!(ui.left_village.is_none(), "the greeting is not repeated");
    for note in [
        Note::Friend,
        Note::Return,
        Note::Wake,
        Note::Slow,
        Note::Missing,
    ] {
        for key in 0..64u64 {
            let line = mascot_line(key, "guest-7", note);
            assert!(!line.is_empty());
            assert!(!line.contains("{name}") || line.contains("guest-7"));
            for claim in ["%", "MiB", "CPU", "RSS"] {
                assert!(
                    !line.contains(claim),
                    "a line never states a number: {line}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn the_pace_preference_cycles_and_changes_the_budget() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    assert_eq!(
        ui.cfg.pace,
        crate::config::Pace::Balanced,
        "balanced by default"
    );
    let rows = ui.care_rows();
    assert!(!rows.is_empty());
    ui.open(Tab::Preferences);
    let pace = ui
        .preferences()
        .iter()
        .position(|row| row.starts_with("Animation pace"))
        .ok_or("the pace row is listed")?;
    assert!(ui.preferences()[pace].contains("balanced"));
    ui.preference(pace);
    assert_eq!(ui.cfg.pace, crate::config::Pace::Smooth);
    ui.preference(pace);
    assert_eq!(ui.cfg.pace, crate::config::Pace::Eco);
    ui.preference(pace);
    assert_eq!(ui.cfg.pace, crate::config::Pace::Balanced);
    Ok(())
}

#[test]
fn petting_keeps_the_resident_picked_on_press() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let id = ui.sample.procs[0].id;
    ui.open(Tab::Field);
    ui.care(Tool::Pet);
    ui.cursor = (20, 30);
    ui.hits.push(Hit {
        i: 15,
        j: 25,
        w: 12,
        h: 12,
        action: Action::Group(id),
    });
    ui.press();
    ui.hits.clear();
    ui.release();
    assert!(ui.village.pets.contains_key(&crate::behaviour::key(id)));
    Ok(())
}

#[test]
fn care_lives_in_a_popover_and_notices_never_cover_the_header() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Field);
    let mut b = Canvas::new(640, 360);
    ui.key('o');
    assert!(ui.village.popover, "o opens the care popover in place");
    assert_eq!(ui.tab, Tab::Field, "the village stays on screen");
    ui.draw(&mut b);
    let buttons: Vec<_> = ui
        .hits
        .iter()
        .filter(|h| matches!(h.action, Action::Care(_)))
        .map(|h| (h.action, h.j))
        .collect();
    assert_eq!(buttons.len(), 4, "pet, treat, ball and bell");
    assert!(ui.hits.iter().any(|h| h.action == Action::Care(3)));
    assert!(
        buttons.iter().all(|(_, j)| *j > 250),
        "the popover sits above the navigation bar, not over the header"
    );
    let header_before = ui.hits.iter().filter(|h| h.j < 30).count();
    ui.alert("Placed a treat. Residents may nibble it.");
    ui.draw(&mut b);
    let header_after = ui.hits.iter().filter(|h| h.j < 30).count();
    assert_eq!(
        header_before, header_after,
        "a toast adds nothing over the header strip"
    );
    Ok(())
}

#[test]
fn the_popover_is_keyboard_reachable_and_leaves_with_its_tab() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Field);
    ui.village.aim = Some((400, 330));
    ui.key('o');
    assert!(ui.village.popover);
    ui.key('2');
    assert!(
        !ui.village.popover,
        "a number key runs the action and closes it"
    );
    assert_eq!(ui.village.treats.len(), 1, "the treat landed");
    ui.key('o');
    assert!(ui.village.popover);
    ui.escape();
    assert!(!ui.village.popover, "escape closes the popover");
    ui.key('o');
    ui.open(Tab::Tree);
    ui.open(Tab::Field);
    assert!(
        !ui.village.popover,
        "the popover does not follow a tab change"
    );
    Ok(())
}

#[test]
fn nicknames_follow_the_application_family_and_survive_a_restart() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let family = crate::identity::AppId {
        key: "browser".into(),
        label: "Browser".into(),
        evidence: "executable".into(),
        service: None,
        verified: true,
    };
    let mut other = family.clone();
    other.key = "editor".into();
    let mut procs = ui.sample.procs.clone();
    procs[2].app = Some(family.clone());
    procs[3].app = Some(other);
    ui.sample = Arc::new(Sample {
        procs,
        ..(*ui.sample).clone()
    });
    let pid = ui.sample.procs[2].id;
    ui.select(pid);
    ui.naming = Some(pid);
    ui.name_buffer = "Sable".into();
    ui.commit_name();
    assert_eq!(
        ui.cfg.nicknames.get("browser").map(String::as_str),
        Some("Sable")
    );
    assert_eq!(ui.label_of(&ui.sample.procs[2]), "Sable");
    assert_eq!(
        ui.label_of(&ui.sample.procs[3]),
        ui.sample.procs[3].display_name(),
        "a name never follows a different family"
    );
    let stored = ui.cfg.clone();
    assert_eq!(
        stored.nicknames.get("browser").map(String::as_str),
        Some("Sable")
    );
    ui.naming = Some(pid);
    ui.name_buffer = String::new();
    ui.commit_name();
    assert!(
        ui.cfg.nicknames.is_empty(),
        "an empty name restores the family name"
    );
    Ok(())
}

#[test]
fn zen_mode_hides_the_chrome_and_offers_a_way_back() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let mut b = Canvas::new(640, 360);
    ui.draw(&mut b);
    let full = ui.hits.len();
    ui.key('.');
    assert!(ui.zen);
    let mut z = Canvas::new(640, 360);
    ui.draw(&mut z);
    assert!(
        ui.hits.len() < full,
        "zen drops the header and navigation hits"
    );
    let restore = ui
        .hits
        .iter()
        .find(|h| matches!(h.action, Action::Key('.')))
        .ok_or("zen must offer a clickable restore")?;
    assert_eq!((restore.i, restore.j), (6, 360 - 17));
    ui.escape();
    assert!(!ui.zen, "Esc restores the interface");
    Ok(())
}

#[test]
fn a_nickname_never_outgrows_the_config_limit() {
    let mut buffer = String::new();
    Stage::push_name_into(&mut buffer, 'é');
    assert_eq!(buffer.len(), 2);
    for _ in 0..15 {
        Stage::push_name_into(&mut buffer, 'a');
    }
    assert_eq!(buffer.len(), 16, "the cap counts bytes, not characters");
    Stage::push_name_into(&mut buffer, 'b');
    assert_eq!(buffer.len(), 16);
    Stage::push_name_into(&mut buffer, '\u{7}');
    assert!(!buffer.contains('\u{7}'));
    let mut cfg = Config::default();
    cfg.nicknames.insert("browser".into(), buffer);
    assert!(cfg.validate().is_ok(), "a full buffer is always savable");
}

#[test]
fn opening_a_destination_leaves_zen() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.key('.');
    assert!(ui.zen);
    ui.open(Tab::Dex);
    assert!(!ui.zen, "a destination needs the chrome that names it");
    ui.key('.');
    ui.village.popover = false;
    ui.open(Tab::Field);
    ui.key('o');
    assert!(ui.village.popover);
    assert!(!ui.zen, "a panel that takes keys must be visible");
    Ok(())
}

#[test]
fn a_nickname_takes_spaces() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.selected = Some(ui.sample.procs[2].id);
    ui.naming = ui.selected;
    Stage::push_name_into(&mut ui.name_buffer, 'a');
    Stage::push_name_into(&mut ui.name_buffer, ' ');
    Stage::push_name_into(&mut ui.name_buffer, 'b');
    assert_eq!(ui.name_buffer, "a b");
    Ok(())
}

#[test]
fn a_crowd_says_whether_its_members_are_one_application() {
    let mut s = sample(4);
    let app = crate::identity::AppId {
        key: "brave".into(),
        label: "Brave".into(),
        evidence: "executable".into(),
        service: None,
        verified: true,
    };
    s.procs[1].app = Some(app.clone());
    s.procs[2].app = Some(app);
    let index = s
        .procs
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id, i as u32))
        .collect();
    let held = Some(Arc::new(s.clone()));
    let family = vec![s.procs[1].id, s.procs[2].id];
    assert_eq!(
        super::view::crowd_app(&index, &held, &family),
        (Some("Brave".into()), true)
    );
    let mixed = vec![s.procs[1].id, s.procs[3].id];
    assert_eq!(super::view::crowd_app(&index, &held, &mixed), (None, true));
    let unnamed = vec![s.procs[3].id];
    assert_eq!(
        super::view::crowd_app(&index, &held, &unnamed),
        (None, false),
        "a process with no resolved application says so"
    );
}

#[test]
fn every_species_explains_itself() {
    for k in 0..8 {
        let text = super::view::role(k);
        assert!(text.len() > 20, "species {k} needs a real explanation");
        assert!(text.len() < 56, "species {k} must fit one Petdex line");
        assert!(text.ends_with('.'), "species {k} should read as a sentence");
    }
}

#[test]
fn a_tooltip_leads_with_the_name_and_explains_a_crowd() {
    assert_eq!(super::view::single_tip("Brave", 3), "Brave / Nekomata");
    assert_eq!(
        super::view::group_tip(0, 88, None, true),
        "Mochi / 88 processes, several apps"
    );
    assert_eq!(
        super::view::group_tip(0, 88, None, false),
        "Mochi / 88 processes, apps unknown"
    );
    assert_eq!(
        super::view::group_tip(3, 31, Some("Brave"), true),
        "Brave / 31 processes of one app"
    );
    assert!(
        super::view::group_tip(3, 999, Some("A very long application label"), true).len() < 46,
        "a tooltip stays inside the landscape"
    );
}

#[test]
fn a_resident_opened_from_the_list_returns_to_the_list() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Tree);
    let id = ui.sample.procs[3].id;
    ui.select(id);
    assert_eq!(ui.tab, Tab::Field, "the card is drawn over the village");
    ui.escape();
    assert_eq!(ui.tab, Tab::Tree, "escape goes back to where you came from");
    assert_eq!(ui.selected, None);
    ui.select(id);
    ui.escape();
    assert_eq!(ui.tab, Tab::Tree, "and again on the next visit");
    Ok(())
}

#[test]
fn counts_read_as_sentences() {
    assert_eq!(profile::plural(1, "thread", "threads"), "1 thread");
    assert_eq!(profile::plural(7, "thread", "threads"), "7 threads");
    assert_eq!(profile::plural(0, "row", "rows"), "0 rows");
}

#[test]
fn the_frame_budget_reacts_to_sustained_rendering_cost() {
    let mut pace = FramePace::new(32_000, 30);
    assert_eq!(pace.rate, 30);
    pace.observe(16_000, 32_000, 30);
    assert_eq!(pace.rate, 30);
    for _ in 0..48 {
        pace.observe(3_000, 32_000, 30);
    }
    assert!(pace.rate < 20);
    for _ in 0..96 {
        pace.observe(650, 32_000, 30);
    }
    assert_eq!(pace.rate, 30);
    // The same budget on a sixty-frame display reaches sixty frames and stops
    // there, and it never pretends to afford more than the budget allows.
    let mut fast = FramePace::new(48_000, 60);
    for _ in 0..96 {
        fast.observe(650, 48_000, 60);
    }
    assert_eq!(fast.rate, 60);
    for _ in 0..96 {
        fast.observe(1_500, 48_000, 60);
    }
    assert!(fast.rate < 40, "cost above the budget steps the rate down");
}

#[test]
fn watching_a_selected_process_records_its_lifetime() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    let id = ui.sample.procs[4].id;
    ui.select(id);
    ui.key('v');
    let watched = &ui.cfg.watch.lifetimes;
    assert_eq!(watched.len(), 1, "watching a process records one lifetime");
    assert_eq!(watched[0].1.pid, id.pid);
    assert_eq!(watched[0].1.start, id.start);
    ui.key('v');
    assert!(
        ui.cfg.watch.lifetimes.is_empty(),
        "watching again removes it"
    );
    Ok(())
}

#[test]
fn props_scale_with_the_zoom_so_they_read_at_1080p() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Field);
    ui.cursor = (480, 400);
    ui.drop_treat();
    assert_eq!(ui.village.treats.len(), 1, "notice: {}", ui.notice);
    let count = |ui: &mut Stage, zoom: i32| {
        ui.view = (0, 0, zoom, 0, 0);
        let mut b = crate::paint::Canvas::new(960 * zoom, 540 * zoom);
        ui.draw(&mut b);
        b.data.iter().filter(|&&c| c == 0xd94a5a).count()
    };
    let small = count(&mut ui, 1);
    let large = count(&mut ui, 2);
    assert!(
        small >= 20,
        "a treat must be a berry, not a 6 pixel speck: got {small}"
    );
    assert!(
        large >= small,
        "props must not shrink as the field grows: {small} then {large}"
    );
    Ok(())
}

#[test]
fn care_chosen_from_the_popover_lands_on_the_last_aim() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Field);
    let mut b = crate::paint::Canvas::new(960, 540);
    ui.draw(&mut b);
    ui.village.aim = Some((420, 330));
    ui.village.popover = true;
    ui.cursor = (440, 516);
    ui.drop_treat();
    assert_eq!(ui.village.treats.len(), 1, "notice: {}", ui.notice);
    assert_eq!(
        (ui.village.treats[0].x, ui.village.treats[0].y),
        (420, 330),
        "a treat picked from the popover lands where the caretaker aimed, not under the button"
    );
    ui.cursor = (500, 380);
    ui.drop_treat();
    assert_eq!(
        (ui.village.treats[1].x, ui.village.treats[1].y),
        (500, 380),
        "over open meadow the live pointer still wins"
    );
    Ok(())
}

#[test]
fn moving_the_ball_restarts_its_roll_at_the_new_aim() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut ui = scene(tmp.path().into())?;
    ui.open(Tab::Field);
    ui.cursor = (420, 330);
    ui.place_toy();
    assert_eq!(ui.village.toys.len(), 1);
    let id = ui.village.toys[0].id;
    ui.village.toys[0].born = u64::MAX;
    ui.cursor = (500, 380);
    ui.place_toy();
    assert_eq!(ui.village.toys.len(), 1);
    let ball = &ui.village.toys[0];
    assert_eq!((ball.id, ball.x, ball.y), (id, 500, 380));
    assert!(ball.born <= ui.ms());
    Ok(())
}
