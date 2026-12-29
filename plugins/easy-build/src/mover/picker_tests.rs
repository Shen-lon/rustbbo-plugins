use super::*;
const MAIN: plugins::windows::Opener = EasyBuild::PANEL;

fn free_clicks(c: &mut Client<EasyBuild>, f: &Furni) {
    assert_eq!(c.open(MAIN).value("Multi-select"), "");
    assert!(!c.plugin().mover.capturing());
    assert!(!c.click_tile((5, 6)).is_cancelled());
    assert!(
        !c.happens(Click::new(
            Target::Furni(f.clone()),
            f.tile,
            Held::default()
        ))
        .is_cancelled()
    );
    assert!(
        !c.happens(DoubleClick::new(
            Target::Furni(f.clone()),
            f.tile,
            Held::default()
        ))
        .is_cancelled()
    );
}

#[test]
fn move_pickup_and_save_start_off_and_every_mode_toggles_back_off() {
    let a = lamp(11, 2, 2, 1.);
    let mut c = room(std::slice::from_ref(&a));
    c.command(":ezbuilder");
    for (section, tab) in [
        ("Build tools", "nav_move"),
        ("Build tools", "nav_pickup"),
        ("Presets", "nav_save"),
    ] {
        c.open(MAIN).tab(section).click(tab);
        assert!(c.open(MAIN).shows("Expand tools"));
        assert!(!c.open(MAIN).shows("Filter by height"));
        free_clicks(&mut c, &a);
        for mode in ["Items", "By type", "Stack", "Area"] {
            c.open(MAIN).pick("Multi-select", mode);
            assert!(c.plugin().mover.capturing());
            assert_eq!(c.open(MAIN).value("Multi-select"), mode);
            if mode == "Area" {
                assert!(c.click_tile((1, 1)).is_cancelled());
                assert_eq!(c.open(MAIN).value("Multi-select"), mode);
            }
            c.open(MAIN).pick("Multi-select", mode);
            free_clicks(&mut c, &a);
        }
        assert!(c.plugin().mover.candidates.is_empty());
    }
}

#[test]
fn navigation_remembers_both_pages_and_only_uses_tabs_for_categories() {
    let mut c = room(&[]);
    c.command(":ezbuilder");
    let move_view = c.open(MAIN).story();
    assert_eq!(move_view.matches("tabs \"").count(), 1, "{move_view}");
    assert!(move_view.contains("nav_pickup") && move_view.contains("on_move"));
    c.open(MAIN)
        .click("nav_pickup")
        .tab("Presets")
        .click("nav_library");
    let library = c.open(MAIN).story();
    assert_eq!(library.matches("tabs \"").count(), 1, "{library}");
    assert!(library.contains("nav_save") && library.contains("on_library"));
    c.open(MAIN).tab("Build tools");
    assert!(c.plugin().active_tab == Some("Pick"));
    c.open(MAIN).tab("Presets");
    assert!(c.open(MAIN).shows("Your saves"));
    c.open(MAIN).click("nav_save");
    assert!(c.open(MAIN).shows("Save whole room"));
}

#[test]
fn all_aliases_toggle_the_same_main_window() {
    let mut c = room(&[]);
    for (open, close) in [
        (":ez", ":easybuilder"),
        (":easybuilder", ":ezbuilder"),
        (":ezbuilder", ":ez"),
    ] {
        c.command(open);
        assert!(c.is_open(MAIN));
        assert!(c.open(MAIN).shows("Multi-select"));
        c.command(close);
        assert!(!c.is_open(MAIN));
    }
}

