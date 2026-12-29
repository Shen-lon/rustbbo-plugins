use super::*;
const FOUR: &str = "tile_stackmagic4x4";
const TWO: &str = "tile_stackmagic2";
const RECT: &str = "tile_stackmagic1";
const ONE: &str = "tile_stackmagic";
const PANEL: plugins::windows::Opener = EasyBuild::PANEL;
const SECOND: Duration = Duration::from_secs(1);

fn paste(c: &mut Client<EasyBuild>, at: (i32, i32)) {
    pin_paste(c, at);
    c.open(PANEL).click("Paste here");
    c.wait(SECOND);
}

fn pin_paste(c: &mut Client<EasyBuild>, at: (i32, i32)) {
    c.open(PANEL)
        .click("Settings")
        .pick("Stacking", "Drop a spare")
        .pick("Stack tile size", "4 × 4")
        .click("Done");
    c.when(
        || Room.tiles(),
        (1..=4)
            .flat_map(|x| (1..=4).map(move |y| Tile { x, y }))
            .collect(),
    );
    load(c);
    c.click_tile(at);
    c.wait(SECOND);
}

#[test]
fn missing_spare_resumes_the_same_item_before_and_after_the_drop() {
    for already_sent in [false, true] {
        let mut p = lamp();
        p["furni"][0]["location"]["z"] = json!(1.);
        let mut c = room(p.clone(), &["lamp", FOUR]);
        c.change_room(|r| {
            r.width = 16;
            r.length = 16;
        });
        mock_preview(&mut c, &p, (7, 7), 0.);
        paste(&mut c, (7, 7));
        placed(&mut c, owned(-2, FOUR), 81, (1, 1));
        c.wait(SECOND);
        assert!(
            c.did(|| Furniture.move_to(81.into(), (7, 7), Direction::North)),
            "{:?}",
            c.done()
        );
        let tile = |id: i32, height: f32| Furni {
            id: id.into(),
            owner_id: 42,
            tile: Some((7, 7).into()),
            class: owned(-2, FOUR).class,
            height,
            ..Default::default()
        };
        if already_sent {
            c.when(|| Furniture.with_id(81.into()), Some(tile(81, 1.)));
            c.wait(SECOND);
        }
        assert_eq!(c.did(|| Inventory.place_at(-1, (7, 7))), already_sent);
        c.when(|| Furniture.with_id(81.into()), None);
        c.happens(FurniRemoved {
            furni: tile(81, 1.),
        });
        c.when(|| Inventory.furni(), vec![owned(-9, FOUR)]);
        c.happens(FurniArrived {
            furni: owned(-9, FOUR),
        });
        c.wait(SECOND);
        assert!(c.did(|| Inventory.place_at(-9, (1, 1))), "{:?}", c.done());
        let lamp = Furni {
            id: 91.into(),
            owner_id: 42,
            class: owned(-1, "lamp").class,
            tile: Some((7, 7).into()),
            height: 1.,
            ..Default::default()
        };
        if already_sent {
            placed(&mut c, owned(-1, "lamp"), 91, (7, 7));
            c.when(|| Furniture.with_id(91.into()), Some(lamp.clone()));
        }
        c.wait(SECOND);
        assert!(!c.did(|| Furniture.pick_up(81.into())));
        placed(&mut c, owned(-9, FOUR), 82, (1, 1));
        c.wait(SECOND);
        if !already_sent {
            assert!(
                c.did(|| Furniture.move_to(82.into(), (7, 7), Direction::North)),
                "{:?}",
                c.done()
            );
            c.when(|| Furniture.with_id(82.into()), Some(tile(82, 0.)));
            c.wait(SECOND);
            assert!(c.did(|| Outgoing::SetCustomStackingHeight.send((82i32, 100i32))));
            c.when(|| Furniture.with_id(82.into()), Some(tile(82, 1.)));
            c.wait(SECOND);
            assert!(c.did(|| Inventory.place_at(-1, (7, 7))));
            placed(&mut c, owned(-1, "lamp"), 91, (7, 7));
            c.when(|| Furniture.with_id(91.into()), Some(lamp));
            c.wait(SECOND);
        }
        assert_eq!(
            c.done()
                .iter()
                .filter(|a| a.contains("Inventory.place_at"))
                .count(),
            3,
            "{:?}",
            c.done()
        );
        assert!(c.did(|| Furniture.pick_up(82.into())), "{:?}", c.done());
        c.when(|| Furniture.with_id(82.into()), None);
        c.wait(SECOND);
        assert!(c.open(PANEL).shows("Paste complete"));
    }
}

