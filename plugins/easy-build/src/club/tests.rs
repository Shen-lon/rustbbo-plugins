use super::*;
use crate::preset::{Location, Place, Preset};
use crate::supply::{Options, Source, Stock, Supply};
use plugins::packets::Write;
use plugins::prelude::{FurniClass, Furniture, OwnedFurni};
use plugins::testing::Client;

fn event(name: Incoming, fields: impl Write) -> PacketIn {
    let mut bytes = vec![];
    fields.write(&mut bytes);
    PacketIn::new(name, bytes)
}

fn loan(code: &str, at: (i32, i32), direction: Direction) {
    Inventory.place_lent_at(
        code,
        at,
        FurniLook {
            direction: Some(direction),
            ..Default::default()
        },
    );
}

#[test]
fn repeat_paste_rechecks_lending_and_charges_the_confirmed_loan_once() {
    use crate::EasyBuild;
    use plugins::prelude::{Camera, Cancel, Furni, FurniAdded, Wired, Zoom};
    let json =
        serde_json::json!({"furni":[{"id":1,"className":"chair*4","location":{"x":0,"y":0}}]});
    let mut c = Client::with(EasyBuild {
        source: "Builders' Club only".into(),
        stacking: crate::supply::NATURAL.into(),
        latest: json.to_string().into_bytes(),
        ..Default::default()
    });
    c.room_is_mine();
    c.when(|| Wired.can_edit(), true);
    c.when(|| Camera.zoom(), Zoom::Normal);
    c.when(|| Camera.is_mirrored(), false);
    let class = FurniClass {
        code: "chair*4".to_owned(),
        width: 1,
        length: 1,
        ..Default::default()
    };
    c.builders_lend("chair*4");
    crate::import_tests::mock_preview(&mut c, &json, (3, 4), 0.);
    c.when(|| Furniture.class_named("chair*4"), Some(class.clone()));
    let tick = Duration::from_secs(1);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_library")
        .click("Last copy");
    c.wait(Duration::from_secs(3));
    assert!(c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    c.happens(event(Incoming::BuildersClubSubscriptionStatus, (10, 10, 0)));
    c.happens(event(Incoming::BuildersClubFurniCount, 8));
    c.wait(tick);
    c.wait(tick);
    assert!(c.click_tile((3, 4)).is_cancelled());
    c.wait(tick);
    c.open(EasyBuild::PANEL).click("Paste here");
    assert!(c.question().is_none());
    c.wait(tick);
    assert!(c.did(|| loan("chair*4", (3, 4), Direction::North)));
    let chair = Furni {
        id: (i32::MAX - 100).into(),
        class,
        tile: Some((3, 4).into()),
        ..Default::default()
    };
    c.when(|| Furniture.with_id(chair.id), Some(chair.clone()));
    c.happens(event(Incoming::BuildersClubFurniCount, 9));
    c.happens(FurniAdded { furni: chair });
    c.wait(tick);
    let story = c.open(EasyBuild::PANEL).story();
    assert!(story.contains("Paste complete"), "{story}");
    assert_eq!(c.plugin().club.remaining(), Some(1));
    c.open(EasyBuild::PANEL).click("Back");
    c.forget();
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_library")
        .click("Last copy");
    c.open(EasyBuild::PANEL).click("Advanced information");
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("Paste preview") && story.contains("1 from BC"),
        "{story}"
    );
    assert!(!c.done().iter().any(|s| s.contains("Packets.send")));
    c.happens(event(Incoming::BuildersClubFurniCount, 10));
    c.click_tile((3, 4));
    c.wait(tick);
    c.open(EasyBuild::PANEL).click("Paste here");
    c.wait(tick);
    assert!(c.open(EasyBuild::PANEL).shows("capacity changed"));
    assert!(!c.done().iter().any(|s| s.contains("Packets.send")));
}

#[test]
fn short_lived_usage_is_retired_by_a_new_loan_and_expires() {
    let mut c = Client::with(crate::EasyBuild::default());
    let mut club = Club {
        count: Some(4),
        limit: Some(9),
        ..Default::default()
    };
    let codes = BTreeSet::from(["chair*4".to_owned()]);
    c.builders_lend("chair*4");
    c.when(
        || Furniture.class_named("chair*4"),
        Some(crate::import_tests::owned(-1, "chair*4").class),
    );
    let estimate = club.start_loans(2);
    club.cancel();
    assert!(club.begin(codes.clone(), true));
    club.finished_loans(estimate);
    assert_eq!(club.remaining(), Some(3));
    assert!(!club.begin(codes.clone(), true));
    assert!(club.class("chair*4").is_some());
    club.cancel();
    c.wait(REPEAT + Duration::from_secs(1));
    assert!(club.begin(codes, true));
}

