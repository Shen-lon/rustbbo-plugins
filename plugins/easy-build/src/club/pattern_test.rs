//! Confirm each placed color before collecting the original tile.
use super::event;
use crate::club::{Club, Product};
use plugins::testing::Client;

#[test]
fn replace_finds_a_new_bc_water_patch_even_without_an_added_event() {
    use crate::EasyBuild;
    use plugins::prelude::{
        Camera, Click, Duration, Furni, FurniClass, Furniture, Held, Incoming, Inventory, Me,
        Myself, Outgoing, Room, Target, Wired, Zoom,
    };
    let panel = EasyBuild::PANEL;
    let mut c = Client::with(EasyBuild {
        source: "Prefer Builders' Club".into(),
        stacking: crate::supply::NATURAL.into(),
        ..Default::default()
    });
    c.room_is_mine();
    c.change_room(|r| {
        r.width = 64;
        r.length = 64;
        r.door = None;
    });
    c.when(|| Wired.can_edit(), true);
    c.when(|| Camera.zoom(), Zoom::Normal);
    c.when(|| Camera.is_mirrored(), false);
    c.when(
        || Me.about(),
        Some(Myself {
            id: 42,
            ..Default::default()
        }),
    );
    c.when(|| Inventory.furni(), vec![]);
    let code = "bw_water_2";
    let mut seed = Club::default();
    seed.cache.status();
    seed.cache.page(
        8,
        vec![Product {
            label: code.into(),
            type_id: 3541,
            offer_id: 8744,
            free: false,
            extra: String::new(),
        }],
    );
    seed.cache.save();
    let at = (21, 43);
    let old = Furni {
        id: 44.into(),
        owner_id: 42,
        tile: Some(at.into()),
        height: 0.34,
        class: FurniClass {
            code: "stool".into(),
            width: 1,
            length: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    let sample = Furni {
        id: (i32::MAX - 100).into(),
        tile: Some((7, 8).into()),
        class: FurniClass {
            code: code.into(),
            width: 1,
            length: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    c.when(|| Room.height(at), Some(old.height));
    c.when(|| Room.floor_height(at), Some(0.));
    c.when(|| Furniture.all(), vec![old.clone(), sample.clone()]);
    c.when(|| Furniture.near(at, 0), vec![old.clone()]);
    for f in [&old, &sample] {
        c.when(
            || Furniture.class_named(&f.class.code),
            Some(f.class.clone()),
        );
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.when(|| Furniture.color(f.id), None);
    }
    let layout = serde_json::json!({"furni":[{"id":1,"className":code,"location":{"x":0,"y":0}}]});
    crate::import_tests::mock_preview(&mut c, &layout, at, old.height);
    c.command(":ezbuilder");
    c.open(panel).pick("Multi-select", "Items");
    c.happens(Click::new(
        Target::Furni(old.clone()),
        old.tile,
        Held::default(),
    ));
    c.open(panel).click("Expand tools").click("nav_replace");
    c.happens(Click::new(
        Target::Furni(sample.clone()),
        sample.tile,
        Held::default(),
    ));
    for _ in 0..15 {
        c.open(panel).story();
        c.wait(Duration::from_millis(200));
        if c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())) {
            break;
        }
    }
    c.happens(event(Incoming::BuildersClubSubscriptionStatus, (10, 20, 0)));
    c.happens(event(Incoming::BuildersClubFurniCount, 4));
    let tick = Duration::from_secs(1);
    for _ in 0..2 {
        c.open(panel).story();
        c.wait(tick);
    }
    c.open(panel).click("Advanced information");
    assert!(
        c.open(panel).shows("1 from BC, 0 from inventory"),
        "{}",
        c.open(panel).story()
    );
    c.open(panel).click("Replace & pick up originals");
    c.wait(tick);
    assert!(
        c.did(|| Outgoing::BuildersClubPlaceRoomItem.send((8, 8744, "", 21, 43, 0, false))),
        "{}",
        c.open(panel).story()
    );
    // A patch moved from elsewhere must not count as a new BC loan.
    let moved = Furni {
        tile: old.tile,
        height: old.height,
        ..sample.clone()
    };
    c.when(|| Furniture.near(at, 0), vec![old.clone(), moved.clone()]);
    c.when(|| Furniture.with_id(moved.id), Some(moved.clone()));
    c.when(|| Furniture.all(), vec![old.clone(), moved.clone()]);
    c.wait(tick);
    assert!(!c.did(|| Furniture.pick_up(old.id)));
    // Room refresh without FurniAdded. Only the new ID is eligible.
    let new = Furni {
        id: (i32::MAX - 101).into(),
        ..moved.clone()
    };
    c.when(|| Furniture.with_id(new.id), Some(new.clone()));
    c.when(|| Furniture.color(new.id), None);
    let all = vec![old.clone(), moved.clone(), new.clone()];
    c.when(|| Furniture.near(at, 0), all.clone());
    c.when(|| Furniture.all(), all);
    c.wait(Duration::from_secs(3));
    assert!(
        c.did(|| Furniture.pick_up(old.id)),
        "{}",
        c.open(panel).story()
    );
    assert!(!c.did(|| Furniture.pick_up(new.id)));
    assert!(!c.did(|| Furniture.pick_up(sample.id)));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("BuildersClubPlaceRoomItem"))
            .count(),
        1
    );
}

