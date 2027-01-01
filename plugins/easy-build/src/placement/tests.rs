use super::*;
use crate::{EasyBuild, preset::Location};
use plugins::testing::Client;
use serde_json::json;

fn setup() -> (Client<EasyBuild>, Place, OwnedFurni, Furni) {
    let mut c = Client::with(EasyBuild::default());
    c.when(
        || Me.about(),
        Some(Myself {
            id: 5,
            ..Default::default()
        }),
    );
    c.when(
        || Room.info(),
        Some(RoomInfo {
            id: 4,
            rights: RoomRights::Owner,
            width: 16,
            length: 16,
            ..Default::default()
        }),
    );
    c.when(|| Room.height((4, 3)), Some(1.0));
    let item = Place {
        id: 1,
        name: String::new(),
        class_name: "lamp".into(),
        rotation: 0,
        location: Location { x: 1, y: 0, z: 0.0 },
        state: None,
    };
    let owned = OwnedFurni {
        id: -61,
        class: FurniClass {
            code: "lamp".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let f = Furni {
        id: 932.into(),
        owner_id: 5,
        class: owned.class.clone(),
        tile: Some((4, 3).into()),
        height: 1.0,
        ..Default::default()
    };
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    (c, item, owned, f)
}

#[test]
fn requires_both_confirmations_ignores_wrong_owner_and_never_uses_strip_id_as_live_id() {
    let (c, item, owned, f) = setup();
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 1.0, None).unwrap();
    let now = Duration::ZERO;
    p.added(&f);
    assert_eq!(p.step(now), Ok(None));
    assert!(c.did(|| Inventory.place_at(-61, (4, 3))));
    p.gone(&owned);
    p.added(&Furni {
        owner_id: 2,
        ..f.clone()
    });
    assert_eq!(p.step(now), Ok(None));
    p.added(&f);
    assert_eq!(p.step(now), Ok(Some(932)));
}

#[test]
fn retry_after_timeout_does_not_send_another_drop() {
    let (mut c, mut item, owned, mut f) = setup();
    item.rotation = 4;
    f.direction = Direction::South;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 1.0, None).unwrap();
    assert_eq!(p.step(Duration::ZERO), Ok(None));
    assert!(c.did(|| Outgoing::PlaceObject.send("-61 4 3 4")));
    assert!(p.step(WAIT).is_err());
    c.forget();
    p.retry();
    assert_eq!(p.step(WAIT), Ok(None));
    assert!(!c.did(|| Outgoing::PlaceObject.send("-61 4 3 4")));
    p.added(&f);
    p.gone(&owned);
    assert_eq!(p.step(WAIT), Ok(Some(932)));
}

#[test]
fn negative_import_needs_no_work_spot_and_malformed_input_still_fails() {
    let (c, mut item, owned, f) = setup();
    item.state = Some("invalid".into());
    assert!(Placement::new(&item, &owned, (3, 3).into(), 1.0, None).is_err());
    item.state = Some("-1".into());
    assert_eq!(item.preview_state(), 0);
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 1.0, None).unwrap();
    assert_eq!(p.step(Duration::ZERO), Ok(None));
    assert!(c.did(|| Inventory.place_at(owned.id, (4, 3))));
    p.added(&f);
    p.gone(&owned);
    assert_eq!(p.step(Duration::ZERO), Ok(Some(932)));
    assert!(!c.did(|| Furniture.use_it(f.id)));
}

#[test]
fn wired_inspect_never_writes_a_protected_or_negative_state() {
    for (policy, state) in [(0, 0), (1, -1)] {
        let (mut c, mut item, owned, mut f) = setup();
        item.state = Some("1".into());
        f.state = state;
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        let mut p = Placement::new(&item, &owned, (3, 3).into(), 1.0, None).unwrap();
        p.wired_state = true;
        assert_eq!(p.step(Duration::ZERO), Ok(None));
        p.added(&f);
        p.gone(&owned);
        let details = crate::preset::Details::from([(
            932,
            crate::details::Detail {
                id: 932,
                usage_policy: policy,
                ..Default::default()
            },
        )]);
        assert_eq!(
            p.batch_step(
                Duration::ZERO,
                false,
                BatchContext {
                    staging: None,
                    terrain: None,
                    prior: None,
                    floor: &Default::default(),
                    details: &details,
                }
            ),
            Ok(Some(932))
        );
        assert!(!c.did(|| f.set_wired_value("@state", 1)));
    }
}

#[test]
fn late_policy_or_negative_live_state_returns_staged_drop_without_toggling() {
    for (policy, state) in [(0, 0), (1, -1)] {
        let (mut c, mut item, owned, mut f) = setup();
        c.when(|| Room.tiles(), vec![(2, 3).into()]);
        item.state = Some("1".into());
        let mut p = Placement::new(&item, &owned, (3, 3).into(), 1.0, None).unwrap();
        let now = Duration::ZERO;
        assert_eq!(p.step(now), Ok(None));
        assert!(c.did(|| Inventory.place_at(owned.id, (2, 3))));
        f.tile = Some((2, 3).into());
        f.height = 0.;
        f.state = state;
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        p.added(&f);
        p.gone(&owned);
        let details = crate::preset::Details::from([(
            932,
            crate::details::Detail {
                id: 932,
                usage_policy: policy,
                ..Default::default()
            },
        )]);
        let floor = crate::space::Floor::default();
        let step = |p: &mut Placement| {
            p.batch_step(
                now,
                false,
                BatchContext {
                    staging: None,
                    terrain: None,
                    prior: None,
                    floor: &floor,
                    details: &details,
                },
            )
        };
        assert_eq!(step(&mut p), Ok(None));
        assert_eq!(step(&mut p), Ok(None));
        assert!(!c.did(|| Furniture.use_it(f.id)));
        assert!(c.did(|| Furniture.move_to(f.id, (4, 3), Direction::North)));
        f.tile = Some((4, 3).into());
        f.height = 1.;
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        assert_eq!(step(&mut p), Ok(Some(932)));
        assert_eq!(item.state.as_deref(), Some("1"));
    }
}