#[test]
fn local_lookup_filters_aliases_and_walls_and_rechecks_lending_on_repeat() {
    let mut c = Client::with(crate::EasyBuild::default());
    let mut club = Club::default();
    let code = "bc_block_1_recolorable";
    let codes = BTreeSet::from([
        code.to_owned(),
        "name".into(),
        "wall".into(),
        "missing".into(),
    ]);
    for (name, actual, on_wall) in [
        (code, code, false),
        ("name", code, false),
        ("wall", "wall", true),
    ] {
        c.builders_lend(name);
        c.when(
            || Furniture.class_named(name),
            Some(FurniClass {
                code: actual.into(),
                on_wall,
                ..Default::default()
            }),
        );
    }
    assert!(club.begin(codes.clone(), false));
    assert!(!club.step(Duration::ZERO));
    assert!(c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
    assert_eq!(club.available.len(), 1);
    assert_eq!(club.class(code).unwrap().code, code);
    assert!(club.step(Duration::from_secs(2)));
    assert_eq!(club.remaining(), None);
    club.finished_loans(Some(2));
    c.when(|| Inventory.is_lent(code), false);
    assert!(!club.begin(codes, true));
    assert!(club.available.is_empty());
}

#[test]
fn distinct_types_are_checked_in_batches_and_unavailable_types_do_not_wait_for_usage() {
    let c = Client::with(crate::EasyBuild::default());
    let mut club = Club::default();
    let codes = (0..=BATCH).map(|i| format!("unavailable_{i}")).collect();
    assert!(club.begin(codes, false));
    assert!(!club.step(Duration::ZERO));
    assert_eq!(club.pending.len(), 1);
    assert!(club.step(Duration::ZERO));
    assert!(!c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    assert!(club.available.is_empty());
}

#[test]
fn ten_blocks_with_three_owned_and_five_free_loans_leave_two_missing() {
    let code = "bc_block_1_recolorable";
    let (_c, mut club, preset, mut inventory) = stock_fixture(&[code; 10], 5);
    let options = Options::from_settings("Prefer Builders' Club", crate::supply::NATURAL, "4 × 4");
    let mut stock = Stock::count(&preset, options);
    inventory.truncate(3);
    stock.add(inventory);
    assert!(stock.begin_club(options, &mut club, false));
    assert!(!club.step(Duration::ZERO));
    club.receive(&event(Incoming::BuildersClubFurniCount, 5));
    assert!(club.step(Duration::ZERO));
    assert_eq!(club.available.len(), 1);
    let cart = stock.allocate(&preset, options, &club).unwrap();
    assert_eq!(cart.missing, [format!("2 × {code}")]);
    assert_eq!(cart.capacity_shortage, 2);
    assert_eq!(cart.unavailable, BTreeSet::from([9, 10]));
}

#[test]
fn membership_capacity_uses_the_current_limit_and_handles_unavailability() {
    let mut club = Club::default();
    club.receive(&event(Incoming::BuildersClubFurniCount, 15));
    assert_eq!(club.remaining(), None);
    club.receive(&event(
        Incoming::BuildersClubSubscriptionStatus,
        (3600, 20, 200, 7200),
    ));
    assert_eq!(club.remaining(), Some(5));
    for count in [20, 21, -1] {
        club.receive(&event(Incoming::BuildersClubFurniCount, count));
        assert_eq!(club.remaining(), Some(0));
    }
}

fn stock_fixture(
    codes: &[&str],
    capacity: i32,
) -> (Client<crate::EasyBuild>, Club, Preset, Vec<OwnedFurni>) {
    let mut client = Client::with(crate::EasyBuild::default());
    let mut club = Club {
        count: Some(5),
        limit: Some(5 + capacity),
        ..Default::default()
    };
    let mut preset = Preset::default();
    let mut inventory = Vec::new();
    for (index, &code) in codes.iter().enumerate() {
        client.builders_lend(code);
        let id = index as i32 + 1;
        let class = FurniClass {
            code: code.into(),
            ..Default::default()
        };
        client.when(|| Furniture.class_named(code), Some(class.clone()));
        club.available.insert(code.into(), Rc::new(class.clone()));
        preset.furni.push(Place {
            id,
            class_name: code.into(),
            name: String::new(),
            rotation: 0,
            location: Location {
                x: id - 1,
                y: 0,
                z: 0.0,
            },
            state: None,
        });
        inventory.push(OwnedFurni {
            id: -id,
            class,
            ..Default::default()
        });
    }
    (client, club, preset, inventory)
}

#[test]
fn group_admin_paste_keeps_its_confirmed_bc_spare_until_done() {
    use crate::{
        EasyBuild,
        import_tests::{owned, placed, room},
    };
    use plugins::prelude::*;
    let panel = EasyBuild::PANEL;
    let code = "tile_stackmagic";
    let lamp = serde_json::json!({"furni":[{"id":1,"className":"lamp","location":{"x":0,"y":0}}]});
    let mut c = room(lamp, &["lamp"]);
    c.change_room(|r| {
        r.rights = RoomRights::Admin;
        r.owner = "Another builder".into();
    });
    c.builders_lend(code);
    c.when(|| Room.tiles(), vec![(1, 1).into()]);
    c.when(|| Room.height((1, 1)), Some(0.));
    c.when(|| Furniture.class_named(code), Some(owned(-2, code).class));
    c.open(panel)
        .click("Settings")
        .pick("Furniture source", "Prefer inventory")
        .pick("Stacking", "Drop a spare")
        .click("Done");
    c.open(panel)
        .tab("Presets")
        .click("nav_library")
        .click("From clipboard");
    let tick = Duration::from_secs(1);
    c.wait(Duration::from_secs(3));
    c.happens(event(Incoming::BuildersClubSubscriptionStatus, (10, 10, 0)));
    c.happens(event(Incoming::BuildersClubFurniCount, 1));
    c.wait(tick);
    assert!(
        c.click_tile((3, 4)).is_cancelled(),
        "{}",
        c.open(panel).story()
    );
    c.wait(tick);
    c.open(panel).click("Paste here");
    c.wait(tick);
    assert!(
        c.did(|| Inventory.place_lent_at(
            code,
            (1, 1),
            FurniLook {
                direction: Some(Direction::North),
                ..Default::default()
            }
        )),
        "{}",
        c.open(panel).story()
    );
    let spare = Furni {
        id: (i32::MAX - 90).into(),
        owner_id: 7,
        tile: Some((1, 1).into()),
        class: owned(-2, code).class,
        ..Default::default()
    };
    c.when(|| Furniture.with_id(spare.id), Some(spare.clone()));
    c.happens(FurniAdded {
        furni: spare.clone(),
    });
    c.wait(tick);
    assert!(
        !c.did(|| Furniture.pick_up(spare.id)),
        "{}",
        c.open(panel).story()
    );
    assert!(
        c.did(|| Inventory.place_at(-1, (3, 4))),
        "{}",
        c.open(panel).story()
    );
    placed(&mut c, owned(-1, "lamp"), 91, (3, 4));
    c.wait(tick);
    assert!(c.did(|| Furniture.pick_up(spare.id)));
    assert!(!c.did(|| Furniture.pick_up(91.into())));
}

#[test]
fn reserved_bc_tile_requires_a_live_loan_before_sending_a_drop() {
    use plugins::prelude::*;
    let code = "tile_stackmagic4x4";
    let (mut c, club, _, items) = stock_fixture(&[code], 1);
    c.room_is_mine();
    c.when(|| Inventory.is_lent(code), false);
    c.when(|| Inventory.furni(), items);
    let pad = Tile::from((1, 1));
    let offer = Supply::Club(club.class(code).unwrap().clone());
    for setting in ["Prefer Builders' Club", "Builders' Club only"] {
        let opts = Options::from_settings(setting, "Drop a spare", "4 × 4");
        let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
        let result = kit.prepare_drop(
            &Room.info().unwrap(),
            pad,
            None,
            Some(pad),
            Some(&offer),
            |_| false,
        );
        if setting == "Prefer Builders' Club" {
            assert!(matches!(result.unwrap().0.supply, Supply::Owned(_)));
        } else {
            assert!(result.err().unwrap().contains("BC cannot lend"));
        }
    }
    assert!(
        !c.done()
            .iter()
            .any(|s| s.contains("place_lent_at") || s.contains("BuildersClubPlaceRoomItem"))
    );
}

#[test]
fn missing_tile_rechecks_the_room_and_uses_the_preferred_source_once() {
    use plugins::prelude::*;
    let four = "tile_stackmagic4x4";
    for (setting, bc) in [
        ("Builders' Club only", true),
        ("Prefer Builders' Club", true),
        ("Prefer inventory", false),
        ("Inventory only", false),
    ] {
        let (mut c, club, _, items) = stock_fixture(&[four], 1);
        c.room_is_mine();
        c.when(
            || Me.about(),
            Some(Myself {
                id: 42,
                ..Default::default()
            }),
        );
        c.when(|| Inventory.furni(), items.clone());
        let pad = Tile::from((1, 1));
        let opts = Options::from_settings(setting, "Drop a spare", "4 × 4");
        let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
        let original = kit
            .choose(&Room.info().unwrap(), pad, None, Some(pad), None, |_| false)
            .unwrap();
        assert_eq!(matches!(original.supply, Supply::Club(_)), bc);
        let tile = Furni {
            id: if bc { 2147418140.into() } else { 81.into() },
            owner_id: 42,
            tile: Some(pad),
            class: items[0].class.clone(),
            ..Default::default()
        };
        kit.track(&tile);
        c.when(|| Furniture.with_id(tile.id), None);
        assert!(kit.recover(&tile, |_| false).unwrap());
        c.wait(Duration::from_millis(200));
        c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
        assert!(!kit.recover(&tile, |_| false).unwrap());
        assert!(!kit.busy());
        c.when(|| Furniture.with_id(tile.id), None);
        assert!(kit.recover(&tile, |_| false).unwrap());
        c.wait(Duration::from_secs(1));
        assert!(kit.recover(&tile, |_| false).unwrap());
        assert!(kit.busy());
        for _ in 0..3 {
            assert!(!kit.recover(&tile, |_| false).unwrap());
            assert!(kit.poll(false).unwrap().is_none());
        }
        assert_eq!(c.did(|| Inventory.place_at(-1, pad)), !bc);
        assert_eq!(
            c.did(|| Inventory.place_lent_at(
                four,
                (1, 1),
                FurniLook {
                    direction: Some(Direction::North),
                    ..Default::default()
                }
            )),
            bc
        );
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("Inventory.place_at")
                    || s.contains("Inventory.place_lent_at")
                    || s.contains("BuildersClubPlaceRoomItem"))
                .count(),
            1
        );
        let replacement = Furni {
            id: if bc { 2147418141.into() } else { 82.into() },
            ..tile.clone()
        };
        c.when(
            || Furniture.with_id(replacement.id),
            Some(replacement.clone()),
        );
        kit.added(&replacement);
        if !bc {
            kit.gone(&items[0]);
        }
        let next = kit.poll(false).unwrap().unwrap();
        assert_eq!(next.id, replacement.id);
        assert!(!kit.recover(&next, |_| false).unwrap());
    }
}

