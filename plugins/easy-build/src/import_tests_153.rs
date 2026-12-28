use super::*;

const SAVED_MAP: &str = "00000\r00000\r00000\r00000\r00000\r";
const PAD_MAP: &str = "00000\r00000\r00000\r00000\r00000\rx0000\rx0000\rx0000\rx0000\r";
const FOUR: &str = "tile_stackmagic4x4";

#[test]
fn prefer_club_keeps_four_by_four_after_floor_reload_with_only_two_in_inventory() {
    use plugins::packets::Write;
    const BC: &str = "BUILDERS_CLUB";
    let mut save = lamp();
    save["floorplan"] = json!({"map":SAVED_MAP,"origin":[3,4]});
    let mut c = room(save, &["lamp", "tile_stackmagic2"]);
    c.builders_lend(FOUR);
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Furniture source", "Prefer Builders' Club")
        .pick("Stacking", supply::SPARE)
        .pick("Stack tile size", "4 × 4")
        .click("Done");
    load(&mut c);
    assert!(c.did(|| Outgoing::GetCatalogIndex.send(BC)));
    let mut index = vec![];
    (false, 0, -1, "root", "", 0, 1).write(&mut index);
    (true, 0, 8, "floor", "", vec![23863, 12691], 0).write(&mut index);
    (false, BC).write(&mut index);
    c.happens(PacketIn::new(Incoming::CatalogIndex, index));
    c.wait(Duration::from_secs(1));
    let mut page = vec![];
    (8, BC, "default_3x3", 0, 0, 2).write(&mut page);
    for (offer, code, kind) in [(23863, FOUR, 12104), (12691, "tile_stackmagic2", 5181)] {
        (offer, code, false, 0, 0, 0, 0, false).write(&mut page);
        1i32.write(&mut page);
        ("s", kind, "", 1, false).write(&mut page);
        (0, false, false, "").write(&mut page);
    }
    (-1, false).write(&mut page);
    c.happens(PacketIn::new(Incoming::CatalogPage, page));
    c.wait(Duration::from_secs(1));
    c.open(EasyBuild::PANEL).click("Apply floorplan and paste");
    assert!(c.did(|| Outgoing::UpdateFloorProperties.send(PAD_MAP)));
    c.happens(RoomLeft { id: 1 });
    reenter(&mut c, 1);
    c.happens(floor_reply(PAD_MAP, -1));
    c.wait(Duration::from_secs(2));
    assert!(
        c.did(|| Inventory.place_lent_at(
            FOUR,
            (1, 5),
            FurniLook {
                direction: Some(Direction::North),
                ..Default::default()
            }
        )),
        "{:?}",
        c.done()
    );
    assert!(!c.did(|| Inventory.place_at(-2, (1, 5))));
}

fn reenter(c: &mut Client<EasyBuild>, id: i32) {
    c.change_room(|r| r.id = id);
    c.happens(RoomEntered {
        room: RoomInfo {
            id,
            rights: RoomRights::Owner,
            width: 12,
            length: 12,
            door: Some((0, 0).into()),
            ..Default::default()
        },
        was_here: false,
    });
}

#[test]
fn reload_waits_for_same_room_and_resume_does_not_repeat_the_floor_or_spare() {
    for map_first in [true, false] {
        let mut c = with_pad(true);
        c.happens(RoomLeft { id: 1 });
        if map_first {
            c.happens(floor_reply(PAD_MAP, -1));
        } else {
            reenter(&mut c, 1);
        }
        c.wait(Duration::from_secs(12));
        assert!(c.open(EasyBuild::PANEL).shows("Waiting for the same room"));
        assert!(!c.did(|| Inventory.place_at(-2, (1, 5))));
        if map_first {
            reenter(&mut c, 1);
        } else {
            c.happens(floor_reply(PAD_MAP, -1));
        }
        c.wait(Duration::from_secs(2));
        assert!(c.did(|| Inventory.place_at(-2, (1, 5))));
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("UpdateFloorProperties"))
                .count(),
            1
        );
        assert_eq!(
            c.done().iter().filter(|s| s.contains("place_at")).count(),
            1
        );
        placed(&mut c, owned(-2, FOUR), 81, (1, 5));
        c.wait(Duration::from_secs(1));
        assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
    }
}