#[test]
fn replace_tile_with_four_bc_blocks_after_color_confirmation() {
    replace_blocks(true);
}

#[test]
fn late_block_color_after_timeout_does_not_pick_up_the_tile() {
    replace_blocks(false);
}

fn replace_blocks(confirm_in_time: bool) {
    use crate::EasyBuild;
    use plugins::prelude::{
        Camera, Click, Color, Direction, Duration, Furni, FurniAdded, FurniClass, Furniture, Ghost,
        GhostId, Held, Incoming, Inventory, Me, Myself, Outgoing, Room, Target, Wired, Zoom,
    };
    let p = EasyBuild::PANEL;
    let mut c = Client::with(EasyBuild {
        source: "Prefer Builders' Club".into(),
        stacking: crate::supply::NATURAL.into(),
        ..Default::default()
    });
    c.room_is_mine();
    c.change_room(|r| {
        r.width = 16;
        r.length = 16;
        r.door = None;
    });
    c.when(|| Wired.can_edit(), true);
    c.when(|| Camera.zoom(), Zoom::Normal);
    c.when(|| Camera.is_mirrored(), false);
    c.when(
        || Me.about(),
        Some(Myself {
            id: 42,
            ..Default::default()
        }),
    );
    c.when(|| Inventory.furni(), vec![]);
    let code = "bc_block_1_recolorable";
    let class = FurniClass {
        code: code.into(),
        width: 1,
        length: 1,
        ..Default::default()
    };
    let mut seed = Club::default();
    seed.cache.status();
    seed.cache.page(
        8,
        vec![Product {
            label: code.into(),
            type_id: 19349,
            offer_id: 35203,
            free: true,
            extra: String::new(),
        }],
    );
    seed.cache.save();
    let old = Furni {
        id: 44.into(),
        owner_id: 42,
        tile: Some((3, 4).into()),
        class: FurniClass {
            code: "tile".into(),
            width: 2,
            length: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    let colors = [
        Color::rgb(255, 0, 0),
        Color::WHITE,
        Color::WHITE,
        Color::rgb(0, 0, 255),
    ];
    let directions = [
        Direction::North,
        Direction::East,
        Direction::West,
        Direction::South,
    ];
    let mut all = vec![old.clone()];
    c.when(|| Furniture.class_named(code), Some(class.clone()));
    c.when(|| Furniture.class_named("tile"), Some(old.class.clone()));
    c.when(|| Furniture.with_id(old.id), Some(old.clone()));
    c.when(|| Furniture.color(old.id), None);
    for (i, &dir) in directions.iter().enumerate() {
        let n = i as i32;
        let f = Furni {
            id: (i32::MAX - 100 - n).into(),
            tile: Some((8 + n % 2, 9 + n / 2).into()),
            direction: dir,
            class: class.clone(),
            ..Default::default()
        };
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.when(|| Furniture.color(f.id), Some(colors[i]));
        let at = (3 + n % 2, 4 + n / 2);
        c.when(|| Room.height(at), Some(0.));
        c.when(|| Room.floor_height(at), Some(0.));
        let ghost = Ghost::new(code, at)
            .direction(dir)
            .height(0.)
            .tint(colors[i])
            .paint(crate::style::Style::default().paint().unwrap());
        c.when(|| ghost.show(), GhostId(500 + i as u32));
        all.push(f);
    }
    c.when(|| Furniture.all(), all.clone());
    c.command(":ezbuilder");
    c.open(p).pick("Multi-select", "Items");
    c.happens(Click::new(
        Target::Furni(old.clone()),
        old.tile,
        Held::default(),
    ));
    c.open(p)
        .click("Expand tools")
        .click("nav_replace")
        .click("Pick area");
    c.click_tile((9, 10));
    c.click_tile((8, 9));
    c.open(p).click("Preview replacements");
    let tick = Duration::from_secs(1);
    for _ in 0..15 {
        c.open(p).story();
        c.wait(Duration::from_millis(200));
        if c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())) {
            break;
        }
    }
    assert!(c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    c.happens(event(Incoming::BuildersClubSubscriptionStatus, (10, 20, 0)));
    c.happens(event(Incoming::BuildersClubFurniCount, 4));
    for _ in 0..2 {
        c.open(p).story();
        c.wait(tick);
    }
    c.open(p).click("Advanced information");
    assert!(
        c.open(p).shows("4 from BC, 0 from inventory"),
        "{}",
        c.open(p).story()
    );
    c.open(p).click("Replace & pick up originals");
    let mut seen = [false; 4];
    for _ in 0..4 {
        c.wait(tick);
        let sent = (0..4).find(|&i| {
            let n = i as i32;
            !seen[i]
                && c.did(|| {
                    Outgoing::BuildersClubPlaceRoomItem.send((
                        8,
                        35203,
                        "",
                        3 + n % 2,
                        4 + n / 2,
                        directions[i] as i32,
                        false,
                    ))
                })
        });
        let i = sent.unwrap_or_else(|| panic!("{} {:?}", c.open(p).story(), c.done()));
        seen[i] = true;
        let n = i as i32;
        let f = Furni {
            id: (i32::MAX - 200 - n).into(),
            tile: Some((3 + n % 2, 4 + n / 2).into()),
            direction: directions[i],
            class: class.clone(),
            ..Default::default()
        };
        c.when(|| Furniture.color(f.id), Some(Color::rgb(0, 255, 0)));
        c.when(|| Furniture.palette(f.id), colors.to_vec());
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        all.push(f.clone());
        c.when(|| Furniture.all(), all.clone());
        c.happens(FurniAdded { furni: f.clone() });
        c.wait(Duration::from_millis(450));
        assert!(
            c.did(|| Furniture.recolor(f.id, colors[i])),
            "{}",
            c.open(p).story()
        );
        if seen.iter().all(|v| *v) {
            assert!(!c.did(|| Furniture.pick_up(old.id)));
            if !confirm_in_time {
                c.wait(Duration::from_secs(3));
                assert!(c.open(p).shows("Originals kept"));
            }
        }
        let [r, g, b] = crate::colors::channels(colors[i]).map(i16::from);
        c.when(|| Furniture.color(f.id), Some(colors[i]));
        c.happens(event(
            Incoming::FurniRecolorUpdate,
            (1, 1, f.id.number, r, g, b),
        ));
    }
    c.wait(tick);
    if !confirm_in_time {
        assert!(!c.did(|| Furniture.pick_up(old.id)));
        assert!(c.open(p).shows("Pick up 1 original"));
        return;
    }
    assert!(c.did(|| Furniture.pick_up(old.id)), "{}", c.open(p).story());
    c.when(|| Furniture.with_id(old.id), None);
    all.remove(0);
    c.when(|| Furniture.all(), all.clone());
    c.wait(tick);
    assert!(all.iter().all(|f| !c.did(|| Furniture.pick_up(f.id))));
    assert!(!c.open(p).shows("undo.png"));
}