#[test]
fn narrow_paste_uses_largest_level_helper_and_rotates_the_rectangle() {
    for (w, h, id, code, dir) in [
        (2, 2, -3, TWO, Direction::North),
        (2, 1, -4, RECT, Direction::North),
        (1, 2, -4, RECT, Direction::East),
        (1, 1, -5, ONE, Direction::North),
    ] {
        let mut p = lamp();
        p["furni"][0]["location"]["z"] = json!(1.0);
        let mut c = room(p.clone(), &["lamp", FOUR, TWO, RECT, ONE]);
        mock_preview(&mut c, &p, (7, 7), 0.);
        for x in 6..=9 {
            for y in 6..=9 {
                if !(7..7 + w).contains(&x) || !(7..7 + h).contains(&y) {
                    c.when(
                        || Room.floor_height((x, y)),
                        if x == 6 { Some(2.) } else { None },
                    );
                }
            }
        }
        paste(&mut c, (7, 7));
        assert!(
            c.did(|| Inventory.place_at(id, (1, 1))),
            "{w} {h} {:?}",
            c.done()
        );
        assert!(!c.did(|| Inventory.place_at(-2, (1, 1))));
        placed(&mut c, owned(id, code), 81, (1, 1));
        c.wait(SECOND);
        assert!(
            c.did(|| Furniture.move_to(81.into(), (7, 7), dir)),
            "{w} {h} {:?}",
            c.done()
        );
        assert!(!c.did(|| Inventory.place_at(-1, (7, 7))));
        assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
    }
}

#[test]
fn saved_stack_ui_previews_a_rotated_tile_with_a_separate_spare() {
    let mut save = lamp();
    save["furni"][0]["className"] = json!(RECT);
    save["furni"][0]["rotation"] = json!(2);
    save["furni"][0]["location"]["z"] = json!(1.20);
    let mut c = room(save.clone(), &[RECT, FOUR]);
    c.open(PANEL)
        .click("Settings")
        .pick("Stacking", "Drop a spare")
        .pick("Stack tile size", "4 × 4")
        .click("Done");
    mock_preview(&mut c, &save, (1, 6), 0.);
    load(&mut c);
    c.open(PANEL).click("Advanced information");
    let story = c.open(PANEL).story();
    assert!(story.contains("includes stack tile"), "{story}");
    assert!(c.click_tile((1, 6)).is_cancelled());
    c.wait(SECOND);
    assert!(c.open(PANEL).shows("Paste here"));
    assert!(!c.done().iter().any(|a| a.contains("place_at")));
}

#[test]
fn queue_tile_ui_keeps_the_stacker_for_raised_variants() {
    for variant in 0..=9 {
        let code = format!("queue_tile1*{variant}");
        let mut save = lamp();
        save["furni"][0]["className"] = json!(code);
        save["furni"][0]["location"]["z"] = json!(0.25);
        let mut c = room(save.clone(), &[&code, FOUR]);
        c.open(PANEL)
            .click("Settings")
            .pick("Stacking", "Drop a spare")
            .pick("Stack tile size", "4 × 4")
            .click("Done");
        mock_preview(&mut c, &save, (2, 6), 0.);
        load(&mut c);
        c.open(PANEL).click("Advanced information");
        let story = c.open(PANEL).story();
        assert!(story.contains("includes stack tile"), "{code}: {story}");
        assert!(c.click_tile((2, 6)).is_cancelled());
        c.wait(SECOND);
        assert!(c.open(PANEL).shows("Paste here"), "{code}");
    }
}

