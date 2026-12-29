//! User workflows, through real Rustbbo SDK controls with simulated room receipts.
use super::*;
const PANEL: plugins::windows::Opener = EasyBuild::PANEL;

fn five_clicks(items: &[Furni]) -> Client<EasyBuild> {
    let mut c = room(items);
    c.happens(map());
    for f in items {
        let t = f.tile.unwrap();
        preview(&mut c, f, (t.x + 7, t.y), f.height);
    }
    c.command(":ezbuilder");
    c.open(PANEL).pick("Multi-select", "Area");
    assert!(c.click_tile((2, 2)).is_cancelled());
    assert!(c.click_tile((6, 7)).is_cancelled());
    assert_eq!(c.plugin().mover.selected.len(), items.len());
    assert!(c.click_tile((9, 2)).is_cancelled());
    assert_eq!(c.plugin().mover.ghosts.len(), items.len());
    assert!(!c.done().iter().any(|a| a.contains("move_to(")));
    c.open(PANEL).click("Move here");
    assert!(c.question().is_none());
    assert!(c.plugin().mover.running());
    c
}

#[test]
fn ten_complete_five_click_moves_preserve_29_poses() {
    for round in 0..10 {
        let mut scene: Vec<_> = (0..29)
            .map(|id| {
                let mut item = lamp(id + 1, 2 + id % 5, 2 + id / 5, 0.);
                item.direction = if (round + id) % 2 == 0 {
                    Direction::East
                } else {
                    Direction::North
                };
                item
            })
            .collect();
        let mut c = five_clicks(&scene);
        let plan = c.plugin().mover.plan.moves.clone();
        assert_eq!(plan.len(), 29);
        assert!(c.plugin().mover.pending.is_none());
        for step in &plan {
            c.wait(TICK);
            assert!(
                c.did(|| Furniture.move_to(step.id, step.tile, step.direction)),
                "round {round}: {:?}",
                c.done()
            );
            let item = &mut scene[(step.id.number - 1) as usize];
            let t = item.tile.unwrap();
            assert_eq!(step.tile, Tile::from((t.x + 7, t.y)));
            assert_eq!(step.direction, item.direction);
            assert_eq!(step.height, item.height);
            item.tile = Some(step.tile);
            c.when(|| Furniture.with_id(step.id), Some(item.clone()));
            c.when(|| Furniture.all(), scene.clone());
        }
        c.wait(TICK);
        assert!(!c.plugin().mover.running());
        assert_eq!(
            c.done()
                .iter()
                .filter(|v| v.contains("Furniture.move_to("))
                .count(),
            29
        );
        assert!(c.open(PANEL).shows("Moved 29 of 29."));
        assert!(!c.open(PANEL).shows("undo.png"));
    }
}

#[test]
fn recheck_delayed_arrival_without_resending_and_reject_stale_remainder() {
    let mut scene = [lamp(1, 2, 2, 0.), lamp(2, 2, 3, 0.), lamp(3, 2, 4, 0.)];
    let mut c = five_clicks(&scene);
    c.wait(TICK);
    scene[0].tile = Some((9, 2).into());
    c.when(|| Furniture.with_id(scene[0].id), Some(scene[0].clone()));
    c.wait(Duration::from_secs(8));
    assert!(c.open(PANEL).shows("Move paused"));
    assert_eq!(c.plugin().mover.run.as_ref().unwrap().done, 1);
    c.when(|| Furniture.all(), scene.to_vec());
    c.open(PANEL).click("Recheck");
    assert!(c.open(PANEL).shows("won't be repeated"));
    scene[1].tile = Some((9, 3).into());
    c.when(|| Furniture.with_id(scene[1].id), Some(scene[1].clone()));
    let mut changed = scene.clone();
    changed[2].height = 0.25;
    c.when(|| Furniture.all(), changed.to_vec());
    c.open(PANEL).click("Recheck");
    assert!(c.open(PANEL).shows("changed"));
    c.when(|| Furniture.all(), scene.to_vec());
    c.open(PANEL).click("Recheck");
    c.wait(TICK);
    assert!(c.did(|| scene[2].move_to((9, 4))));
    scene[2].tile = Some((9, 4).into());
    c.when(|| Furniture.with_id(scene[2].id), Some(scene[2].clone()));
    c.wait(TICK);
    assert_eq!(
        c.done()
            .iter()
            .filter(|v| v.contains("Furniture.move_to("))
            .count(),
        3
    );
    assert!(c.open(PANEL).shows("Moved 3 of 3."));
}