#[test]
fn no_state_click_until_confirmed_and_no_repeats_until_state_changes() {
    let (mut c, mut item, owned, mut f) = setup();
    c.when(|| Room.tiles(), vec![(2, 3).into()]);
    item.state = Some("1".to_string());
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 1.0, None).unwrap();
    let t = Duration::ZERO;
    p.step(t).unwrap();
    assert!(c.did(|| Inventory.place_at(owned.id, (2, 3))));
    f.tile = Some((2, 3).into());
    f.height = 0.;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    p.added(&f);
    assert_eq!(p.step(t), Ok(None));
    assert!(!c.did(|| Furniture.use_it(f.id)));
    p.gone(&owned);
    assert_eq!(p.step(t), Ok(None));
    assert!(!c.did(|| Furniture.move_to(f.id, (2, 3), Direction::North)));
    assert_eq!(p.step(t), Ok(None));
    assert!(c.did(|| Furniture.use_it(f.id)));
    c.forget();
    assert_eq!(p.step(t), Ok(None));
    assert!(!c.did(|| Furniture.use_it(f.id)));
    f.state = 1;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    assert_eq!(p.step(t), Ok(None));
    assert!(c.did(|| Furniture.move_to(f.id, (4, 3), Direction::North)));
    assert_eq!(p.step(t), Ok(None));
    f.tile = Some((4, 3).into());
    f.height = 1.;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    assert_eq!(p.step(t), Ok(Some(932)));
}

#[test]
fn shared_room_spare_does_not_authorize_existing_tiles_or_bypass_rights() {
    let (mut c, _, _, mut tile) = setup();
    tile.class.code = "tile_stackmagic4x4".into();
    tile.id = (i32::MAX - 80).into();
    tile.owner_id = 7;
    let mut room = Room.info().unwrap();
    room.rights = RoomRights::Admin;
    c.when(|| Room.info(), Some(room.clone()));
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    assert!(Helper::select(&tile).is_err());
    let helper = Helper::new(&tile).unwrap();
    assert!(helper.current().is_ok());
    assert!(Helper::resume(&tile).is_ok());
    let personal = Furni {
        id: 45.into(),
        ..tile.clone()
    };
    assert!(Helper::new(&personal).is_err());
    assert!(
        Helper::select(&Furni {
            owner_id: 5,
            ..personal
        })
        .is_ok()
    );
    room.rights = RoomRights::Visitor;
    c.when(|| Room.info(), Some(room));
    assert!(Helper::new(&tile).is_err());
    assert!(helper.current().is_err());
    assert!(Helper::resume(&tile).is_err());
}

#[test]
fn helper_checks_location_and_height_both_ways() {
    let (mut c, _, _, mut tile) = setup();
    tile.class = FurniClass {
        code: "tile_stackmagic".to_string(),
        width: 1,
        length: 1,
        ..Default::default()
    };
    let id = tile.id;
    c.when(|| Furniture.with_id(id), Some(tile.clone()));
    let mut h = Helper::new(&tile).unwrap();
    let dest = (6, 6).into();
    let t = Duration::ZERO;
    assert!(!h.prepare_for(t, dest, 2.1, (1, 1)).unwrap());
    assert!(c.did(|| Furniture.move_to(id, dest, Direction::North)));
    let mut moved = Furni {
        tile: Some(dest),
        ..tile.clone()
    };
    c.when(|| Furniture.with_id(id), Some(moved.clone()));
    assert!(!h.prepare_for(t, dest, 2.1, (1, 1)).unwrap());
    assert!(c.did(|| Outgoing::SetCustomStackingHeight.send((932i32, 210i32))));
    moved.height = 2.1;
    c.when(|| Furniture.with_id(id), Some(moved));
    assert!(h.prepare_for(t, dest, 2.1, (1, 1)).unwrap());
    assert!(!h.restore(t).unwrap());
    assert!(c.did(|| Furniture.move_to(id, (4, 3), Direction::North)));
    c.when(
        || Furniture.with_id(id),
        Some(Furni {
            height: 2.1,
            ..tile.clone()
        }),
    );
    assert!(!h.restore(t).unwrap());
    assert!(c.did(|| Outgoing::SetCustomStackingHeight.send((932i32, 100i32))));
    c.when(|| Furniture.with_id(id), Some(tile));
    assert!(h.restore(t).unwrap());
}

#[test]
fn paste_checks_state_changes_against_the_shared_floor_and_live_anchor() {
    let (mut c, _, _, mut f) = setup();
    let spot = Tile::from((4, 3));
    f.height = 0.;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.when(|| Furniture.all(), vec![f.clone()]);
    let room = crate::space::Floor::default();
    assert_eq!(room.items().len(), 1);
    let mut rug = f.clone();
    rug.id = 850.into();
    rug.tile = Some((3, 3).into());
    rug.class.width = 2;
    let attempt = || {
        let mut change = Some(StateChange::on_floor(
            &f,
            1,
            spot,
            0.,
            f.direction,
            spot,
            0.,
        ));
        StateChange::poll_on(&mut change, Duration::ZERO, None, &room)
    };
    // The rug's anchor is outside the work tile. Only the event puts it
    // in the cached footprint. A fresh copy of the old list would miss it.
    room.changed(&rug);
    assert!(attempt().unwrap_err().contains("no longer clear"));
    assert!(!c.did(|| Furniture.use_it(f.id)));
    room.removed(rug.id);
    c.when(|| Furniture.all(), vec![f.clone(), rug.clone()]);
    rug.tile = Some(spot);
    c.when(|| Furniture.near(spot, 0), vec![f.clone(), rug]);
    assert!(attempt().unwrap_err().contains("no longer clear"));
    assert!(!c.did(|| Furniture.use_it(f.id)));
    c.when(|| Furniture.near(spot, 0), vec![f.clone()]);
    assert_eq!(attempt(), Ok(false));
    assert!(c.did(|| Furniture.use_it(f.id)));
}

