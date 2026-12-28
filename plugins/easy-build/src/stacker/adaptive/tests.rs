use super::*;
use plugins::testing::Client;

#[test]
fn spare_scan_keeps_the_fallback_if_the_reserved_tile_disappears() {
    let mut c = Client::with(crate::EasyBuild::default());
    let mut kit = Kit {
        options: Options::from_settings("Inventory only", "Drop a spare", "4 × 4"),
        ..Default::default()
    };
    let spare = OwnedFurni {
        id: -10,
        class: FurniClass {
            code: "tile_stackmagic4x4".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let fallback = OwnedFurni {
        id: -11,
        ..spare.clone()
    };
    c.when(|| Inventory.is_loaded(Belongings::Furni), true);
    c.when(|| Inventory.furni(), vec![fallback.clone(), spare.clone()]);
    let primary = Supply::Owned(spare.clone());
    assert!(kit.read_initial_stock(Some(&primary)));
    kit.gone(&spare);
    assert!(kit.read_initial_stock(Some(&primary)));
    assert!(!kit.read_initial_stock(Some(&primary)));
    assert!(
        matches!(kit.initial_stock.as_ref().unwrap().stock.get("tile_stackmagic4x4"),
        Some(Supply::Owned(f)) if f.id == fallback.id)
    );
    kit.gone(&fallback);
    assert!(kit.initial_stock.unwrap().stock.is_empty());
}

#[test]
fn missing_parked_tile_is_replaced_only_when_needed() {
    let mut c = Client::with(crate::EasyBuild::default());
    c.room_is_mine();
    c.when(
        || Me.about(),
        Some(Myself {
            id: 42,
            ..Default::default()
        }),
    );
    let pad = Tile::from((1, 1));
    let active = Furni {
        id: 81.into(),
        owner_id: 42,
        tile: Some(pad),
        class: FurniClass {
            code: "tile_stackmagic4x4".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let small = Furni {
        id: 82.into(),
        class: FurniClass {
            code: "tile_stackmagic2".into(),
            ..Default::default()
        },
        ..active.clone()
    };
    c.when(
        || Furniture.with_id(active.id),
        Some(Furni {
            tile: Some((5, 5).into()),
            ..active.clone()
        }),
    );
    c.when(|| Furniture.with_id(small.id), None);
    c.when(
        || Inventory.furni(),
        vec![OwnedFurni {
            id: -2,
            class: small.class.clone(),
            ..Default::default()
        }],
    );
    let mut kit = Kit {
        options: Options::from_settings("Inventory only", "Drop a spare", "4 × 4"),
        home: Some((pad, (4, 4))),
        ..Default::default()
    };
    kit.track(&active);
    kit.track(&small);
    kit.borrowed.insert(small.class.code.clone(), -2);
    kit.reserved.insert(-2);
    assert!(kit.recover(&active, |_| false).unwrap());
    c.wait(Duration::from_secs(1));
    assert!(!kit.recover(&active, |_| false).unwrap());
    assert!(!kit.tiles.contains_key(&small.class.code));
    assert!(!c.did(|| Inventory.place_at(-2, pad)));
    for p in [(6, 7), (7, 6), (9, 7), (7, 9)] {
        c.when(|| Room.floor_height(p), None);
    }
    assert!(
        kit.request(
            &active,
            Target {
                at: (7, 7).into(),
                size: (1, 1),
                exclude: None
            }
        )
        .unwrap()
    );
    kit.poll(false).unwrap();
    assert!(c.did(|| Inventory.place_at(-2, pad)));
    assert!(!c.did(|| Furniture.pick_up(active.id)));
}

#[test]
fn candle_timeout_releases_only_the_idle_spare_and_can_borrow_it_again() {
    let mut c = Client::with(crate::EasyBuild::default());
    c.room_is_mine();
    c.when(
        || Me.about(),
        Some(Myself {
            id: 42,
            ..Default::default()
        }),
    );
    let pad = Tile::from((1, 1));
    let dest = Tile::from((6, 9));
    let four = "tile_stackmagic4x4";
    let active = Furni {
        id: (i32::MAX - 100).into(),
        owner_id: 42,
        tile: Some(pad),
        class: FurniClass {
            code: "tile_stackmagic2".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let idle = Furni {
        id: (i32::MAX - 101).into(),
        class: FurniClass {
            code: four.into(),
            ..Default::default()
        },
        ..active.clone()
    };
    let candles = Furni {
        id: 2147418128.into(),
        owner_id: 42,
        tile: Some((10, 2).into()),
        class: FurniClass {
            code: "xmas_c16_candles".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    c.when(
        || Furniture.with_id(active.id),
        Some(Furni {
            tile: Some(dest),
            height: 1.02,
            ..active.clone()
        }),
    );
    c.when(|| Furniture.with_id(idle.id), Some(idle.clone()));
    c.when(|| Furniture.with_id(candles.id), Some(candles.clone()));
    c.when(|| Furniture.all(), vec![idle.clone(), candles.clone()]);
    let mut kit = Kit {
        options: Options::from_settings("Prefer Builders' Club", "Drop a spare", "4 × 4"),
        home: Some((pad, (4, 4))),
        ..Default::default()
    };
    kit.tiles.insert(active.class.code.clone(), active.clone());
    kit.tiles.insert(idle.class.code.clone(), idle.clone());
    c.builders_lend(four);
    kit.offers.insert(
        four.into(),
        crate::club::Offer {
            page_id: 8,
            offer_id: 23863,
            class: four.into(),
            extra: String::new(),
        },
    );
    let mut change = Some(placement::StateChange::on_floor(
        &candles,
        3,
        dest,
        1.02,
        Direction::North,
        candles.tile.unwrap(),
        0.,
    ));
    assert!(!placement::StateChange::poll(&mut change, Duration::ZERO, None).unwrap());
    let pending = change.as_mut().unwrap();
    assert!(!pending.take_timeout(Duration::from_secs(7)));
    assert!(pending.take_timeout(Duration::from_secs(8)));
    assert!(!pending.take_timeout(Duration::from_secs(9)));
    assert!(kit.release_idle(&active));
    assert!(c.did(|| Furniture.pick_up(idle.id)));
    assert!(!c.did(|| Furniture.pick_up(active.id)));
    assert!(!c.did(|| Furniture.pick_up(candles.id)));
    kit.poll(false).unwrap();
    assert_eq!(kit.loans, 0);
    assert!(kit.busy());
    c.when(|| Furniture.with_id(idle.id), None);
    c.when(|| Furniture.all(), vec![]);
    kit.poll(false).unwrap();
    assert_eq!(kit.loans, 1);
    assert!(!kit.busy());
    assert!(!kit.release_idle(&active));
    assert!(
        kit.request(
            &active,
            Target {
                at: (5, 5).into(),
                size: (4, 4),
                exclude: None
            }
        )
        .unwrap()
    );
    kit.poll(false).unwrap();
    assert!(c.did(|| {
        Inventory.place_lent_at(
            four,
            (1, 1),
            FurniLook {
                direction: Some(Direction::North),
                ..Default::default()
            },
        )
    }));
    assert_eq!(kit.loans, 0);
    assert!(!c.did(|| Furniture.pick_up(active.id)));
}

#[test]
fn third_size_reuses_the_parked_loan_and_exact_drop_point() {
    let mut c = Client::with(crate::EasyBuild::default());
    c.room_is_mine();
    c.when(
        || Me.about(),
        Some(Myself {
            id: 42,
            ..Default::default()
        }),
    );
    let at = Tile::from((1, 1));
    let spare = |id: i32, code: &str| Furni {
        id: id.into(),
        owner_id: 42,
        tile: Some(at),
        class: FurniClass {
            code: code.into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let big = spare(i32::MAX - 100, "tile_stackmagic4x4");
    let parked = spare(i32::MAX - 101, "tile_stackmagic2");
    let one = "tile_stackmagic";
    c.when(
        || Furniture.with_id(big.id),
        Some(Furni {
            tile: Some((4, 4).into()),
            ..big.clone()
        }),
    );
    c.when(|| Furniture.with_id(parked.id), Some(parked.clone()));
    c.when(|| Furniture.all(), vec![parked.clone()]);
    c.when(
        || Inventory.furni(),
        vec![OwnedFurni {
            id: -1,
            class: spare(1, one).class,
            ..Default::default()
        }],
    );
    let mut kit = Kit {
        options: Options::from_settings("Prefer Builders' Club", "Drop a spare", "4 × 4"),
        home: Some((at, (4, 4))),
        ..Default::default()
    };
    kit.tiles.insert(parked.class.code.clone(), parked.clone());
    c.builders_lend(one);
    kit.offers.insert(
        one.into(),
        crate::club::Offer {
            page_id: 8,
            offer_id: 51,
            extra: String::new(),
            class: one.into(),
        },
    );
    for p in [(6, 7), (8, 7), (7, 6), (7, 8)] {
        c.when(|| Room.floor_height(p), None);
    }
    let target = Target {
        at: (7, 7).into(),
        size: (1, 1),
        exclude: None,
    };
    assert!(kit.request(&big, target).unwrap());
    kit.poll(false).unwrap();
    kit.poll(false).unwrap();
    assert!(c.did(|| Furniture.pick_up(parked.id)));
    assert!(!c.did(|| Furniture.pick_up(big.id)));
    assert!(!c.done().iter().any(|a| a.contains("PlaceRoomItem")
        || a.contains("place_lent_at")
        || a.contains("place_at")));
    c.when(|| Furniture.with_id(parked.id), None);
    c.when(|| Furniture.all(), vec![]);
    kit.poll(false).unwrap();
    kit.poll(false).unwrap();
    assert!(c.did(|| {
        Inventory.place_lent_at(
            one,
            (1, 1),
            FurniLook {
                direction: Some(Direction::North),
                ..Default::default()
            },
        )
    }));
    assert!(!c.did(|| Inventory.place_at(-1, at)));
    assert_eq!(kit.loans, 0);
    assert!(!kit.tiles.contains_key(&parked.class.code));
    assert!(kit.tiles.contains_key(&big.class.code));
}