#[test]
fn pickup_hides_floor_and_wall_then_restores_both_before_the_first_request() {
    let floor = lamp(1, 4, 4, 0.);
    let mut wall = lamp(2, 1, 1, 0.);
    wall.id.on_wall = true;
    wall.class.on_wall = true;
    wall.tile = None;
    let mut c = room(&[floor.clone(), wall.clone()]);
    start(&mut c);
    pick(&mut c, &floor);
    c.open(MAIN).click("nav_pickup");
    free_clicks(&mut c, &floor);
    c.open(MAIN).pick("Multi-select", "Items");
    pick(&mut c, &wall);
    assert!(!c.click_tile((9, 9)).is_cancelled());
    assert!(c.plugin().mover.ghosts.is_empty());
    assert!(!c.open(MAIN).shows("Adjust position"));
    c.forget();
    c.open(MAIN).click("Preview pickup");
    assert!(c.did(|| Things::OneFurni(floor.id).hide()));
    assert!(c.did(|| Things::OneFurni(wall.id).hide()));
    assert!(!c.plugin().mover.has_tray());
    assert!(c.plugin().timer.is_stopped());
    assert!(c.open(MAIN).shows("2 items selected"));
    assert!(c.open(MAIN).shows("Includes 1 wall item"));
    c.forget();
    c.open(MAIN).click("Back to selection");
    assert!(c.did(|| Scenery.clean_all()));
    assert!(c.did(|| Things::OneFurni(floor.id).paint(&SELECTED)));
    assert!(c.did(|| Things::OneFurni(wall.id).paint(&SELECTED)));
    assert!(!c.did(|| floor.pick_up()) && !c.did(|| wall.pick_up()));
    c.open(MAIN).click("nav_move");
    assert!(c.open(MAIN).shows("Adjust floor position"));
    c.open(MAIN).click("nav_pickup").click("Preview pickup");
    c.wait(TICK);
    assert!(!c.did(|| floor.pick_up()));
    assert!(!c.did(|| wall.pick_up()));
    c.forget();
    c.open(MAIN).click("Confirm pickup");
    assert!(c.did(|| Scenery.clean_all()));
    assert!(!c.did(|| floor.pick_up()) && !c.did(|| wall.pick_up()));
    assert!(c.plugin().mover.paints.is_empty());
    c.wait(TICK);
    assert!(c.did(|| floor.pick_up()));
    assert!(!c.did(|| wall.pick_up()));
    c.when(|| Furniture.with_id(floor.id), None);
    c.wait(TICK);
    assert!(c.did(|| wall.pick_up()));
}

#[test]
fn group_admin_returns_club_items_with_a_different_owner_one_at_a_time() {
    let mut floor = lamp(i32::MAX - 80, 4, 4, 1.);
    floor.owner_id = 100;
    let mut wall = lamp(i32::MAX - 90, 1, 1, 0.);
    wall.id.on_wall = true;
    wall.class.on_wall = true;
    wall.tile = None;
    wall.owner_id = 0;
    let mut c = room(&[floor.clone(), wall.clone()]);
    c.change_room(|r| r.rights = RoomRights::Admin);
    c.open(MAIN)
        .tab("Build tools")
        .click("nav_pickup")
        .pick("Multi-select", "Items");
    pick(&mut c, &floor);
    pick(&mut c, &wall);
    c.open(MAIN).click("Preview pickup");
    assert!(!c.did(|| floor.pick_up()));
    c.open(MAIN).click("Confirm pickup");
    assert!(c.plugin().mover.running(), "{}", c.open(MAIN).story());
    c.wait(TICK);
    assert!(c.did(|| floor.pick_up()));
    assert!(!c.did(|| wall.pick_up()));
    c.when(|| Furniture.with_id(floor.id), None);
    c.happens(FurniRemoved { furni: floor });
    c.wait(TICK);
    assert!(c.did(|| wall.pick_up()));
    c.when(|| Furniture.with_id(wall.id), None);
    c.happens(FurniRemoved { furni: wall });
    c.wait(TICK);
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Furniture.pick_up("))
            .count(),
        2
    );
    assert!(!c.plugin().mover.running());
    assert!(c.open(MAIN).shows("2 confirmed"));
}