#[test]
fn both_spare_drops_obey_the_source_even_with_a_conflicting_cart_choice() {
    use plugins::prelude::*;
    let four = "tile_stackmagic4x4";
    let two = "tile_stackmagic2";
    for (setting, bc) in [
        ("Inventory only", false),
        ("Prefer inventory", false),
        ("Prefer Builders' Club", true),
        ("Builders' Club only", true),
    ] {
        let (mut c, club, _, mut items) = stock_fixture(&[four, two], 2);
        c.room_is_mine();
        c.when(
            || Me.about(),
            Some(Myself {
                id: 42,
                ..Default::default()
            }),
        );
        items[0].id = -1;
        items[1].id = -2;
        c.when(|| Inventory.furni(), items.clone());
        let home = Tile { x: 1, y: 1 };
        let info = Room.info().unwrap();
        let opts = Options::from_settings(setting, "Drop a spare", "4 × 4");
        let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
        let wrong = if bc {
            Supply::Owned(items[0].clone())
        } else {
            Supply::Club(club.class(four).unwrap().clone())
        };
        let first = kit
            .choose(&info, home, None, Some(home), Some(&wrong), |_| false)
            .unwrap();
        assert_eq!(first.code, four);
        first.start().unwrap().step(Clock.open_for()).unwrap();
        assert_eq!(c.did(|| Inventory.place_at(-1, home)), !bc, "{setting}");
        assert_eq!(
            c.did(|| Inventory.place_lent_at(
                four,
                (1, 1),
                FurniLook {
                    direction: Some(Direction::North),
                    ..Default::default()
                }
            )),
            bc,
            "{setting}"
        );
        let f = Furni {
            id: 81.into(),
            tile: Some(home),
            owner_id: 42,
            class: items[0].class.clone(),
            ..Default::default()
        };
        c.when(
            || Furniture.with_id(f.id),
            Some(Furni {
                tile: Some((5, 5).into()),
                ..f.clone()
            }),
        );
        let t = crate::stacker::Landing {
            at: (7, 7).into(),
            size: (1, 1),
            exclude: None,
        };
        for p in [(6, 7), (7, 6), (9, 7), (7, 9)] {
            c.when(|| Room.floor_height(p), None);
        }
        assert!(kit.request(&f, t).unwrap());
        kit.poll(false).unwrap();
        assert_eq!(c.did(|| Inventory.place_at(-2, home)), !bc, "{setting}");
        assert_eq!(
            c.did(|| Inventory.place_lent_at(
                two,
                (1, 1),
                FurniLook {
                    direction: Some(Direction::North),
                    ..Default::default()
                }
            )),
            bc,
            "{setting}"
        );
        assert!(!c.did(|| Furniture.pick_up(f.id)));
    }
}

