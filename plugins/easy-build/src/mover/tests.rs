use super::*;
use crate::EasyBuild;
use plugins::testing::Client;

const TICK: Duration = Duration::from_millis(220);

#[test]
fn profile_ui_preview_compares_full_and_selected_reads_with_ghost_updates() {
    use std::time::Instant;
    let items: Vec<_> = (0..100)
        .map(|n| lamp(n + 1, 2 + n % 10, 2 + n / 10, 1.))
        .collect();
    let mut c = room(&items);
    c.change_room(|r| {
        r.width = 64;
        r.length = 64;
    });
    let mut all = items.clone();
    all.extend((101..=5000).map(|id| lamp(id, id % 64, 32 + (id / 64) % 32, 0.)));
    c.when(|| Furniture.all(), all);
    for f in &items {
        let t = f.tile.unwrap();
        preview(&mut c, f, (t.x + 12, t.y), f.height);
    }
    let mut m = Mover {
        selected: sel(&items),
        room: Some(Room.info().unwrap().id),
        offset: Offset {
            stack: true,
            x: 12,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut full = Vec::new();
    let mut selected = Vec::new();
    let mut draw = Vec::new();
    for n in 0..11 {
        m.offset.x = 12 + n % 2;
        let start = Instant::now();
        let expected = m.snapshot().unwrap();
        full.push(start.elapsed());
        c.forget();
        let start = Instant::now();
        let actual = m.preview_snapshot().unwrap();
        selected.push(start.elapsed());
        assert_eq!(expected, actual);
        assert_eq!(actual.moves.len(), items.len());
        m.plan = actual;
        let start = Instant::now();
        m.render();
        draw.push(start.elapsed());
        assert_eq!(m.ghosts.len(), items.len());
    }
    full.sort_unstable();
    selected.sort_unstable();
    draw.sort_unstable();
    println!(
        "PREVIEW_UI median of 11, 5000 items, 100 selected: full read + plan {:?}, selected read + plan {:?}, ghost updates {:?}",
        full[5], selected[5], draw[5]
    );
    m.clear_visuals();
}

#[test]
fn focused_preview_ui_rejects_missing_items_and_uses_full_floor_for_rollers() {
    let mut f = lamp(7, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    let mut m = Mover {
        selected: sel(std::slice::from_ref(&f)),
        room: Some(Room.info().unwrap().id),
        offset: Offset {
            stack: true,
            x: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    c.when(|| Furniture.with_id(f.id), None);
    assert!(
        m.preview_snapshot()
            .unwrap_err()
            .contains("selection changed")
    );
    f.class.code = "hc_rllr".into();
    m.selected = sel(std::slice::from_ref(&f));
    c.when(|| Furniture.all(), vec![f.clone(), lamp(8, 4, 4, 0.)]);
    let plan = m.preview_snapshot().unwrap();
    assert_eq!(
        plan.blocked.get(&f.id),
        Some(&"This item needs empty floor.")
    );
    assert!(plan.moves.is_empty());
    // with_id still returns None. Only a fresh full read can observe the
    // newly cleared floor and include this roller in the preview.
    c.when(|| Furniture.all(), vec![f.clone()]);
    assert_eq!(m.preview_snapshot().unwrap().moves.len(), 1);
}

#[test]
fn move_tab_opens_multi_select_and_keeps_each_pick_until_preview() {
    let items = [lamp(1, 3, 4, 0.), lamp(2, 3, 5, 0.)];
    let mut c = room(&items);
    c.command(":ezbuilder");
    c.open(EasyBuild::PANEL)
        .tab("Build tools")
        .click("nav_move");
    let window = EasyBuild::PANEL;
    let story = c.open(window).story();
    assert!(
        story.contains("Expand tools")
            && !story.contains("Filter by class")
            && !story.contains("button \"Multi-select\""),
        "{story}"
    );
    assert_eq!(c.plugin().mover.mode, Mode::Ready);
    c.open(window).pick("Multi-select", "Items");
    for f in &items {
        pick(&mut c, f);
    }
    assert_eq!(c.plugin().mover.selected.len(), 2);
    assert_eq!(c.plugin().mover.mode, Mode::Items);
    c.command(":ezbuilder");
    c.open(EasyBuild::PANEL)
        .tab("Build tools")
        .click("nav_move");
    assert_eq!(c.plugin().mover.selected.len(), 2);
    assert!(c.plugin().mover.ghosts.is_empty());
    assert!(c.open(window).shows("Adjust position"));
}

#[test]
fn quick_item_moves_only_after_the_button_and_standard_move_still_confirms() {
    for quick in [true, false] {
        let f = lamp(1, 3, 4, 0.);
        let mut c = room(std::slice::from_ref(&f));
        c.happens(map());
        preview(&mut c, &f, (4, 4), 0.);
        if quick {
            c.open(EasyBuild::PANEL)
                .tab("Build tools")
                .click("nav_move")
                .click("Quick move");
            c.open(EasyBuild::PANEL).story();
        } else {
            start(&mut c);
        }
        pick(&mut c, &f);
        assert_eq!(
            c.plugin().mover.mode,
            if quick { Mode::Aim } else { Mode::Items }
        );
        assert!(c.click_tile((4, 4)).is_cancelled());
        assert_eq!(c.plugin().mover.mode, Mode::Adjust);
        assert!(!c.did(|| f.move_to((4, 4))));
        assert!(c.plugin().mover.offset.stack);
        c.open(EasyBuild::PANEL)
            .toggle("Use stacker")
            .click("Move here");
        assert_eq!(c.question().is_none(), quick);
        if !quick {
            c.say_yes();
        }
        c.wait(TICK);
        assert!(c.did(|| f.move_to((4, 4))));
    }
}

#[test]
fn quick_area_confirms_groups_and_pins_after_both_corners() {
    let items = [lamp(1, 3, 4, 0.), lamp(2, 3, 5, 0.)];
    let mut c = room(&items);
    c.happens(map());
    preview(&mut c, &items[0], (4, 4), 0.);
    preview(&mut c, &items[1], (4, 5), 0.);
    c.open(EasyBuild::PANEL)
        .tab("Build tools")
        .click("nav_move")
        .click("Quick move");
    c.open(EasyBuild::PANEL).click("Area");
    c.open(EasyBuild::PANEL).story();
    c.click_tile((3, 4));
    assert!(matches!(c.plugin().mover.mode, Mode::Area(Some(_))));
    c.click_tile((3, 5));
    assert_eq!(c.plugin().mover.mode, Mode::Adjust);
    assert_eq!(key(&mut c, "key-z.png").0, Tile::from((3, 4)));
    c.click_tile((4, 4));
    assert!(c.plugin().mover.offset.stack);
    c.open(EasyBuild::PANEL)
        .toggle("Use stacker")
        .click("Move here");
    assert!(c.question().is_some());
    assert!(!c.did(|| items[0].move_to((4, 4))));
}

fn lamp(id: i32, x: i32, y: i32, z: f32) -> Furni {
    Furni {
        id: id.into(),
        tile: Some((x, y).into()),
        owner_id: 42,
        height: z,
        class: FurniClass {
            code: "lamp".into(),
            width: 1,
            length: 1,
            ..Default::default()
        },
        direction: Direction::North,
        ..Default::default()
    }
}
fn helper() -> Furni {
    let mut f = lamp(88, 1, 1, 0.);
    f.class.code = "tile_stackmagic".into();
    f
}
fn room(items: &[Furni]) -> Client<EasyBuild> {
    // The move fixtures provide their own spares without a BC catalogue.
    let mut c = Client::with(EasyBuild {
        source: "Inventory only".into(),
        ..Default::default()
    });
    c.room_is_mine();
    c.change_room(|r| {
        r.width = 16;
        r.length = 16;
        r.door = None
    });
    c.when(
        || Me.about(),
        Some(Myself {
            id: 42,
            ..Default::default()
        }),
    );
    c.when(|| Camera.is_mirrored(), false);
    c.when(|| Camera.zoom(), Zoom::Normal);
    c.when(|| Furniture.all(), items.to_vec());
    for code in ["lamp", "hc_rllr", "cine_tile"] {
        c.when(|| Furniture.class_named(code), None);
    }
    for f in items {
        c.when(
            || Furniture.class_named(&f.class.code),
            Some(f.class.clone()),
        );
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.when(
            || Furniture.shape(&f.class.code),
            Some(FurniShape {
                height: 1.,
                directions: vec![Direction::North],
            }),
        );
    }
    c
}
fn sel(items: &[Furni]) -> Selection {
    items.iter().map(|f| (f.id, f.clone())).collect()
}
fn pick(c: &mut Client<EasyBuild>, f: &Furni) {
    assert!(
        c.happens(Click::new(
            Target::Furni(f.clone()),
            f.tile,
            Held::default()
        ))
        .is_cancelled()
    );
}
fn start(c: &mut Client<EasyBuild>) {
    c.open(EasyBuild::PANEL)
        .tab("Build tools")
        .click("nav_move");
    assert!(c.open(EasyBuild::PANEL).shows("Multi-select"));
    c.open(EasyBuild::PANEL).pick("Multi-select", "Items");
}
fn preview(c: &mut Client<EasyBuild>, f: &Furni, t: (i32, i32), height: f32) {
    let ghost = f
        .class
        .ghost(t)
        .direction(f.direction)
        .state(f.state)
        .height(height)
        .opacity(78)
        .outline(CYAN);
    c.when(|| ghost.show(), GhostId(f.id.number as u32 + 100));
}
fn map() -> PacketIn {
    let mut body = [16u32.to_be_bytes(), 256u32.to_be_bytes()].concat();
    body.resize(8 + 512, 0);
    PacketIn::new(Incoming::HeightMap, body)
}
fn block(x: u8, y: u8) -> PacketIn {
    PacketIn::new(Incoming::HeightMapUpdate, vec![1, x, y, 0x40, 0])
}
#[test]
fn tracks_blocked_and_void_until_leaving_or_invalid_update() {
    let mut t = Terrain::default();
    let preview = t.clone();
    t.receive(&block(2, 3));
    assert_eq!(preview.blocked((2, 3).into()), Some(true));
    assert_eq!(preview.blocked((3, 2).into()), None);
    assert!(!preview.known());
    let mut p = map();
    p.body[8..10].copy_from_slice(&0xffffu16.to_be_bytes());
    t.receive(&p);
    assert_eq!(preview.blocked((2, 3).into()), Some(false));
    assert_eq!(t.blocked((0, 0).into()), Some(true));
    assert_eq!(t.blocked((2, 3).into()), Some(false));
    t.receive(&block(2, 3));
    assert_eq!(t.blocked((2, 3).into()), Some(true));
    assert_eq!(t.blocked((3, 2).into()), Some(false));
    assert_eq!(t.blocked((-1, 0).into()), None);
    t.receive(&PacketIn::new(Incoming::HeightMapUpdate, vec![1, 0]));
    assert!(!t.known());
    p.body.pop();
    t.receive(&p);
    assert!(!t.known());
}
#[test]
fn natural_stack_moves_bottom_first_and_flatten_marks_the_top_red() {
    let items = [lamp(1, 3, 4, 3.), lamp(2, 3, 4, 2.)];
    let mut c = room(&items);
    c.when(|| Room.height((4, 4)), Some(1.5));
    let calc = |flat| {
        plan::build(
            &sel(&items),
            &items,
            Offset {
                x: 1,
                flat,
                ..Default::default()
            },
            None,
            &Terrain::default(),
            None,
        )
        .unwrap()
    };
    let p = calc(false);
    assert_eq!(
        p.moves
            .iter()
            .map(|s| (s.id.number, s.height))
            .collect::<Vec<_>>(),
        vec![(2, 1.5), (1, 2.5)]
    );
    let p = calc(true);
    assert_eq!(p.moves.len(), 1);
    assert!(p.blocked.contains_key(&items[0].id));
}
#[test]
fn checks_rotated_footprint_for_blocked_tiles_steps_doors_and_void() {
    let mut f = lamp(1, 3, 4, 0.);
    f.class.width = 2;
    f.direction = Direction::East;
    let items = [f];
    let mut c = room(&items);
    let at = Tile::from((4, 5));
    let calc = |t: &Terrain, d| {
        plan::build(
            &sel(&items),
            &items,
            Offset {
                x: 1,
                ..Default::default()
            },
            None,
            t,
            d,
        )
        .unwrap()
        .blocked
        .len()
    };
    let mut t = Terrain::default();
    t.receive(&map());
    assert_eq!(calc(&t, None), 0);
    assert_eq!(calc(&t, Some(at)), 1);
    t.receive(&block(4, 5));
    assert_eq!(calc(&t, None), 1);
    t.receive(&map());
    c.when(|| Room.height(at), Some(0.25));
    assert_eq!(calc(&t, None), 1);
    c.when(|| Room.height(at), Some(0.));
    c.when(|| Room.floor_height(at), None);
    assert_eq!(calc(&t, None), 1);
}
#[test]
fn leading_edge_moves_first_and_a_blocked_front_stops_the_row() {
    let items = [lamp(1, 3, 4, 0.), lamp(2, 4, 4, 0.)];
    let _c = room(&items);
    let mut t = Terrain::default();
    t.receive(&map());
    let calc = |t: &Terrain| {
        plan::build(
            &sel(&items),
            &items,
            Offset {
                x: 1,
                ..Default::default()
            },
            None,
            t,
            None,
        )
        .unwrap()
    };
    assert_eq!(
        calc(&t)
            .moves
            .iter()
            .map(|s| s.id.number)
            .collect::<Vec<_>>(),
        vec![2, 1]
    );
    t.receive(&block(5, 4));
    assert_eq!(calc(&t).blocked.len(), 2);
}
#[test]
fn stacker_adjusts_and_flattens_without_moving_onto_its_home() {
    let items = [lamp(1, 3, 4, 2.5), lamp(2, 3, 4, 5.)];
    let _c = room(&items);
    let calc = |x, y, flat, cm| {
        plan::build(
            &sel(&items),
            &items,
            Offset {
                x,
                y,
                flat,
                cm,
                stack: true,
                turns: 0,
            },
            Some(&helper()),
            &Terrain::default(),
            None,
        )
        .unwrap()
    };
    assert_eq!(
        calc(0, 0, false, 25)
            .moves
            .iter()
            .map(|s| s.height)
            .collect::<Vec<_>>(),
        vec![2.75, 5.25]
    );
    assert!(calc(1, 0, true, 25).moves.iter().all(|s| s.height == 2.75));
    assert_eq!(calc(-2, -3, true, 25).blocked.len(), 2);
    assert_eq!(calc(1, 0, false, -300).blocked.len(), 1);
}
#[test]
fn red_originals_have_no_ghost_and_only_confirmed_ready_ids_move() {
    let a = lamp(1, 3, 4, 0.);
    let b = lamp(2, 3, 5, 0.);
    let mut c = room(&[a.clone(), b.clone()]);
    c.happens(map());
    c.happens(block(4, 5));
    preview(&mut c, &a, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &a);
    pick(&mut c, &b);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .toggle("Use stacker")
        .slide("X", 1);
    let m = &c.plugin().mover;
    assert_eq!(m.ghosts.len(), 1);
    assert_eq!(m.paints[&a.id], Paint::new().hide());
    assert_eq!(
        m.paints[&b.id],
        Paint::new()
            .show()
            .opacity(90)
            .tint(Color::rgb(255, 100, 100))
            .outline(RED)
    );
    assert!(!m.ghosts.contains_key(&b.id));
    c.open(EasyBuild::PANEL).click("Move here");
    assert!(c.question().is_some());
    assert!(!c.did(|| a.move_to((4, 4))));
    c.say_yes();
    c.wait(TICK);
    assert!(c.did(|| a.move_to((4, 4))));
    assert!(c.did(|| GhostId(101).remove()));
    c.when(|| Furniture.with_id(a.id), Some(lamp(1, 4, 4, 0.)));
    c.wait(TICK);
    assert!(!c.plugin().mover.running());
    assert!(!c.did(|| b.move_to((4, 5))));
}
#[test]
fn rectangle_and_axis_follow_are_local_and_escape_restores_the_originals() {
    let items = [lamp(1, 3, 4, 0.), lamp(2, 3, 5, 0.), lamp(3, 3, 6, 0.)];
    let mut c = room(&items);
    preview(&mut c, &items[0], (4, 4), 0.);
    preview(&mut c, &items[1], (4, 5), 0.);
    start(&mut c);
    c.open(EasyBuild::PANEL).pick("Multi-select", "Area");
    assert!(c.click_tile((3, 5)).is_cancelled());
    assert!(c.click_tile((3, 4)).is_cancelled());
    assert_eq!(c.plugin().mover.selected.len(), 2);
    c.open(EasyBuild::PANEL).click("Adjust position");
    c.click_tile((3, 4));
    c.click_tile((5, 4));
    c.when(|| Pointer.tile(), Some((6, 7).into()));
    c.wait(TICK);
    let o = c.plugin().mover.offset;
    assert_eq!((o.x, o.y), (1, 0));
    c.click_tile((6, 7));
    assert_eq!(c.plugin().mover.mode, Mode::Adjust);
    c.press(Key::Escape);
    assert!(c.plugin().mover.paints.is_empty());
    assert!(c.did(|| GhostId(101).remove()) && c.did(|| GhostId(102).remove()));
    assert!(!c.did(|| items[0].move_to((4, 4))));
}
#[test]
fn changing_z_and_flatten_updates_the_same_ghost_and_switching_to_copy_cleans_it() {
    let items = [lamp(1, 3, 4, 2.), lamp(2, 3, 4, 3.), helper()];
    let mut c = room(&items);
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", crate::supply::EXISTING)
        .pick("Stack tile size", "1 × 1")
        .click("Done");
    for f in &items[..2] {
        preview(&mut c, f, (3, 4), f.height + 0.5);
    }
    start(&mut c);
    c.open(EasyBuild::PANEL).pick("Multi-select", "Stack");
    c.click_tile((3, 4));
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .slide("Z", 0.5);
    assert_eq!(c.plugin().mover.ghosts.len(), 2);
    c.open(EasyBuild::PANEL).toggle("Flatten");
    let m = &c.plugin().mover;
    assert_eq!(m.helper.as_ref().unwrap().id, items[2].id);
    assert!(m.plan.moves.iter().all(|s| s.height == 2.5));
    assert_eq!(m.ghosts[&items[1].id].0, GhostId(102));
    c.open(EasyBuild::PANEL).tab("Presets").click("nav_save");
    assert!(c.is_open(EasyBuild::PANEL));
    assert_eq!(c.plugin().mover.selected.len(), 2);
    assert!(c.plugin().mover.ghosts.is_empty());
    assert!(
        c.plugin()
            .mover
            .paints
            .values()
            .all(|p| *p == Paint::new().show().tint(CYAN).opacity(90).outline(CYAN))
    );
    assert!(c.open(EasyBuild::PANEL).shows("Save selection"));
    assert!(c.did(|| GhostId(102).remove()));
}
#[test]
fn runner_waits_for_confirmation_then_returns_the_helper() {
    let f = lamp(1, 3, 4, 0.);
    let mut h = helper();
    let mut c = room(&[f.clone(), h.clone()]);
    let mut run = Run::new(1, Some(&h)).unwrap();
    let selected = sel(&[f]);
    let steps = [plan::Step {
        id: 1.into(),
        direction: Direction::North,
        tile: (5, 4).into(),
        height: 1.,
    }];
    let t = Terrain::default();
    let tick = |r: &mut Run| r.tick(&selected, &steps, &t, &Default::default());
    assert!(tick(&mut run).is_none());
    assert!(c.did(|| h.move_to((5, 4))));
    h.tile = Some((5, 4).into());
    c.when(|| Furniture.with_id(h.id), Some(h.clone()));
    assert!(tick(&mut run).is_none());
    assert!(!c.did(|| Furniture.move_to(1.into(), (5, 4), Direction::North)));
    h.height = 1.;
    c.when(|| Furniture.with_id(h.id), Some(h.clone()));
    c.when(|| Room.height((5, 4)), Some(1.));
    assert!(tick(&mut run).is_none());
    assert!(c.did(|| Furniture.move_to(1.into(), (5, 4), Direction::North)));
    c.when(|| Furniture.with_id(1.into()), Some(lamp(1, 5, 4, 1.)));
    assert!(tick(&mut run).is_none());
    assert!(c.did(|| h.move_to((1, 1))));
    c.when(|| Furniture.with_id(h.id), Some(helper()));
    assert_eq!(tick(&mut run).unwrap(), "Moved 1 of 1.");
}
#[test]
fn rejection_stops_remaining_moves() {
    let items = [lamp(1, 3, 4, 0.), lamp(2, 3, 5, 0.)];
    let mut c = room(&items);
    let selected = sel(&items);
    let t = Terrain::default();
    let steps = plan::build(
        &selected,
        &items,
        Offset {
            x: 1,
            ..Default::default()
        },
        None,
        &t,
        None,
    )
    .unwrap()
    .moves;
    let mut run = Run::new(2, None).unwrap();
    run.tick(&selected, &steps, &t, &Default::default());
    c.wait(Duration::from_secs(7));
    assert!(
        run.tick(&selected, &steps, &t, &Default::default())
            .is_none()
    );
    assert!(run.pause.as_deref().unwrap().contains("wasn't confirmed"));
    assert!(!c.did(|| items[1].move_to((4, 5))));
}

#[test]
fn closing_the_panel_restores_hidden_items_without_sending_a_move() {
    let f = lamp(7, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .slide("X", 1);
    c.close(EasyBuild::PANEL);
    c.wait(Duration::from_secs(3));
    assert!(c.did(|| GhostId(107).remove()));
    assert!(c.plugin().mover.paints.is_empty());
    assert!(!c.plugin().mover.capturing());
    assert!(!c.did(|| f.move_to((4, 4))));
}

#[test]
fn stale_preview_cannot_commit_a_new_landing_height() {
    let f = lamp(7, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .toggle("Use stacker")
        .slide("X", 1)
        .click("Move here");
    c.when(|| Room.height((4, 4)), Some(1.));
    c.say_yes();
    c.wait(TICK);
    assert!(!c.plugin().mover.running());
    assert_eq!(c.plugin().mover.plan.moves[0].height, 1.);
    assert!(!c.did(|| f.move_to((4, 4))));
}

#[test]
fn area_uses_both_clicked_tiles_even_when_the_same_large_furni_is_hit_twice() {
    let mut base = lamp(1, 3, 4, 0.);
    base.class.width = 2;
    base.class.length = 2;
    let top = lamp(2, 4, 5, 1.);
    let outside = lamp(3, 5, 5, 0.);
    let group = [base.clone(), top.clone(), outside];
    let panel = EasyBuild::PANEL;
    for (tab, action) in [
        ("Build tools", "nav_move"),
        ("Build tools", "nav_pickup"),
        ("Presets", "nav_save"),
    ] {
        for corners in [[(3, 4), (4, 5)], [(4, 5), (3, 4)]] {
            let mut c = room(&group);
            c.open(panel)
                .tab(tab)
                .click(action)
                .pick("Multi-select", "Area");
            for corner in corners {
                assert!(
                    c.happens(Click::new(
                        Target::Furni(base.clone()),
                        Some(corner.into()),
                        Held::default()
                    ))
                    .is_cancelled()
                );
            }
            let m = &c.plugin().mover;
            assert_eq!(
                m.rectangle,
                Some(Area::between((3, 4).into(), (4, 5).into())),
                "{action}"
            );
            assert_eq!(m.selected, sel(&group[..2]));
            assert_eq!(m.paints.len(), 2);
            assert_eq!(m.paints.get(&top.id), Some(&SELECTED));
        }
    }
}

#[test]
fn area_corner_respects_rotated_footprints_and_missing_floor_hits() {
    let mut shelf = lamp(1, 3, 4, 0.);
    shelf.class.width = 3;
    shelf.direction = Direction::East;
    let target = Target::Furni(shelf);
    let corner = |t| Area::corner(&target, Some(t));
    assert_eq!(corner((3, 6).into()), Some((3, 6).into()));
    assert_eq!(corner((5, 4).into()), Some((3, 4).into()));
    assert_eq!(Area::corner(&target, None), Some((3, 4).into()));
}

#[test]
fn stack_selection_includes_every_floor_item_above_300_and_excludes_walls() {
    let mut items: Vec<_> = (1..=301).map(|id| lamp(id, 3, 4, 0.)).collect();
    let mut wall = lamp(302, 3, 4, 0.);
    wall.id.on_wall = true;
    items.push(wall);
    let mut c = room(&items);
    start(&mut c);
    c.open(EasyBuild::PANEL).pick("Multi-select", "Stack");
    c.click_tile((3, 4));
    assert_eq!(c.plugin().mover.selected.len(), 301);
    assert_eq!(c.plugin().mover.paints.len(), 301);
    assert!(c.open(EasyBuild::PANEL).shows("Adjust position"));
    assert!(c.plugin().mover.selected.keys().all(|id| !id.on_wall));
}

#[test]
fn type_picker_keeps_large_wall_groups_when_changing_tools() {
    let items: Vec<_> = (1..=450)
        .map(|id| {
            let mut f = lamp(id, 3, 4, 0.);
            f.id.on_wall = true;
            f.class.on_wall = true;
            f.tile = None;
            f
        })
        .collect();
    let mut c = room(&items);
    start(&mut c);
    c.open(EasyBuild::PANEL).pick("Multi-select", "By type");
    pick(&mut c, &items[0]);
    assert_eq!(c.plugin().mover.edit.walls.len(), 450);
    assert_eq!(c.plugin().mover.paints.len(), 450);
    c.open(EasyBuild::PANEL)
        .click("nav_pickup")
        .click("Preview pickup");
    assert!(c.plugin().mover.previewing_pickup());
    c.open(EasyBuild::PANEL)
        .click("Back to selection")
        .click("nav_move");
    assert_eq!(c.plugin().mover.edit.walls.len(), 450);
}

#[test]
fn large_move_rechecks_the_whole_selection_before_confirmation() {
    let mut items: Vec<_> = (1..=1_201).map(|id| lamp(id, 3, 4, 0.)).collect();
    let mut c = room(&[]);
    c.when(|| Furniture.all(), items.clone());
    preview(&mut c, &items[0], (4, 4), 0.);
    start(&mut c);
    c.open(EasyBuild::PANEL).pick("Multi-select", "Stack");
    c.click_tile((3, 4));
    c.open(EasyBuild::PANEL).click("Adjust position");
    c.click_tile((4, 4));
    c.wait(Duration::from_millis(850));
    assert_eq!(c.plugin().mover.plan.moves.len(), 1_201);
    items.pop();
    c.when(|| Furniture.all(), items.clone());
    c.open(EasyBuild::PANEL).click("Move here");
    c.wait(TICK);
    assert!(c.plugin().mover.plan.moves.is_empty());
    assert!(!c.plugin().mover.running());
    assert!(!c.did(|| items[0].move_to((4, 4))));
    assert!(c.open(EasyBuild::PANEL).shows("selection changed"));
}

#[test]
fn move_preview_keeps_all_picks_even_beyond_the_ghost_budget() {
    let items: Vec<_> = (1..=5_001).map(|id| lamp(id, 3, 4, 0.)).collect();
    let mut c = room(&[]);
    c.when(|| Furniture.all(), items.clone());
    preview(&mut c, &items[0], (4, 4), 0.);
    start(&mut c);
    c.open(EasyBuild::PANEL).pick("Multi-select", "Area");
    c.click_tile((3, 3));
    c.click_tile((3, 4));
    c.wait(Duration::from_millis(450));
    assert_eq!(c.plugin().mover.selected.len(), 5_001);
    assert_eq!(c.plugin().mover.paints.len(), 5_000);
    c.open(EasyBuild::PANEL).click("Adjust position");
    c.click_tile((4, 4));
    c.wait(Duration::from_millis(1750));
    let m = &c.plugin().mover;
    assert_eq!(m.plan.moves.len(), 5_001);
    assert_eq!(m.ghosts.len(), 5_000);
    assert_eq!(m.paints.len(), 5_000);
    assert!(m.plan.blocked.is_empty());
    assert!(c.did(|| Things::Furni.paint(&Paint::new().hide())));
    assert!(!c.did(|| items[0].move_to((4, 4))));
    c.open(EasyBuild::PANEL).click("Edit selection");
    c.wait(Duration::from_millis(350));
    assert_eq!(c.plugin().mover.selected.len(), 5_001);
    assert!(c.plugin().mover.ghosts.is_empty());
    assert!(c.plugin().mover.paints.values().all(|&p| p == SELECTED));
}

#[test]
fn toggling_the_stacker_replaces_red_with_a_ghost_and_back() {
    let f = lamp(7, 3, 4, 0.);
    let mut c = room(&[f.clone(), helper()]);
    c.happens(map());
    c.happens(block(4, 4));
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .toggle("Use stacker")
        .slide("X", 1);
    assert!(c.plugin().mover.plan.blocked.contains_key(&f.id));
    c.open(EasyBuild::PANEL).toggle("Use stacker");
    assert_eq!(c.plugin().mover.ghosts.len(), 1);
    assert_eq!(c.plugin().mover.paints[&f.id], Paint::new().hide());
    c.open(EasyBuild::PANEL).toggle("Use stacker");
    assert!(c.did(|| GhostId(107).remove()));
    assert!(c.plugin().mover.plan.blocked.contains_key(&f.id));
    assert!(!c.did(|| helper().move_to((4, 4))));
}

#[test]
fn wide_item_gets_full_coverage_even_when_the_anchor_is_occupied() {
    let mut h = helper();
    h.class.code = "tile_stackmagic1".into();
    h.class.width = 2;
    let c = room(&[lamp(1, 4, 4, 0.), h.clone()]);
    let mut tile = placement::Helper::new(&h).unwrap();
    assert!(
        !tile
            .prepare_for(Duration::ZERO, (4, 4).into(), 1., (2, 1))
            .unwrap()
    );
    assert!(c.did(|| h.move_to((4, 4))));
}

#[test]
fn save_highlights_five_thousand_without_painting_neighbours_or_new_arrivals() {
    let mut items: Vec<_> = (1..=5000).map(|id| lamp(id, 4, 4, 0.)).collect();
    let outside = lamp(5001, 5, 5, 0.);
    items.push(outside.clone());
    let mut c = room(&[]);
    c.when(|| Furniture.all(), items);
    let p = EasyBuild::PANEL;
    c.open(p)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    c.click_tile((3, 3));
    c.click_tile((4, 4));
    c.wait(Duration::from_millis(350));
    assert!(c.plugin().timer.is_stopped());
    assert_eq!(c.plugin().mover.selected.len(), 5000);
    assert_eq!(c.plugin().mover.paints.len(), 5000);
    assert_eq!(c.plugin().mover.grouped_rules, Some(2));
    assert!(c.did(|| Things::Furni.paint(&SELECTED)));
    assert!(c.did(|| Things::OneFurni(outside.id).clean()));
    assert!(!c.open(p).story().contains("items are highlighted"));
    let new_item = lamp(5002, 4, 4, 0.);
    c.happens(FurniAdded {
        furni: new_item.clone(),
    });
    assert!(c.did(|| Things::OneFurni(new_item.id).clean()));
    assert_eq!(c.plugin().mover.selected.len(), 5000);
    c.forget();
    c.open(p).click("Clear selection");
    assert!(c.did(|| Scenery.clean_all()));
    assert!(c.plugin().mover.grouped_rules.is_none());
    assert!(c.plugin().mover.paints.is_empty());
}

#[test]
fn stopping_a_large_selection_before_painting_does_not_restore_highlights() {
    let mut c = room(&[]);
    let items = (1..=2500).map(|id| lamp(id, 4, 4, 0.)).collect();
    c.when(|| Furniture.all(), items);
    let p = EasyBuild::PANEL;
    c.open(p)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Stack");
    c.click_tile((4, 4));
    assert!(c.plugin().timer.is_running());
    c.command(":abort");
    c.wait(Duration::from_secs(3));
    assert!(c.plugin().mover.selected.is_empty() && c.plugin().mover.paints.is_empty());
    assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
    assert!(!c.did(|| Things::Furni.paint(&SELECTED)));
}

#[test]
fn sparse_highlights_only_group_fully_selected_classes_and_fall_back_safely() {
    let mut c = room(&[]);
    let mut items: Vec<_> = (1..=4200).map(|id| lamp(id, 3, 3, 0.)).collect();
    for f in &mut items[2100..] {
        f.class.code = "chair".into();
    }
    let mut mover = Mover::default();
    let next: BTreeMap<_, _> = items[..2100].iter().map(|f| (f.id, SELECTED)).collect();
    c.when(|| Furniture.all(), items.clone());
    mover.highlight(next.clone());
    assert!(mover.advance_selection(&ClassFilter::default()));
    assert!(c.did(|| Things::Class("lamp".into()).paint(&SELECTED)));
    assert_eq!(mover.grouped_rules, Some(1));
    c.forget();
    items[2100].class.code = "lamp".into();
    c.when(|| Furniture.all(), items);
    mover.highlight(next);
    assert!(mover.advance_selection(&ClassFilter::default()));
    assert!(c.did(|| Scenery.clean_all()));
    assert!(!c.did(|| Things::Class("lamp".into()).paint(&SELECTED)));
    assert_eq!(mover.grouped_rules, None);
    assert_eq!(mover.paints.len(), PAINT_LIMIT);
    assert!(!mover.paints.contains_key(&2101.into()));
}

#[test]
fn save_prompt_keeps_the_exact_group_highlighted_while_naming_or_waiting() {
    let panel = EasyBuild::PANEL;
    let mut items = [lamp(1, 2, 2, 0.), lamp(2, 3, 2, 0.), lamp(3, 4, 2, 0.)];
    items[1].class.code = "unselected".into();
    for name in ["My lamps", ""] {
        let mut c = room(&items);
        c.open(panel)
            .tab("Presets")
            .click("nav_save")
            .pick("Multi-select", "Items");
        pick(&mut c, &items[0]);
        pick(&mut c, &items[2]);
        c.open(panel).click("Save selection");
        c.wait(Duration::from_secs(8));
        if !name.is_empty() {
            c.open(panel).write("Preset name", name);
        }
        c.wait(Duration::from_secs(30));
        assert_eq!(c.plugin().mover.selected.len(), 2);
        assert_eq!(c.plugin().mover.paints.len(), 2);
        assert!(c.plugin().timer.is_stopped());
        assert!(Storage.names().is_empty() && c.plugin().latest.is_empty());
        c.open(panel).click("Save");
        c.wait(Duration::from_secs(3));
        let bytes = &c.plugin().latest;
        let json: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        let furni = json["furni"].as_array().unwrap();
        assert_eq!(furni.len(), 2);
        assert!(furni.iter().all(|f| f["className"] == "lamp"));
        if name.is_empty() {
            assert!(Storage.names().is_empty());
        } else {
            assert_eq!(Storage.read_bytes("My-lamps.json").as_ref(), Some(bytes));
        }
    }
}

#[test]
fn save_prompt_parks_the_group_when_closed_and_resumes_it_with_the_draft() {
    let panel = EasyBuild::PANEL;
    let mut c = room(&[lamp(1, 2, 2, 0.), lamp(2, 4, 2, 0.)]);
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    c.click_tile((1, 1));
    c.click_tile((5, 3));
    c.open(panel).click("Save selection");
    c.open(panel).write("Preset name", "Room lights");
    c.close(panel);
    c.wait(Duration::from_secs(10));
    assert!(c.plugin().mover.paints.is_empty());
    assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
    assert!(Storage.names().is_empty());
    c.command(":ez");
    assert_eq!(c.open(panel).value("Preset name"), "Room lights");
    assert_eq!(c.plugin().mover.selected.len(), 2);
    c.open(panel).click("Save");
    c.wait(Duration::from_secs(3));
    assert_eq!(c.plugin().mover.paints.len(), 2);
    let bytes = Storage.read_bytes("Room-lights.json").unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["furni"].as_array().unwrap().len(), 2);
    assert_eq!(json["furni"][0]["location"]["x"], 1);
}

#[test]
fn copy_and_move_edit_the_same_mixed_selection_without_copying_neighbours() {
    let panel = EasyBuild::PANEL;
    let mut items = [
        lamp(1, 2, 2, 0.),
        lamp(2, 2, 2, 1.),
        lamp(3, 3, 3, 0.),
        lamp(4, 5, 5, 0.),
        lamp(5, 5, 5, 1.),
        lamp(6, 7, 7, 0.),
    ];
    for (i, f) in items.iter_mut().enumerate() {
        f.class.code = format!("piece_{i}");
    }
    let mut c = room(&items);
    c.when(|| Wired.can_edit(), true);
    c.command(":ezbuilder");
    c.open(panel).pick("Multi-select", "Items");
    pick(&mut c, &items[0]);
    c.open(panel).pick("Multi-select", "Stack");
    c.click_tile((5, 5));
    c.open(panel).pick("Multi-select", "Area");
    c.click_tile((6, 6));
    c.click_tile((8, 8));
    assert_eq!(c.plugin().mover.selected.len(), 4);
    c.open(panel).tab("Build tools").click("nav_move");
    assert_eq!(c.plugin().mover.selected.len(), 4);
    c.open(panel).pick("Multi-select", "Items");
    pick(&mut c, &items[3]);
    c.open(panel).tab("Presets").click("nav_save");
    assert_eq!(c.plugin().mover.selected.len(), 3);
    c.open(panel).click("Save selection");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(3));
    let json: serde_json::Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    let codes: Vec<_> = json["furni"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["className"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["piece_0", "piece_4", "piece_5"]);
    assert_eq!(json["furni"][2]["location"]["x"], 5);
    assert!(Storage.names().is_empty());
    c.open(panel).tab("Build tools").click("nav_move");
    assert_eq!(c.plugin().mover.selected.len(), 3);
    c.open(panel)
        .click("Clear selection")
        .tab("Presets")
        .click("nav_save");
    assert!(c.plugin().mover.candidates.is_empty());
    assert!(!c.open(panel).shows("Save selection"));
}

#[test]
fn copy_and_move_reapply_their_own_filter_without_losing_picks() {
    let panel = EasyBuild::PANEL;
    let a = lamp(1, 3, 3, 0.);
    let mut b = lamp(2, 3, 3, 1.);
    b.class.code = "chair".into();
    let mut c = room(&[a.clone(), b.clone()]);
    c.when(|| Wired.can_edit(), true);
    start(&mut c);
    c.open(panel).pick("Multi-select", "Stack");
    c.click_tile((3, 3));
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .click("Settings")
        .toggle("Move / Pick up")
        .click("Edit names")
        .write("Exclude", "chair")
        .click("Done");
    assert_eq!(c.plugin().mover.selected.len(), 1);
    assert!(c.plugin().mover.selected.contains_key(&a.id));
    c.open(panel).tab("Build tools").click("nav_move");
    assert_eq!(c.plugin().mover.selected.len(), 2);
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .click("Save selection");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(3));
    let json: serde_json::Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(json["furni"].as_array().unwrap().len(), 1);
    assert_eq!(json["furni"][0]["className"], "lamp");
    c.open(EasyBuild::PANEL)
        .tab("Build tools")
        .click("nav_move");
    assert_eq!(c.plugin().mover.selected.len(), 2);
    c.happens(RoomLeft { id: 1 });
    assert!(c.plugin().mover.candidates.is_empty());
}

#[test]
fn switching_from_a_pinned_move_copies_original_positions_and_never_moves_items() {
    let f = lamp(1, 3, 4, 0.);
    let b = lamp(2, 5, 4, 0.);
    let mut c = room(&[f.clone(), b.clone()]);
    c.when(|| Wired.can_edit(), true);
    c.happens(map());
    preview(&mut c, &f, (4, 4), 0.);
    preview(&mut c, &b, (6, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    pick(&mut c, &b);
    c.click_tile((4, 4));
    assert_eq!(c.plugin().mover.ghosts.len(), 2);
    let panel = EasyBuild::PANEL;
    c.open(panel).tab("Presets").click("nav_save");
    assert!(c.plugin().mover.plan.moves.is_empty());
    assert!(c.plugin().mover.ghosts.is_empty());
    assert_eq!(c.plugin().mover.selected[&f.id].tile, f.tile);
    c.open(panel).click("Save selection");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(3));
    let json: serde_json::Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(json["furni"][1]["location"]["x"], 2);
    assert!(!c.did(|| f.move_to((4, 4))));
    assert!(!c.did(|| b.move_to((6, 4))));
    c.open(panel).tab("Build tools").click("nav_move");
    assert_eq!(c.plugin().mover.mode, Mode::Ready);
    assert_eq!(c.plugin().mover.selected.len(), 2);
}

#[test]
fn large_selection_survives_switching_between_save_move_and_pickup() {
    let items: Vec<_> = (1..=301).map(|id| lamp(id, 3, 4, 0.)).collect();
    let mut c = room(&items);
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Stack");
    c.click_tile((3, 4));
    assert_eq!(c.plugin().mover.selected.len(), 301);
    c.open(panel).tab("Build tools").click("nav_move");
    assert_eq!(c.plugin().mover.selected.len(), 301);
    assert!(c.open(panel).shows("Adjust position"));
    c.open(panel).click("nav_pickup");
    assert_eq!(c.plugin().mover.selected.len(), 301);
    assert!(c.open(panel).shows("Preview pickup"));
    c.open(panel).tab("Presets").click("nav_save");
    assert_eq!(c.plugin().mover.selected.len(), 301);
    assert!(c.open(panel).shows("Save selection"));
}

#[test]
fn tabs_clear_inactive_room_pickers_and_keep_naming_separate() {
    let mut c = room(&[]);
    c.when(|| Wired.can_edit(), true);
    c.command(":ezbuilder");
    let panel = EasyBuild::PANEL;
    assert!(c.is_open(panel));
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    assert_eq!(c.plugin().mover.mode, Mode::Area(None));
    c.open(panel).tab("Build tools").click("nav_move");
    assert_eq!(c.plugin().mover.mode, Mode::Ready);
    assert!(c.open(panel).shows("Multi-select"));
    c.open(panel).tab("Presets").click("nav_library");
    assert!(!c.plugin().mover.capturing());
    assert!(c.open(panel).shows("Your saves"));
    c.open(panel).tab("Presets").click("nav_save");
    assert!(!c.open(panel).shows("Preset name"));
    assert!(c.plugin().save_request.is_none());
    assert!(c.open(panel).shows("Multi-select"));
}

#[test]
fn shared_settings_keep_the_move_preview_and_restore_the_active_tab() {
    let f = lamp(7, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .click("Adjust position")
        .slide("X", 1)
        .click("Settings");
    c.open(panel).toggle("Show ghosts");
    assert!(c.did(|| GhostId(107).remove()));
    assert_eq!(c.plugin().mover.selected.len(), 1);
    assert_ne!(c.plugin().mover.paints[&f.id], Paint::new().hide());
    assert!(!c.click_tile((7, 7)).is_cancelled());
    c.wait(Duration::from_secs(3));
    c.open(panel).toggle("Show ghosts").click("Done");
    assert!(c.open(panel).shows("Move here"));
    assert_eq!(c.plugin().mover.ghosts.len(), 1);
    assert!(!c.did(|| f.move_to((4, 4))));
}

#[test]
fn reopening_build_does_not_cancel_a_move_preview_but_switching_tools_does() {
    let f = lamp(7, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .slide("X", 1);
    c.close(EasyBuild::PANEL);
    c.command(":ezbuilder");
    c.wait(Duration::from_secs(3));
    assert!(c.is_open(EasyBuild::PANEL));
    assert_eq!(c.plugin().mover.ghosts.len(), 1);
    assert!(!c.did(|| GhostId(107).remove()));
    c.open(EasyBuild::PANEL).tab("Presets").click("nav_library");
    assert!(c.did(|| GhostId(107).remove()));
    assert!(c.open(EasyBuild::PANEL).shows("Your saves"));
    assert!(!c.did(|| f.move_to((4, 4))));
}

#[test]
fn confirmed_move_keeps_the_mover_in_charge_until_completion() {
    let f = lamp(7, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .toggle("Use stacker")
        .slide("X", 1)
        .click("Move here");
    c.say_yes();
    c.command(":ezbuilder");
    assert!(c.open(EasyBuild::PANEL).shows("Moving furniture"));
    c.close(EasyBuild::PANEL);
    c.command(":ezbuilder");
    assert!(c.is_open(EasyBuild::PANEL));
    assert!(c.plugin().mover.running());
    c.wait(TICK);
    c.when(|| Furniture.with_id(f.id), Some(lamp(7, 4, 4, 0.)));
    c.wait(TICK);
    c.open(EasyBuild::PANEL).tab("Presets").click("nav_save");
    assert!(c.open(EasyBuild::PANEL).shows("Save whole room"));
}

#[test]
fn switching_tools_during_copy_reopens_progress() {
    let mut c = room(&[lamp(7, 3, 4, 0.)]);
    c.when(|| Wired.can_edit(), true);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.close(EasyBuild::PANEL);
    c.command(":ezbuilder");
    assert!(c.is_open(EasyBuild::PANEL));
    assert!(c.plugin().snapshot.is_some());
    c.command(":ezbuilder");
    assert!(c.open(EasyBuild::PANEL).shows("Cancel copy"));
}

// Image offsets reported by the SDK are relative to the live stack at
// the anchor, with the bottom of the image four pixels above the anchor.
fn key(c: &mut Client<EasyBuild>, file: &str) -> (Tile, i32, i32) {
    use plugins::overlay::{Anchor, Drawing};
    c.drawn()
        .into_iter()
        .find_map(|m| match (m.at, m.drawing) {
            (Anchor::Tile(tile), Drawing::Image(img)) if img.file() == file => {
                Some((tile, m.right, m.down - 18))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing {file}"))
}

#[test]
fn area_handles_wait_for_adjust_position_then_work_before_any_destination() {
    let panel = EasyBuild::PANEL;
    for (axis, button, end, expected) in [
        (0, (7, 5), (8, 8), (1, 0, 0)),
        (1, (5, 7), (8, 8), (0, 1, 0)),
        (2, (3, 3), (2, 2), (0, 0, 100)),
    ] {
        let items = [lamp(1, 5, 5, 0.), lamp(2, 7, 5, 0.)];
        let mut c = room(&items);
        for item in &items {
            let t = item.tile.unwrap();
            preview(
                &mut c,
                item,
                (t.x + expected.0, t.y + expected.1),
                expected.2 as f32 / 100.,
            );
        }
        start(&mut c);
        c.open(panel).pick("Multi-select", "Area");
        c.click_tile((5, 5));
        c.click_tile((7, 5));
        assert_eq!(c.plugin().mover.mode, Mode::AreaReady);
        assert!(c.plugin().timer.is_stopped());
        assert!(
            c.drawn()
                .iter()
                .all(|m| matches!(m.drawing, plugins::overlay::Drawing::Tile { .. }))
        );
        c.open(panel).click("Adjust position");
        assert_eq!(c.plugin().mover.mode, Mode::Adjust);
        assert_eq!(mouse_tip(&mut c), Some(100));
        for file in ["key-x.png", "key-y.png", "key-z.png"] {
            assert_eq!(key(&mut c, file).0, Tile::from((5, 5)));
        }
        assert!(c.plugin().mover.ghosts.is_empty());
        if axis == 0 {
            // The X handle is directly over the second item.
            pick(&mut c, &items[1]);
        } else {
            assert!(c.click_tile(button).is_cancelled());
        }
        assert!(matches!(c.plugin().mover.mode, Mode::Axis(i, ..) if i == axis));
        assert_eq!(mouse_tip(&mut c), None);
        c.click_tile(end);
        assert_eq!(mouse_tip(&mut c), None);
        let m = &c.plugin().mover;
        assert_eq!((m.offset.x, m.offset.y, m.offset.cm), expected);
        assert_eq!(m.ghosts.len(), 2);
        assert!(!c.done().iter().any(|a| a.contains("Furniture.move_to")));
    }
}

#[test]
fn area_corner_overlapping_a_future_handle_still_selects_and_edit_hides_handles() {
    use plugins::overlay::Drawing;
    let f = lamp(1, 7, 7, 2.);
    let other = lamp(2, 7, 5, 0.);
    let mut c = room(&[f, other.clone()]);
    c.when(|| Room.height((7, 7)), Some(3.));
    start(&mut c);
    c.open(EasyBuild::PANEL).pick("Multi-select", "Area");
    c.click_tile((6, 6));
    c.click_tile((8, 8));
    // The projected X handle of (7,7,2) would be over (7,5,0).
    pick(&mut c, &other);
    assert_eq!(c.plugin().mover.mode, Mode::Area(Some((7, 5).into())));
    c.open(EasyBuild::PANEL).click("Adjust position");
    assert_eq!(key(&mut c, "key-z.png"), ((7, 7).into(), 0, -32));
    c.open(EasyBuild::PANEL).click("Edit selection");
    assert_eq!(mouse_tip(&mut c), None);
    assert!(
        c.drawn()
            .iter()
            .all(|m| !matches!(m.drawing, Drawing::Image(_)))
    );
}

fn mouse_tip(c: &mut Client<EasyBuild>) -> Option<u8> {
    c.drawn().iter().find_map(|m| match &m.drawing {
        plugins::overlay::Drawing::Text { text, .. } if text.starts_with("Click an axis") => {
            Some(m.opacity)
        }
        _ => None,
    })
}

#[test]
fn move_mouse_hint_fades_once_and_leaves_the_handles_in_place() {
    let f = lamp(1, 7, 7, 0.);
    let mut c = room(std::slice::from_ref(&f));
    start(&mut c);
    pick(&mut c, &f);
    let panel = EasyBuild::PANEL;
    assert_eq!(mouse_tip(&mut c), None);
    c.open(panel).click("Adjust position");
    assert_eq!(mouse_tip(&mut c), Some(100));
    c.wait(Duration::from_millis(1500));
    c.open(panel).story();
    c.wait(Duration::from_millis(1100));
    assert!(matches!(mouse_tip(&mut c), Some(1..=99)));
    c.wait(Duration::from_millis(500));
    assert_eq!(mouse_tip(&mut c), None);
    assert_eq!(key(&mut c, "key-x.png").0, Tile::from((7, 7)));
    c.open(panel)
        .click("Edit selection")
        .click("Adjust position");
    assert_eq!(mouse_tip(&mut c), Some(100));
    c.click_tile((7, 7));
    assert_eq!(mouse_tip(&mut c), None);
    c.open(panel).click("Cancel move");
    assert!(c.drawn().is_empty());
}

#[test]
fn move_panel_opens_with_sliders_and_keeps_stack_details_behind_advanced() {
    let f = lamp(7, 3, 4, 0.);
    let mut c = room(&[f.clone(), helper()]);
    start(&mut c);
    pick(&mut c, &f);
    let p = EasyBuild::PANEL;
    c.click_tile((3, 4));
    let normal = c.open(p).story();
    assert!(normal.contains("Hide sliders") && normal.contains("Advanced"));
    for text in [
        "Pick stack tile",
        "Auto · spare",
        "Choose a new position",
        "Click a tile or use your Move shortcuts",
    ] {
        assert!(!normal.contains(text), "{normal}");
    }
    c.open(p).click("Hide sliders");
    assert!(c.open(p).shows("Show sliders"));
    c.open(p).click("Show sliders").click("Advanced");
    assert!(c.open(p).shows("Pick stack tile"));
    c.open(p).click("Pick stack tile");
    assert_eq!(c.plugin().mover.mode, Mode::Helper);
    c.open(p).click("Hide advanced");
    assert_eq!(c.plugin().mover.mode, Mode::Adjust);
    assert!(!c.open(p).shows("Pick stack tile"));
    c.open(p).click("Advanced").click("Pick stack tile");
    pick(&mut c, &helper());
    assert_eq!(c.plugin().mover.helper.as_ref().unwrap().id, helper().id);
    c.open(p).click("Hide sliders").click("Cancel move");
    assert!(c.plugin().mover.selected.is_empty());
    assert!(!c.plugin().mover.running());
    assert!(!c.done().iter().any(|a| a.contains("Furniture.move_to")));
    start(&mut c);
    pick(&mut c, &f);
    c.click_tile((3, 4));
    assert!(c.open(p).shows("Hide sliders"));
    assert!(!c.open(p).shows("Pick stack tile"));
}

#[test]
fn move_preview_links_precede_the_two_buttons_and_cancel_clears_the_preview() {
    let f = lamp(7, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    let p = EasyBuild::PANEL;
    c.click_tile((4, 4));
    let normal = c.open(p).story();
    let labels = [
        "Hover to move",
        "Reset",
        "Edit selection",
        "Move here",
        "Cancel move",
    ];
    let indices = labels.map(|label| normal.find(label).unwrap_or_else(|| panic!("{normal}")));
    assert!(indices.windows(2).all(|pair| pair[0] < pair[1]), "{normal}");
    assert!(!normal.contains("First tile") && !normal.contains("Stop keeps confirmed moves"));
    c.open(p).click("Hover to move");
    assert_eq!(c.plugin().mover.mode, Mode::Aim);
    c.open(p).click("Use axes to move");
    assert_eq!(c.plugin().mover.mode, Mode::Adjust);
    c.open(p).click("Reset");
    assert_eq!(c.plugin().mover.offset.x, 0);
    c.open(p).slide("X", 1);
    assert_eq!(c.plugin().mover.ghosts.len(), 1);
    c.open(p).click("Cancel move");
    assert!(c.plugin().mover.ghosts.is_empty());
    assert!(c.plugin().mover.selected.is_empty());
    assert!(!c.did(|| f.move_to((4, 4))));
}

#[test]
fn adjust_starts_pinned_until_hover_to_move_and_does_not_move_real_items() {
    let items = [lamp(1, 3, 4, 0.), lamp(2, 4, 4, 0.)];
    let mut c = room(&items);
    preview(&mut c, &items[0], (7, 6), 0.);
    preview(&mut c, &items[1], (8, 6), 0.);
    start(&mut c);
    for f in &items {
        pick(&mut c, f);
    }
    c.when(|| Pointer.tile(), Some((7, 6).into()));
    c.open(EasyBuild::PANEL).click("Adjust position");
    c.wait(TICK);
    assert_eq!(c.plugin().mover.mode, Mode::Adjust);
    assert_eq!(key(&mut c, "key-x.png").0, Tile::from((3, 4)));
    assert!(c.plugin().mover.ghosts.is_empty());
    c.open(EasyBuild::PANEL).click("Hover to move");
    assert_eq!(mouse_tip(&mut c), None);
    c.wait(TICK);
    assert_eq!(c.plugin().mover.mode, Mode::Aim);
    assert_eq!(c.plugin().mover.ghosts.len(), 2);
    assert_eq!(c.plugin().mover.offset.x, 4);
    assert_eq!(c.plugin().mover.offset.y, 2);
    assert!(c.click_tile((7, 6)).is_cancelled());
    c.when(|| Pointer.tile(), Some((10, 7).into()));
    c.wait(TICK);
    assert_eq!(c.plugin().mover.offset.x, 4);
    assert_eq!(key(&mut c, "key-x.png").0, Tile::from((7, 6)));
    c.open(EasyBuild::PANEL).click("Hover to move");
    c.wait(TICK);
    assert_eq!(c.plugin().mover.offset.x, 7);
    c.open(EasyBuild::PANEL).click("Use axes to move");
    assert_eq!(c.plugin().mover.mode, Mode::Adjust);
    assert!(!c.done().iter().any(|a| a.contains("Furniture.move_to")));
}

#[test]
fn raised_buttons_share_the_selected_plane_at_all_zoom_levels_without_painting_the_controls() {
    use plugins::overlay::Drawing;
    let f = lamp(11, 10, 10, 7.5);
    let mut c = room(std::slice::from_ref(&f));
    c.when(|| Room.height((10, 10)), Some(9.));
    c.when(|| Room.height((12, 10)), Some(9.));
    c.when(|| Room.height((10, 12)), Some(0.));
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL).click("Adjust position");
    for (zoom, pixels) in [
        (Zoom::Half, 16),
        (Zoom::Normal, 32),
        (Zoom::Double, 64),
        (Zoom::Four, 128),
        (Zoom::Eight, 256),
        (Zoom::Sixteen, 512),
    ] {
        c.when(|| Camera.zoom(), zoom);
        for mirrored in [true, false] {
            c.when(|| Camera.is_mirrored(), mirrored);
            let u = if mirrored { -pixels } else { pixels };
            let base = u * 3 / 2;
            let unit = if pixels == 512 { u / 2 } else { u };
            let at = Tile::from((10, 10));
            assert_eq!(key(&mut c, "key-x.png"), (at, 2 * unit, base + unit));
            assert_eq!(key(&mut c, "key-y.png"), (at, -2 * unit, base + unit));
            assert_eq!(key(&mut c, "key-z.png"), (at, 0, base - 2 * unit));
            let marks = c.drawn();
            assert!(marks.len() < 300);
            assert!(
                marks
                    .iter()
                    .all(|m| !matches!(m.drawing, Drawing::Line { .. }))
            );
        }
    }
}

#[test]
fn elevated_y_button_grabs_the_floor_behind_it_and_tracks_one_axis_on_steps() {
    let f = lamp(11, 9, 9, 4.);
    let mut c = room(std::slice::from_ref(&f));
    c.when(|| Room.height((9, 9)), Some(5.));
    preview(&mut c, &f, (9, 10), 4.);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL).click("Adjust position");
    // The projected Y control is (9,11,4), seen over (5,7,0).
    c.click_tile((5, 7));
    assert!(matches!(c.plugin().mover.mode, Mode::Axis(1, ..)));
    assert_eq!(key(&mut c, "key-y-down.png").0, Tile::from((9, 9)));
    c.when(|| Room.floor_height((6, 9)), Some(1.));
    c.when(|| Pointer.tile(), Some((6, 9).into()));
    c.wait(TICK);
    assert_eq!(c.plugin().mover.offset.x, 0);
    assert_eq!(c.plugin().mover.offset.y, 1);
    c.click_tile((6, 9));
    assert_eq!(c.plugin().mover.mode, Mode::Adjust);
    assert_eq!(key(&mut c, "key-y.png"), (Tile::from((9, 10)), -64, -96));
}

#[test]
fn move_starts_with_a_stacker_for_both_destination_paths() {
    let panel = EasyBuild::PANEL;
    for direct in [true, false] {
        let f = lamp(7, 3, 4, 2.);
        let mut c = room(&[f.clone(), helper()]);
        preview(&mut c, &f, (4, 4), 2.);
        start(&mut c);
        pick(&mut c, &f);
        if direct {
            c.click_tile((4, 4));
        } else {
            c.open(panel).click("Adjust position").slide("X", 1);
        }
        let m = &c.plugin().mover;
        assert!(m.offset.stack);
        assert!(m.helper.is_none() && m.options.drop_spare);
        assert_eq!(m.plan.moves[0].height, 2.);
        assert!(!c.did(|| f.move_to((4, 4))));
        c.open(panel).toggle("Use stacker").click("Reset");
        assert!(!c.plugin().mover.offset.stack);
    }
}

#[test]
fn move_rate_controls_the_confirmed_operation_only() {
    let f = lamp(7, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    let panel = EasyBuild::PANEL;
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.open(panel)
        .click("Settings")
        .click("Advanced")
        .slide("Step delay (ms)", 800)
        .click("Done");
    c.open(panel)
        .click("Adjust position")
        .toggle("Use stacker")
        .slide("X", 1)
        .click("Move here");
    c.say_yes();
    c.wait(Duration::from_millis(799));
    assert!(!c.did(|| f.move_to((4, 4))));
    c.wait(Duration::from_millis(1));
    assert!(c.did(|| f.move_to((4, 4))));
}

#[test]
fn z_adjustments_follow_ghost_height_instead_of_the_live_stack() {
    let f = lamp(11, 8, 8, 1.);
    let mut c = room(std::slice::from_ref(&f));
    c.when(|| Room.height((8, 8)), Some(4.));
    preview(&mut c, &f, (8, 8), 3.25);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .slide("Z", 2.25);
    assert_eq!(key(&mut c, "key-x.png").2, 56);
    assert_eq!(key(&mut c, "key-y.png").2, 56);
    assert_eq!(key(&mut c, "key-z.png").2, -40);
    c.click_tile((3, 3));
    assert!(matches!(c.plugin().mover.mode, Mode::Axis(2, ..)));
    assert_eq!(key(&mut c, "key-z-down.png").2, -40);
    c.click_tile((2, 2));
    assert_eq!(c.plugin().mover.offset.cm, 325);
    assert_eq!(key(&mut c, "key-z.png").2, -72);
}

#[test]
fn move_held_arrow_repeats_until_key_up_and_stops_in_settings() {
    let f = lamp(4, 5, 6, 1.);
    let mut c = room(&[f.clone(), helper()]);
    for x in 5..=10 {
        preview(&mut c, &f, (x, 6), 1.);
    }
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL).click("Adjust position");
    c.press(Key::Right);
    c.wait(Duration::from_millis(650));
    let moved = c.plugin().mover.offset.x;
    assert!(moved >= 3);
    c.happens(plugins::events::KeyRelease { key: Key::Right });
    c.wait(Duration::from_millis(400));
    assert_eq!(c.plugin().mover.offset.x, moved);
    c.press(Key::Left);
    c.open(EasyBuild::PANEL).click("Settings");
    c.wait(Duration::from_millis(700));
    assert_eq!(c.plugin().mover.offset.x, moved - 1);
    assert!(c.plugin().held_nudge.is_none());
}

#[test]
fn move_bindings_are_conditional_and_raw_arrows_never_nudge() {
    let f = lamp(4, 5, 6, 1.);
    let mut c = room(&[f.clone(), helper()]);
    assert!(!c.plugin().can_nudge(false));
    c.press(Key::Left);
    assert!(c.plugin().timer.is_stopped());
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL).click("Adjust position");
    assert!(c.plugin().can_nudge(false) && c.plugin().can_nudge(true));
    // Rustbbo can still send raw events after a user rebinds a shortcut.
    for key in [
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
        Key::PageUp,
        Key::PageDown,
    ] {
        assert!(
            !c.happens(KeyPress::new(key, Held::default()))
                .is_cancelled()
        );
        let offset = c.plugin().mover.offset;
        assert_eq!((offset.x, offset.y, offset.cm), (0, 0, 0));
    }
    c.open(EasyBuild::PANEL).toggle("Use stacker");
    assert!(c.plugin().can_nudge(false) && !c.plugin().can_nudge(true));
    c.press(Key::PageUp);
    assert_eq!(c.plugin().mover.offset.cm, 0);
    c.open(EasyBuild::PANEL).click("Settings");
    assert!(!c.plugin().can_nudge(false));
    c.press(Key::Right);
    assert_eq!(c.plugin().mover.offset.x, 0);
    c.press(Key::Escape);
    c.press(Key::Right);
    assert_eq!(c.plugin().mover.offset.x, 1);
    c.command(":abort");
    assert!(!c.plugin().can_nudge(false));
}

#[test]
fn signed_offsets_accept_centimetres_and_sync_with_arrow_keys() {
    let f = lamp(4, 5, 6, 1.);
    let mut c = room(&[f.clone(), helper()]);
    preview(&mut c, &f, (5, 6), 1.01);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL).click("Adjust position").click("+");
    assert_eq!(c.plugin().mover.offset.cm, 1);
    assert_eq!(c.plugin().mover.plan.moves[0].height, 1.01);
    c.open(EasyBuild::PANEL)
        .write("Z offset", "-0,01")
        .write("X offset", "-2")
        .write("Y offset", "+3");
    let step = &c.plugin().mover.plan.moves[0];
    assert_eq!(step.tile, Tile::from((3, 9)));
    assert_eq!(step.height, 0.99);
    c.open(EasyBuild::PANEL).click("-");
    assert_eq!(c.plugin().mover.offset.cm, -2);
    c.press(Key::Right);
    c.press(Key::Up);
    c.press(Key::PageUp);
    let offset = c.plugin().mover.offset;
    assert_eq!((offset.x, offset.y, offset.cm), (-1, 2, -1));
    c.press(Key::PageDown);
    c.press(Key::Left);
    c.press(Key::Down);
    let offset = c.plugin().mover.offset;
    assert_eq!((offset.x, offset.y, offset.cm), (-2, 3, -2));
    assert!(!c.done().iter().any(|a| a.contains("Furniture.move_to")));
}

#[test]
fn typing_invalid_or_partial_offsets_never_commits_a_stale_move() {
    let f = lamp(4, 5, 6, 1.);
    let mut c = room(&[f.clone(), helper()]);
    preview(&mut c, &f, (5, 6), 1.75);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .write("Z offset", ".75");
    for invalid in ["-", "0.001", "0e1", "80.01", "12..1", "-81"] {
        c.open(EasyBuild::PANEL).write("Z offset", invalid);
        assert!(c.open(EasyBuild::PANEL).shows("Z accepts"));
        assert_eq!(c.plugin().mover.offset.cm, 75);
    }
    c.open(EasyBuild::PANEL)
        .write("Z offset", "1.04")
        .write("X offset", "2.5");
    assert!(c.open(EasyBuild::PANEL).shows("whole number"));
    c.open(EasyBuild::PANEL).write("X offset", "2");
    assert_eq!(c.plugin().mover.offset.cm, 104);
    assert_eq!(c.plugin().mover.offset.x, 2);
    assert!(!c.plugin().mover.running());
    assert!(c.question().is_none());
}

#[test]
fn z_only_move_waits_for_the_actual_one_centimetre_room_update() {
    let f = lamp(4, 5, 6, 1.);
    let mut c = room(std::slice::from_ref(&f));
    let selected = sel(&[f]);
    let steps = [plan::Step {
        id: 4.into(),
        direction: Direction::North,
        tile: (5, 6).into(),
        height: 1.01,
    }];
    let mut r = Run::new(1, None).unwrap();
    let t = Terrain::default();
    assert!(r.tick(&selected, &steps, &t, &Default::default()).is_none());
    assert!(r.tick(&selected, &steps, &t, &Default::default()).is_none());
    assert_eq!(r.done, 0);
    c.when(|| Furniture.with_id(4.into()), Some(lamp(4, 5, 6, 1.01)));
    assert!(r.tick(&selected, &steps, &t, &Default::default()).is_some());
    assert_eq!(r.done, 1);
}

fn painted(c: &mut Client<EasyBuild>) -> BTreeMap<Tile, Color> {
    use plugins::overlay::{Anchor, Drawing};
    c.drawn()
        .into_iter()
        .filter_map(|m| match (m.at, m.drawing) {
            (Anchor::Tile(t), Drawing::Tile { color }) => Some((t, color)),
            _ => None,
        })
        .collect()
}

#[test]
fn marks_only_the_original_rotated_footprint_and_cleans_on_escape() {
    let mut f = lamp(7, 3, 4, 0.);
    f.direction = Direction::East;
    f.class.width = 2;
    let mut c = room(std::slice::from_ref(&f));
    preview(&mut c, &f, (6, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .write("X offset", "3");
    let tiles = painted(&mut c);
    assert_eq!(
        tiles.keys().copied().collect::<Vec<_>>(),
        vec![Tile::from((3, 4)), Tile::from((3, 5))]
    );
    assert!(tiles.values().all(|v| *v == Color::rgb(183, 132, 255)));
    c.press(Key::Escape);
    assert!(painted(&mut c).is_empty());
}

#[test]
fn ghost_overflow_marks_destinations_and_keeps_source_tiles_at_max_zoom() {
    let items: Vec<_> = (0..300)
        .map(|id| lamp(id + 1, 3 + id % 15, 4 + id / 15, 0.))
        .collect();
    let mut c = room(&items);
    c.change_room(|r| {
        r.width = 44;
        r.length = 32;
    });
    c.when(|| Camera.zoom(), Zoom::Sixteen);
    for f in &items {
        let p = f.tile.unwrap();
        preview(&mut c, f, (p.x + 16, p.y), 0.);
    }
    start(&mut c);
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .slide("Ghost limit", 200)
        .click("Done")
        .pick("Multi-select", "Area");
    c.click_tile((3, 4));
    c.click_tile((17, 23));
    assert_eq!(c.plugin().mover.selected.len(), 300);
    c.open(EasyBuild::PANEL)
        .click("Adjust position")
        .write("X offset", "16");
    assert_eq!(c.plugin().mover.plan.moves.len(), 300);
    assert_eq!(c.plugin().mover.ghosts.len(), 200);
    let tiles = painted(&mut c);
    assert_eq!(
        tiles
            .values()
            .filter(|v| **v == Color::rgb(183, 132, 255))
            .count(),
        300
    );
    assert_eq!(
        tiles
            .values()
            .filter(|v| **v == Color::rgb(255, 224, 85))
            .count(),
        100
    );
    assert!(c.drawn().len() <= 500);
    c.press(Key::Escape);
    assert!(c.plugin().mover.paints.is_empty());
    assert!(painted(&mut c).is_empty());
}

#[test]
fn include_and_exclude_can_refine_an_existing_area_without_losing_the_group() {
    let mut a = lamp(1, 3, 3, 0.);
    a.class.code = "wf_trg_enter".into();
    let mut b = lamp(2, 3, 4, 0.);
    b.class.code = "wf_act_move".into();
    let mut d = lamp(3, 3, 5, 0.);
    d.class.code = "chair_norja*4".into();
    let mut c = room(&[a.clone(), b.clone(), d.clone()]);
    start(&mut c);
    c.open(EasyBuild::PANEL).pick("Multi-select", "Area");
    c.click_tile((3, 3));
    c.click_tile((3, 5));
    assert_eq!(c.plugin().mover.selected.len(), 3);
    c.open(EasyBuild::PANEL)
        .click("Expand tools")
        .click("Filter by class")
        .click("Edit names")
        .write("Include only", "WF_*, chair_norja*3")
        .write("Exclude", "wf_trg_*");
    assert_eq!(c.plugin().mover.selected.len(), 1);
    assert!(c.plugin().mover.selected.contains_key(&b.id));
    assert_eq!(painted(&mut c).len(), 1);
    c.open(EasyBuild::PANEL)
        .write("Include only", "chair_norja*4");
    assert!(c.plugin().mover.selected.contains_key(&d.id));
    let story = c.open(EasyBuild::PANEL).click("Show icons").story();
    assert!(
        story.contains("furni \"chair_norja*4\"") && story.contains("link \"wf_trg_*\""),
        "{story}"
    );
    c.open(EasyBuild::PANEL).click("chair_norja*4");
    assert_eq!(c.plugin().mover.selected.len(), 2);
    c.open(EasyBuild::PANEL).click("Clear filters");
    assert_eq!(c.plugin().mover.selected.len(), 3);
    assert_eq!(painted(&mut c).len(), 3);
}

#[test]
fn settings_pick_classes_independently_for_move_and_copy() {
    let a = lamp(1, 3, 3, 0.);
    let mut b = lamp(2, 3, 3, 1.);
    b.class.code = "chair_norja*4".into();
    let mut c = room(&[a.clone(), b.clone()]);
    let panel = EasyBuild::PANEL;
    start(&mut c);
    c.open(panel).pick("Multi-select", "Stack");
    c.click_tile((3, 3));
    c.open(panel)
        .click("Settings")
        .toggle("Move / Pick up")
        .click("Pick to include");
    pick(&mut c, &a);
    pick(&mut c, &a);
    pick(&mut c, &b);
    assert_eq!(c.plugin().class_filter.include, "lamp, chair_norja*4");
    c.open(panel).click("Pick to exclude");
    pick(&mut c, &b);
    assert_eq!(c.plugin().mover.selected.len(), 2);
    c.open(panel)
        .click("Stop picking")
        .toggle("Move / Pick up")
        .toggle("Save");
    assert_eq!(c.plugin().mover.selected.len(), 1);
    assert!(c.plugin().mover.selected.contains_key(&a.id));
    c.open(panel).toggle("Move / Pick up");
    assert_eq!(c.plugin().mover.selected.len(), 2);
    assert!(c.open(panel).story().contains("Filter paused"));
    c.open(panel)
        .toggle("Move / Pick up")
        .click("Done")
        .tab("Presets")
        .click("nav_save");
    assert!(!c.open(panel).story().contains("Class filter on"));
    c.open(panel)
        .click("Settings")
        .click("Clear filters")
        .click("Done");
    assert!(c.plugin().class_filter.for_move);
    assert!(!c.plugin().class_filter.for_copy);
    assert!(!c.plugin().class_filter.active());
}

#[test]
fn filtering_a_pinned_move_clears_the_old_plan_and_ghosts() {
    let f = lamp(1, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    c.happens(map());
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.click_tile((4, 4));
    assert!(!c.plugin().mover.ghosts.is_empty());
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .click("Settings")
        .click("Edit names")
        .write("Exclude", "lamp")
        .click("Done");
    assert!(c.plugin().mover.ghosts.is_empty());
    assert!(c.plugin().mover.selected.is_empty());
    assert!(c.plugin().mover.plan.moves.is_empty());
    assert!(!c.did(|| f.move_to((4, 4))));
    c.open(panel)
        .click("Settings")
        .click("Clear filters")
        .click("Done");
    assert!(c.plugin().mover.selected.contains_key(&f.id));
}

#[test]
fn settings_refilter_selected_furniture_and_share_move_icon_edits_with_copy() {
    let lamp = lamp(1, 3, 3, 0.);
    let mut chair = lamp.clone();
    chair.id = 2.into();
    chair.class.code = "chair_norja*4".into();
    let mut c = room(&[lamp.clone(), chair.clone()]);
    let panel = EasyBuild::PANEL;
    start(&mut c);
    c.open(panel).pick("Multi-select", "Stack");
    c.click_tile((3, 3));
    assert_eq!(c.plugin().mover.selected.len(), 2);
    c.open(panel)
        .click("Settings")
        .click("Edit names")
        .write("Include only", "chair_*")
        .click("Done");
    assert_eq!(c.plugin().mover.selected.len(), 1);
    assert!(c.plugin().mover.selected.contains_key(&chair.id));
    c.open(panel)
        .click("Expand tools")
        .click("Edit class filter")
        .click("Clear filters")
        .click("Pick to exclude");
    pick(&mut c, &lamp);
    assert_eq!(c.plugin().mover.selected.len(), 1);
    c.open(panel).tab("Presets").click("nav_save");
    assert!(c.open(panel).story().contains("Class filter on"));
    assert_eq!(c.plugin().class_filter.exclude, "lamp");
    c.open(panel)
        .click("Settings")
        .click("Clear filters")
        .click("Done");
    assert!(!c.plugin().class_filter.active());
}

#[test]
fn picking_classes_from_room_items_does_not_select_them() {
    let a = lamp(1, 3, 3, 0.);
    let mut b = lamp(2, 3, 3, 1.);
    b.class.code = "table".into();
    let mut c = room(&[a.clone(), b.clone()]);
    start(&mut c);
    c.open(EasyBuild::PANEL)
        .pick("Multi-select", "By type")
        .click("Expand tools")
        .click("Filter by class")
        .click("Pick to include");
    pick(&mut c, &a);
    assert!(c.plugin().mover.selected.is_empty());
    assert_eq!(c.plugin().class_filter.include, "lamp");
    assert_eq!(c.plugin().mover.mode, Mode::Type);
    c.open(EasyBuild::PANEL).click("Pick to exclude");
    pick(&mut c, &b);
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("furni \"lamp\"") && story.contains("furni \"table\""),
        "{story}"
    );
    assert!(!story.contains("input \"Include only\"") && !story.contains("input \"Exclude\""));
    pick(&mut c, &b);
    assert!(c.plugin().mover.selected.is_empty());
    c.open(EasyBuild::PANEL).pick("Multi-select", "Stack");
    c.click_tile((3, 3));
    assert_eq!(c.plugin().mover.selected.len(), 1);
    assert!(c.plugin().mover.selected.contains_key(&a.id));
    c.open(EasyBuild::PANEL).click("lamp");
    assert_eq!(c.plugin().mover.selected.len(), 1);
    c.open(EasyBuild::PANEL).click("table");
    assert_eq!(c.plugin().mover.selected.len(), 2);
}

fn confirm_stacked(items: &[OwnedFurni]) -> Client<EasyBuild> {
    let f = lamp(1, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    c.when(
        || Room.tiles(),
        vec![(3, 4).into(), (4, 4).into(), (1, 1).into()],
    );
    c.when(|| Inventory.furni(), items.to_vec());
    preview(&mut c, &f, (4, 4), 0.);
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", "Drop a spare")
        .click("Done");
    start(&mut c);
    pick(&mut c, &f);
    c.click_tile((4, 4));
    c.open(EasyBuild::PANEL).click("Move here");
    assert!(!c.did(|| Inventory.place_at(-2, (1, 1))));
    c.say_yes();
    c.wait(TICK);
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
    assert!(!c.did(|| f.move_to((4, 4))));
    c
}

#[test]
fn move_reuses_both_spares_across_two_narrow_sections() {
    let panel = EasyBuild::PANEL;
    let mut items: Vec<_> = [5, 10, 15, 20]
        .into_iter()
        .enumerate()
        .map(|(i, y)| lamp(i as i32 + 1, 6, y, 0.))
        .collect();
    let mut c = room(&items);
    c.change_room(|r| r.length = 26);
    c.open(panel)
        .click("Settings")
        .pick("Stacking", "Drop a spare")
        .pick("Stack tile size", "4 × 4")
        .click("Done");
    let mut big = helper();
    big.class.code = "tile_stackmagic4x4".into();
    big.class.width = 4;
    big.class.length = 4;
    let mut small = helper();
    small.id = 89.into();
    small.class.code = "tile_stackmagic2".into();
    small.class.width = 2;
    small.class.length = 2;
    let owned = |id, f: &Furni| OwnedFurni {
        id,
        class: f.class.clone(),
        ..Default::default()
    };
    c.when(
        || Inventory.furni(),
        vec![owned(-1, &big), owned(-2, &small)],
    );
    c.when(
        || Room.tiles(),
        (1..=4)
            .flat_map(|x| (1..=4).map(move |y| Tile { x, y }))
            .collect(),
    );
    // Both narrow landings are on distinct 2x2 level sections.
    for y in [10, 20] {
        for at in [(6, y), (9, y), (7, y - 1), (7, y + 2)] {
            c.when(|| Room.floor_height(at), None);
        }
    }
    for f in &items {
        preview(&mut c, f, (7, f.tile.unwrap().y), 0.);
    }
    start(&mut c);
    for f in &items {
        pick(&mut c, f);
    }
    c.open(panel).click("Adjust position").slide("X", 1);
    c.open(panel).click("Move here");
    c.say_yes();
    let wait = Duration::from_secs(1);
    c.wait(wait);
    assert!(c.did(|| Inventory.place_at(-1, (1, 1))), "{:?}", c.done());
    let arrive = |c: &mut Client<EasyBuild>, tool: &Furni, id: i32, items: &[Furni]| {
        c.when(|| Furniture.with_id(tool.id), Some(tool.clone()));
        c.when(
            || Furniture.all(),
            items.iter().cloned().chain([tool.clone()]).collect(),
        );
        c.happens(FurniAdded {
            furni: tool.clone(),
        });
        c.happens(FurniGone {
            furni: owned(id, tool),
        });
        c.wait(wait);
    };
    arrive(&mut c, &big, -1, &items);
    for i in 0..4 {
        let y = items[i].tile.unwrap().y;
        if i == 1 {
            assert!(c.did(|| Inventory.place_at(-2, (1, 1))), "{:?}", c.done());
            arrive(&mut c, &small, -2, &items);
        }
        if i == 2 {
            assert!(c.did(|| small.move_to((1, 1))), "{:?}", c.done());
            assert!(!c.did(|| big.move_to((7, y))));
            small.tile = Some((1, 1).into());
            c.when(|| Furniture.with_id(small.id), Some(small.clone()));
            c.wait(wait);
        }
        let tool = if i % 2 == 0 { &mut big } else { &mut small };
        assert!(c.did(|| tool.move_to((7, y))), "step {i} {:?}", c.done());
        tool.tile = Some((7, y).into());
        c.when(|| Furniture.with_id(tool.id), Some(tool.clone()));
        c.wait(wait);
        assert!(c.did(|| items[i].move_to((7, y))), "{:?}", c.done());
        assert!(!c.did(|| Furniture.pick_up(big.id)));
        assert!(!c.did(|| Furniture.pick_up(small.id)));
        items[i].tile = Some((7, y).into());
        c.when(|| Furniture.with_id(items[i].id), Some(items[i].clone()));
        c.when(
            || Furniture.all(),
            items
                .iter()
                .cloned()
                .chain([big.clone()])
                .chain((i > 0).then_some(small.clone()))
                .collect(),
        );
        c.wait(wait);
    }
    assert_eq!(
        c.done().iter().filter(|a| a.contains("place_at")).count(),
        2
    );
    assert!(c.did(|| Furniture.pick_up(small.id)));
    c.when(|| Furniture.with_id(small.id), None);
    c.wait(wait);
    assert!(c.did(|| Furniture.pick_up(big.id)));
    c.when(|| Furniture.with_id(big.id), None);
    c.wait(wait);
    assert!(!c.plugin().mover.running());
}

#[test]
fn move_rolls_directly_onto_bare_floor_and_delays_the_spare_until_state_matches() {
    let panel = EasyBuild::PANEL;
    let a = lamp(1, 3, 4, 0.);
    let mut roller = lamp(2, 3, 5, 0.);
    roller.class.code = "hc_rllr".into();
    roller.state = 1;
    let mut c = room(&[a.clone(), roller.clone()]);
    let h = helper();
    let spare = OwnedFurni {
        id: -2,
        class: h.class.clone(),
        ..Default::default()
    };
    c.when(|| Inventory.furni(), vec![spare.clone()]);
    c.when(|| Room.tiles(), vec![(1, 1).into()]);
    preview(&mut c, &a, (4, 4), 0.);
    preview(&mut c, &roller, (4, 5), 0.);
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", "Drop a spare")
        .click("Done");
    start(&mut c);
    pick(&mut c, &a);
    pick(&mut c, &roller);
    c.open(panel).click("Adjust position").slide("X", 1);
    assert_eq!(c.plugin().mover.plan.moves[0].id, roller.id);
    c.open(panel).click("Move here");
    c.say_yes();
    c.wait(TICK);
    assert!(c.did(|| roller.move_to((4, 5))));
    assert!(!c.did(|| Inventory.place_at(-2, (1, 1))));
    roller.tile = Some((4, 5).into());
    roller.state = 0;
    c.when(|| Furniture.with_id(roller.id), Some(roller.clone()));
    c.when(|| Furniture.all(), vec![a.clone(), roller.clone()]);
    c.wait(TICK);
    assert!(c.did(|| Furniture.use_it(roller.id)));
    assert!(!c.did(|| Inventory.place_at(-2, (1, 1))));
    roller.state = 1;
    c.when(|| Furniture.with_id(roller.id), Some(roller.clone()));
    c.when(|| Furniture.all(), vec![a.clone(), roller.clone()]);
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-2, (1, 1))), "{:?}", c.done());
    assert!(!c.did(|| a.move_to((4, 4))));
    c.when(|| Furniture.with_id(h.id), Some(h.clone()));
    c.when(
        || Furniture.all(),
        vec![a.clone(), roller.clone(), h.clone()],
    );
    c.happens(FurniAdded { furni: h.clone() });
    c.happens(FurniGone { furni: spare });
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| h.move_to((4, 4))), "{:?}", c.done());
    assert!(!c.did(|| h.move_to((4, 5))));
}

#[test]
fn moving_a_roller_ignores_protected_and_negative_states() {
    for (policy, before, after) in [(0, 1, 0), (1, -1, 0), (1, 1, -1)] {
        let mut f = lamp(1, 3, 4, 0.);
        f.class.code = "hc_rllr".into();
        f.state = before;
        let mut c = room(std::slice::from_ref(&f));
        c.happens(crate::import_tests::object_policy(1, policy));
        preview(&mut c, &f, (4, 4), 0.);
        start(&mut c);
        pick(&mut c, &f);
        c.open(EasyBuild::PANEL)
            .click("Adjust position")
            .slide("X", 1);
        c.open(EasyBuild::PANEL).click("Move here");
        c.wait(TICK);
        assert!(c.did(|| f.move_to((4, 4))));
        f.tile = Some((4, 4).into());
        f.state = after;
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.when(|| Furniture.all(), vec![f.clone()]);
        c.wait(Duration::from_secs(1));
        assert!(!c.did(|| Furniture.use_it(f.id)));
        assert!(!c.plugin().mover.running());
    }
}

#[test]
fn unstackable_move_rechecks_empty_ground_even_for_a_zero_height_rug() {
    let mut roller = lamp(1, 3, 4, 0.);
    roller.class.code = "hc_rllr".into();
    let rug = lamp(2, 4, 4, 0.);
    let mut c = room(std::slice::from_ref(&roller));
    let selected = sel(std::slice::from_ref(&roller));
    for stack in [true, false] {
        let plan = plan::build(
            &selected,
            &[roller.clone(), rug.clone()],
            Offset {
                x: 1,
                stack,
                ..Default::default()
            },
            None,
            &Terrain::default(),
            None,
        )
        .unwrap();
        assert!(plan.blocked.contains_key(&roller.id));
    }
    preview(&mut c, &roller, (4, 4), 0.);
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", "Drop a spare")
        .click("Done");
    start(&mut c);
    pick(&mut c, &roller);
    c.click_tile((4, 4));
    c.open(EasyBuild::PANEL).click("Move here");
    c.say_yes();
    c.when(|| Furniture.all(), vec![roller.clone(), rug]);
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| roller.move_to((4, 4))));
    assert!(c.open(EasyBuild::PANEL).shows("Move paused"));
    c.open(EasyBuild::PANEL).click("Stop moving");
    c.wait(TICK);
    assert!(!c.plugin().mover.running());
    assert_eq!(c.plugin().mover.selected.len(), 1);
}

#[test]
fn move_uses_a_rotated_small_spare_when_only_a_strip_fits() {
    let f = lamp(1, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", "Drop a spare")
        .pick("Stack tile size", "4 × 4")
        .click("Done");
    let mut h = helper();
    h.class.code = "tile_stackmagic1".into();
    h.class.width = 2;
    h.direction = Direction::East;
    let small = OwnedFurni {
        id: -3,
        class: h.class.clone(),
        ..Default::default()
    };
    let mut large = small.clone();
    large.id = -2;
    large.class.code = "tile_stackmagic4x4".into();
    c.when(|| Inventory.furni(), vec![large, small.clone()]);
    c.when(|| Room.tiles(), vec![(1, 1).into(), (1, 2).into()]);
    for t in [(3, 4), (5, 4), (4, 3)] {
        c.when(|| Room.floor_height(t), Some(1.));
    }
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.click_tile((4, 4));
    c.open(EasyBuild::PANEL).click("Move here");
    c.say_yes();
    c.wait(TICK);
    assert!(
        c.did(|| Outgoing::PlaceObject.send("-3 1 1 2".to_string())),
        "{:?}",
        c.done()
    );
    c.when(|| Furniture.with_id(h.id), Some(h.clone()));
    c.when(|| Furniture.all(), vec![f.clone(), h.clone()]);
    c.happens(FurniAdded { furni: h.clone() });
    c.happens(FurniGone { furni: small });
    c.wait(Duration::from_secs(1));
    assert!(
        c.did(|| Furniture.move_to(h.id, (4, 4), Direction::East)),
        "{:?}",
        c.done()
    );
    h.tile = Some((4, 4).into());
    c.when(|| Furniture.with_id(h.id), Some(h.clone()));
    c.wait(TICK);
    assert!(c.did(|| f.move_to((4, 4))));
    assert!(!c.did(|| Furniture.pick_up(f.id)));
}

#[test]
fn move_spare_waits_for_receipts_then_picks_up_only_its_own_tile() {
    for cancel in [true, false] {
        let f = lamp(1, 3, 4, 0.);
        let mut h = helper();
        let owned = OwnedFurni {
            id: -2,
            class: h.class.clone(),
            ..Default::default()
        };
        let mut c = confirm_stacked(std::slice::from_ref(&owned));
        assert!(c.did(|| Inventory.place_at(-2, (1, 1))));
        if cancel {
            c.open(EasyBuild::PANEL).click("Stop moving");
        }
        c.when(|| Furniture.with_id(h.id), Some(h.clone()));
        c.when(|| Furniture.all(), vec![f.clone(), h.clone()]);
        c.happens(FurniAdded { furni: h.clone() });
        c.wait(TICK);
        assert!(!c.did(|| h.move_to((4, 4))));
        c.happens(FurniGone { furni: owned });
        c.wait(Duration::from_millis(440));
        if cancel {
            assert!(!c.did(|| h.move_to((4, 4))));
            assert!(!c.did(|| f.move_to((4, 4))));
        } else {
            assert!(
                c.did(|| h.move_to((4, 4))),
                "{}",
                c.open(EasyBuild::PANEL).story()
            );
            h.tile = Some((4, 4).into());
            c.when(|| Furniture.with_id(h.id), Some(h.clone()));
            c.wait(TICK);
            assert!(c.did(|| f.move_to((4, 4))));
            c.when(|| Furniture.with_id(f.id), Some(lamp(1, 4, 4, 0.)));
            c.wait(TICK);
            assert!(c.did(|| h.move_to((1, 1))));
            c.when(|| Furniture.with_id(h.id), Some(helper()));
            c.wait(TICK);
        }
        assert!(c.did(|| Furniture.pick_up(h.id)));
        assert!(!c.did(|| Furniture.pick_up(f.id)));
        c.when(|| Furniture.with_id(h.id), None);
        c.wait(TICK);
        assert!(!c.plugin().mover.running());
    }
}

#[test]
fn move_timeout_allows_placing_a_tile_and_does_not_repeat_the_request() {
    let panel = EasyBuild::PANEL;
    let mut c = confirm_stacked(&[OwnedFurni {
        id: -2,
        class: helper().class,
        ..Default::default()
    }]);
    assert!(
        c.open(panel)
            .shows("Waiting for an inventory stack tile at (1, 1)")
    );
    c.wait(Duration::from_secs(9));
    assert!(c.open(panel).shows("No inventory stack tile was confirmed"));
    assert!(!c.click_tile((1, 1)).is_cancelled());
    c.wait(Duration::from_secs(2));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Inventory.place_at"))
            .count(),
        1
    );
}

#[test]
fn move_manual_done_rechecks_size_and_owner_without_dropping_or_picking_up() {
    let panel = EasyBuild::PANEL;
    let mut c = confirm_stacked(&[]);
    let f = lamp(1, 3, 4, 0.);
    let mut h = helper();
    h.class.code = "tile_stackmagic2".into();
    c.when(|| Furniture.all(), vec![f.clone(), h.clone()]);
    assert!(c.open(panel).shows("Couldn't drop a stack tile"));
    c.open(panel).click("Done");
    assert!(c.open(panel).shows("No usable tile"));
    h.owner_id = 77;
    c.when(|| Furniture.all(), vec![f.clone(), h.clone()]);
    c.open(panel).pick("Stack tile size", "2 × 2").click("Done");
    assert!(c.open(panel).shows("No usable tile"));
    h.owner_id = 42;
    c.when(|| Furniture.all(), vec![f.clone(), h.clone()]);
    c.when(|| Furniture.with_id(h.id), Some(h.clone()));
    c.open(panel).click("Done");
    assert_eq!(c.plugin().stack_size, "2 × 2");
    assert!(c.plugin().mover.run.is_some());
    c.open(panel).click("Stop moving");
    c.wait(TICK);
    assert!(!c.plugin().mover.running());
    assert!(!c.did(|| Furniture.pick_up(h.id)));
    assert!(!c.done().iter().any(|call| call.contains("place_at")));
}

#[test]
fn move_abort_releases_the_panel_and_keeps_furniture_in_place() {
    let mut c = confirm_stacked(&[]);
    c.open(EasyBuild::PANEL).click("Abort");
    c.wait(TICK);
    assert!(!c.plugin().mover.running());
    assert!(
        !c.done()
            .iter()
            .any(|call| call.contains("place_at") || call.contains("Furniture.move_to"))
    );
}

#[test]
fn move_follows_natural_stacking_and_club_only_ignores_inventory() {
    for natural in [true, false] {
        let f = lamp(1, 3, 4, 0.);
        let mut c = room(std::slice::from_ref(&f));
        let panel = EasyBuild::PANEL;
        c.open(panel)
            .click("Settings")
            .pick("Furniture source", "Builders' Club only")
            .pick(
                "Stacking",
                if natural {
                    crate::supply::NATURAL
                } else {
                    crate::supply::SPARE
                },
            )
            .click("Done");
        c.when(|| Inventory.is_loaded(Belongings::Furni), false);
        let code = crate::supply::DEFAULT_STACK;
        c.builders_lend(code);
        c.when(
            || Furniture.class_named(code),
            Some(crate::import_tests::owned(-1, code).class),
        );
        c.happens(map());
        preview(&mut c, &f, (4, 4), 0.);
        start(&mut c);
        pick(&mut c, &f);
        c.click_tile((4, 4));
        assert_eq!(c.plugin().mover.offset.stack, !natural);
        c.open(panel).click("Move here");
        c.say_yes();
        c.wait(Duration::from_secs(1));
        assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
        assert_eq!(
            c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())),
            !natural
        );
        assert_eq!(c.did(|| f.move_to((4, 4))), natural);
    }
}

/// Measures local UI work only. Does not confirm any room actions.
#[test]
fn profile_ui_lab_selection_and_natural_preview() {
    use std::time::Instant;
    let items: Vec<_> = (0..180)
        .map(|i| lamp(i + 1, 2 + i % 15, 2 + i / 15, 0.))
        .collect();
    let mut c = room(&items);
    c.change_room(|r| {
        r.width = 64;
        r.length = 64;
    });
    let mut all = items.clone();
    all.extend((181..=5000).map(|id| lamp(id, id % 64, 32 + (id / 64) % 32, 0.)));
    c.when(|| Furniture.all(), all);
    let mut picks = Vec::new();
    let mut drags = Vec::new();
    let filter = ClassFilter::default();
    for _ in 0..7 {
        let mut m = Mover {
            room: Some(Room.info().unwrap().id),
            ..Default::default()
        };
        let start = Instant::now();
        for f in &items {
            m.group(vec![f.clone()], &filter);
        }
        picks.push(start.elapsed());
        assert_eq!(m.selected.len(), 180);
        m.offset.stack = false;
        m.offset.x = 18;
        m.rebuild();
        assert_eq!(m.plan.moves.len(), 180, "{}", m.message);
        let start = Instant::now();
        for x in 19..27 {
            c.wait(TICK);
            c.forget();
            m.offset.x = x;
            m.rebuild();
            assert_eq!(m.plan.moves.len(), 180);
            assert!(
                m.plan
                    .moves
                    .iter()
                    .all(|s| s.tile.x == m.selected[&s.id].tile.unwrap().x + x)
            );
        }
        drags.push(start.elapsed());
        m.clear_visuals();
        c.forget();
    }
    picks.sort_unstable();
    drags.sort_unstable();
    println!(
        "LAB_UI median of 7: 180 picks {:?}, 8 natural previews {:?} (5000 room items)",
        picks[3], drags[3]
    );
}

#[test]
fn lab_ui_type_height_and_tabs() {
    let mut items = [
        lamp(1, 3, 3, 0.),
        lamp(2, 3, 3, 1.),
        lamp(3, 3, 4, 2.),
        lamp(4, 4, 4, 1.),
    ];
    items[3].class.code = "chair".into();
    let mut c = room(&items);
    let p = EasyBuild::PANEL;
    start(&mut c);
    c.open(p).pick("Multi-select", "By type");
    pick(&mut c, &items[0]);
    assert_eq!(c.plugin().mover.selected.len(), 3);
    c.open(p).click("Expand tools").click("Filter by height");
    let panel = c.open(p).story();
    assert!(!panel.contains("Above Z") && !panel.contains("Below Z"));
    c.open(p).click("Above");
    pick(&mut c, &items[0]);
    assert_eq!(c.plugin().mover.selected, sel(&items[1..3]));
    c.open(p)
        .click("Below")
        .write("Height", "2.00")
        .click("Apply height");
    assert_eq!(c.plugin().mover.selected, sel(&items[1..2]));
    c.open(p).tab("Presets").click("nav_save");
    assert_eq!(c.plugin().mover.selected, sel(&items[1..2]));
    c.open(p)
        .tab("Build tools")
        .click("nav_move")
        .click("Reset height");
    assert_eq!(c.plugin().mover.selected, sel(&items[..3]));
}

#[test]
fn lab_ui_rotation_round_trip() {
    let items = [lamp(1, 3, 3, 1.), lamp(2, 4, 3, 1.)];
    let mut c = room(&items);
    c.when(
        || Furniture.shape("lamp"),
        Some(FurniShape {
            height: 1.,
            directions: vec![
                Direction::North,
                Direction::East,
                Direction::South,
                Direction::West,
            ],
        }),
    );
    let p = EasyBuild::PANEL;
    start(&mut c);
    c.open(p).click("Expand tools").click("Whole room");
    c.click_tile((7, 7));
    let before = c.plugin().mover.plan.moves.clone();
    assert_eq!(before.len(), 2);
    c.open(p).click("Turn right");
    assert!(
        c.plugin()
            .mover
            .plan
            .moves
            .iter()
            .any(|s| s.tile == Tile::from((7, 8)) && s.direction == Direction::East)
    );
    c.open(p).click("Turn left");
    assert_eq!(c.plugin().mover.plan.moves, before);
    assert!(!c.plugin().mover.running());
}

#[test]
fn lab_ui_actions_review_without_writing() {
    let items = [lamp(1, 3, 3, 1.)];
    let mut c = room(&items);
    let p = EasyBuild::PANEL;
    c.when(|| Wired.can_edit(), true);
    c.when(
        || Wired.variables(),
        ["@state", "@altitude"]
            .into_iter()
            .map(|name| WiredVariable {
                name: name.into(),
                holder: Holder::Furni,
                has_value: true,
            })
            .collect(),
    );
    start(&mut c);
    assert!(!c.open(p).shows("Set altitude"));
    pick(&mut c, &items[0]);
    c.open(p).click("Expand tools");
    let panel = c.open(p).story();
    assert!(!panel.contains("More actions"));
    assert!(!panel.contains("Preview pickup"));
    for action in ["Set altitude", "Set state", "nav_replace"] {
        assert!(panel.contains(action), "{panel}");
    }
    for (action, field, value) in [
        ("Set altitude", "Altitude (Z)", "1.01"),
        ("Set state", "State number", "2"),
    ] {
        c.open(p).click(action).write(field, value);
        assert!(c.open(p).shows("Apply to selection"));
        c.open(p).click("Back to selection");
    }
    c.open(p).click("nav_pickup").click("Preview pickup");
    assert!(c.open(p).shows("Confirm pickup"));
    c.open(p)
        .click("Back to selection")
        .click("nav_move")
        .click("nav_replace");
    assert!(c.open(p).shows("Click one example"));
    assert!(!c.plugin().mover.running());
}

#[test]
fn lab_ui_wall_selection_and_paste_options() {
    let mut wall = lamp(7, 1, 1, 0.);
    wall.id.on_wall = true;
    wall.class.on_wall = true;
    wall.tile = None;
    let mut c = room(std::slice::from_ref(&wall));
    let p = EasyBuild::PANEL;
    start(&mut c);
    assert!(!c.open(p).shows("Wall items"));
    pick(&mut c, &wall);
    assert!(c.open(p).click("nav_pickup").shows("Preview pickup"));
    assert!(c.open(p).shows("Multi-select"));
    c.open(p)
        .click("Expand tools")
        .toggle("Filter out wall items");
    assert!(c.plugin().mover.edit.walls.is_empty());
    assert!(
        !c.happens(Click::new(
            Target::Furni(wall.clone()),
            None,
            Held::default()
        ))
        .is_cancelled()
    );
    c.open(p).toggle("Filter out wall items");
    assert!(c.plugin().mover.edit.walls.contains_key(&wall.id));
    c.open(p).tab("Presets").click("nav_save");
    assert!(c.plugin().mover.selected.is_empty());
    assert!(c.plugin().mover.edit.walls.is_empty());
    assert!(
        !c.open(p)
            .tab("Presets")
            .click("nav_library")
            .shows("Placement options")
    );
    c.open(p).tab("Build tools").click("nav_placing");
    for label in [
        "Paste",
        "Override saved state",
        "Furniture class",
        "WIRED Inspect",
    ] {
        assert!(!c.open(p).shows(label));
    }
    assert!(!c.open(p).click("Settings").is_on("WIRED Inspect"));
    c.open(p).toggle("WIRED Inspect");
    assert!(c.did(|| Wired.ask_variables()));
    assert!(c.plugin().tool.wired_states);
    c.open(p).click("Done");
    assert!(!c.open(p).shows("WIRED Inspect"));
    c.happens(RoomLeft { id: 1 });
    assert!(!c.plugin().tool.wired_states);
}

#[test]
fn lab_ui_sample_state_and_height_without_writing() {
    let mut f = lamp(1, 2, 3, 1.25);
    f.state = 7;
    let mut c = room(&[f.clone()]);
    c.when(|| Wired.can_edit(), true);
    let p = EasyBuild::PANEL;
    start(&mut c);
    c.open(p)
        .tab("Build tools")
        .click("nav_placing")
        .toggle("Force state")
        .click("Copy state");
    pick(&mut c, &f);
    assert!(c.open(p).story().contains("Copied state 7"));
    c.open(p).toggle("Force altitude").click("Copy height");
    pick(&mut c, &f);
    assert!(c.open(p).story().contains("Copied height 1.25"));
    assert!(!c.open(p).shows("Hover to change altitude"));
    c.open(p).tab("Presets").click("nav_library");
    assert!(!c.open(p).story().contains("lamp will use state 7"));
    c.open(p).tab("Build tools").click("nav_placing");
    assert!(!c.open(p).story().contains("Hold over a piece"));
    assert!(c.done().iter().all(|v| !v.contains("set_value")));
}

#[test]
fn lab_ui_hover_preview_disarms_on_leave() {
    let f = lamp(1, 2, 3, 1.25);
    let mut c = room(std::slice::from_ref(&f));
    c.when(|| Wired.can_edit(), true);
    c.when(|| Pointer.target(), Target::Furni(f.clone()));
    let p = EasyBuild::PANEL;
    start(&mut c);
    c.open(p)
        .tab("Build tools")
        .click("nav_placing")
        .toggle("Force altitude")
        .number("Z", 2.0);
    c.when(|| Furniture.states("lamp"), vec![0, 1, 3]);
    assert!(!c.open(p).shows("Hover to change altitude"));
    assert_eq!(c.drawn().len(), 1);
    c.wait(Duration::from_millis(300));
    c.when(|| Pointer.target(), Target::Nothing);
    c.open(p);
    assert!(c.drawn().is_empty());
    c.open(p).tab("Build tools").click("nav_move");
    c.wait(Duration::from_millis(1000));
    assert!(c.done().iter().all(|v| !v.contains("set_value")));
}

#[test]
fn lab_ui_height_entry_and_sampling_do_not_move_or_lose_picks() {
    let items = [lamp(1, 1, 1, 0.), lamp(2, 1, 1, 1.25), lamp(3, 1, 1, 3.)];
    let mut c = room(&items);
    let p = EasyBuild::PANEL;
    start(&mut c);
    c.open(p)
        .click("Expand tools")
        .click("Whole room")
        .click("Filter by height");
    let panel = c.open(p).story();
    assert!(
        !panel.contains("1.25") && !panel.contains("3.00"),
        "{panel}"
    );
    c.open(p).write("Height", "1.234").click("Apply height");
    assert_eq!(c.plugin().mover.selected, sel(&items));
    c.open(p).write("Height", "1,25").click("Apply height");
    assert_eq!(c.plugin().mover.selected, sel(&items[1..2]));
    c.open(p).click("Below");
    pick(&mut c, &items[2]);
    assert_eq!(c.plugin().mover.selected, sel(&items[..2]));
    c.open(p)
        .tab("Presets")
        .click("nav_save")
        .click("Reset height");
    assert_eq!(c.plugin().mover.selected, sel(&items));
    assert!(!c.plugin().mover.running());
    assert!(c.done().iter().all(|v| !v.contains("set_value")));
}

#[test]
fn lab_ui_wall_direct_pick_and_offsets() {
    use plugins::packets::Write;
    let mut wall = lamp(14, 1, 1, 0.);
    wall.id.on_wall = true;
    wall.class.on_wall = true;
    wall.tile = None;
    let floor = lamp(1, 2, 2, 0.);
    let mut c = room(&[wall.clone(), floor.clone()]);
    let mut data = Vec::new();
    (1, 42, "", 1).write(&mut data);
    ("14", 21, ":w=1,0 l=19,24 l", "", -1, 2, 42).write(&mut data);
    c.happens(PacketIn::new(Incoming::Items, data));
    start(&mut c);
    pick(&mut c, &floor);
    pick(&mut c, &wall);
    assert_eq!(c.plugin().mover.paints[&wall.id], SELECTED);
    assert_eq!(c.plugin().mover.paints[&floor.id], SELECTED);
    let p = EasyBuild::PANEL;
    assert!(c.open(p).shows("Move on wall"));
    c.open(p).click("Right").click("Up");
    assert!(c.open(p).story().contains("offset 20, 23"));
    c.open(p)
        .write("Altitude (px)", "-10")
        .write("Horizontal (px)", "4");
    assert!(c.open(p).story().contains("offset 23, 34"));
    c.open(p)
        .toggle("Exact position")
        .write("Wall X", "3")
        .toggle("Right wall");
    assert!(c.open(p).story().contains("Right (3, 0)"));
    assert!(c.open(p).shows("Adjust floor position"));
    c.open(p)
        .click("Expand tools")
        .toggle("Filter out wall items");
    assert!(!c.open(p).shows("Move on wall"));
    assert!(c.open(p).shows("Adjust position"));
    assert!(c.plugin().mover.selected.contains_key(&floor.id));
    assert!(c.done().iter().all(|v| !v.contains("MoveWallItem")));
}

#[test]
fn lab_ui_combined_color_and_rotation() {
    let mut f = lamp(1, 2, 3, 1.);
    f.direction = Direction::East;
    let mut c = room(&[f.clone()]);
    c.when(|| Wired.can_edit(), true);
    c.when(|| Furniture.color(f.id), Some(Color::rgb(32, 64, 128)));
    let p = EasyBuild::PANEL;
    start(&mut c);
    c.open(p)
        .tab("Build tools")
        .click("nav_placing")
        .toggle("Force rotation")
        .toggle("Force recolor")
        .click("Copy color");
    pick(&mut c, &f);
    assert!(c.open(p).story().contains("#204080"));
    c.open(p).click("Copy rotation");
    pick(&mut c, &f);
    assert!(c.open(p).story().contains("Copied rotation 2"));
    c.open(p).toggle("On click").toggle("On drop");
    assert!(!c.open(p).shows("undo.png") && !c.open(p).shows("redo.png"));
    c.open(p).tab("Presets").click("nav_save");
    assert!(
        c.done()
            .iter()
            .all(|v| !v.contains("set_value") && !v.contains("recolor("))
    );
}

#[path = "picker_tests.rs"]
mod picker_tests;

#[path = "pattern_tests.rs"]
mod pattern_tests;

#[test]
fn lab_ui_replace_area_pattern_hides_only_matching_originals() {
    let mut items = [
        lamp(1, 2, 2, 1.25),
        lamp(2, 7, 2, 3.),
        lamp(3, 10, 10, 0.5),
        lamp(4, 11, 10, 0.5),
        lamp(5, 10, 11, 0.75),
        lamp(6, 11, 11, 1.),
        lamp(7, 3, 3, 1.),
    ];
    for f in &mut items[..2] {
        f.class.width = 2;
        f.class.length = 2;
        f.state = 3;
    }
    for (f, code) in items[2..].iter_mut().zip(["a", "b", "c", "d", "other"]) {
        f.class.code = code.into();
    }
    let mut c = room(&items);
    c.when(|| Wired.can_edit(), true);
    c.when(|| Inventory.furni(), vec![]);
    for f in &items[2..] {
        c.when(|| Furniture.color(f.id), None);
        c.when(
            || Furniture.class_named(&f.class.code),
            Some(f.class.clone()),
        );
    }
    let panel = EasyBuild::PANEL;
    start(&mut c);
    c.open(panel)
        .tab("Build tools")
        .click("nav_replace")
        .toggle("Whole room")
        .click("Pick original type");
    pick(&mut c, &items[0]);
    c.open(panel).pick("Replace in", "Area");
    c.click_tile((3, 3));
    c.click_tile((2, 2));
    assert!(c.open(panel).story().contains("1 matched"));
    c.open(panel).click("Pick area");
    c.click_tile((11, 11));
    c.click_tile((10, 10));
    assert!(c.open(panel).story().contains("4 per original"));
    assert_eq!(c.plugin().mover.paints[&items[0].id], SELECTED);
    for f in &items[2..6] {
        assert_eq!(c.plugin().mover.paints[&f.id], PATTERN);
        assert_eq!(PATTERN.opacity, Some(90));
        assert!(PATTERN.tint.is_some());
    }
    assert_eq!(c.plugin().mover.paints.len(), 5);
    let job = c.plugin().mover.replacement().unwrap();
    assert_eq!(job.originals, [items[0].clone()]);
    assert_eq!(job.origin, Tile::from((2, 2)));
    let data: crate::preset::Preset = serde_json::from_slice(&job.bytes).unwrap();
    assert_eq!(
        data.furni
            .iter()
            .map(|p| (
                p.class_name.as_str(),
                p.location.x,
                p.location.y,
                p.location.z
            ))
            .collect::<Vec<_>>(),
        [
            ("a", 0, 0, 1.25),
            ("b", 1, 0, 1.25),
            ("c", 0, 1, 1.5),
            ("d", 1, 1, 1.75)
        ]
    );
    c.open(panel).click("Preview replacements");
    for _ in 0..15 {
        c.wait(TICK);
        assert!(c.open(panel).shows("Replacement preview"));
        assert_eq!(c.plugin().active_tab, Some("Replace"));
    }
    assert!(c.did(|| Things::OneFurni(items[0].id).paint(&Paint::new().hide())));
    for f in &items[1..] {
        assert!(!c.did(|| Things::OneFurni(f.id).paint(&Paint::new().hide())));
    }
    let clears = |c: &Client<EasyBuild>| {
        c.done()
            .iter()
            .filter(|v| v.contains("Scenery.clean_all("))
            .count()
    };
    let before = clears(&c);
    c.open(panel).click("Edit replacement");
    assert!(clears(&c) > before);
    assert!(c.open(panel).story().contains("4 per original"));
    assert_eq!(
        c.plugin().mover.replacement().unwrap().originals,
        job.originals
    );
    c.open(panel).click("Preview replacements");
    c.wait(Duration::from_secs(1));
    c.press(Key::Escape);
    assert!(c.plugin().importing.is_none());
    assert!(c.open(panel).story().contains("4 per original"));
    c.open(panel).click("Preview replacements");
    c.wait(Duration::from_secs(1));
    c.open(panel).tab("Presets").click("nav_library");
    assert!(c.plugin().importing.is_none());
    assert!(c.open(panel).shows("From clipboard"));
    // Closing the window must not leave the original invisible.
    c.open(panel)
        .tab("Build tools")
        .click("nav_replace")
        .pick("Replace in", "Area");
    c.click_tile((2, 2));
    c.click_tile((3, 3));
    c.open(panel).click("Pick original type");
    pick(&mut c, &items[0]);
    c.open(panel).click("Pick area");
    c.click_tile((10, 10));
    c.click_tile((11, 11));
    c.open(panel).click("Preview replacements");
    c.wait(Duration::from_secs(1));
    assert!(c.plugin().replacement_preview());
    let before = clears(&c);
    c.close(panel);
    c.wait(Duration::from_secs(3));
    assert!(c.plugin().importing.is_none());
    assert!(clears(&c) > before);
    assert!(
        !c.done()
            .iter()
            .any(|v| v.contains("place_at") || v.contains("pick_up("))
    );
}

#[test]
fn replace_picker_allows_dropping_a_carried_stack_tile() {
    let item = lamp(1, 2, 2, 0.);
    let mut c = room(std::slice::from_ref(&item));
    let p = EasyBuild::PANEL;
    c.open(p)
        .tab("Build tools")
        .click("nav_replace")
        .pick("Replace in", "Items");
    for tile in [
        Carried::Furni(helper().class),
        Carried::Lent {
            class: helper().class,
            color: None,
        },
    ] {
        c.when(|| Inventory.carried(), Some(tile));
        assert!(!c.click_tile((1, 1)).is_cancelled());
        assert!(
            !c.happens(DoubleClick::new(
                Target::Furni(item.clone()),
                item.tile,
                Held::default()
            ))
            .is_cancelled()
        );
    }
    c.when(|| Inventory.carried(), None);
    pick(&mut c, &item);
    assert!(c.open(p).shows("1 item selected"));
}

#[test]
fn replace_target_radios_start_off_and_release_room_clicks_when_toggled_off() {
    let item = lamp(1, 2, 2, 0.);
    let mut c = room(std::slice::from_ref(&item));
    let p = EasyBuild::PANEL;
    c.open(p).tab("Build tools").click("nav_replace");
    assert!(!c.plugin().mover.capturing());
    assert!(!c.click_tile((1, 1)).is_cancelled());
    c.open(p).pick("Replace in", "Items");
    assert!(c.plugin().mover.capturing());
    pick(&mut c, &item);
    c.open(p).pick("Replace in", "Items");
    assert!(!c.plugin().mover.capturing());
    assert!(!c.click_tile((1, 1)).is_cancelled());
    c.open(p).pick("Replace in", "Area");
    assert!(c.click_tile((1, 1)).is_cancelled());
    c.open(p).pick("Replace in", "Area");
    assert!(!c.plugin().mover.capturing());
    assert!(!c.click_tile((2, 2)).is_cancelled());
}

#[test]
fn lab_ui_replace_empty_selection_never_falls_back_to_room() {
    let items = [lamp(1, 2, 2, 1.), lamp(2, 3, 3, 0.)];
    let mut c = room(&items);
    c.when(|| Furniture.color(items[1].id), None);
    start(&mut c);
    let p = EasyBuild::PANEL;
    c.open(p)
        .tab("Build tools")
        .click("nav_replace")
        .click("Pick original type");
    pick(&mut c, &items[0]);
    c.open(p).click("Pick items");
    pick(&mut c, &items[1]);
    assert!(c.plugin().mover.replacement().is_err());
    c.open(p).pick("Replace in", "Items");
    pick(&mut c, &items[0]);
    assert_eq!(
        c.plugin().mover.replacement().unwrap().originals,
        [items[0].clone()]
    );
    c.open(p).pick("Replace in", "Area");
    c.click_tile((8, 8));
    c.click_tile((9, 9));
    assert!(c.plugin().mover.replacement().is_err());
    c.open(p).click("Preview replacements");
    assert!(c.plugin().importing.is_none());
}

#[test]
fn lab_ui_replace_room_keeps_sample_rotation_and_color_at_each_original_height() {
    let mut items = [
        lamp(1, 2, 3, 1.),
        lamp(2, 5, 4, 3.75),
        lamp(3, 8, 7, 2.25),
        lamp(4, 7, 7, 2.75),
    ];
    items[0].state = 3;
    items[1].state = 7;
    items[1].direction = Direction::East;
    items[2].class.code = "panel_recolorable".into();
    items[3].class.code = "table".into();
    items[3].direction = Direction::West;
    let mut c = room(&items);
    c.when(|| Furniture.states("panel_recolorable"), (0..=7).collect());
    c.when(|| Furniture.states("table"), (0..=7).collect());
    let red = Color::rgb(251, 10, 40);
    for (f, color) in items
        .iter()
        .zip([Some(red), None, Some(Color::WHITE), None])
    {
        c.when(|| Furniture.color(f.id), color);
    }
    c.when(|| Furniture.palette(items[2].id), vec![red, Color::WHITE]);
    start(&mut c);
    let p = EasyBuild::PANEL;
    c.open(p)
        .tab("Build tools")
        .click("nav_replace")
        .toggle("Whole room")
        .click("Pick original type");
    pick(&mut c, &items[0]);
    assert_eq!(c.plugin().mover.paints.len(), 2);
    assert_eq!(c.plugin().mover.paints[&items[1].id], SELECTED);
    c.open(p).click("Pick items");
    for f in &items[2..] {
        pick(&mut c, f);
    }
    let job = c.plugin().mover.replacement().unwrap();
    let data: crate::preset::Preset = serde_json::from_slice(&job.bytes).unwrap();
    assert_eq!(job.origin, Tile::from((2, 3)));
    assert_eq!(
        data.furni
            .iter()
            .map(|f| (f.location.z, f.rotation, f.state.as_deref()))
            .collect::<Vec<_>>(),
        [
            (1.5, 6, Some("3")),
            (1., 0, Some("3")),
            (4.25, 6, Some("7")),
            (3.75, 0, Some("7"))
        ]
    );
    assert_eq!(data.recolorables[0]["furniId"], 2);
    assert_eq!(data.recolorables[0]["red"], "255");
    assert_eq!(data.recolorables[1]["furniId"], 4);
    assert_eq!(data.recolorables[1]["red"], "255");
}

#[test]
fn replacement_rejects_an_unstackable_sample_while_water_and_gates_are_normal() {
    for code in [
        "hc_rllr",
        "pet_breeding_cat",
        "bw_water_2",
        "bw_water_1",
        "fball_gate",
    ] {
        let old = lamp(1, 3, 4, 0.);
        let mut sample = lamp(2, 7, 8, 0.);
        sample.class.code = code.into();
        let mut c = room(&[old.clone(), sample.clone()]);
        c.when(|| Furniture.color(sample.id), None);
        c.when(|| Wired.can_edit(), true);
        start(&mut c);
        pick(&mut c, &old);
        c.open(EasyBuild::PANEL)
            .click("Expand tools")
            .click("nav_replace");
        pick(&mut c, &sample);
        if matches!(code, "hc_rllr" | "pet_breeding_cat") {
            let story = c.open(EasyBuild::PANEL).story();
            assert!(
                story.contains(&format!("Cannot replace with {code} at (3, 4)")),
                "{story}"
            );
            assert!(story.contains("empty, level floor"));
            assert!(c.plugin().importing.is_none());
        } else {
            assert!(c.plugin().importing.is_some(), "{code}");
        }
        assert!(!c.did(|| Furniture.pick_up(old.id)));
    }
}

#[test]
fn lab_ui_replacement_picker_prepares_two_ghosts_at_source_height() {
    let items = [lamp(1, 3, 3, 1.), lamp(2, 5, 5, 0.), lamp(3, 5, 5, 0.)];
    let mut c = room(&items);
    let p = EasyBuild::PANEL;
    c.when(|| Wired.can_edit(), true);
    c.when(|| Furniture.color(items[1].id), None);
    c.when(|| Furniture.color(items[2].id), None);
    c.when(
        || Furniture.class_named("lamp"),
        Some(items[0].class.clone()),
    );
    start(&mut c);
    pick(&mut c, &items[0]);
    c.open(p)
        .click("Expand tools")
        .click("nav_replace")
        .click("Pick original type");
    pick(&mut c, &items[0]);
    c.open(p).click("Pick items");
    for f in &items[1..] {
        pick(&mut c, f);
    }
    let job = c.plugin().mover.replacement().unwrap();
    let data: crate::preset::Preset = serde_json::from_slice(&job.bytes).unwrap();
    assert_eq!(job.origin, Tile::from((3, 3)));
    assert_eq!(data.furni.len(), 2);
    assert!(
        data.furni
            .iter()
            .all(|f| f.location.x == 0 && f.location.y == 0 && f.location.z == 1.)
    );
    c.open(p).click("Preview replacements");
    assert!(
        c.plugin()
            .importing
            .as_ref()
            .is_some_and(|job| job.replacement.is_some() && !job.placing())
    );
}

#[test]
fn menu_resumes_parked_highlights_and_let_them_expire_without_polling() {
    let f = lamp(1, 3, 4, 0.);
    for (section, button) in [("Build tools", "nav_move"), ("Presets", "nav_save")] {
        let mut c = room(std::slice::from_ref(&f));
        start(&mut c);
        pick(&mut c, &f);
        c.open(EasyBuild::PANEL).tab("Presets").click("nav_library");
        c.close(EasyBuild::PANEL);
        c.wait(Duration::from_secs(3));
        assert!(c.plugin().expiry.is_stopped());
        c.command(":ezbuilder");
        c.open(EasyBuild::PANEL).tab(section).click(button);
        assert!(c.plugin().timer.is_stopped());
        assert!(c.plugin().expiry.is_running());
        assert_eq!(c.plugin().mover.paints.get(&f.id), Some(&SELECTED));
        c.close(EasyBuild::PANEL);
        c.wait(Duration::from_secs(3));
        assert!(c.plugin().mover.paints.is_empty());
        assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
    }
}

#[test]
fn move_keeps_the_ghost_and_hidden_original_through_state_updates() {
    let mut f = lamp(1, 3, 4, 0.);
    let mut c = room(std::slice::from_ref(&f));
    c.happens(map());
    preview(&mut c, &f, (4, 4), 0.);
    start(&mut c);
    pick(&mut c, &f);
    c.click_tile((4, 4));
    let panel = EasyBuild::PANEL;
    let (handle, original) = c.plugin().mover.ghosts[&f.id].clone();
    c.forget();
    for state in 1..=5 {
        f.state = state;
        c.when(|| Furniture.all(), vec![f.clone()]);
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.happens(FurniChanged { furni: f.clone() });
        // Even a full recheck of the same destination must leave it alone.
        c.happens(map());
        c.wait(TICK);
        let m = &c.plugin().mover;
        assert_eq!(m.ghosts[&f.id].0, handle);
        assert_eq!(m.ghosts[&f.id].1, original);
        assert_eq!(m.paints[&f.id], Paint::new().hide());
        assert!(m.message.is_empty());
    }
    assert!(!c.did(|| handle.remove()));
    assert!(!c.did(|| Things::OneFurni(f.id).clean()));
    assert!(!c.did(|| Scenery.clean_all()));
    assert!(!c.done().iter().any(|call| call.contains("change_ghost(")));

    c.open(panel).slide("X", 2);
    let (id, moved) = c.plugin().mover.ghosts[&f.id].clone();
    assert_eq!(id, handle);
    assert_eq!(moved.tile, (5, 4).into());
    assert_eq!(moved.state, f.state);
    assert!(c.did(|| handle.change(&moved)));
    assert!(!c.did(|| handle.remove()));

    f.state += 1;
    c.when(|| Furniture.all(), vec![f.clone()]);
    c.open(panel).click("Move here");
    assert!(c.plugin().mover.running());
    f.state += 1;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.wait(TICK);
    assert!(c.did(|| f.move_to((5, 4))));
    f.tile = Some((5, 4).into());
    f.state += 1;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.wait(TICK);
    assert!(c.open(panel).shows("Moved 1 of 1."));
    assert!(!c.did(|| Furniture.use_it(f.id)));
    assert!(c.plugin().fade_timer.is_stopped());
}

#[test]
fn move_state_tolerance_does_not_hide_identity_or_position_changes() {
    let f = lamp(1, 3, 4, 0.);
    for change in 0..7 {
        let mut c = room(std::slice::from_ref(&f));
        c.happens(map());
        preview(&mut c, &f, (4, 4), 0.);
        start(&mut c);
        pick(&mut c, &f);
        c.click_tile((4, 4));
        let mut changed = f.clone();
        changed.state += 1;
        match change {
            0 => changed.owner_id += 1,
            1 => changed.class.code = "hc_rllr".into(),
            2 => changed.tile = Some((3, 5).into()),
            3 => changed.direction = Direction::East,
            4 => changed.height += 0.1,
            5 => changed.owner = "other".into(),
            _ => changed.id = 2.into(),
        }
        c.when(|| Furniture.all(), vec![changed.clone()]);
        c.open(EasyBuild::PANEL).click("Move here");
        assert!(!c.plugin().mover.running());
        assert!(c.plugin().mover.message.contains("selection changed"));
        assert!(!c.did(|| f.move_to((4, 4))));
        c.close(EasyBuild::PANEL);
        c.wait(Duration::from_secs(3));
        assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
        assert!(c.plugin().fade_timer.is_stopped());
    }
}

#[test]
fn lab_ui_drag_cache_refreshes_on_room_changes() {
    let items = [lamp(1, 3, 3, 1.)];
    let mut c = room(&items);
    let mut m = Mover {
        selected: sel(&items),
        room: Some(Room.info().unwrap().id),
        offset: Offset {
            x: 3,
            ..Default::default()
        },
        ..Default::default()
    };
    m.rebuild();
    assert_eq!(m.plan.moves.len(), 1);
    let mut next = items[0].clone();
    next.tile = Some((4, 4).into());
    c.when(|| Furniture.all(), vec![next]);
    m.invalidate();
    m.rebuild();
    assert!(m.plan.moves.is_empty());
    assert!(m.message.contains("selection changed"));
}

#[test]
fn lab_ui_wall_counts_only_for_whole_room() {
    let mut wall = lamp(7, 1, 1, 0.);
    wall.id.on_wall = true;
    wall.class.on_wall = true;
    wall.tile = None;
    wall.class.code = "poster".into();
    let items = vec![wall, lamp(1, 3, 3, 0.)];
    let full = crate::preset::Index::new(items.clone(), None).unwrap();
    let mut doc = full.layout.preset;
    assert_eq!(doc.wall_items.get("poster"), Some(&1));
    doc.furni.push(crate::preset::Place {
        id: 1,
        name: String::new(),
        class_name: "lamp".into(),
        rotation: 0,
        location: crate::preset::Location { x: 0, y: 0, z: 0. },
        state: None,
    });
    let mut reader = crate::reader::Reader::new(serde_json::to_vec(&doc).unwrap()).unwrap();
    while !reader.batch().unwrap() {}
    assert_eq!(reader.preset.wall_items, doc.wall_items);
    let area = crate::preset::Index::new(items, Some(Area::between((3, 3).into(), (3, 3).into())))
        .unwrap();
    assert!(area.layout.preset.wall_items.is_empty());
}

/// Repaint the same on-screen selection as the client would between cursor changes.
#[test]
fn profile_ui_lab_overlay_repaint() {
    use std::time::Instant;
    let items: Vec<_> = (0..300)
        .map(|id| lamp(id + 1, 3 + id % 15, 4 + id / 15, 0.))
        .collect();
    let mut c = room(&items);
    c.change_room(|r| {
        r.width = 44;
        r.length = 32;
    });
    start(&mut c);
    c.open(EasyBuild::PANEL).pick("Multi-select", "Area");
    c.click_tile((3, 4));
    c.click_tile((17, 23));
    assert_eq!(c.plugin().mover.selected.len(), 300);
    let mut samples = Vec::new();
    assert_eq!(painted(&mut c).len(), 300);
    assert_eq!(c.drawn().len(), 300);
    for _ in 0..7 {
        let start = Instant::now();
        for _ in 0..60 {
            assert_eq!(c.drawn().len(), 300);
        }
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    println!(
        "OVERLAY_UI median of 7: 60 redraws, 300 selected {:?}",
        samples[3]
    );
}

#[test]
fn lab_ui_large_selection_bounds_and_refreshes_overlay() {
    let items: Vec<_> = (0..1200)
        .map(|id| lamp(id + 1, 2 + id % 40, 2 + id / 40, 0.))
        .collect();
    let mut c = room(&items);
    c.change_room(|r| {
        r.width = 60;
        r.length = 60;
    });
    start(&mut c);
    let p = EasyBuild::PANEL;
    c.open(p).click("Expand tools").click("Whole room");
    assert_eq!(c.plugin().mover.selected.len(), 1200);
    assert_eq!(c.plugin().mover.paints.len(), 1200);
    assert_eq!(c.drawn().len(), 400); // Tile overlay only.
    c.open(p).pick("Multi-select", "Area");
    c.click_tile((1, 1));
    c.when(|| Pointer.tile(), Some((18, 18).into()));
    assert!(c.drawn().len() <= 500);
    c.open(p)
        .pick("Multi-select", "Items")
        .click("Clear selection");
    assert!(c.drawn().is_empty());
    pick(&mut c, &items[0]);
    assert_eq!(c.drawn().len(), 1);
    pick(&mut c, &items[0]);
    assert!(c.drawn().is_empty());
}

#[test]
fn lab_ui_rotation_reserves_full_turned_footprint() {
    let mut f = lamp(1, 3, 3, 1.);
    f.class.width = 3;
    let mut c = room(std::slice::from_ref(&f));
    c.when(
        || Furniture.shape("lamp"),
        Some(FurniShape {
            height: 1.,
            directions: vec![Direction::North, Direction::East],
        }),
    );
    let p = EasyBuild::PANEL;
    start(&mut c);
    pick(&mut c, &f);
    c.click_tile((7, 7));
    c.open(p).click("Turn right");
    assert_eq!(
        c.plugin().mover.targets(),
        [(7, 7).into(), (7, 8).into(), (7, 9).into()]
            .into_iter()
            .collect()
    );
    c.open(p).click("Turn left");
    assert_eq!(
        c.plugin().mover.targets(),
        [(7, 7).into(), (8, 7).into(), (9, 7).into()]
            .into_iter()
            .collect()
    );
    assert!(!c.plugin().mover.running());
}

#[test]
fn lab_ui_wall_save_keeps_positions_and_no_private_text() {
    use plugins::packets::Write;
    let mut wall = lamp(14, 1, 1, 0.);
    wall.id.on_wall = true;
    wall.class.on_wall = true;
    wall.class.code = "poster".into();
    wall.tile = None;
    let items = vec![wall, lamp(1, 2, 2, 0.)];
    let mut c = room(&items);
    let mut data = Vec::new();
    (1, 42, "private name", 1).write(&mut data);
    ("14", 21, ":w=1,0 l=19,24 l", "note contents", -1, 2, 42).write(&mut data);
    c.happens(PacketIn::new(Incoming::Items, data));
    let mut updates = Vec::new();
    (1, 2, 14, true).write(&mut updates);
    (1, 0, 19, 24).write(&mut updates);
    (2, 0, 3, 18, 200).write(&mut updates);
    c.happens(PacketIn::new(Incoming::WiredMovements, updates));
    assert_eq!(c.plugin().positions.by_id[&14].wire(), ":w=2,0 l=3,18 r");
    let index = crate::preset::Index::filtered(
        items,
        None,
        None,
        &ClassFilter::default(),
        None,
        &c.plugin().positions,
    )
    .unwrap();
    let json = serde_json::to_string(&index.layout.preset).unwrap();
    assert!(json.contains("wallPositions") && json.contains("poster"));
    assert!(!json.contains("private name") && !json.contains("note contents"));
    let mut remove = Vec::new();
    ("14", 42).write(&mut remove);
    c.happens(PacketIn::new(Incoming::ItemRemove, remove));
    assert!(c.plugin().positions.by_id.is_empty());
}

#[path = "acceptance.rs"]
mod acceptance;

#[test]
fn selections_use_local_ninety_percent_tint_and_clear_on_removal() {
    let f = lamp(1, 2, 2, 0.);
    let mut c = room(std::slice::from_ref(&f));
    start(&mut c);
    pick(&mut c, &f);
    let expected = Paint::new().show().tint(CYAN).opacity(90).outline(CYAN);
    assert!(c.did(|| Things::OneFurni(f.id).paint(&expected)));
    pick(&mut c, &f);
    assert!(c.did(|| Things::OneFurni(f.id).clean()));
    assert!(c.plugin().mover.paints.is_empty());
    assert!(!c.done().iter().any(|a| a.contains("recolor(")));
}

#[test]
fn early_pickup_matches_pattern_indices_even_when_placement_order_changes() {
    let mut old = [lamp(1, 2, 2, 0.), lamp(2, 3, 2, 0.)];
    old[1].class.code = "hc_rllr".into();
    let mut c = room(&old);
    let mut job = Replacement {
        room: Room.info().unwrap().id,
        origin: (2, 2).into(),
        bytes: vec![],
        originals: old.to_vec(),
        picked_early: Default::default(),
        pending_pickup: None,
    };
    // The roller switched on before its turn, without moving.
    let mut switched = old[1].clone();
    switched.state += 1;
    c.when(|| Furniture.with_id(old[1].id), Some(switched));
    assert!(job.unchanged());
    // Two pieces per original, placed out of order.
    assert!(!job.ready_for_drop(3, 4).unwrap());
    assert!(c.did(|| Furniture.pick_up(old[1].id)));
    c.when(|| Furniture.with_id(old[1].id), None);
    assert!(job.ready_for_drop(3, 4).unwrap());
    assert!(job.ready_for_drop(0, 4).unwrap());
    assert!(job.ready_for_drop(2, 4).unwrap());
    assert_eq!(job.remaining(), 1);
    assert!(job.unchanged());
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Furniture.pick_up("))
            .count(),
        1
    );
}

#[test]
fn rechecks_each_replacement_before_the_next_pickup() {
    let old = [lamp(1, 2, 2, 0.), lamp(2, 3, 2, 0.)];
    let new = [lamp(3, 2, 2, 0.), lamp(4, 3, 2, 0.)];
    let mut c = room(&[
        old[0].clone(),
        old[1].clone(),
        new[0].clone(),
        new[1].clone(),
    ]);
    let mut mover = Mover::default();
    let job = Replacement {
        room: Room.info().unwrap().id,
        origin: (2, 2).into(),
        bytes: vec![],
        originals: old.to_vec(),
        picked_early: Default::default(),
        pending_pickup: None,
    };
    let groups = BTreeMap::from([
        (old[0].id, vec![new[0].clone()]),
        (old[1].id, vec![new[1].clone()]),
    ]);
    for f in &old {
        c.when(|| Furniture.color(f.id), None);
    }
    mover.pickup_originals(&job, groups).unwrap();
    mover.batch_tick();
    assert!(c.did(|| Furniture.pick_up(old[0].id)));
    c.when(|| Furniture.with_id(old[0].id), None);
    c.when(|| Furniture.with_id(new[1].id), None);
    mover.batch_tick();
    assert!(!c.did(|| Furniture.pick_up(old[1].id)));
    assert!(mover.message.contains("Kept original"));
}

#[test]
fn failed_helper_return_waits_for_a_decision_then_can_be_left_in_place() {
    let f = lamp(1, 3, 4, 0.);
    let mut h = helper();
    let mut c = room(&[f.clone(), h.clone()]);
    let mut run = Run::new(1, Some(&h)).unwrap();
    let selected = sel(&[f]);
    let steps = [plan::Step {
        id: 1.into(),
        direction: Direction::North,
        tile: (5, 4).into(),
        height: 1.,
    }];
    let t = Terrain::default();
    let tick = |r: &mut Run| r.tick(&selected, &steps, &t, &Default::default());
    assert!(tick(&mut run).is_none());
    assert!(c.did(|| h.move_to((5, 4))));
    h.tile = Some((5, 4).into());
    c.when(|| Furniture.with_id(h.id), Some(h.clone()));
    assert!(tick(&mut run).is_none());
    assert!(!c.did(|| Furniture.move_to(1.into(), (5, 4), Direction::North)));
    h.height = 1.;
    c.when(|| Furniture.with_id(h.id), Some(h.clone()));
    c.when(|| Room.height((5, 4)), Some(1.));
    assert!(tick(&mut run).is_none());
    assert!(c.did(|| Furniture.move_to(1.into(), (5, 4), Direction::North)));
    c.when(|| Furniture.with_id(1.into()), Some(lamp(1, 5, 4, 1.)));
    assert!(tick(&mut run).is_none());
    assert!(c.did(|| h.move_to((1, 1))));

    c.when(|| Furniture.with_id(h.id), None);
    assert!(tick(&mut run).is_none());
    assert!(run.pause.is_some() && run.restoring);
    run.leave_helper();
    assert!(tick(&mut run).unwrap().contains("Check the stack tile"));
}