#[test]
fn state_return_uses_the_same_floor_as_the_drop_to_choose_a_clear_anchor() {
    let (mut c, _, _, mut f) = setup();
    let home = Tile::from((4, 3));
    let spot = Tile::from((1, 1));
    f.tile = Some(spot);
    f.height = 0.;
    let tile = Furni {
        id: 77.into(),
        owner_id: 5,
        tile: Some((9, 9).into()),
        class: FurniClass {
            code: "tile_stackmagic1".into(),
            width: 2,
            length: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.when(|| Room.height(home), Some(0.));
    c.when(|| Furniture.all(), vec![tile.clone(), f.clone()]);
    let room = crate::space::Floor::default();
    assert_eq!(room.items().len(), 2);
    let mut rug = f.clone();
    rug.id = 850.into();
    rug.tile = Some((3, 3).into());
    rug.class.length = 2;
    rug.direction = Direction::East;
    room.changed(&rug);
    let mut helper = Helper::new(&tile).unwrap();
    let mut change = Some(StateChange::on_floor(
        &f,
        f.state,
        home,
        0.,
        f.direction,
        spot,
        0.,
    ));
    assert_eq!(
        StateChange::poll_on(&mut change, Duration::ZERO, Some(&mut helper), &room),
        Ok(false)
    );
    assert!(c.did(|| Furniture.move_to(tile.id, (4, 2), Direction::East)));
    assert!(!c.did(|| Furniture.move_to(f.id, home, f.direction)));
}

#[test]
fn zero_height_rug_under_target_uses_clear_anchor_in_the_other_rotation() {
    let (mut c, item, owned, mut rug) = setup();
    let target = Tile::from((4, 3));
    c.when(|| Room.height(target), Some(0.0));
    rug.tile = Some((3, 3).into());
    rug.height = 0.0;
    rug.class.code = "rug".into();
    rug.class.width = 1;
    rug.class.length = 2;
    rug.direction = Direction::East;
    c.when(|| Furniture.all(), vec![rug]);
    let mut tile = Furni {
        id: 77.into(),
        owner_id: 5,
        tile: Some((1, 1).into()),
        class: FurniClass {
            code: "tile_stackmagic1".into(),
            width: 2,
            length: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    let id = tile.id;
    c.when(|| Furniture.with_id(id), Some(tile.clone()));
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 0.0, Some(&tile)).unwrap();
    assert_eq!(p.step(Duration::ZERO), Ok(None));
    // The entire horizontal option is occupied, including its left anchor.
    assert!(c.did(|| Furniture.move_to(id, (4, 2), Direction::East)));
    assert!(!c.did(|| Inventory.place_at(owned.id, target)));
    tile.direction = Direction::East;
    tile.tile = Some((4, 2).into());
    c.when(|| Furniture.with_id(id), Some(tile));
    assert_eq!(p.step(Duration::from_secs(1)), Ok(None));
    assert!(c.did(|| Inventory.place_at(owned.id, target)));
}

#[test]
fn rotated_incoming_sofa_uses_helper_when_only_the_second_square_is_occupied() {
    let (mut c, mut item, mut owned, mut beneath) = setup();
    let target = Tile::from((4, 3));
    c.when(|| Room.height(target), Some(0.0));
    item.rotation = 2;
    item.class_name = "sofa".into();
    owned.class.code = item.class_name.clone();
    owned.class.width = 2;
    owned.class.length = 1;
    beneath.tile = Some((4, 4).into());
    beneath.height = 0.0;
    c.when(|| Furniture.all(), vec![beneath]);
    let tile = Furni {
        id: 77.into(),
        owner_id: 5,
        tile: Some((1, 1).into()),
        class: FurniClass {
            code: "tile_stackmagic1".into(),
            width: 2,
            length: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    let mut placement = Placement::new(&item, &owned, (3, 3).into(), 0.0, Some(&tile)).unwrap();
    assert_eq!(placement.step(Duration::ZERO), Ok(None));
    assert!(c.did(|| Furniture.move_to(tile.id, target, Direction::East)));
    assert!(!c.done().iter().any(|s| s.contains("PlaceObject")));
}

#[test]
fn same_height_wired_uses_occupied_anchor_if_no_clear_anchor_exists() {
    let (mut c, mut item, mut owned, mut existing) = setup();
    item.class_name = "wf_act_change_var_val".into();
    owned.class.code = item.class_name.clone();
    existing.class.code = "wf_var_user".into();
    let at = existing.tile.unwrap();
    c.when(|| Furniture.near(at, 0), vec![existing.clone()]);
    let mut tile = existing;
    tile.id = 12.into();
    tile.class.code = "tile_stackmagic".into();
    tile.tile = Some((1, 1).into());
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 1.0, Some(&tile)).unwrap();
    assert_eq!(p.step(Duration::ZERO), Ok(None));
    assert!(c.did(|| Furniture.move_to(tile.id, at, Direction::North)));
    assert!(!c.did(|| Inventory.place_at(owned.id, at)));
    // The same layout with natural stacking retains direct placement.
    let mut natural = Placement::new(&item, &owned, (3, 3).into(), 1.0, None).unwrap();
    assert_eq!(natural.step(Duration::ZERO), Ok(None));
    assert!(c.did(|| Inventory.place_at(owned.id, at)));
}

#[test]
fn trigger_parking_excludes_even_a_far_corner_of_the_helper() {
    let (mut c, item, owned, mut tile) = setup();
    tile.class.code = "tile_stackmagic2".into();
    tile.tile = Some((1, 1).into());
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 2.0, Some(&tile)).unwrap();
    p.exclude(Some((5, 4).into()));
    assert_eq!(p.step(Duration::ZERO), Ok(None));
    assert!(c.did(|| Furniture.move_to(tile.id, (4, 2), Direction::North)));
    assert!(!c.did(|| Inventory.place_at(owned.id, (4, 3))));

    let mut h = Helper::new(&tile).unwrap();
    h.exclude(Some((4, 3).into()));
    assert!(
        h.prepare_for(Duration::ZERO, (4, 3).into(), 1.0, (1, 1))
            .is_err()
    );
}

#[test]
fn ignored_helper_move_retries_once_without_dropping_an_item() {
    let (mut c, item, owned, mut tile) = setup();
    tile.class.code = "tile_stackmagic".into();
    tile.tile = Some((1, 1).into());
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 2.0, Some(&tile)).unwrap();
    for sec in 0..8 {
        c.forget();
        assert_eq!(p.step(Duration::from_secs(sec)), Ok(None));
        assert_eq!(
            c.did(|| Furniture.move_to(tile.id, (4, 3), Direction::North)),
            sec == 0 || sec == 2
        );
        assert!(!c.did(|| Inventory.place_at(owned.id, (4, 3))));
    }
    assert!(p.step(WAIT).is_err());
    assert!(!c.did(|| Inventory.place_at(owned.id, (4, 3))));
}

#[test]
fn staged_trigger_requires_exact_landing_height_class_and_direction_without_redropping() {
    let (mut c, mut item, mut owned, mut f) = setup();
    item.class_name = "wf_trg_says_something".into();
    owned.class.code = item.class_name.clone();
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 1.0, None).unwrap();
    let now = Duration::ZERO;
    assert_eq!(p.step(now), Ok(None));
    p.gone(&owned);
    p.added(&f);
    assert_eq!(p.live(), None);
    f.class = owned.class.clone();
    f.height = 3.4;
    f.direction = Direction::South;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    p.added(&f);
    assert!(p.step(now).unwrap_err().contains("rotation"));
    p.retry();
    f.direction = Direction::North;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    assert!(p.step(now).unwrap_err().contains("Correct it to Z 1.00"));
    p.retry();
    f.height = 1.0;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    assert_eq!(p.step(now), Ok(Some(f.id.number)));
    assert_eq!(
        c.done().iter().filter(|s| s.contains("place_at")).count(),
        1
    );
}

#[test]
fn interrupted_move_cannot_look_like_a_successful_restore() {
    let (mut c, _, _, mut tile) = setup();
    tile.class.code = "tile_stackmagic".to_owned();
    let id = tile.id;
    c.when(|| Furniture.with_id(id), Some(tile.clone()));
    let mut h = Helper::new(&tile).unwrap();
    let dest = (6, 6).into();
    assert!(!h.prepare_for(Duration::ZERO, dest, 2.1, (1, 1)).unwrap());
    assert!(!h.restore(Duration::from_secs(1)).unwrap());
    c.when(
        || Furniture.with_id(id),
        Some(Furni {
            tile: Some(dest),
            ..tile.clone()
        }),
    );
    assert!(!h.restore(Duration::from_secs(2)).unwrap());
    assert!(c.did(|| Furniture.move_to(id, (4, 3), Direction::North)));
    c.when(|| Furniture.with_id(id), Some(tile));
    assert!(h.restore(Duration::from_secs(3)).unwrap());
}

#[test]
fn advertisement_uses_only_background_fields() {
    let fields = advertisement(
        &json!({"imageUrl":"http://example.test/1","offsetX":"-7","clickUrl":"ignored","id":9}),
    )
    .unwrap();
    assert_eq!(
        fields,
        [
            "imageUrl",
            "https://example.test/1",
            "offsetX",
            "-7",
            "offsetY",
            "0",
            "offsetZ",
            "0"
        ]
    );
    assert!(advertisement(&json!({"imageUrl":"file:///local"})).is_err());
}

#[test]
fn supported_stack_sizes_cover_an_edge_without_using_void_or_steps() {
    for (code, w, h) in [
        ("tile_stackmagic", 1, 1),
        ("tile_stackmagic1", 2, 1),
        ("tile_stackmagic2", 2, 2),
        ("tile_stackmagic4x4", 4, 4),
        ("tile_stackmagic6x6", 6, 6),
        ("tile_stackmagic8x8", 8, 8),
    ] {
        let size = stack_size(code).unwrap();
        assert_eq!(size, (w, h));
        let target = (7, 7).into();
        let c = covering(target, size, Direction::North, |tile| {
            (tile.x < 8 && tile.y < 8).then_some(0.0)
        })
        .unwrap();
        assert_eq!(c.anchor, Tile { x: 8 - w, y: 8 - h });
    }
    assert!(stack_size("tile_stackmagic_unknown").is_none());
    let c = covering((3, 4).into(), (2, 1), Direction::North, |t| {
        (t.x == 3 && (3..=4).contains(&t.y)).then_some(0.0)
    })
    .unwrap();
    assert_eq!(c.anchor, Tile { x: 3, y: 3 });
    assert_eq!(c.direction, Direction::East);
    assert!(
        covering((2, 2).into(), (2, 2), Direction::South, |t| Some(
            (t.x + t.y) as f32
        ))
        .is_none()
    );
}

#[test]
fn retry_recovers_one_new_bc_id_excluding_the_original_and_wrong_source() {
    let (mut c, item, _, f) = setup();
    let at = f.tile.unwrap();
    let old = Furni {
        id: (i32::MAX - 91).into(),
        ..f.clone()
    };
    c.when(|| Furniture.near(at, 0), vec![old.clone()]);
    c.builders_lend(&item.class_name);
    let offer = f.class.clone();
    let mut p = Placement::builder(&item, &offer, (3, 3).into(), 1., None).unwrap();
    p.step(Duration::ZERO).unwrap();
    p.added(&old);
    c.when(|| Furniture.near(at, 0), vec![old.clone(), f.clone()]);
    assert_eq!(p.step(Duration::from_millis(4999)), Ok(None));
    let deadline = Duration::from_secs(5);
    assert!(p.step(deadline).unwrap_err().contains("No new BC"));
    let new = Furni {
        id: (i32::MAX - 92).into(),
        ..old.clone()
    };
    c.when(|| Furniture.with_id(new.id), Some(new.clone()));
    c.when(|| Furniture.near(at, 0), vec![old, f, new.clone()]);
    p.retry();
    assert_eq!(p.step(deadline), Ok(Some(new.id.number)));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("place_lent_at"))
            .count(),
        1
    );
}