#[test]
fn unstackable_state_is_confirmed_in_place_before_spare_and_normal_items() {
    let save = json!({"furni":[
        {"id":1,"className":"lamp","location":{"x":0,"y":0,"z":0}},
        {"id":2,"className":"hc_rllr","location":{"x":0,"y":0,"z":0},"state":"1"}
    ]});
    let mut c = room(save.clone(), &["lamp", "hc_rllr", FOUR]);
    mock_preview(&mut c, &save, (7, 7), 0.);
    paste(&mut c, (7, 7));
    assert!(c.did(|| Inventory.place_at(-2, (7, 7))), "{:?}", c.done());
    assert!(!c.did(|| Inventory.place_at(-3, (1, 1))));
    let item = owned(-2, "hc_rllr");
    placed(&mut c, item.clone(), 91, (7, 7));
    c.wait(SECOND);
    assert!(c.did(|| Furniture.use_it(91.into())), "{:?}", c.done());
    assert!(!c.did(|| Inventory.place_at(-1, (7, 7))));
    assert!(!c.did(|| Inventory.place_at(-3, (1, 1))));
    let roller = Furni {
        id: 91.into(),
        tile: Some((7, 7).into()),
        owner_id: 42,
        class: item.class,
        state: 1,
        ..Default::default()
    };
    c.when(|| Furniture.with_id(roller.id), Some(roller.clone()));
    c.when(|| Furniture.all(), vec![roller]);
    c.wait(SECOND);
    assert!(c.did(|| Inventory.place_at(-3, (1, 1))), "{:?}", c.done());
    assert!(!c.done().iter().any(|a| a.contains("Furniture.move_to")));
    placed(&mut c, owned(-3, FOUR), 82, (1, 1));
    c.wait(SECOND);
    assert!(
        c.did(|| Furniture.move_to(82.into(), (6, 7), Direction::North))
            || c.did(|| Furniture.move_to(82.into(), (7, 6), Direction::North)),
        "{:?}",
        c.done()
    );
    assert_eq!(
        c.done().iter().filter(|a| a.contains("place_at")).count(),
        2
    );
}

#[test]
fn only_floor_items_never_drop_a_spare_and_blocked_footprints_can_retry() {
    let save = json!({"furni":[{"id":1,"className":"hc_rllr","location":{"x":0,"y":0,"z":0},"rotation":2}]});
    let mut c = room(save.clone(), &["hc_rllr", FOUR]);
    mock_preview(&mut c, &save, (7, 7), 0.);
    let mut item = owned(-1, "hc_rllr");
    item.class.width = 2;
    c.when(|| Inventory.furni(), vec![item, owned(-2, FOUR)]);
    let other = Furni {
        id: 90.into(),
        tile: Some((7, 8).into()),
        ..Default::default()
    };
    pin_paste(&mut c, (7, 7));
    assert!(!c.plugin().can_nudge(true));
    // The occupied square is under the far end of the rotated roller.
    c.when(|| Furniture.all(), vec![other.clone()]);
    c.happens(FurniAdded {
        furni: other.clone(),
    });
    c.wait(SECOND);
    let red = cyan(78)
        .tint(Color::rgb(255, 100, 100))
        .outline(Color::rgb(243, 67, 62));
    let roller = Ghost::new("hc_rllr", (7, 7))
        .direction(Direction::East)
        .height(0.);
    assert!(changed(&c, 1000, &roller, red));
    assert!(c.open(PANEL).shows("Red items need empty floor"));
    assert!(!c.open(PANEL).shows("Paste here"));
    c.when(|| Furniture.all(), vec![]);
    c.happens(FurniRemoved {
        furni: other.clone(),
    });
    c.wait(SECOND);
    assert!(changed(&c, 1000, &roller, cyan(78)));
    c.open(PANEL).click("Paste here");
    // A second obstruction after confirmation still has a safe retry.
    c.when(|| Furniture.all(), vec![other.clone()]);
    c.happens(FurniAdded {
        furni: other.clone(),
    });
    c.wait(SECOND);
    assert!(c.open(PANEL).shows("Clear the floor"), "{:?}", c.done());
    assert!(!c.did(|| Outgoing::PlaceObject.send("-1 7 7 2".to_string())));
    c.when(|| Furniture.all(), vec![]);
    c.happens(FurniRemoved { furni: other });
    c.open(PANEL).click("Retry");
    c.wait(SECOND);
    assert!(c.did(|| Outgoing::PlaceObject.send("-1 7 7 2".to_string())));
    assert!(!c.did(|| Inventory.place_at(-2, (1, 1))));
}