#[test]
fn park_selection_and_set_two_heights_with_three_controls() {
    let mut items = [lamp(1, 2, 2, 0.5), lamp(2, 2, 3, 1.)];
    let mut c = room(&items);
    c.when(|| Wired.can_edit(), true);
    c.when(
        || Wired.variables(),
        vec![WiredVariable {
            name: "@altitude".into(),
            holder: Holder::Furni,
            has_value: true,
        }],
    );
    start(&mut c);
    for f in &items {
        pick(&mut c, f);
    }
    c.open(PANEL)
        .tab("Presets")
        .click("nav_library")
        .tab("Build tools")
        .click("nav_placing")
        .tab("Build tools")
        .click("nav_move");
    assert_eq!(c.plugin().mover.selected.len(), 2);
    c.open(PANEL)
        .click("Expand tools")
        .click("Set altitude")
        .write("Altitude (Z)", "2.50")
        .click("Apply to selection");
    for f in items.iter_mut().rev() {
        c.wait(TICK);
        assert!(c.did(|| f.set_wired_value("@altitude", 250)));
        f.height = 2.5;
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    }
    c.wait(TICK);
    assert!(c.open(PANEL).shows("2 confirmed"));
}

#[test]
fn preview_300() {
    let items: Vec<_> = (0..300)
        .map(|id| lamp(id + 1, 1 + id % 20, 1 + id / 20, 0.))
        .collect();
    let mut c = room(&items);
    c.change_room(|r| {
        r.width = 64;
        r.length = 64;
    });
    for f in &items {
        let t = f.tile.unwrap();
        preview(&mut c, f, (t.x + 25, t.y), 0.);
    }
    c.command(":ezbuilder");
    c.open(PANEL).pick("Multi-select", "Area");
    c.click_tile((1, 1));
    c.click_tile((20, 15));
    let now = std::time::Instant::now();
    c.click_tile((26, 1));
    let elapsed = now.elapsed();
    assert_eq!(c.plugin().mover.ghosts.len(), 300);
    println!("300 items, selection to ghosts: {elapsed:?}");
    if !cfg!(debug_assertions) {
        assert!(elapsed < Duration::from_millis(100));
    }
}

#[test]
fn raised_29_items_use_one_automatic_spare_and_survive_a_helper_timeout() {
    let mut scene: Vec<_> = (0..29)
        .map(|id| {
            lamp(
                id + 1,
                2 + id % 5,
                2 + id / 5,
                if id % 2 == 0 { 1.25 } else { 0.75 },
            )
        })
        .collect();
    let mut c = five_clicks(&scene);
    let mut h = helper();
    let owned = OwnedFurni {
        id: -2,
        class: h.class.clone(),
        ..Default::default()
    };
    c.when(|| Inventory.furni(), vec![owned.clone()]);
    c.when(|| Room.tiles(), vec![(1, 1).into()]);
    c.wait(TICK);
    assert!(
        c.did(|| Inventory.place_at(-2, (1, 1))),
        "{}",
        c.open(PANEL).story()
    );
    c.when(|| Furniture.with_id(h.id), Some(h.clone()));
    c.when(
        || Furniture.all(),
        scene.iter().cloned().chain([h.clone()]).collect(),
    );
    c.happens(FurniAdded { furni: h.clone() });
    c.happens(FurniGone { furni: owned });
    c.wait(Duration::from_secs(10));
    assert!(
        c.open(PANEL).shows("Move paused"),
        "{}",
        c.open(PANEL).story()
    );
    assert!(c.open(PANEL).shows("Last seen"));
    assert_eq!(c.plugin().mover.selected.len(), 29);
    assert_eq!(c.plugin().mover.run.as_ref().unwrap().done, 0);
    c.open(PANEL).click("Resume");
    c.wait(TICK);
    let steps = c.plugin().mover.plan.moves.clone();
    for step in &steps {
        let f = &mut scene[(step.id.number - 1) as usize];
        assert!(c.did(|| h.move_to(step.tile)), "{}", c.open(PANEL).story());
        h.tile = Some(step.tile);
        c.when(|| Furniture.with_id(h.id), Some(h.clone()));
        c.wait(TICK);
        if !same_level(h.height, step.height) {
            assert!(c.did(|| {
                Outgoing::SetCustomStackingHeight
                    .send((h.id.number, (step.height * 100.).round() as i32))
            }));
        }
        h.height = step.height;
        c.when(|| Furniture.with_id(h.id), Some(h.clone()));
        c.when(|| Room.height(step.tile), Some(h.height));
        c.wait(TICK);
        assert!(c.did(|| f.move_to(step.tile)), "{}", c.open(PANEL).story());
        assert_eq!(f.height, step.height);
        assert_eq!(f.direction, step.direction);
        f.tile = Some(step.tile);
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.when(
            || Furniture.all(),
            scene.iter().cloned().chain([h.clone()]).collect(),
        );
        c.wait(TICK);
    }
    assert!(c.did(|| h.move_to((1, 1))));
    c.when(|| Furniture.with_id(h.id), Some(helper()));
    c.wait(TICK);
    assert!(c.did(|| Furniture.pick_up(h.id)));
    c.when(|| Furniture.with_id(h.id), None);
    c.wait(TICK);
    assert!(
        c.open(PANEL).shows("Moved 29 of 29."),
        "{}",
        c.open(PANEL).story()
    );
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Inventory.place_at("))
            .count(),
        1
    );
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Furniture.pick_up("))
            .count(),
        1
    );
}