#[test]
fn a_room_recheck_never_chooses_between_two_new_bc_pieces() {
    let (mut c, item, _, f) = setup();
    let at = f.tile.unwrap();
    c.builders_lend(&item.class_name);
    let offer = f.class.clone();
    let mut p = Placement::builder(&item, &offer, (3, 3).into(), 1., None).unwrap();
    p.step(Duration::ZERO).unwrap();
    let a = Furni {
        id: (i32::MAX - 91).into(),
        ..f.clone()
    };
    let b = Furni {
        id: (i32::MAX - 92).into(),
        ..f
    };
    c.when(|| Furniture.near(at, 0), vec![a, b]);
    assert!(
        p.step(Duration::from_secs(1))
            .unwrap_err()
            .contains("More than one")
    );
    assert_eq!(p.live(), None);
}

#[test]
fn rechecking_an_inventory_drop_requires_the_matching_removal() {
    let (mut c, item, owned, f) = setup();
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 1., None).unwrap();
    p.step(Duration::ZERO).unwrap();
    c.when(|| Furniture.near((4, 3), 0), vec![f.clone()]);
    c.when(|| Inventory.furni(), vec![owned.clone()]);
    assert_eq!(p.step(Duration::from_secs(1)), Ok(None));
    assert!(p.step(WAIT).is_err());
    p.gone(&owned);
    p.retry();
    assert_eq!(p.step(WAIT), Ok(Some(f.id.number)));
}