#[test]
fn reload_can_verify_live_terrain_when_map_arrived_before_leaving() {
    let mut c = with_pad(true);
    c.happens(floor_reply(PAD_MAP, -1));
    c.happens(RoomLeft { id: 1 });
    reenter(&mut c, 1);
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| Inventory.place_at(-2, (1, 5))));
    let tiles = PAD_MAP
        .split('\r')
        .enumerate()
        .flat_map(|(y, row)| {
            row.bytes()
                .enumerate()
                .filter(|(_, b)| *b != b'x')
                .map(move |(x, _)| Tile {
                    x: x as i32,
                    y: y as i32,
                })
        })
        .collect();
    c.when(|| Room.tiles(), tiles);
    c.wait(Duration::from_secs(2));
    assert!(c.did(|| Inventory.place_at(-2, (1, 5))));
}

#[test]
fn reload_cancels_on_another_room_or_expiry_and_ignores_late_packets() {
    for different in [true, false] {
        let mut c = with_pad(true);
        c.happens(RoomLeft { id: 1 });
        c.happens(floor_reply(PAD_MAP, -1));
        if different {
            reenter(&mut c, 2);
        } else {
            c.wait(Duration::from_secs(31));
        }
        reenter(&mut c, 1);
        c.happens(floor_reply(PAD_MAP, -1));
        c.wait(Duration::from_secs(2));
        assert!(
            c.open(EasyBuild::PANEL)
                .shows("Applying the floorplan failed")
        );
        assert!(!c.done().iter().any(|a| a.contains("place_at")));
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("UpdateFloorProperties"))
                .count(),
            1
        );
    }
}