#[test]
fn raising_a_mixed_paste_keeps_roller_at_its_level_in_preview_and_on_drop() {
    let save = json!({"furni":[
        {"id":1,"className":"hc_rllr","location":{"x":0,"y":0,"z":0}},
        {"id":2,"className":"lamp","location":{"x":1,"y":0,"z":0}}
    ]});
    let mut c = room(save, &["hc_rllr", "lamp", ONE]);
    c.when(|| Room.tiles(), vec![(1, 1).into()]);
    c.open(PANEL)
        .click("Settings")
        .pick("Stacking", "Automatic")
        .click("Done");
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(SECOND);
    assert!(c.plugin().can_nudge(true));
    c.forget();
    c.open(PANEL).write("Z offset", "1.25");
    c.wait(SECOND);
    let lamp = Ghost::new("lamp", (4, 4))
        .direction(Direction::North)
        .height(1.25);
    assert!(changed(&c, 1001, &lamp, cyan(78)));
    assert_eq!(changes(&c), 1);
    assert!(!c.open(PANEL).shows("No stack tile needed"));
    c.open(PANEL)
        .click("Preview options")
        .toggle("Show heights");
    assert!(c.draws("1.25"));
    no_live_changes(&c);
    c.open(PANEL).click("Paste here");
    c.wait(SECOND);
    assert!(
        c.did(|| Inventory.place_at(-1, (3, 4))),
        "{}",
        c.open(PANEL).story()
    );
    assert!(!c.did(|| Inventory.place_at(-3, (1, 1))));
    placed(&mut c, owned(-1, "hc_rllr"), 72, (3, 4));
    c.wait(SECOND);
    assert!(
        c.did(|| Inventory.place_at(-3, (1, 1))),
        "{}",
        c.open(PANEL).story()
    );
    placed(&mut c, owned(-3, ONE), 81, (1, 1));
    c.wait(SECOND);
    let mut tile = Furniture.with_id(81.into()).unwrap();
    tile.tile = Some((4, 4).into());
    c.when(|| Furniture.with_id(81.into()), Some(tile.clone()));
    c.wait(SECOND);
    assert!(
        c.did(|| Outgoing::SetCustomStackingHeight.send((81i32, 125i32))),
        "{}",
        c.open(PANEL).story()
    );
    tile.height = 1.25;
    c.when(|| Furniture.with_id(81.into()), Some(tile));
    c.wait(SECOND);
    assert!(c.did(|| Inventory.place_at(-2, (4, 4))));
}

#[test]
fn a_late_obstruction_cannot_start_a_mixed_paste_or_paint_the_lamp_red() {
    let save = json!({"furni":[
        {"id":1,"className":"hc_rllr","location":{"x":0,"y":0,"z":0}},
        {"id":2,"className":"lamp","location":{"x":0,"y":0,"z":1}}
    ]});
    let mut c = room(save, &["hc_rllr", "lamp", ONE]);
    c.open(PANEL)
        .click("Settings")
        .pick("Stacking", "Automatic")
        .click("Done");
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(SECOND);
    c.open(PANEL).write("Z offset", "-0.50");
    c.wait(SECOND);
    assert!(c.open(PANEL).shows("Paste here"));
    c.forget();
    let rug = Furni {
        id: 84.into(),
        class: FurniClass {
            width: 2,
            length: 1,
            ..Default::default()
        },
        tile: Some((2, 4).into()),
        ..Default::default()
    };
    c.when(|| Furniture.all(), vec![rug.clone()]);
    c.happens(FurniAdded { furni: rug });
    c.open(PANEL).click("Paste here");
    c.wait(SECOND);
    assert!(c.open(PANEL).shows("Red items need empty floor"));
    assert_eq!(changes(&c), 1);
    no_live_changes(&c);
    tap(&mut c, Key::Right);
    c.wait(SECOND);
    assert!(c.open(PANEL).shows("Paste here"));
    assert_eq!(c.open(PANEL).value("Z offset"), "-0.50");
}

