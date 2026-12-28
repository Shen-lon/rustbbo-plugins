use super::*;

fn whole_room(c: &mut Client<EasyBuild>) {
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
}

fn visitor() -> Client<EasyBuild> {
    let mut c = builder(vec![item(601, "wf_xtra_or_eval", 9), item(202, "lamp", 6)]);
    c.change_room(|r| r.rights = RoomRights::Visitor);
    c.when(|| Wired.can_edit(), false);
    c
}

fn permissions(read: bool) -> PacketIn {
    PacketIn::new(Incoming::WiredPermissions, vec![0, u8::from(read)])
}

fn finish_read(c: &mut Client<EasyBuild>) {
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    c.happens(variables(true));
    c.wait(Duration::from_millis(400));
    assert!(c.did(|| Outgoing::Open.send(601)));
    assert!(c.happens(addon(601)).is_cancelled());
    c.wait(Duration::from_secs(1));
    let save: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(save["wired"]["addons"][0]["options"], json!([1, 0, 0]));
    assert!(c.plugin().ready_to_paste().is_err());
}

#[test]
fn inspection_only_visitor_can_save_wired_in_rooms_and_selections() {
    for selected in [true, false] {
        let mut c = visitor();
        assert!(!c.happens(permissions(true)).is_cancelled());
        assert!(c.plugin().timer.is_stopped());
        if selected {
            save_area(&mut c, (6, 8), (9, 8));
            c.open(EasyBuild::PANEL).click("Save");
        } else {
            whole_room(&mut c);
        }
        finish_read(&mut c);
        c.happens(RoomLeft { id: 1 });
        assert!(c.plugin().wired_read.is_none());
    }
}

#[test]
fn enabled_mid_room_waits_for_the_guarded_sdk_answer() {
    let mut c = visitor();
    whole_room(&mut c);
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Wired.ask_variables()));
    assert!(!c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    assert!(c.plugin().timer.is_stopped());
    c.happens(WiredVariables { variables: vec![] });
    finish_read(&mut c);
}