#[test]
fn relative_heights_are_local_until_pinned_and_cancelled() {
    let items = [lamp(1, 2, 2, 0.5), lamp(2, 2, 3, 1.)];
    let mut c = room(&items);
    c.when(|| Wired.variables(), vec![]);
    start(&mut c);
    for f in &items {
        pick(&mut c, f);
        let t = f.tile.unwrap();
        preview(&mut c, f, (t.x, t.y), f.height + 0.25);
    }
    c.open(PANEL)
        .click("Expand tools")
        .click("Set altitude")
        .write("Altitude (Z)", "+0.25")
        .click("Preview height");
    let heights: Vec<_> = c
        .plugin()
        .mover
        .plan
        .moves
        .iter()
        .map(|s| s.height)
        .collect();
    assert_eq!(heights, [0.75, 1.25]);
    c.open(PANEL).click("Edit selection");
    assert_eq!(c.plugin().mover.selected.len(), 2);
    assert!(
        !c.done()
            .iter()
            .any(|a| a.contains("move_to(") || a.contains("set_wired_value("))
    );
}

#[test]
fn partial_move_stops_with_current_selection() {
    let mut items = [lamp(1, 2, 2, 0.), lamp(2, 2, 3, 0.)];
    let mut c = five_clicks(&items);
    c.wait(TICK);
    c.open(PANEL).click("Stop moving");
    items[0].tile = Some((9, 2).into());
    c.when(|| Furniture.with_id(items[0].id), Some(items[0].clone()));
    c.when(|| Furniture.all(), items.to_vec());
    c.wait(TICK);
    assert!(!c.open(PANEL).shows("undo.png"));
    assert_eq!(c.plugin().mover.selected.len(), 2);
    assert!(!c.did(|| items[1].move_to((9, 3))));
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| items[0].move_to((2, 2))));
}

// The SDK exposes visual state IDs, not a guaranteed contiguous range.
fn brush_client(f: &Furni, states: Vec<i32>) -> Client<EasyBuild> {
    let mut c = room(std::slice::from_ref(f));
    c.when(|| Wired.can_edit(), true);
    c.when(
        || Wired.variables(),
        vec!["@state", "@altitude"]
            .into_iter()
            .map(|name| WiredVariable {
                name: name.into(),
                holder: Holder::Furni,
                has_value: true,
            })
            .collect(),
    );
    c.when(|| Furniture.states("lamp"), states);
    start(&mut c);
    c.open(PANEL)
        .tab("Build tools")
        .click("nav_placing")
        .toggle("Force state")
        .number("State", 2.)
        .toggle("On click")
        .toggle("On drop");
    c
}