#[test]
fn cleanup_reload_finishes_without_restarting_paste() {
    let mut c = with_pad(true);
    c.happens(floor_reply(PAD_MAP, -1));
    c.wait(Duration::from_secs(1));
    placed(&mut c, owned(-2, FOUR), 81, (1, 5));
    c.wait(Duration::from_secs(1));
    placed(&mut c, owned(-1, "lamp"), 91, (3, 4));
    c.wait(Duration::from_secs(1));
    c.when(|| Furniture.with_id(81.into()), None);
    c.wait(Duration::from_millis(900));
    assert!(!c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
    c.wait(Duration::from_millis(700));
    assert!(c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
    c.happens(RoomLeft { id: 1 });
    c.happens(floor_reply(SAVED_MAP, -1));
    reenter(&mut c, 1);
    c.wait(Duration::from_secs(2));
    assert!(c.open(EasyBuild::PANEL).shows("Paste complete"));
    assert_eq!(
        c.done().iter().filter(|a| a.contains("place_at")).count(),
        2
    );
}

#[test]
fn stop_command_during_reload_prevents_any_later_resume() {
    let mut c = with_pad(true);
    c.happens(RoomLeft { id: 1 });
    c.command(":abort");
    assert!(c.plugin().importing.is_none());
    reenter(&mut c, 1);
    c.happens(floor_reply(PAD_MAP, -1));
    c.wait(Duration::from_secs(2));
    assert!(!c.done().iter().any(|a| a.contains("place_at")));
}

#[test]
fn done_borrows_a_manually_dropped_four_by_four_on_the_temporary_floor() {
    let mut c = with_pad(false);
    c.happens(floor_reply(PAD_MAP, -1));
    c.wait(Duration::from_secs(1));
    let tile = Furni {
        id: 88.into(),
        owner_id: 42,
        tile: Some((1, 5).into()),
        class: owned(-3, FOUR).class,
        ..Default::default()
    };
    c.when(|| Furniture.all(), vec![tile.clone()]);
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    c.open(EasyBuild::PANEL).click("Done");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
    placed(&mut c, owned(-1, "lamp"), 91, (3, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(tile.id)));
    c.when(|| Furniture.all(), vec![]);
    c.when(|| Furniture.with_id(tile.id), None);
    c.wait(Duration::from_secs(2));
    assert!(c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
}

#[test]
fn a_full_64_square_room_offers_its_unmodified_map_without_dropping() {
    let mut save = lamp();
    let map = format!("{}\r", "0".repeat(64)).repeat(64);
    save["floorplan"] = json!({"map":map,"origin":[3,4]});
    let mut c = room(save, &["lamp"]);
    let panel = EasyBuild::PANEL;
    load(&mut c);
    c.open(panel).click("Apply floorplan and paste");
    assert!(c.open(panel).shows("Applying the floorplan failed"));
    c.open(panel).click("Copy floorplan");
    assert!(c.did(|| Clipboard.write(&map)));
    assert!(
        !c.done()
            .iter()
            .any(|a| a.contains("place_at") || a.contains("UpdateFloorProperties"))
    );
}

fn with_pad(spare: bool) -> Client<EasyBuild> {
    let mut save = lamp();
    save["floorplan"] = json!({"map":SAVED_MAP,"origin":[3,4]});
    let mut c = room(save, if spare { &["lamp", FOUR] } else { &["lamp"] });
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", supply::SPARE)
        .pick("Stack tile size", "4 × 4")
        .click("Done");
    load(&mut c);
    c.open(EasyBuild::PANEL).click("Apply floorplan and paste");
    assert!(c.did(|| Outgoing::UpdateFloorProperties.send(PAD_MAP)));
    assert!(!c.did(|| Inventory.place_at(-2, (1, 5))));
    c
}

#[test]
fn temporary_floor_and_four_by_four_are_removed_in_order() {
    let mut c = with_pad(true);
    let panel = EasyBuild::PANEL;
    c.happens(floor_reply(PAD_MAP, -1));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-2, (1, 5))));
    placed(&mut c, owned(-2, FOUR), 81, (1, 5));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
    placed(&mut c, owned(-1, "lamp"), 91, (3, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(81.into())));
    assert!(!c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
    c.when(|| Furniture.with_id(81.into()), None);
    c.wait(Duration::from_millis(900));
    assert!(!c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
    c.wait(Duration::from_millis(700));
    assert!(c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
    assert!(!c.open(panel).shows("Paste complete"));
    c.happens(floor_reply(SAVED_MAP, -1));
    assert!(c.open(panel).shows("Paste complete"));
}

#[test]
fn unsuccessful_floor_does_not_drop_and_only_copies_the_original() {
    for rejected in [false, true] {
        let mut c = with_pad(true);
        if rejected {
            c.happens(floor_reply("00\r00\r", -1));
        }
        c.wait(Duration::from_secs(12));
        let panel = EasyBuild::PANEL;
        assert!(c.open(panel).shows("Applying the floorplan failed"));
        c.open(panel).click("Copy floorplan");
        assert!(c.did(|| Clipboard.write(SAVED_MAP)));
        assert!(!c.did(|| Clipboard.write(PAD_MAP)));
        assert!(
            !c.done()
                .iter()
                .any(|a| a.contains("place_at") || a.contains("show_ghost"))
        );
    }
}

#[test]
fn occupied_temporary_floor_is_never_removed_on_abort() {
    let mut c = with_pad(false);
    let panel = EasyBuild::PANEL;
    c.happens(floor_reply(PAD_MAP, -1));
    c.wait(Duration::from_secs(1));
    let f = Furni {
        id: 88.into(),
        tile: Some((3, 6).into()),
        ..Default::default()
    };
    c.when(|| Furniture.all(), vec![f]);
    c.open(panel).click("Abort");
    c.wait(Duration::from_secs(2));
    assert!(!c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
    assert!(c.open(panel).shows("Copy floorplan"));
}

#[test]
fn done_finds_a_four_by_four_in_a_clear_gap_between_items() {
    let mut save = lamp();
    save["furni"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":2,"className":"lamp","rotation":0,"location":{"x":6,"y":5,"z":0}}));
    save["floorplan"] = json!({"map":"0000000000\r".repeat(10),"origin":[1,1]});
    let mut c = room(save, &["lamp", "lamp"]);
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .click("Settings")
        .pick("Stacking", supply::SPARE)
        .pick("Stack tile size", "4 × 4")
        .click("Done");
    load(&mut c);
    c.open(panel).click("Paste the preset");
    c.wait(Duration::from_secs(1));
    let tile = Furni {
        id: 88.into(),
        owner_id: 42,
        tile: Some((2, 2).into()),
        class: owned(-3, FOUR).class,
        ..Default::default()
    };
    c.when(|| Furniture.all(), vec![tile.clone()]);
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    c.open(panel).click("Done");
    c.wait(Duration::from_secs(1));
    assert!(c.done().iter().any(|a| a.contains("Inventory.place_at")));
    assert!(!c.did(|| Furniture.pick_up(tile.id)));
}

fn entry_reply(x: i32, y: i32, direction: i32) -> PacketIn {
    PacketIn::new(
        Incoming::RoomEntryTile,
        [x, y, direction]
            .into_iter()
            .flat_map(i32::to_be_bytes)
            .collect(),
    )
}

#[test]
fn matching_floor_resumes_without_an_entrance_reply_and_cleans_up_only_after_paste() {
    let panel = EasyBuild::PANEL;
    for reload in [false, true] {
        let mut save = lamp();
        save["floorplan"] =
            json!({"map":SAVED_MAP,"origin":[3,4],"entrance":{"x":1,"y":0,"direction":4}});
        let mut c = room(save, &["lamp"]);
        load(&mut c);
        c.open(panel).click("Apply floorplan and paste");
        if reload {
            c.happens(RoomLeft { id: 1 });
        }
        c.happens(floor_reply(PAD_MAP, -1));
        if reload {
            reenter(&mut c, 1);
        }
        c.wait(Duration::from_secs(2));
        assert!(
            c.did(|| Outgoing::UpdateFloorProperties.send((PAD_MAP, 1i32, 0i32, 4i32, 0i32, 0i32)))
        );
        assert!(!c.did(|| Outgoing::GetRoomEntryTile.send(())));
        assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
        assert_eq!(
            c.done()
                .iter()
                .filter(|a| a.contains("UpdateFloorProperties"))
                .count(),
            1
        );
        placed(&mut c, owned(-1, "lamp"), 91, (3, 4));
        c.wait(Duration::from_millis(900));
        assert!(!c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
        c.wait(Duration::from_secs(2));
        assert!(c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
        c.happens(floor_reply(SAVED_MAP, -1));
        assert!(c.open(panel).shows("Paste complete"));
        assert_eq!(
            c.done().iter().filter(|a| a.contains("place_at")).count(),
            1
        );
    }
}

#[test]
fn cleanup_preserves_the_entrance_even_if_covered_or_missing_after_reload() {
    for door in [Some((1, 0).into()), None] {
        let mut save = lamp();
        save["floorplan"] =
            json!({"map":SAVED_MAP,"origin":[3,4],"entrance":{"x":1,"y":0,"direction":4}});
        let mut c = room(save, &["lamp"]);
        load(&mut c);
        let panel = EasyBuild::PANEL;
        c.open(panel).click("Apply floorplan and paste");
        c.happens(floor_reply(PAD_MAP, -1));
        c.change_room(|r| r.door = door);
        c.wait(Duration::from_secs(2));
        assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
        let rug = Furni {
            id: 90.into(),
            tile: Some((1, 0).into()),
            class: owned(-2, "rug").class,
            ..Default::default()
        };
        c.when(|| Furniture.all(), vec![rug]);
        placed(&mut c, owned(-1, "lamp"), 91, (3, 4));
        c.wait(Duration::from_secs(3));
        assert!(c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
        c.happens(floor_reply(SAVED_MAP, -1));
        assert!(c.open(panel).shows("Paste complete"));
        assert!(!c.open(panel).shows("Removing the temporary floor failed"));
        assert_eq!(
            c.done()
                .iter()
                .filter(|a| a.contains("UpdateFloorProperties"))
                .count(),
            2
        );
    }
}

#[test]
fn cleanup_rechecks_pad_after_pickup_delay() {
    for door_on_pad in [false, true] {
        let mut c = with_pad(true);
        c.happens(floor_reply(PAD_MAP, -1));
        c.wait(Duration::from_secs(1));
        placed(&mut c, owned(-2, FOUR), 81, (1, 5));
        c.wait(Duration::from_secs(1));
        placed(&mut c, owned(-1, "lamp"), 91, (3, 4));
        c.wait(Duration::from_secs(1));
        assert!(c.did(|| Furniture.pick_up(81.into())));
        c.when(|| Furniture.with_id(81.into()), None);
        c.wait(Duration::from_millis(700));
        if door_on_pad {
            c.change_room(|r| r.door = Some((1, 5).into()));
        } else {
            c.when(
                || Furniture.all(),
                vec![Furni {
                    id: 95.into(),
                    tile: Some((2, 6).into()),
                    ..Default::default()
                }],
            );
        }
        c.wait(Duration::from_secs(2));
        assert!(!c.did(|| Outgoing::UpdateFloorProperties.send(SAVED_MAP)));
        assert!(c.open(EasyBuild::PANEL).shows("Copy floorplan"));
    }
}

#[test]
fn entrance_before_map_never_replaces_floor_confirmation() {
    let panel = EasyBuild::PANEL;
    let mut save = lamp();
    save["floorplan"] =
        json!({"map":SAVED_MAP,"origin":[3,4],"entrance":{"x":1,"y":0,"direction":4}});
    let mut c = room(save, &["lamp"]);
    load(&mut c);
    c.open(panel).click("Apply floorplan and paste");
    c.happens(entry_reply(1, 0, 4));
    c.wait(Duration::from_secs(2));
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    c.happens(floor_reply(PAD_MAP, -1));
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| Outgoing::GetRoomEntryTile.send(())));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
}

#[test]
fn floor_only_finishes_immediately_without_a_door_query() {
    let panel = EasyBuild::PANEL;
    let mut c = room(
        json!({"furni":[],"floorplan":{"map":SAVED_MAP,"origin":[3,4],"entrance":{"x":1,"y":0,"direction":4}}}),
        &[],
    );
    load(&mut c);
    c.open(panel).click("Set room floor");
    c.happens(floor_reply(SAVED_MAP, -1));
    assert!(!c.did(|| Outgoing::GetRoomEntryTile.send(())));
    assert!(c.open(panel).shows("Floorplan applied."));
}

fn floor_reply(map: &str, height: i32) -> PacketIn {
    let mut body = vec![0];
    body.extend(height.to_be_bytes());
    body.extend((map.len() as u16).to_be_bytes());
    body.extend(map.as_bytes());
    PacketIn::new(Incoming::FloorHeightMap, body)
}

#[test]
fn blocked_legacy_door_sends_projecting_tile_with_floorplan() {
    let map = "xxxx\rx000\r0000\rx000\r";
    let mut c = room(
        json!({"furni":[],"floorplan":{"map":map,"origin":[0,0]}}),
        &[],
    );
    let mut style = vec![0];
    style.extend((-2i32).to_be_bytes());
    style.extend(1i32.to_be_bytes());
    c.happens(PacketIn::new(Incoming::RoomVisualizationSettings, style));
    c.happens(floor_reply("00\r00\r", 5));
    load(&mut c);
    let panel = EasyBuild::PANEL;
    assert!(c.open(panel).shows("Suggested entrance"));
    c.open(panel).click("Set room floor");
    assert!(
        c.did(|| Outgoing::UpdateFloorProperties.send((map, 0i32, 2i32, 2i32, -2i32, 1i32, 5i32)))
    );
    assert!(!c.did(|| Outgoing::GetRoomEntryTile.send(())));
    c.happens(floor_reply(map, 5));
    assert!(!c.did(|| Outgoing::GetRoomEntryTile.send(())));
    assert!(c.open(panel).shows("Floorplan applied."));
}

#[test]
fn saved_door_and_manual_override_use_all_eight_directions() {
    let map = "x0x\r000\rx00\r";
    let mut c = room(
        json!({"furni":[],"floorplan":{"map":map,"origin":[0,0],"entrance":{"x":1,"y":0,"direction":4}}}),
        &[],
    );
    load(&mut c);
    let panel = EasyBuild::PANEL;
    assert!(c.open(panel).shows("Saved entrance"));
    c.open(panel).click("Set room floor");
    assert!(c.did(|| Outgoing::UpdateFloorProperties.send((map, 1i32, 0i32, 4i32, 0i32, 0i32))));
    c.happens(floor_reply(map, -1));
    c.happens(entry_reply(1, 0, 2));
    assert!(!c.did(|| Outgoing::GetRoomEntryTile.send(())));
    assert!(c.open(panel).shows("Floorplan applied."));
    c.open(panel).click("Back");
    load(&mut c);
    c.open(panel)
        .write("Entrance X", "0")
        .write("Entrance Y", "1")
        .pick("Facing", "South-east")
        .click("Set room floor");
    assert!(c.did(|| Outgoing::UpdateFloorProperties.send((map, 0i32, 1i32, 3i32, 0i32, 0i32))));
    c.happens(floor_reply(map, -1));
    c.wait(Duration::from_secs(11));
    assert!(c.open(panel).shows("Floorplan applied."));
    assert!(!c.open(panel).shows("Applying the floorplan failed"));
}

#[test]
fn whole_room_captures_reported_entrance_and_direction() {
    let mut c = room(lamp(), &[]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    assert!(c.did(|| Outgoing::GetRoomEntryTile.send(())));
    c.happens(entry_reply(2, 3, 7));
    c.wait(Duration::from_secs(2));
    let save: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(
        save["floorplan"]["entrance"],
        json!({"x":2,"y":3,"direction":7})
    );
}

#[test]
fn plan_cannot_change_existing_furniture_height_or_be_applied_by_a_visitor() {
    let plan = crate::floorplan::Floorplan {
        map: "00\r01\r".into(),
        origin: (0, 0),
        entrance: None,
    };
    let mut c = room(lamp(), &[]);
    let mut info = RoomInfo {
        id: 8,
        width: 2,
        length: 2,
        door: Some((0, 0).into()),
        ..Default::default()
    };
    c.when(|| Room.info(), Some(info.clone()));
    assert!(
        plan.apply(8, None, Default::default())
            .unwrap_err()
            .contains("owner")
    );
    info.rights = RoomRights::Owner;
    c.when(|| Room.info(), Some(info.clone()));
    let mut f = Furni {
        tile: Some((1, 0).into()),
        direction: Direction::East,
        ..Default::default()
    };
    f.class.width = 2;
    c.when(|| Furniture.all(), vec![f]);
    assert!(
        plan.apply(8, None, Default::default())
            .unwrap_err()
            .contains("(1, 1)")
    );
    assert!(!c.did(|| Outgoing::UpdateFloorProperties.send(plan.map.as_str())));
}

#[test]
fn three_blocks_resolve_by_room_id_and_verify_palette_changes() {
    let block = "bc_block_1_recolorable";
    let save = json!({
        "furni":[
            {"id":1,"className":block,"name":"bc_block_1_recolorable[0]","rotation":0,"location":{"x":0,"y":1,"z":0.0},"state":"0"},
            {"id":2,"className":block,"name":"bc_block_1_recolorable[1]","rotation":0,"location":{"x":3,"y":0,"z":0.0},"state":"0"},
            {"id":3,"className":block,"name":"bc_block_1_recolorable[2]","rotation":0,"location":{"x":3,"y":3,"z":0.0},"state":"0"}
        ],
        "wired":{"effects":[],"conditions":[],"triggers":[],"selectors":[],"addons":[],"variables":[],"variables_map":{}},
        "bindings":[],
        "recolorables":[{"blue":"61","furniId":1,"green":"209","red":"146"},{"blue":"255","furniId":2,"green":"255","red":"255"},{"blue":"200","furniId":3,"green":"0","red":"0"}]
    });
    let mut c = room(save, &[block; 3]);
    let mint = Color::rgb(146, 209, 61);
    let blue = Color::rgb(0, 0, 200);
    for id in 81..=83 {
        c.when(|| Furniture.color(FurniId::from(id)), Some(Color::WHITE));
        c.when(
            || Furniture.palette(FurniId::from(id)),
            vec![mint, Color::WHITE, blue],
        );
    }
    let panel = EasyBuild::PANEL;
    load(&mut c);
    assert!(!c.open(panel).shows("Change floorplan"));
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.open(panel).click("Paste here");
    let mut sent = Vec::new();
    for _ in 0..3 {
        c.wait(Duration::from_secs(1));
        let mut next = None;
        for (id, at) in [(81, (3, 5)), (82, (6, 4)), (83, (6, 7))] {
            for strip in [-1, -2, -3] {
                if !sent.contains(&id) && c.did(|| Inventory.place_at(strip, at)) {
                    next = Some((strip, id, at));
                }
            }
        }
        let (strip, id, at) = next.unwrap_or_else(|| panic!("{:?}", c.done()));
        sent.push(id);
        placed(&mut c, owned(strip, block), id, at);
    }
    c.wait(Duration::from_secs(1));
    let story = c.open(panel).story();
    assert!(
        story.contains("#92D13D") && story.contains("2 left") && story.contains("Room ID 81"),
        "{story}"
    );
    assert!(!c.done().iter().any(|a| a.contains("RecolorFurniture")));
    assert!(c.did(|| Furniture.recolor(FurniId::from(81), mint)));
    assert!(!c.did(|| Furniture.recolor(FurniId::from(82), Color::WHITE)));
    assert!(c.did(|| Furniture.recolor(FurniId::from(83), blue)));
    let update = |id: i32, rgb: [i16; 3]| {
        let mut body: Vec<u8> = [1, 1, id].into_iter().flat_map(i32::to_be_bytes).collect();
        body.extend(rgb.into_iter().flat_map(i16::to_be_bytes));
        PacketIn::new(Incoming::FurniRecolorUpdate, body)
    };
    c.happens(update(1, [146, 209, 61]));
    c.happens(update(81, [146, 209, 62]));
    assert!(c.open(panel).shows("#92D13D"));
    c.happens(update(81, [146, 209, 61]));
    assert!(c.open(panel).shows("#0000C8"));
    c.happens(update(83, [0, 0, 200]));
    assert!(!c.open(panel).shows("Apply color"));
    c.happens(update(82, [0, 0, 200]));
    assert!(c.open(panel).shows("#FFFFFF"));
}

#[test]
fn custom_place_ui_offers_both_buttons_and_area_preview_controls() {
    let panel = EasyBuild::PANEL;
    for coordinates in [false, true] {
        let mut save = lamp();
        save["floorplan"] = json!({"map": SAVED_MAP, "origin":[3,4]});
        let mut c = room(save.clone(), &["lamp"]);
        mock_preview(&mut c, &save, (1, 2), 0.);
        load(&mut c);
        assert!(c.open(panel).shows("Apply floorplan and paste"));
        assert!(c.open(panel).is_enabled("Paste the preset"));
        c.open(panel).click("Paste the preset at a custom place");
        let view = c.open(panel).story();
        assert!(
            view.contains("Paste preview") && view.contains("Click a tile or enter X and Y."),
            "{view}"
        );
        assert!(!view.contains("Apply floorplan and paste"));
        if coordinates {
            c.open(panel)
                .write("X", "1")
                .write("Y", "2")
                .click("Preview here");
        } else {
            assert!(c.click_tile((1, 2)).is_cancelled());
        }
        c.wait(Duration::from_secs(1));
        let view = c.open(panel).story();
        assert!(
            view.contains("Starting tile (1, 2)") && view.contains("Paste here"),
            "{view}"
        );
        assert!(!view.contains("Current entrance"));
        c.open(panel).click("Change location");
        assert!(c.open(panel).shows("Click a tile or enter X and Y."));
        assert!(!c.done().iter().any(|a| a.contains("UpdateFloorProperties")
            || a.contains("place_at")
            || a.contains("place_lent_at")
            || a.contains("BuildersClubPlaceRoomItem")));
    }
}

#[test]
fn custom_place_ui_hidden_for_floor_only_saves() {
    let mut c = room(
        json!({"furni":[],"floorplan":{"map":SAVED_MAP,"origin":[0,0]}}),
        &[],
    );
    load(&mut c);
    let view = c.open(EasyBuild::PANEL).story();
    assert!(
        view.contains("Set room floor") && !view.contains("Paste the preset"),
        "{view}"
    );
}

#[test]
fn whole_room_skips_preview_and_places_at_the_saved_origin() {
    let mut save = lamp();
    save["floorplan"] = json!({"map":"00000\r00000\r00000\r00000\r00000\r","origin":[3,4]});
    let mut c = room(save, &["lamp"]);
    let panel = EasyBuild::PANEL;
    load(&mut c);
    assert!(!c.open(panel).shows("Paste preview"));
    assert!(!c.click_tile((1, 1)).is_cancelled());
    c.open(panel).click("Paste the preset");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
    assert!(
        !c.done()
            .iter()
            .any(|a| a.contains("UpdateFloorProperties") || a.contains("show_ghost"))
    );
    placed(&mut c, owned(-1, "lamp"), 51, (3, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.open(panel).shows("Paste complete"));
}

#[test]
fn old_floorplan_only_saves_suggest_a_new_entrance_and_reject_void() {
    let map = "x0\r00\r";
    let mut c = room(
        json!({"furni":[],"floorplan":{"map":map,"origin":[0,0]}}),
        &[],
    );
    load(&mut c);
    let panel = EasyBuild::PANEL;
    assert!(c.open(panel).shows("Suggested entrance"));
    c.open(panel)
        .write("Entrance X", "0")
        .write("Entrance Y", "0")
        .click("Set room floor");
    assert!(c.open(panel).shows("Choose an entrance on a floor tile"));
    assert!(!c.did(|| Outgoing::UpdateFloorProperties.send(map)));
    c.open(panel).click("Copy floorplan");
    assert!(c.did(|| Clipboard.write(map)));
}

#[test]
fn floorplan_saves_base_heights_and_holes_but_never_for_area_copies() {
    let mut c = room(lamp(), &[]);
    let f = Furni {
        id: 91.into(),
        tile: Some((3, 4).into()),
        height: 12.,
        class: owned(-1, "lamp").class,
        ..Default::default()
    };
    c.when(|| Furniture.all(), vec![f]);
    c.when(|| Room.tiles(), vec![(0, 0).into(), (3, 4).into()]);
    c.when(|| Room.floor_height((3, 4)), Some(10.));
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    let save: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    let map = save["floorplan"]["map"].as_str().unwrap();
    assert!(map.starts_with("0x") && map.split('\r').nth(4).unwrap().starts_with("xxxa"));
    assert_eq!(save["floorplan"]["origin"], json!([3, 4]));
    crate::tests::save_area(&mut c, (3, 4), (3, 4));
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    let save: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert!(save.get("floorplan").is_none());
    c.when(|| Furniture.all(), Vec::new());
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    let empty: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(empty["furni"], json!([]));
    assert_eq!(empty["floorplan"]["map"], map);
}

#[test]
fn lab_ui_wall_review_distinguishes_existing_and_inventory() {
    use plugins::packets::Write;
    let spot = json!({"x":2,"y":0,"dx":8,"dy":40,"right":true});
    let save = json!({"furni":[],"floorplan":{"map":SAVED_MAP,"origin":[0,0]},
        "wallItems":{"poster":2},"wallPositions":{"poster":[spot,{"x":3,"y":0,"dx":9,"dy":42,"right":true}]}});
    let mut c = room(save, &[]);
    let p = EasyBuild::PANEL;
    let wall = Furni {
        id: FurniId {
            on_wall: true,
            number: 8,
        },
        owner_id: 42,
        class: FurniClass {
            code: "poster".into(),
            on_wall: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut spare = wall.clone();
    spare.id.number = 9;
    c.when(|| Furniture.all(), vec![wall.clone(), spare]);
    c.when(|| Inventory.is_loaded(Belongings::Furni), true);
    c.when(
        || Inventory.furni(),
        vec![OwnedFurni {
            id: 17,
            class: wall.class.clone(),
            ..Default::default()
        }],
    );
    load(&mut c);
    let mut body = Vec::new();
    (0, 2).write(&mut body);
    for (id, pos) in [("8", ":w=2,0 l=8,40 r"), ("9", ":w=1,0 l=10,30 r")] {
        (id, 18, pos, "content omitted", -1, 2, 42).write(&mut body);
    }
    c.happens(PacketIn::new(Incoming::Items, body));
    assert_eq!(c.plugin().positions.by_id.len(), 2);
    c.open(p)
        .click("Review saved wall positions")
        .click("Align existing");
    let story = c.open(p).story();
    assert!(
        story.contains("Move 1 wall item")
            && story.contains("Room #9")
            && !story.contains("Room #8"),
        "{story}"
    );
    c.open(p).click("Use inventory");
    assert!(c.open(p).shows("Place 1 wall item"));
    assert!(!c.plugin().importing.as_ref().unwrap().placing());
    let mut body = Vec::new();
    ("9", 18, ":w=3,0 l=9,42 r", "0", -1, 2, 42).write(&mut body);
    c.happens(PacketIn::new(Incoming::ItemUpdate, body));
    assert!(c.open(p).shows("The wall changed. Review it again."));
    c.open(p).click("Align existing");
    assert!(c.open(p).story().contains("2 in place"));
    assert!(!c.plugin().importing.as_ref().unwrap().placing());
}