#[test]
fn denied_or_revoked_inspection_cannot_consume_late_replies() {
    let mut c = visitor();
    c.happens(permissions(false));
    whole_room(&mut c);
    c.wait(Duration::from_secs(1));
    assert!(c.open(EasyBuild::PANEL).shows("WIRED inspection required"));
    assert!(!c.did(|| Wired.ask_variables()));
    assert!(!c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    c.happens(permissions(true));
    c.wait(Duration::from_secs(1));
    c.happens(variables(true));
    c.wait(Duration::from_millis(400));
    assert!(c.did(|| Outgoing::Open.send(601)));
    c.happens(permissions(false));
    c.happens(WiredVariables { variables: vec![] });
    assert!(!c.happens(addon(601)).is_cancelled());
    c.open(EasyBuild::PANEL).click("Save anyway");
    c.wait(Duration::from_secs(1));
    let save: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(save["wired"]["addons"], json!([]));
}

#[test]
fn whole_room_at_z_keeps_relative_heights_and_a_real_entrance() {
    let mut lamp = item(202, "lamp", 6);
    lamp.height = 37.5;
    let mut c = builder(vec![lamp]);
    c.change_room(|r| r.door = Some((6, 8).into()));
    c.when(|| Room.tiles(), vec![(6, 8).into()]);
    c.when(|| Room.floor_height((6, 8)), Some(35.));
    whole_room(&mut c);
    c.wait(Duration::from_secs(2));
    let save: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(save["floorplan"]["entrance"]["x"], 6);
    assert_eq!(save["furni"][0]["location"]["z"], 2.5);
    assert!(c.plugin().status.contains("Floorplan included"));
}

#[test]
fn whole_room_high_tiles_round_trip_through_save_and_clipboard() {
    // Optionally replay a real map locally without shipping the room.
    let source = if let Some(path) = std::env::var_os("EASY_BUILD_TEST_FLOOR") {
        std::fs::read_to_string(path).unwrap()
    } else {
        "0xwxyz\n0yzxwx\n".repeat(12)
    };
    let rows: Vec<_> = source.lines().collect();
    let map = rows.join("\r") + "\r";
    let mut c = builder(vec![]);
    c.room_is_mine();
    c.change_room(|r| {
        r.width = rows[0].len() as i32;
        r.length = rows.len() as i32;
        r.door = None;
    });
    let mut tiles = Vec::new();
    for (y, row) in rows.iter().enumerate() {
        assert_eq!(row.len(), rows[0].len());
        for (x, cell) in row.chars().enumerate() {
            if cell != 'x' {
                let t = Tile {
                    x: x as i32,
                    y: y as i32,
                };
                tiles.push(t);
                c.when(
                    || Room.floor_height(t),
                    Some(cell.to_digit(36).unwrap() as f32),
                );
            }
        }
    }
    println!(
        "Map round trip {} x {}, {} tiles, {} at z",
        rows[0].len(),
        rows.len(),
        tiles.len(),
        map.matches('z').count()
    );
    c.when(|| Room.tiles(), tiles);
    whole_room(&mut c);
    c.wait(Duration::from_secs(6));
    let save = String::from_utf8(c.plugin().latest.clone()).unwrap();
    let decoded: Value = serde_json::from_str(&save).unwrap();
    assert_eq!(decoded["floorplan"]["map"], map);
    c.when(|| Clipboard.read(), Some(save));
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_library")
        .click("From clipboard");
    c.wait(Duration::from_secs(3));
    c.open(EasyBuild::PANEL).click("Copy floorplan");
    assert!(c.did(|| Clipboard.write(&map)));
    assert!(!c.did(|| Outgoing::UpdateFloorProperties.send(map.as_str())));
}

#[test]
fn unreadable_or_unsupported_floor_omits_only_the_map() {
    for level in [None, Some(1.5), Some(33.), Some(36.), Some(f32::NAN)] {
        let mut c = builder(vec![item(202, "lamp", 6)]);
        c.when(|| Room.tiles(), vec![(6, 8).into(), (1, 1).into()]);
        c.when(|| Room.floor_height((1, 1)), level);
        c.when(|| Room.floor_height((6, 8)), Some(2.));
        whole_room(&mut c);
        c.wait(Duration::from_secs(2));
        let save: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
        assert!(save.get("floorplan").is_none());
        assert_eq!(save["furni"][0]["location"]["z"], 0.5);
        assert!(c.plugin().status.contains("floorplan unavailable"));
        assert!(c.plugin().status.contains("(1, 1)"));
        if let Some(z) = level {
            assert!(c.plugin().status.contains(&format!("height {z}.")));
        } else {
            assert!(c.plugin().status.contains("no base height"));
        }
        assert!(c.plugin().timer.is_stopped());
    }
}

#[test]
fn missing_floor_retries_the_same_tile_then_preserves_real_heights() {
    for recovered in [true, false] {
        let mut c = builder(vec![item(202, "lamp", 6)]);
        c.when(|| Room.tiles(), vec![(6, 8).into()]);
        c.when(|| Room.floor_height((6, 8)), None);
        whole_room(&mut c);
        c.wait(Duration::from_millis(400));
        assert!(c.plugin().job.as_ref().unwrap().paused.is_none());
        if recovered {
            c.when(|| Room.floor_height((6, 8)), Some(1.));
        }
        c.wait(Duration::from_secs(2));
        let save: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
        assert_eq!(save.get("floorplan").is_some(), recovered);
        assert_eq!(
            save["furni"][0]["location"]["z"],
            if recovered { 1.5 } else { 2.5 }
        );
        assert_eq!(
            c.plugin().status.contains("Kept original heights"),
            !recovered
        );
    }
}

#[test]
fn empty_room_requires_a_complete_floor_and_retry_uses_the_open_panel() {
    let mut c = builder(vec![]);
    c.when(|| Room.tiles(), vec![(1, 1).into()]);
    c.when(|| Room.floor_height((1, 1)), None);
    whole_room(&mut c);
    c.wait(Duration::from_secs(1));
    assert!(c.plugin().latest.is_empty());
    assert!(c.plugin().status.contains("(1, 1)"));
    assert!(c.is_open(EasyBuild::PANEL));
    c.when(|| Room.floor_height((1, 1)), Some(1.));
    c.open(EasyBuild::PANEL).click("Retry");
    c.wait(Duration::from_secs(2));
    let save: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert!(save["floorplan"]["map"].is_string());
}