#[test]
fn pickup_checks_the_entire_selection_and_explains_blocked_items() {
    for (rights, id, reason) in [
        (RoomRights::Member, i32::MAX - 42, "group admin"),
        (RoomRights::Rights, i32::MAX - 42, "group admin"),
        (RoomRights::Admin, 33, "another player's furniture"),
    ] {
        let mine = lamp(1, 3, 4, 1.);
        let mut other = lamp(id, 4, 4, 0.);
        other.owner_id = 100;
        let mut c = room(&[mine.clone(), other.clone()]);
        c.change_room(|r| r.rights = rights);
        start(&mut c);
        pick(&mut c, &mine);
        pick(&mut c, &other);
        c.open(MAIN)
            .click("nav_pickup")
            .click("Preview pickup")
            .click("Confirm pickup");
        c.wait(TICK);
        let panel = c.open(MAIN).story();
        assert!(
            panel.contains(reason) && panel.contains("Preview pickup"),
            "{panel}"
        );
        assert!(!c.did(|| mine.pick_up()) && !c.did(|| other.pick_up()));
        assert!(!c.plugin().mover.running());
    }
}

#[test]
fn losing_group_admin_rights_stops_before_the_next_club_pickup() {
    let mut first = lamp(i32::MAX - 21, 3, 4, 1.);
    first.owner_id = 100;
    let mut next = lamp(i32::MAX - 22, 4, 4, 0.);
    next.owner_id = 100;
    let mut c = room(&[first.clone(), next.clone()]);
    c.change_room(|r| r.rights = RoomRights::Admin);
    start(&mut c);
    pick(&mut c, &first);
    pick(&mut c, &next);
    c.open(MAIN)
        .click("nav_pickup")
        .click("Preview pickup")
        .click("Confirm pickup");
    c.wait(TICK);
    assert!(c.did(|| first.pick_up()));
    c.change_room(|r| r.rights = RoomRights::Member);
    c.when(|| Furniture.with_id(first.id), None);
    c.wait(TICK);
    assert!(!c.did(|| next.pick_up()));
    assert!(c.open(MAIN).shows("Stopped after 1 of 2"));
    assert!(!c.plugin().mover.running());
}

#[test]
fn pickup_continues_when_the_next_item_switches_state() {
    let items: Vec<_> = (1..=13).map(|id| lamp(id, id, 3, 0.)).collect();
    let mut c = room(&items);
    start(&mut c);
    for f in &items {
        pick(&mut c, f);
    }
    c.open(MAIN)
        .click("nav_pickup")
        .click("Preview pickup")
        .click("Confirm pickup");
    c.wait(TICK);
    for (i, f) in items.iter().enumerate() {
        assert!(c.did(|| f.pick_up()), "pickup {}", i + 1);
        if let Some(next) = items.get(i + 1) {
            let mut changed = next.clone();
            changed.state += 1;
            c.when(|| Furniture.with_id(next.id), Some(changed));
            assert!(!c.did(|| next.pick_up()));
        }
        c.when(|| Furniture.with_id(f.id), None);
        c.wait(TICK);
    }
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Furniture.pick_up("))
            .count(),
        13
    );
    assert!(!c.plugin().mover.running());
}

#[test]
fn pickup_still_rejects_other_changes_alongside_a_state_change() {
    let f = lamp(1, 4, 4, 0.);
    for change in 0..7 {
        let mut c = room(std::slice::from_ref(&f));
        start(&mut c);
        pick(&mut c, &f);
        c.open(MAIN)
            .click("nav_pickup")
            .click("Preview pickup")
            .click("Confirm pickup");
        let mut changed = f.clone();
        changed.state = 1;
        match change {
            0 => changed.owner_id += 1,
            1 => changed.id = 2.into(),
            2 => changed.tile = Some((5, 4).into()),
            3 => changed.direction = Direction::West,
            4 => changed.height += 0.01,
            5 => changed.class.code = "stool".into(),
            _ => {}
        }
        c.when(|| Furniture.with_id(f.id), (change != 6).then_some(changed));
        c.wait(TICK);
        assert!(!c.done().iter().any(|s| s.contains("Furniture.pick_up(")));
        assert!(c.plugin().mover.message.contains("A selected item changed"));
    }
}