#[test]
fn mixed_paste_parks_the_two_by_two_and_reuses_the_original_four_by_four() {
    let save = json!({"furni":[
        {"id":1,"className":"lamp","location":{"x":0,"y":0,"z":0}},
        {"id":2,"className":"table","location":{"x":4,"y":0,"z":1}},
        {"id":3,"className":"platform","location":{"x":7,"y":0,"z":2}}
    ]});
    let mut c = room(save.clone(), &[]);
    c.change_room(|r| {
        r.width = 16;
        r.length = 16;
    });
    let mut platform = owned(-5, "platform");
    platform.class.width = 4;
    platform.class.length = 4;
    c.when(
        || Inventory.furni(),
        vec![
            owned(-1, "lamp"),
            owned(-2, "table"),
            owned(-3, FOUR),
            owned(-4, TWO),
            platform.clone(),
        ],
    );
    mock_preview(&mut c, &save, (5, 6), 0.);
    for t in [(8, 6), (9, 5), (9, 8), (11, 6)] {
        c.when(|| Room.floor_height(t), None);
    }
    paste(&mut c, (5, 6));
    assert!(c.did(|| Inventory.place_at(-3, (1, 1))), "{:?}", c.done());
    placed(&mut c, owned(-3, FOUR), 83, (1, 1));
    c.wait(SECOND);
    assert!(c.did(|| Inventory.place_at(-1, (5, 6))));
    placed(&mut c, owned(-1, "lamp"), 91, (5, 6));
    c.wait(SECOND);
    assert!(!c.did(|| Furniture.pick_up(83.into())));
    assert!(
        c.did(|| Furniture.move_to(83.into(), (4, 6), Direction::North)),
        "{:?}",
        c.done()
    );
    assert!(!c.did(|| Inventory.place_at(-4, (1, 1))));
    let big = Furni {
        id: 83.into(),
        tile: Some((4, 6).into()),
        owner_id: 42,
        class: owned(-3, FOUR).class,
        ..Default::default()
    };
    c.when(|| Furniture.with_id(big.id), Some(big.clone()));
    c.wait(SECOND);
    assert!(c.did(|| Inventory.place_at(-4, (1, 1))));
    placed(&mut c, owned(-4, TWO), 84, (1, 1));
    c.wait(SECOND);
    assert!(
        c.did(|| Furniture.move_to(84.into(), (9, 6), Direction::North)),
        "{:?}",
        c.done()
    );
    assert!(!c.did(|| Furniture.pick_up(91.into())));
    let active = Furni {
        id: 84.into(),
        owner_id: 42,
        tile: Some((9, 6).into()),
        class: owned(-4, TWO).class,
        ..Default::default()
    };
    c.when(|| Furniture.with_id(active.id), Some(active.clone()));
    c.wait(SECOND);
    assert!(c.did(|| Outgoing::SetCustomStackingHeight.send((84i32, 100i32))));
    c.when(
        || Furniture.with_id(active.id),
        Some(Furni {
            height: 1.,
            ..active.clone()
        }),
    );
    c.wait(SECOND);
    assert!(c.did(|| Inventory.place_at(-2, (9, 6))));
    placed(&mut c, owned(-2, "table"), 92, (9, 6));
    let table = Furni {
        id: 92.into(),
        owner_id: 42,
        tile: Some((9, 6).into()),
        class: owned(-2, "table").class,
        height: 1.,
        ..Default::default()
    };
    c.when(|| Furniture.with_id(table.id), Some(table.clone()));
    c.wait(SECOND);
    assert!(c.did(|| Furniture.move_to(active.id, (1, 1), Direction::North)));
    c.when(
        || Furniture.with_id(active.id),
        Some(Furni {
            tile: Some((1, 1).into()),
            ..active.clone()
        }),
    );
    c.wait(SECOND);
    assert!(
        c.did(|| Furniture.move_to(big.id, (12, 6), Direction::North)),
        "{:?}",
        c.done()
    );
    assert!(!c.did(|| Furniture.pick_up(active.id)));
    assert!(!c.did(|| Furniture.pick_up(big.id)));
    let last = Furni {
        tile: Some((12, 6).into()),
        ..big.clone()
    };
    c.when(|| Furniture.with_id(big.id), Some(last.clone()));
    c.wait(SECOND);
    assert!(c.did(|| Outgoing::SetCustomStackingHeight.send((83i32, 200i32))));
    c.when(
        || Furniture.with_id(big.id),
        Some(Furni {
            height: 2.,
            ..last.clone()
        }),
    );
    c.wait(SECOND);
    assert!(c.did(|| Inventory.place_at(-5, (12, 6))));
    assert!(!c.did(|| Furniture.pick_up(big.id)));
    placed(&mut c, platform.clone(), 93, (12, 6));
    let final_item = Furni {
        id: 93.into(),
        tile: Some((12, 6).into()),
        owner_id: 42,
        class: platform.class,
        height: 2.,
        ..Default::default()
    };
    c.when(
        || Furniture.with_id(final_item.id),
        Some(final_item.clone()),
    );
    c.wait(SECOND);
    assert!(c.did(|| Furniture.pick_up(big.id)), "{:?}", c.done());
    assert!(!c.did(|| Furniture.pick_up(active.id)));
    c.when(|| Furniture.with_id(big.id), None);
    c.wait(SECOND);
    assert!(c.did(|| Furniture.pick_up(active.id)));
    c.when(|| Furniture.with_id(active.id), None);
    c.wait(SECOND);
    assert!(c.open(PANEL).shows("Paste complete"));
    assert_eq!(
        c.done().iter().filter(|a| a.contains("place_at")).count(),
        5
    );
}