#[test]
fn preferred_size_wins_and_club_loans_are_not_reused() {
    use plugins::prelude::*;
    let four = "tile_stackmagic4x4";
    let two = "tile_stackmagic2";
    for prefer_owned in [true, false] {
        let (mut c, club, _, mut inventory) = stock_fixture(&[four, two], 1);
        c.room_is_mine();
        c.when(
            || Me.about(),
            Some(Myself {
                id: 42,
                ..Default::default()
            }),
        );
        let mut small = inventory.pop().unwrap();
        small.id = -2;
        c.when(|| Inventory.furni(), vec![small.clone()]);
        let home = Tile { x: 1, y: 1 };
        let info = Room.info().unwrap();
        let pref = if prefer_owned {
            "Prefer inventory"
        } else {
            "Prefer Builders' Club"
        };
        let opts = Options::from_settings(pref, "Drop a spare", "4 × 4");
        let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
        let primary = Supply::Club(club.class(four).unwrap().clone());
        let first = kit
            .choose(&info, home, None, Some(home), Some(&primary), |_| false)
            .unwrap();
        assert_eq!(first.code, four);
        assert!(matches!(first.supply, Supply::Club(_)));
        let big = Furni {
            id: (i32::MAX - 100).into(),
            tile: Some(home),
            owner_id: 42,
            class: inventory[0].class.clone(),
            ..Default::default()
        };
        c.when(
            || Furniture.with_id(big.id),
            Some(Furni {
                tile: Some((5, 5).into()),
                ..big.clone()
            }),
        );
        for p in [(6, 7), (7, 6), (9, 7), (7, 9)] {
            c.when(|| Room.floor_height(p), None);
        }
        let t = crate::stacker::Landing {
            at: (7, 7).into(),
            size: (1, 1),
            exclude: None,
        };
        assert!(kit.request(&big, t).unwrap());
        kit.poll(false).unwrap();
        assert!(c.did(|| Inventory.place_at(-2, home)));
        assert!(!c.did(|| Furniture.pick_up(big.id)));
    }
}