#[test]
fn placing_values_can_be_prepared_before_enabling_the_switches() {
    let f = lamp(43, 2, 2, 0.);
    let mut c = room(std::slice::from_ref(&f));
    c.when(|| Wired.can_edit(), true);
    c.open(PANEL)
        .tab("Build tools")
        .click("nav_placing")
        .number("State", 3)
        .number("Z", 1.25)
        .number("Rotation", 6);
    for label in [
        "Force state",
        "Force altitude",
        "Force rotation",
        "On click",
        "On drop",
    ] {
        assert!(!c.open(PANEL).is_on(label));
    }
    assert!(!c.plugin().tool.wired_states);
    assert!(!c.did(|| Wired.ask_variables()));
    c.open(PANEL).toggle("On click");
    assert!(!c.plugin().tool.captures(&Target::Furni(f.clone())));
    c.open(PANEL)
        .toggle("Force state")
        .toggle("Force altitude")
        .toggle("Force rotation");
    assert_eq!(c.open(PANEL).value("State"), "3");
    assert_eq!(c.open(PANEL).value("Z"), "1.25");
    assert_eq!(c.open(PANEL).value("Rotation"), "6");
    assert!(c.plugin().tool.captures(&Target::Furni(f)));
}

#[test]
fn changing_an_inactive_value_preserves_the_pending_edit() {
    let f = lamp(44, 2, 2, 0.);
    let mut c = brush_client(&f, vec![0, 1, 2]);
    pick(&mut c, &f);
    c.open(PANEL).number("Z", 6.25).number("Rotation", 4);
    c.wait(TICK);
    assert!(c.did(|| f.set_wired_value("@state", 2)));
    assert!(!c.did(|| f.set_wired_value("@altitude", 625)));
    assert!(!c.open(PANEL).is_on("Force rotation"));
}

#[test]
fn brush_ignores_protected_or_negative_state_and_still_applies_height() {
    for (policy, state) in [(0, 0), (-1, 1), (1, -1)] {
        let mut f = lamp(40, 2, 2, 0.);
        f.state = state;
        let mut c = brush_client(&f, vec![0, 1, 2]);
        c.happens(crate::import_tests::object_policy(40, policy));
        c.open(PANEL).toggle("Force altitude").number("Z", 1.25);
        pick(&mut c, &f);
        c.wait(TICK);
        assert!(!c.did(|| f.set_wired_value("@state", 2)));
        assert!(c.did(|| f.set_wired_value("@altitude", 125)));
        f.height = 1.25;
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.wait(TICK);
        let mut w = c.open(PANEL);
        assert!(w.is_on("Force state") && w.is_on("On click") && w.is_on("On drop"));
    }
}

#[test]
fn brush_rechecks_policy_before_sending_the_next_property() {
    let mut f = lamp(43, 2, 2, 0.);
    let mut c = brush_client(&f, vec![0, 1, 2]);
    c.happens(crate::import_tests::object_policy(43, 1));
    c.open(PANEL).toggle("Force altitude").number("Z", 1.25);
    pick(&mut c, &f);
    c.wait(TICK);
    assert!(c.did(|| f.set_wired_value("@altitude", 125)));
    f.height = 1.25;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.happens(crate::import_tests::object_policy(43, 0));
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| f.set_wired_value("@state", 2)));
    assert!(c.open(PANEL).is_on("Force state"));
    assert!(!c.plugin().tool.busy());
}

#[test]
fn batch_state_skips_protected_and_negative_items_and_continues() {
    let protected = lamp(1, 2, 2, 0.);
    let mut negative = lamp(2, 3, 2, 0.);
    negative.state = -1;
    let valid = lamp(3, 4, 2, 0.);
    let items = [protected, negative, valid];
    let mut c = room(&items);
    c.when(|| Wired.can_edit(), true);
    c.when(
        || Wired.variables(),
        vec![WiredVariable {
            name: "@state".into(),
            holder: Holder::Furni,
            has_value: true,
        }],
    );
    start(&mut c);
    c.happens(crate::import_tests::object_policy(1, 0));
    c.happens(crate::import_tests::object_policy(3, 1));
    for f in &items {
        pick(&mut c, f);
    }
    c.open(PANEL)
        .click("Expand tools")
        .click("Set state")
        .write("State number", "2")
        .click("Apply to selection");
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| items[0].set_wired_value("@state", 2)));
    assert!(!c.did(|| items[1].set_wired_value("@state", 2)));
    assert!(c.did(|| items[2].set_wired_value("@state", 2)));
}