#[test]
fn temporary_bc_tile_uses_live_offer_and_stops_waiting_after_five_seconds() {
    let (mut c, ..) = setup();
    let code = "tile_stackmagic4x4";
    let item = crate::supply::helper_item(code).unwrap();
    let offer = FurniClass {
        code: code.into(),
        ..Default::default()
    };
    let mut drop = Placement::builder(&item, &offer, (4, 3).into(), 1.0, None).unwrap();
    assert!(
        drop.step(Duration::ZERO)
            .unwrap_err()
            .contains("BC cannot lend")
    );
    assert!(!drop.sent());
    c.builders_lend(code);
    assert_eq!(drop.step(Duration::ZERO), Ok(None));
    assert!(c.did(|| Inventory.place_lent_at(
        code,
        (4, 3),
        FurniLook {
            direction: Some(Direction::North),
            ..Default::default()
        }
    )));
    assert!(drop.stack_progress().contains("BC stack tile at (4, 3)"));
    assert_eq!(drop.step(Duration::from_secs(4)), Ok(None));
    assert!(
        drop.step(Duration::from_secs(5))
            .unwrap_err()
            .contains("BC did not confirm a stack tile at (4, 3)")
    );
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("place_lent_at"))
            .count(),
        1
    );
}

#[test]
fn ordinary_bc_drop_rechecks_lending_before_sending_and_allows_retry() {
    let (mut c, item, _, f) = setup();
    let mut drop = Placement::builder(&item, &f.class, (3, 3).into(), 1., None).unwrap();
    assert!(
        drop.step(Duration::ZERO)
            .unwrap_err()
            .contains("BC cannot lend lamp")
    );
    assert!(!drop.sent());
    assert!(!c.done().iter().any(|s| s.contains("place_lent_at")));
    c.builders_lend(&item.class_name);
    assert_eq!(drop.step(Duration::from_secs(1)), Ok(None));
    assert!(drop.sent());
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("place_lent_at"))
            .count(),
        1
    );
}