#[test]
fn optional_smaller_tiles_respect_loan_limits_and_never_steal_reserved_inventory() {
    use plugins::prelude::{Inventory, Room, Tile};
    let (mut client, club, _, items) = stock_fixture(&["tile_stackmagic4x4", "tile_stackmagic"], 1);
    client.room_is_mine();
    client.when(|| Inventory.furni(), items.clone());
    let info = Room.info().unwrap();
    let at = Tile { x: 1, y: 1 };
    let target = crate::stacker::Landing {
        at: (6, 6).into(),
        size: (1, 1),
        exclude: None,
    };
    for t in [(5, 6), (6, 5), (7, 6), (6, 7)] {
        client.when(|| Room.floor_height(t), None);
    }
    let opts = Options::from_settings("Builders' Club only", "Drop a spare", "4 × 4");
    let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
    let chosen = kit
        .choose(&info, at, Some(target), Some(at), None, |_| false)
        .unwrap();
    assert_eq!(chosen.code, "tile_stackmagic");
    assert!(matches!(chosen.supply, Supply::Club(_)));
    let loan = Supply::Club(club.class("tile_stackmagic").unwrap().clone());
    let mut full = crate::stacker::Kit::new(opts, &club, &[loan]);
    assert!(
        full.choose(&info, at, Some(target), Some(at), None, |_| false)
            .is_none()
    );
    let owned = Options::from_settings("Inventory only", "Drop a spare", "4 × 4");
    let reserved = items.into_iter().map(Supply::Owned).collect::<Vec<_>>();
    let mut kit = crate::stacker::Kit::new(owned, &club, &reserved);
    assert!(
        kit.choose(&info, at, Some(target), Some(at), None, |_| false)
            .is_none()
    );
}