#[test]
fn brush_skips_unavailable_state_but_keeps_both_triggers_and_height() {
    let mut f = lamp(40, 2, 2, 0.);
    let mut c = brush_client(&f, vec![0, 1, 3]);
    c.open(PANEL).toggle("Force altitude").number("Z", 1.25);
    pick(&mut c, &f);
    c.wait(TICK);
    assert!(!c.did(|| f.set_wired_value("@state", 2)));
    assert!(c.did(|| f.set_wired_value("@altitude", 125)));
    f.height = 1.25;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.wait(TICK);
    let mut w = c.open(PANEL);
    assert!(!w.is_on("Force state"));
    assert!(w.is_on("Force altitude") && w.is_on("On click") && w.is_on("On drop"));
    assert!(!w.shows("unavailable"));
}

#[test]
fn brush_abandons_an_unconfirmed_state_in_under_one_second() {
    let f = lamp(45, 2, 2, 0.);
    let mut c = brush_client(&f, vec![]);
    assert!(c.plugin().timer.is_stopped());
    pick(&mut c, &f);
    assert!(c.plugin().timer.is_running());
    c.wait(TICK);
    assert!(c.did(|| f.set_wired_value("@state", 2)));
    c.open(PANEL).story();
    c.wait(Duration::from_millis(450));
    assert!(!c.plugin().tool.busy());
    assert!(c.plugin().timer.is_stopped());
    let mut w = c.open(PANEL);
    assert!(w.is_on("On click") && w.is_on("On drop"));
    assert!(!w.is_on("Force state"));
    assert!(!w.shows("No confirmation"));
    assert!(!c.plugin().tool.captures(&Target::Furni(f)));
}

#[test]
fn brush_hover_shows_known_states_even_without_any_switches() {
    let f = lamp(3, 2, 2, 1.25);
    let mut c = room(std::slice::from_ref(&f));
    c.when(|| Wired.can_edit(), true);
    c.when(|| Pointer.target(), Target::Furni(f.clone()));
    c.when(|| Furniture.states("lamp"), vec![0, 2, 4]);
    start(&mut c);
    c.open(PANEL).tab("Build tools").click("nav_placing");
    let panel = c.open(PANEL).story();
    for icon in ["state.png", "z.png", "rotation.png"] {
        assert!(!panel.contains(icon), "{panel}");
    }
    for label in ["Copy state", "Copy height", "Copy rotation", "Copy color"] {
        assert!(panel.contains(label), "{panel}");
    }
    for _ in 0..5 {
        c.open(PANEL).story();
        assert!(c.drawn().iter().any(|m| matches!(&m.drawing,plugins::overlay::Drawing::Text{text,..} if text.contains("State 0 / 4") && text.contains("Z 1.25"))));
        c.wait(TICK);
    }
    assert!(c.done().iter().all(|v| !v.contains("set_wired_value")));
    c.open(PANEL).tab("Build tools").click("nav_move");
    assert!(c.drawn().is_empty());
}

#[test]
fn failed_rotation_continues_to_state_without_disarming_click_or_drop() {
    let mut f = lamp(3, 2, 2, 1.25);
    let mut c = brush_client(&f, vec![0, 1, 2]);
    c.open(PANEL)
        .toggle("Force rotation")
        .number("Rotation", 2.);
    pick(&mut c, &f);
    c.wait(TICK);
    c.open(PANEL).story();
    c.wait(TICK);
    assert!(c.did(|| f.set_wired_value("@state", 2)));
    f.state = 2;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.open(PANEL).story();
    c.wait(TICK);
    let mut w = c.open(PANEL);
    assert!(w.is_on("On click") && w.is_on("On drop") && w.is_on("Force state"));
    assert!(!w.is_on("Force rotation"));
}