#[test]
fn builders_club_waits_for_the_new_club_id_and_preserves_native_confirmation() {
    let (mut c, item, _, mut f) = setup();
    c.builders_lend(&item.class_name);
    let offer = f.class.clone();
    let mut p = Placement::builder(&item, &offer, (3, 3).into(), 1.0, None).unwrap();
    let now = Duration::ZERO;
    p.step(now).unwrap();
    assert!(c.did(|| {
        Inventory.place_lent_at(
            &item.class_name,
            (4, 3),
            FurniLook {
                direction: Some(Direction::North),
                ..Default::default()
            },
        )
    }));
    p.added(&f);
    p.observe_loan(&warning(0, 144, 4, 0).unwrap());
    assert!(p.prompt());
    assert_eq!(p.step(Duration::from_secs(9)), Ok(None));
    f.id = (i32::MAX - 30).into();
    f.owner_id = 0;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    p.added(&f);
    assert_eq!(p.step(now), Ok(Some(f.id.number)));
}

#[test]
fn wrong_club_roof_height_reseats_the_confirmed_id_only_once() {
    for confirmed in [true, false] {
        let (mut c, mut item, _, mut roof) = setup();
        item.class_name = "bazaar_c17_marketroofbig".into();
        c.when(|| Furniture.class_named(&item.class_name), None);
        item.rotation = 4;
        roof.class.code = item.class_name.clone();
        roof.class.length = 4;
        roof.class.width = 4;
        roof.direction = Direction::South;
        roof.height = 0.20;
        roof.id = 2147418130.into();
        roof.owner_id = 0;
        c.builders_lend(&item.class_name);
        let offer = roof.class.clone();
        let mut tile = Furni {
            id: 88.into(),
            owner_id: 5,
            tile: Some((10, 10).into()),
            class: FurniClass {
                code: "tile_stackmagic4x4".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
        c.when(|| Room.height((4, 3)), Some(0.));
        let mut p = Placement::builder(&item, &offer, (3, 3).into(), 0., Some(&tile)).unwrap();
        let now = Duration::ZERO;
        p.step(now).unwrap();
        assert!(c.did(|| {
            Inventory.place_lent_at(
                &item.class_name,
                (4, 3),
                FurniLook {
                    direction: Some(Direction::South),
                    ..Default::default()
                },
            )
        }));
        c.when(|| Furniture.with_id(roof.id), Some(roof.clone()));
        p.added(&roof);
        assert_eq!(p.step(now), Ok(None));
        assert_eq!(p.correction_target().unwrap().at, (4, 3).into());
        assert_eq!(p.step(now), Ok(None));
        assert!(
            c.did(|| Furniture.move_to(tile.id, (4, 3), Direction::North)),
            "{:?}",
            c.done()
        );
        tile.tile = Some((4, 3).into());
        c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
        assert_eq!(p.step(now), Ok(None));
        assert!(c.did(|| Furniture.move_to(roof.id, (4, 3), Direction::South)));
        assert_eq!(p.step(now), Ok(None));
        if confirmed {
            roof.height = 0.;
            c.when(|| Furniture.with_id(roof.id), Some(roof.clone()));
            assert_eq!(
                p.batch_step(
                    now,
                    true,
                    BatchContext {
                        staging: None,
                        terrain: None,
                        prior: None,
                        floor: &Default::default(),
                        details: &Default::default()
                    }
                ),
                Ok(Some(roof.id.number))
            );
        } else {
            assert!(p.step(WAIT).unwrap_err().contains("landed at Z"));
            p.retry();
            assert!(p.step(WAIT).is_err());
        }
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("place_lent_at"))
                .count(),
            1
        );
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("move_to") && s.contains("2147418130"))
                .count(),
            1
        );
    }
}

#[test]
fn club_wall_changes_on_the_stackers_vacated_home_before_the_stacker_returns() {
    let (mut c, mut item, _, mut wall) = setup();
    let now = Duration::ZERO;
    let home = Tile::from((1, 1));
    let target = Tile::from((13, 6));
    let mut tile = Furni {
        id: 88.into(),
        tile: Some(home),
        owner_id: 5,
        height: 1.0,
        class: FurniClass {
            code: "tile_stackmagic2".into(),
            width: 2,
            length: 2,
            ..Default::default()
        },
        ..Default::default()
    };
    item.class_name = "xmas_c16_wall".into();
    item.state = Some("2".into());
    item.rotation = 2;
    item.location.x = 0;
    wall.id = 2147418113.into();
    wall.owner_id = 0;
    wall.direction = Direction::East;
    wall.class.code = item.class_name.clone();
    wall.class.width = 2;
    wall.class.length = 1;
    wall.tile = Some(target);
    c.builders_lend(&item.class_name);
    let offer = wall.class.clone();
    c.when(
        || Furniture.class_named(&item.class_name),
        Some(wall.class.clone()),
    );
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    c.when(|| Room.height(target), Some(0.));
    for x in 13..=14 {
        for y in 6..=7 {
            c.when(|| Room.floor_height((x, y)), Some(0.));
        }
    }
    let mut p = Placement::builder(&item, &offer, target, 1., Some(&tile)).unwrap();
    assert_eq!(p.step(now), Ok(None));
    assert!(c.did(|| Furniture.move_to(tile.id, target, Direction::North)));
    tile.tile = Some(target);
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    assert_eq!(p.step(now), Ok(None));
    assert_eq!(p.destination().0, home);
    wall.tile = Some(home);
    wall.height = 0.;
    p.added(&wall);
    c.when(|| Furniture.with_id(wall.id), Some(wall.clone()));
    c.when(|| Furniture.all(), vec![tile.clone(), wall.clone()]);
    assert_eq!(p.step(now), Ok(None));
    assert!(!c.did(|| Furniture.move_to(wall.id, home, Direction::East)));
    assert!(!c.did(|| Furniture.use_it(wall.id)));
    assert!(!c.did(|| Furniture.move_to(tile.id, home, Direction::North)));
    for state in 0..=2 {
        wall.state = state;
        c.when(|| Furniture.with_id(wall.id), Some(wall.clone()));
        c.when(|| Furniture.all(), vec![tile.clone(), wall.clone()]);
        assert_eq!(p.step(now), Ok(None));
        assert_eq!(c.did(|| Furniture.use_it(wall.id)), state < 2);
        assert!(!c.did(|| Furniture.move_to(tile.id, home, Direction::North)));
        if state < 2 {
            c.forget();
        }
    }
    assert!(c.did(|| Furniture.move_to(wall.id, target, Direction::East)));
    wall.tile = Some(target);
    wall.height = 1.;
    c.when(|| Furniture.with_id(wall.id), Some(wall.clone()));
    assert_eq!(p.step(now), Ok(None));
    assert!(c.did(|| Furniture.move_to(tile.id, home, Direction::North)));
    tile.tile = Some(home);
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    assert_eq!(p.step(now), Ok(Some(wall.id.number)));
}