#[test]
fn partial_club_allocation_prioritizes_layout_items_over_the_spare_and_keeps_source_limits() {
    let (_client, mut club, mut preset, inventory) =
        stock_fixture(&["wf_act_toggle_state", "tile_stackmagic"], 1);
    // The helper is requested separately from the contents of the save.
    preset.furni.pop();
    let mut duplicate = preset.furni[0].clone();
    duplicate.id = 42;
    preset.furni.push(duplicate);
    let options = Options::from_settings("Builders' Club only", "Drop a spare", "1 × 1");
    let mut stock = Stock::count(&preset, options);
    stock.add(inventory);
    let failed = stock.allocate(&preset, options, &club).unwrap();
    assert!(failed.spare_missing && failed.items.is_empty());
    assert_eq!(failed.unavailable, BTreeSet::from([42]));
    assert_eq!(failed.capacity_shortage, 2);
    preset.furni.pop();
    let natural = Options::from_settings("Builders' Club only", "Don't use a stack tile", "1 × 1");
    stock.needed = Stock::count(&preset, natural).needed;
    let partial = stock.allocate(&preset, natural, &club).unwrap();
    assert_eq!((partial.club_count, partial.own_count), (1, 0));
    club.count = club.limit;
    let changed = stock.allocate(&preset, natural, &club).unwrap();
    assert_eq!(changed.unavailable, BTreeSet::from([1]));
}

#[test]
fn all_four_source_settings_apply_preferences_and_respect_exclusive_modes() {
    let (_client, mut club, preset, inventory) = stock_fixture(&["chair", "lamp"], 2);
    for (label, mode, prefer_loans) in [
        ("Inventory only", Source::Owned, false),
        ("Prefer inventory", Source::PreferOwned, false),
        ("Prefer Builders' Club", Source::PreferClub, true),
        ("Builders' Club only", Source::Club, true),
    ] {
        let options = Options::from_settings(label, "Natural stacking", "1 × 1");
        assert_eq!(options.source, mode);
        let mut stock = Stock::count(&preset, options);
        stock.add(inventory.clone());
        assert_eq!(stock.wanted(mode).len(), if prefer_loans { 2 } else { 0 });
        let cart = stock.allocate(&preset, options, &club).unwrap();
        assert!(cart.missing.is_empty() && cart.spare.is_none());
        assert_eq!(
            (cart.own_count, cart.club_count),
            if prefer_loans { (0, 2) } else { (2, 0) }
        );
    }
    // Now a chair is only available from inventory and the lamp only from BC.
    club.available.remove("chair");
    for source in [
        Source::Owned,
        Source::PreferOwned,
        Source::PreferClub,
        Source::Club,
    ] {
        let options = Options {
            source,
            ..Default::default()
        };
        let mut stock = Stock::count(&preset, options);
        stock.add(vec![inventory[0].clone()]);
        if source == Source::PreferOwned {
            assert_eq!(stock.wanted(source), BTreeSet::from(["lamp".into()]));
        }
        let cart = stock.allocate(&preset, options, &club).unwrap();
        match source {
            Source::Owned => assert_eq!(cart.missing, ["1 × lamp"]),
            Source::Club => assert_eq!(cart.missing, ["1 × chair"]),
            Source::PreferOwned | Source::PreferClub => {
                assert!(cart.missing.is_empty());
                assert!(matches!(
                    cart.items.as_slice(),
                    [Supply::Owned(_), Supply::Club(_)]
                ));
            }
        }
    }
}