#[test]
fn pickup_preview_exits_restore_visibility_without_collecting() {
    let a = lamp(1, 4, 4, 0.);
    let other = lamp(2, 5, 4, 0.);
    for exit in [
        "Escape", "Move", "Library", "Settings", "Close", "Stop", "Leave",
    ] {
        let mut c = room(&[a.clone(), other.clone()]);
        start(&mut c);
        pick(&mut c, &a);
        c.open(MAIN).click("nav_pickup").click("Preview pickup");
        assert!(c.did(|| Things::OneFurni(a.id).hide()));
        assert!(!c.did(|| Things::OneFurni(other.id).hide()));
        assert!(!c.did(|| Things::Furni.hide()));
        c.forget();
        c.open(MAIN);
        assert!(!c.did(|| Things::OneFurni(a.id).hide()));
        match exit {
            "Escape" => {
                c.press(Key::Escape);
            }
            "Move" => {
                c.open(MAIN).click("nav_move");
            }
            "Library" => {
                c.open(MAIN).tab("Presets").click("nav_library");
            }
            "Settings" => {
                c.open(MAIN).click("Settings").click("Done");
            }
            "Close" => {
                c.close(MAIN);
                c.wait(Duration::from_secs(3));
            }
            "Stop" => {
                c.command(":abort");
            }
            "Leave" => {
                c.happens(RoomLeft { id: 1 });
            }
            _ => unreachable!(),
        }
        assert!(c.did(|| Scenery.clean_all()), "{exit}");
        assert!(!c.plugin().mover.previewing_pickup(), "{exit}");
        assert!(!c.plugin().mover.running(), "{exit}");
        assert!(!c.did(|| a.pick_up()), "{exit}");
        if matches!(exit, "Escape" | "Move" | "Settings") {
            assert!(c.plugin().mover.selected.contains_key(&a.id), "{exit}");
            assert!(c.did(|| Things::OneFurni(a.id).paint(&SELECTED)), "{exit}");
        }
    }
}

#[test]
fn pickup_preview_stops_if_one_selected_item_moves_or_disappears() {
    let a = lamp(1, 4, 4, 0.);
    let b = lamp(2, 6, 4, 0.);
    for removed in [false, true] {
        let mut c = room(&[a.clone(), b.clone()]);
        start(&mut c);
        pick(&mut c, &a);
        pick(&mut c, &b);
        c.open(MAIN).click("nav_pickup").click("Preview pickup");
        c.forget();
        if removed {
            c.happens(FurniRemoved { furni: b.clone() });
            assert_eq!(c.plugin().mover.selected.len(), 1);
        } else {
            let mut moved = b.clone();
            moved.tile = Some((4, 5).into());
            c.happens(FurniMoved {
                furni: moved,
                from: b.tile,
            });
        }
        assert!(c.did(|| Scenery.clean_all()));
        assert!(c.open(MAIN).shows("Preview pickup"));
        assert!(!c.open(MAIN).shows("Confirm pickup"));
        assert!(c.did(|| Things::OneFurni(a.id).paint(&SELECTED)));
        assert!(!c.did(|| a.pick_up()) && !c.did(|| b.pick_up()));
    }
}

#[test]
fn preview_covers_large_whole_room_and_keeps_filtered_items_visible() {
    let furniture: Vec<_> = (1..=2001).map(|id| lamp(id, 4, 4, 0.)).collect();
    let mut c = room(&[]);
    let mut mover = Mover {
        tool: Tool::Pick,
        selected: sel(&furniture),
        mode: Mode::Ready,
        ..Default::default()
    };
    let omitted = lamp(2010, 6, 6, 0.);
    let mut all = furniture.clone();
    all.push(omitted.clone());
    c.when(|| Furniture.all(), all);
    mover.preview_pickup();
    assert!(c.did(|| Things::Furni.hide()));
    assert!(c.did(|| Things::OneFurni(omitted.id).show()));
    c.forget();
    mover.pickup_room_changed(2020.into(), true);
    assert!(c.did(|| Scenery.clean_all()));
    assert!(!mover.previewing_pickup());
    assert_eq!(mover.selected.len(), 2001);
    assert!(!mover.running());
}