#[test]
fn state_spot_avoids_rotated_overhang_and_every_parked_trigger() {
    let (mut c, _, _, mut f) = setup();
    f.class.width = 2;
    f.class.length = 1;
    f.direction = Direction::East;
    let rug = Furni {
        id: 80.into(),
        tile: Some((0, 2).into()),
        class: FurniClass {
            code: "rug".into(),
            width: 2,
            length: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    let tile = Furni {
        id: 88.into(),
        tile: Some((1, 1).into()),
        owner_id: 5,
        class: FurniClass {
            code: "tile_stackmagic".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let mut h = Helper::new(&tile).unwrap();
    h.away = true;
    let stage = crate::staging::Staging::new(vec![(3, 1).into(), (3, 2).into()], 0.);
    c.when(|| Furniture.all(), vec![rug.clone()]);
    c.when(
        || Room.tiles(),
        vec![(3, 1).into(), (3, 2).into(), (7, 7).into(), (7, 8).into()],
    );
    StateChange::start(
        &f,
        2,
        Duration::ZERO,
        Some(&h),
        Some(&stage),
        &crate::space::Floor::default(),
    )
    .unwrap();
    assert!(c.did(|| Furniture.move_to(f.id, (7, 7), Direction::East)));
    assert!(!c.did(|| Furniture.use_it(f.id)));
}

#[test]
fn unresponsive_state_returns_before_retry_and_does_not_repeat_the_drop() {
    let (mut c, mut item, owned, mut f) = setup();
    item.state = Some("2".into());
    let mut p = Placement::new(&item, &owned, (3, 3).into(), 1., None).unwrap();
    c.when(|| Room.tiles(), vec![(1, 1).into()]);
    let t = Duration::ZERO;
    p.step(t).unwrap();
    f.tile = Some((1, 1).into());
    f.height = 0.;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    p.added(&f);
    p.gone(&owned);
    p.step(t).unwrap();
    p.step(t).unwrap();
    assert!(c.did(|| Furniture.use_it(f.id)));
    assert_eq!(p.step(WAIT), Ok(None));
    assert!(!p.helper_ready());
    assert!(c.did(|| Furniture.move_to(f.id, (4, 3), Direction::North)));
    f.tile = Some((4, 3).into());
    f.height = 1.;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    assert!(p.step(WAIT).unwrap_err().contains("didn't change"));
    assert!(p.helper_ready());
    p.retry();
    assert_eq!(p.step(WAIT), Ok(None));
    assert_eq!(
        c.done().iter().filter(|s| s.contains("place_at")).count(),
        1
    );
}

fn warning(kind: i32, offer: i32, x: i32, direction: i32) -> Option<LoanEvent> {
    use plugins::packets::Write;
    let mut bytes = Vec::new();
    (kind, 1, offer, String::new(), x, 3, direction).write(&mut bytes);
    LoanEvent::incoming(&PacketIn::new(
        Incoming::BuildersClubPlacementWarning,
        bytes,
    ))
}

fn loan_request(confirmed: bool) -> LoanEvent {
    use plugins::packets::Write;
    let mut bytes = Vec::new();
    (1, 144, String::new(), 4, 3, 0, confirmed).write(&mut bytes);
    LoanEvent::outgoing(&PacketOut::new(Outgoing::BuildersClubPlaceRoomItem, bytes)).unwrap()
}

#[test]
fn only_a_matching_native_warning_extends_the_deadline_and_confirm_resumes_five_seconds() {
    let (mut c, item, _, f) = setup();
    c.builders_lend("lamp");
    let mut drop = Placement::builder(&item, &f.class, (3, 3).into(), 1., None).unwrap();
    drop.step(Duration::ZERO).unwrap();
    drop.observe_loan(&loan_request(false));
    assert!(warning(1, 144, 4, 0).is_none());
    for w in [
        warning(0, 145, 4, 0),
        warning(0, 144, 5, 0),
        warning(0, 144, 4, 2),
    ] {
        drop.observe_loan(&w.unwrap());
        assert!(!drop.prompt());
    }
    drop.observe_loan(&warning(0, 144, 4, 0).unwrap());
    assert!(drop.prompt());
    c.wait(Duration::from_secs(10));
    drop.observe_loan(&warning(0, 144, 4, 0).unwrap());
    assert_eq!(drop.step(Duration::from_secs(44)), Ok(None));
    assert!(
        drop.step(Duration::from_secs(45))
            .unwrap_err()
            .contains("confirmation")
    );
    c.wait(Duration::from_secs(35));
    drop.observe_loan(&loan_request(true));
    assert!(!drop.prompt());
    drop.retry();
    assert_eq!(drop.step(Duration::from_secs(45)), Ok(None));
    assert!(
        drop.step(Duration::from_secs(50))
            .unwrap_err()
            .contains("No new BC")
    );
}

#[test]
fn late_loan_found_only_in_the_room_cancels_the_inventory_switch() {
    let (mut c, item, owned, mut f) = setup();
    c.builders_lend("lamp");
    let mut drop = Placement::builder(&item, &f.class, (3, 3).into(), 1., None).unwrap();
    drop.step(Duration::ZERO).unwrap();
    assert!(drop.step(BC_WAIT).is_err());
    drop.switch(&crate::supply::Supply::Owned(owned), BC_WAIT)
        .unwrap();
    assert_eq!(drop.step(BC_WAIT + Duration::from_secs(1)), Ok(None));
    f.id = (i32::MAX - 71).into();
    f.owner_id = 0;
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.when(|| Furniture.near((4, 3), 0), vec![f.clone()]);
    assert_eq!(
        drop.step(BC_WAIT + Duration::from_secs(2)),
        Ok(Some(f.id.number))
    );
    assert!(!c.did(|| Inventory.place_at(-61, (4, 3))));
}

#[test]
fn a_late_inventory_removal_cancels_a_club_switch_even_without_an_add() {
    let (mut c, item, owned, f) = setup();
    c.builders_lend("lamp");
    let mut drop = Placement::new(&item, &owned, (3, 3).into(), 1., None).unwrap();
    drop.step(Duration::ZERO).unwrap();
    assert!(drop.step(WAIT).is_err());
    drop.switch(&crate::supply::Supply::Club(f.class.clone().into()), WAIT)
        .unwrap();
    drop.gone(&owned);
    assert_eq!(drop.step(WAIT + Duration::from_secs(2)), Ok(None));
    assert!(!drop.can_switch());
    drop.added(&f);
    assert_eq!(
        drop.step(WAIT + Duration::from_secs(3)),
        Ok(Some(f.id.number))
    );
    assert!(!c.done().iter().any(|s| s.contains("place_lent_at")));
}

#[test]
fn change_to_club_only_while_the_original_inventory_id_is_still_owned() {
    for available in [true, false] {
        let (mut c, item, owned, mut f) = setup();
        c.builders_lend("lamp");
        c.when(|| Inventory.is_loaded(Belongings::Furni), true);
        c.when(
            || Inventory.furni(),
            if available {
                vec![owned.clone()]
            } else {
                vec![]
            },
        );
        let mut drop = Placement::new(&item, &owned, (3, 3).into(), 1., None).unwrap();
        drop.step(Duration::ZERO).unwrap();
        assert!(drop.step(WAIT).is_err());
        drop.switch(&crate::supply::Supply::Club(f.class.clone().into()), WAIT)
            .unwrap();
        let now = WAIT + Duration::from_secs(2);
        let result = drop.step(now);
        assert_eq!(result.is_ok(), available, "{result:?}");
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("place_lent_at"))
                .count(),
            usize::from(available)
        );
        if available {
            assert!(drop.is_club());
            drop.added(&f);
            f.id = (i32::MAX - 71).into();
            drop.added(&f);
            assert!(drop.step(now).unwrap_err().contains("More than one"));
            assert!(drop.live().is_none());
        }
    }
}

#[test]
fn a_recolorable_cylinder_is_never_an_exact_receipt_for_a_legacy_color() {
    let (mut c, mut item, _, mut f) = setup();
    item.class_name = "bc_cylinder*36".into();
    f.class.code = item.class_name.clone();
    c.builders_lend(&item.class_name);
    let mut drop = Placement::builder(&item, &f.class, (3, 3).into(), 1., None).unwrap();
    drop.step(Duration::ZERO).unwrap();
    f.id = (i32::MAX - 71).into();
    f.class.code = "bc_cylinder_recolorable".into();
    drop.added(&f);
    assert!(!drop.can_switch());
    assert!(drop.live().is_none());
    assert!(drop.step(BC_WAIT).unwrap_err().contains("color variant"));
}

#[test]
fn warning_during_switch_pauses_the_alternate_request() {
    let (mut c, item, owned, f) = setup();
    c.builders_lend("lamp");
    let mut drop = Placement::builder(&item, &f.class, (3, 3).into(), 1., None).unwrap();
    drop.step(Duration::ZERO).unwrap();
    assert!(drop.step(BC_WAIT).is_err());
    drop.switch(&crate::supply::Supply::Owned(owned), BC_WAIT)
        .unwrap();
    drop.observe_loan(&warning(0, 144, 4, 0).unwrap());
    assert!(drop.needs_review());
    assert_eq!(drop.step(Duration::from_secs(10)), Ok(None));
    assert!(!c.did(|| Inventory.place_at(-61, (4, 3))));
}

#[test]
fn delayed_inventory_consumption_after_switch_requires_review_before_using_bc_id() {
    let (mut c, item, owned, mut f) = setup();
    c.builders_lend("lamp");
    c.when(|| Inventory.is_loaded(Belongings::Furni), true);
    c.when(|| Inventory.find("lamp"), Some(owned.clone()));
    let mut drop = Placement::new(&item, &owned, (3, 3).into(), 1., None).unwrap();
    drop.step(Duration::ZERO).unwrap();
    assert!(drop.step(WAIT).is_err());
    drop.switch(&crate::supply::Supply::Club(f.class.clone().into()), WAIT)
        .unwrap();
    let now = WAIT + Duration::from_secs(2);
    drop.step(now).unwrap();
    drop.gone(&owned);
    f.id = (i32::MAX - 71).into();
    drop.added(&f);
    assert!(drop.ambiguous());
    assert_eq!(drop.live(), None);
}