#[test]
fn reserve_the_last_loan_for_a_missing_stack_tile_before_optional_loans() {
    let (_client, mut club, preset, inventory) = stock_fixture(&["chair", "tile_stackmagic"], 1);
    let options = Options::from_settings("Prefer Builders' Club", "Drop a spare", "1 × 1");
    let mut stock = Stock::count(&preset, options);
    assert_eq!(stock.needed["tile_stackmagic"], 2);
    stock.add(inventory.clone());
    let cart = stock.allocate(&preset, options, &club).unwrap();
    assert!(cart.missing.is_empty());
    assert_eq!((cart.own_count, cart.club_count), (2, 1));
    assert!(matches!(cart.items[0], Supply::Owned(_)));
    let tile = |s: &Supply| match s {
        Supply::ByKind(_) => panic!("a small inventory must reserve the original ID"),
        Supply::Owned(item) => {
            assert_eq!(item.id, -2);
            false
        }
        Supply::Club(offer) => {
            assert_eq!(offer.code, "tile_stackmagic");
            true
        }
    };
    assert_ne!(tile(&cart.items[1]), tile(cart.spare.as_ref().unwrap()));
    // Losing that last slot must block the whole import. A duplicate
    // inventory row cannot supply the spare and the preset item twice.
    club.count = club.limit;
    let mut stock = Stock::count(&preset, options);
    let mut rows = inventory.clone();
    rows.push(inventory[1].clone());
    stock.add(rows);
    let cart = stock.allocate(&preset, options, &club).unwrap();
    assert_eq!(cart.missing, ["1 × 1 stack tile"]);
    assert!(cart.spare_missing);
    assert_eq!(cart.capacity_shortage, 1);
    assert!(cart.items.is_empty() && cart.spare.is_none());
    let options = Options::from_settings("Prefer Builders' Club", "Choose in room", "1 × 1");
    let mut stock = Stock::count(&preset, options);
    stock.add(inventory);
    let cart = stock.allocate(&preset, options, &club).unwrap();
    assert!(cart.missing.is_empty() && cart.spare.is_none());
    assert_eq!((cart.own_count, cart.club_count), (2, 0));
}

#[test]
fn replace_prefers_bc_with_an_identical_inventory_copy_and_shows_actual_source() {
    use crate::EasyBuild;
    use plugins::prelude::*;
    let p = EasyBuild::PANEL;
    let mut c = plugins::testing::Client::with(EasyBuild {
        stacking: crate::supply::NATURAL.into(),
        ..Default::default()
    });
    c.room_is_mine();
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
    let class = FurniClass {
        code: "chair*4".into(),
        width: 1,
        length: 1,
        ..Default::default()
    };
    let old = Furni {
        id: 44.into(),
        owner_id: 42,
        class: FurniClass {
            code: "stool".into(),
            width: 1,
            length: 1,
            ..Default::default()
        },
        tile: Some((3, 4).into()),
        ..Default::default()
    };
    let sample = Furni {
        id: 45.into(),
        class: class.clone(),
        owner_id: 42,
        tile: Some((7, 8).into()),
        ..Default::default()
    };
    c.builders_lend("chair*4");
    c.when(
        || Inventory.furni(),
        vec![OwnedFurni {
            id: -7,
            class: class.clone(),
            ..Default::default()
        }],
    );
    c.when(|| Furniture.all(), vec![old.clone(), sample.clone()]);
    for f in [&old, &sample] {
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.when(|| Furniture.color(f.id), None);
    }
    let json =
        serde_json::json!({"furni":[{"id":1,"className":"chair*4","location":{"x":0,"y":0}}]});
    crate::import_tests::mock_preview(&mut c, &json, (3, 4), 0.);
    c.when(|| Furniture.class_named("chair*4"), Some(class.clone()));
    // A fresh install must choose BC even without opening Settings first.
    assert_eq!(c.plugin().source, "Prefer Builders' Club");
    assert_eq!(Source::default(), Source::PreferClub);
    assert_eq!(Source::parse(""), Source::PreferClub);
    c.command(":ezbuilder");
    c.open(p).pick("Multi-select", "Items");
    c.happens(Click::new(
        Target::Furni(old.clone()),
        old.tile,
        Held::default(),
    ));
    c.open(p).click("Expand tools").click("nav_replace");
    assert!(c.open(p).shows("Source · Prefer Builders' Club"));
    c.happens(Click::new(
        Target::Furni(sample.clone()),
        sample.tile,
        Held::default(),
    ));
    c.open(p).story();
    let tick = Duration::from_secs(1);
    for _ in 0..3 {
        c.wait(tick);
        c.open(p).story();
    }
    assert!(
        c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())),
        "{}",
        c.open(p).story()
    );
    c.happens(event(Incoming::BuildersClubSubscriptionStatus, (10, 10, 0)));
    c.happens(event(Incoming::BuildersClubFurniCount, 8));
    c.wait(tick);
    c.open(p).story();
    c.wait(tick);
    c.open(p).story();
    c.wait(tick);
    c.open(p).click("Advanced information");
    assert!(
        c.open(p).shows("1 from BC, 0 from inventory"),
        "{}",
        c.open(p).story()
    );
    c.open(p).click("Replace & pick up originals");
    c.wait(tick);
    assert!(c.did(|| loan("chair*4", (3, 4), Direction::North)));
    assert!(!c.did(|| Inventory.place_at(-7, (3, 4))));
    assert_eq!(c.plugin().source, "Prefer Builders' Club");
}