#[test]
fn pickup_survives_settings_and_room_change_without_retaining_a_selection() {
    let f = lamp(1, 4, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    c.command(":ezbuilder");
    c.open(MAIN)
        .click("nav_pickup")
        .pick("Multi-select", "Area");
    c.click_tile((3, 3));
    c.click_tile((5, 5));
    free_clicks(&mut c, &f);
    c.open(MAIN).click("Settings").click("Done");
    assert!(c.open(MAIN).shows("Preview pickup"));
    c.happens(RoomLeft { id: 1 });
    c.change_room(|r| r.id = 2);
    assert!(!c.open(MAIN).shows("Preview pickup"));
    c.open(MAIN).pick("Multi-select", "Items");
    pick(&mut c, &f);
    assert!(c.open(MAIN).shows("Preview pickup"));
    assert!(!c.click_tile((7, 7)).is_cancelled());
    c.open(EasyBuild::PANEL).tab("Presets").click("nav_save");
    assert!(c.open(MAIN).shows("Save selection"));
    c.open(MAIN).tab("Build tools");
    assert!(c.open(MAIN).shows("Preview pickup"));
    assert!(!c.did(|| f.pick_up()));
}

#[test]
fn switching_modes_cancels_the_corner_and_off_keeps_every_pick() {
    let f = lamp(10, 4, 4, 2.);
    let mut c = room(std::slice::from_ref(&f));
    c.command(":ezbuilder");
    c.open(MAIN).pick("Multi-select", "Items");
    pick(&mut c, &f);
    c.open(MAIN).pick("Multi-select", "Area");
    c.click_tile((1, 1));
    c.open(MAIN).pick("Multi-select", "Stack");
    assert_eq!(c.open(MAIN).value("Multi-select"), "Stack");
    c.open(MAIN).pick("Multi-select", "Area");
    assert_eq!(c.plugin().mover.mode, Mode::Area(None));
    c.open(MAIN).pick("Multi-select", "Area");
    free_clicks(&mut c, &f);
    assert_eq!(c.plugin().mover.paints[&f.id], SELECTED);
    assert!(c.open(MAIN).shows("Adjust position"));
    c.open(MAIN)
        .pick("Multi-select", "Items")
        .tab("Presets")
        .click("nav_save");
    free_clicks(&mut c, &f);
    assert!(c.open(MAIN).shows("Save selection"));
    c.open(MAIN)
        .pick("Multi-select", "By type")
        .tab("Build tools")
        .click("nav_move");
    free_clicks(&mut c, &f);
    assert_eq!(c.plugin().mover.selected[&f.id], f);
    assert!(c.plugin().mover.ghosts.is_empty());
}

#[test]
fn completed_area_can_release_the_floor_click_without_losing_its_bounds() {
    let f = lamp(12, 3, 3, 1.);
    let mut c = room(std::slice::from_ref(&f));
    c.command(":ezbuilder");
    c.open(MAIN).pick("Multi-select", "Area");
    c.click_tile((2, 2));
    c.click_tile((4, 4));
    assert_eq!(c.open(MAIN).value("Multi-select"), "Area");
    c.open(MAIN).click("Expand tools");
    assert!(c.open(MAIN).shows("Click Area again to stop picking."));
    c.open(MAIN).pick("Multi-select", "Area");
    free_clicks(&mut c, &f);
    c.open(MAIN).tab("Presets").click("nav_save");
    free_clicks(&mut c, &f);
    let mover = &c.plugin().mover;
    assert_eq!(mover.selected[&f.id], f);
    assert_eq!(
        mover.rectangle.unwrap().label(),
        "3 × 3 tiles   (2, 2) to (4, 4)"
    );
}

#[test]
fn compact_view_retains_the_selection_and_never_arms_a_picker() {
    let f = lamp(10, 4, 4, 2.);
    let mut c = room(std::slice::from_ref(&f));
    c.command(":ezbuilder");
    c.open(MAIN)
        .click("Expand tools")
        .click("Whole room")
        .click("Compact view");
    assert!(c.open(MAIN).shows("Adjust position"));
    assert!(!c.open(MAIN).shows("Filter by class"));
    free_clicks(&mut c, &f);
    c.open(MAIN).tab("Presets").click("nav_save");
    assert!(c.open(MAIN).shows("Save selection"));
    c.open(MAIN).click("Expand tools");
    assert!(c.open(MAIN).shows("Filter by height"));
    assert_eq!(c.plugin().mover.selected.len(), 1);
}

#[test]
fn native_selection_bar_pages_and_edits_only_the_selection() {
    let items: Vec<_> = (1..=10).map(|id| lamp(id, id, 1, 1.25)).collect();
    let mut c = room(&items);
    let tray = EasyBuild::SELECTED_ITEMS;
    c.command(":ezbuilder");
    c.open(MAIN).story();
    assert!(!c.plugin().show_selection_bar());
    c.open(MAIN).click("Expand tools").click("Whole room");
    assert!(c.plugin().show_selection_bar());
    assert_eq!(c.open(tray).value("1"), "1");
    assert_eq!(c.open(tray).value("8"), "8");
    c.open(tray).click(">");
    assert_eq!(c.open(tray).value("1"), "9");
    assert!(c.open(tray).slot(8).picture.is_none());
    c.open(tray).click_slot(1);
    assert!(c.open(tray).shows("ID 9"), "{}", c.open(tray).story());
    assert!(c.open(tray).slot(1).is_active);
    c.open(tray).click("Deselect");
    assert_eq!(c.plugin().mover.selected.len(), 9);
    assert!(!c.plugin().mover.candidates.contains_key(&items[8].id));
    c.open(tray).click("<").click_slot(3).click("Keep only");
    assert_eq!(c.plugin().mover.selected, sel(&items[2..3]));
    c.open(MAIN).tab("Presets").click("nav_save");
    assert!(c.plugin().show_selection_bar());
    c.open(MAIN)
        .click("Settings")
        .toggle("Selection bar")
        .click("Done");
    assert!(!c.plugin().show_selection_bar());
    c.open(MAIN)
        .click("Settings")
        .toggle("Selection bar")
        .click("Done");
    c.open(MAIN).tab("Presets").click("nav_library");
    assert!(!c.plugin().show_selection_bar());
    assert!(
        !c.done()
            .iter()
            .any(|a| a.contains("move_to(") || a.contains("pick_up("))
    );
}

#[test]
fn timed_out_pickup_can_recheck_then_skip_without_resending() {
    let a = lamp(1, 2, 3, 1.);
    let b = lamp(2, 3, 3, 0.);
    let mut c = room(&[a.clone(), b.clone()]);
    start(&mut c);
    pick(&mut c, &a);
    pick(&mut c, &b);
    c.open(MAIN)
        .click("nav_pickup")
        .click("Preview pickup")
        .click("Confirm pickup");
    c.wait(Duration::from_secs(10));
    assert!(c.open(MAIN).shows("Recheck"));
    assert!(!c.plugin().mover.needs_steps());
    c.open(MAIN).click("Recheck");
    c.wait(Duration::from_secs(10));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Furniture.pick_up("))
            .count(),
        1
    );
    c.open(MAIN).click("Skip");
    c.wait(TICK);
    assert!(c.did(|| b.pick_up()));
    c.when(|| Furniture.with_id(b.id), None);
    c.wait(TICK);
    assert!(c.open(MAIN).shows("1 confirmed, 1 skipped"));
}

#[test]
fn opacity_returns_on_abort_and_can_be_switched_off() {
    let f = lamp(1, 2, 3, 1.);
    let mut c = room(std::slice::from_ref(&f));
    start(&mut c);
    c.open(MAIN)
        .click("nav_pickup")
        .pick("Multi-select", "Area");
    c.when(|| Pointer.target(), Target::Tile((2, 3).into()));
    c.wait(Duration::from_millis(100));
    assert!(c.plugin().dimmed);
    c.command(":abort");
    assert!(c.plugin().fade_timer.is_stopped());
    assert!(!c.plugin().dimmed);
    c.open(MAIN)
        .click("Settings")
        .toggle("Fade windows while picking")
        .click("Done");
    c.open(MAIN).pick("Multi-select", "Area");
    c.wait(Duration::from_millis(100));
    assert!(!c.plugin().dimmed);
    assert!(c.plugin().fade_timer.is_stopped());
}