#[test]
fn unused_helper_loan_goes_to_the_preferred_bc_replacement() {
    let (_c, club, mut p, mut inventory) = stock_fixture(&["lamp", "tile_stackmagic4x4"], 1);
    p.furni.pop();
    inventory.pop();
    let options = Options::from_settings("Prefer Builders' Club", "Automatic", "4 × 4");
    let mut stock = Stock::count(&p, options);
    stock.add(inventory);
    let mut cart = stock.allocate(&p, options, &club).unwrap();
    assert!(matches!(cart.spare, Some(Supply::Club(_))));
    assert!(matches!(cart.items[0], Supply::Owned(_)));
    cart.release_unused_loan(&club);
    assert!(cart.spare.is_none());
    assert!(matches!(cart.items[0], Supply::Club(_)));
    assert_eq!((cart.own_count, cart.permanent_loans()), (0, 1));
}

#[test]
fn prefer_inventory_uses_only_one_loan_for_two_lamps_with_one_owned() {
    let (_c, club, p, mut inventory) = stock_fixture(&["lamp", "lamp"], 2);
    inventory.pop();
    let options = Options::from_settings("Prefer inventory", "Natural stacking", "4 × 4");
    let mut stock = Stock::count(&p, options);
    stock.add(inventory);
    let cart = stock.allocate(&p, options, &club).unwrap();
    assert_eq!((cart.own_count, cart.permanent_loans()), (1, 1));
    assert_eq!(cart.items.len(), 2);
    assert!(
        cart.items
            .iter()
            .any(|f| matches!(f, Supply::Owned(item) if item.id == -1))
    );
    assert!(cart.items.iter().any(|f| matches!(f, Supply::Club(_))));
}

#[path = "pattern_test.rs"]
mod pattern_test;

#[test]
fn forced_types_keep_inventory_when_bc_is_available_and_capacity_changes() {
    for mode in ["Prefer Builders' Club", "Builders' Club only"] {
        let (_c, club, mut p, items) =
            stock_fixture(&["lamp", "lamp", "chair", "tile_stackmagic4x4"], 10);
        p.furni.pop();
        let options = Options::from_settings(mode, "Automatic", "4 × 4");
        let mut stock = Stock::count(&p, options);
        stock.forced.insert("lamp".into());
        stock.add(items.clone());
        assert!(!stock.wanted_with_tools(options).contains("lamp"));
        let mut cart = stock.allocate(&p, options, &club).unwrap();
        assert!(matches!(cart.spare, Some(Supply::Club(_))));
        cart.release_unused_loan(&club);
        assert!(matches!(
            cart.items.as_slice(),
            [Supply::Owned(_), Supply::Owned(_), Supply::Club(_)]
        ));
        assert_eq!((cart.own_count, cart.permanent_loans()), (2, 1));
        let mut missing = Stock::count(&p, options);
        missing.forced.insert("lamp".into());
        missing.add(items[1..].to_vec());
        let cart = missing.allocate(&p, options, &club).unwrap();
        assert!(cart.forced_missing && cart.items.is_empty() && cart.unavailable.is_empty());
    }
}

#[test]
fn forced_saved_stack_tile_and_spare_have_separate_sources() {
    let code = "tile_stackmagic4x4";
    for mode in ["Prefer Builders' Club", "Builders' Club only"] {
        let (_c, club, p, items) = stock_fixture(&[code], 1);
        let options = Options::from_settings(mode, "Drop a spare", "4 × 4");
        let mut stock = Stock::count(&p, options);
        stock.forced.insert(code.into());
        stock.add(items);
        let cart = stock.allocate(&p, options, &club).unwrap();
        assert!(matches!(cart.items.as_slice(), [Supply::Owned(_)]));
        assert!(matches!(cart.spare, Some(Supply::Club(_))));
    }
}
