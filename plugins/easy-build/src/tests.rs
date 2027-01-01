use super::*;
use crate::preset::Layout;
use crate::{decode::Definition, export::file_name};
use plugins::packets::Write;
use plugins::testing::Client;
use serde_json::{Value, json};

#[path = "copy_tests.rs"]
mod copy_tests;
#[path = "outside_tests.rs"]
mod outside_tests;
#[path = "wired_tools_tests.rs"]
mod wired_tools_tests;

#[test]
fn profile_ui_copy_floor_progress_with_and_without_captured_heights() {
    use std::time::Instant;
    let mut first = item(1, "lamp", 0);
    first.tile = Some((0, 0).into());
    let mut last = item(2, "lamp", 31);
    last.tile = Some((31, 31).into());
    for captured in [false, true] {
        let mut timings = Vec::new();
        for _ in 0..11 {
            // Each sample is a separate UI job. Avoid accumulating eleven
            // rooms' host calls against one simulated event budget.
            let mut c = Client::with(EasyBuild::default());
            c.when(|| Furniture.class_named("wf_xtra_or_eval"), None);
            c.change_room(|r| {
                r.width = 32;
                r.length = 32;
            });
            for x in 0..32 {
                for y in 0..32 {
                    c.when(|| Room.floor_height((x, y)), Some(2.));
                }
            }

            let mut layout =
                Layout::new(vec![first.clone(), last.clone()], &Details::default()).unwrap();
            if captured {
                layout.preset.floorplan = Some(floorplan::Floorplan {
                    map: format!("{}\r", "2".repeat(32)).repeat(32),
                    origin: (0, 0),
                    entrance: None,
                });
            }
            let mut job = Export::new(1, layout);
            let mut reads = 0;
            let mut heights = |tile| {
                reads += 1;
                Room.floor_height(tile)
            };
            let start = Instant::now();
            job.step(Duration::ZERO, &mut heights).unwrap();
            assert_eq!(job.progress(), Some(("Floor tiles", 512, 1024)));
            job.step(Duration::ZERO, &mut heights).unwrap();
            timings.push(start.elapsed());
            assert_eq!(reads, if captured { 0 } else { 1024 });
            assert!(job.progress().is_none());
            assert_eq!(job.layout.preset.furni[0].location.z, 0.5);
        }
        timings.sort_unstable();
        println!(
            "COPY_UI median of 11, 32x32, floor 2, captured={captured}: {:?}",
            timings[5]
        );
    }
}

fn item(id: i32, code: &str, x: i32) -> Furni {
    Furni {
        id: id.into(),
        class: FurniClass {
            code: code.into(),
            ..Default::default()
        },
        tile: Some((x, 8).into()),
        height: 2.5,
        direction: Direction::South,
        ..Default::default()
    }
}

fn table() -> Layout {
    Layout::new(
        vec![item(601, "wf_xtra_or_eval", 9), item(202, "lamp", 6)],
        &Details::default(),
    )
    .unwrap()
}

fn addon(id: i32) -> PacketIn {
    let mut body = Vec::new();
    (5, vec![202], 0, 300, id, "").write(&mut body);
    (vec![1, 0, 0], 0, 0, 0, 1, true).write(&mut body);
    (0, 0, 0, 0, false, 0, 0).write(&mut body);
    PacketIn::new(Incoming::WiredFurniAddon, body)
}

fn variables(last: bool) -> PacketIn {
    let mut body = Vec::new();
    (33, last, 0, 0).write(&mut body);
    PacketIn::new(Incoming::WiredAllVariablesDiffs, body)
}

#[test]
fn export_all_six_types_and_bindings() {
    let classes = [
        "wf_act_match_to_sshot",
        "wf_cnd_match_snapshot",
        "wf_trg_says_something",
        "wf_slc_furni_picks",
        "wf_xtra_or_eval",
        "wf_var_user",
    ];
    let mut furniture: Vec<_> = classes
        .iter()
        .enumerate()
        .map(|(i, c)| item(101 + i as i32, c, 8 + i as i32))
        .collect();
    furniture.push(item(904, "chair", 6));
    let mut wall = item(904, "poster", 8);
    wall.id.on_wall = true;
    wall.tile = None;
    furniture.push(wall);
    let mut layout = Layout::new(furniture, &Details::default()).unwrap();
    assert_eq!(layout.walls, 1);
    layout.set_base(2.0);
    layout.variables().insert("level".into(), "220".into());
    for id in 101..=106 {
        let config = match id {
            101 => "904,1,2,7,10,250;",
            103 => "hello  there ☼",
            106 => "level",
            _ => "",
        }
        .into();
        layout
            .add(Definition {
                id,
                config,
                items: if id == 105 { vec![102] } else { vec![904] },
                second_items: vec![904],
                variable_ids: vec!["-240".into(), "n".into()],
                options: vec![-10, 1],
                delay: 2,
                quantifier: 1,
                filter: true,
                inverse: false,
                ..Default::default()
            })
            .unwrap();
    }
    let bytes = layout.encode().unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        json["furni"][0],
        json!({"className":"chair","id":1,"rotation":4,"name":"chair[0]","location":{"x":0,"y":0,"z":0.5}})
    );
    let w = &json["wired"];
    assert_eq!(w["effects"][0]["delay"], 2);
    assert_eq!(w["effects"][0]["config"], "");
    assert_eq!(w["effects"][0]["secondItems"], json!([1]));
    assert_eq!(w["effects"][0]["variableIds"], json!(["-240", "n"]));
    assert_eq!(w["conditions"][0]["quantifier"], 1);
    assert_eq!(w["triggers"][0]["config"], "hello  there ☼");
    assert_eq!(w["selectors"][0]["inverse"], false);
    assert_eq!(w["selectors"][0]["filter"], true);
    assert_eq!(w["addons"][0]["items"], json!([3]));
    assert_eq!(w["addons"][0]["furniSources"], json!([]));
    assert_eq!(w["variables"][0]["variableId"], "220");
    assert_eq!(
        json["bindings"],
        json!([{"furniId":1,"wiredId":2,"state":"1","rotation":2,"altitude":50,"location":{"x":1,"y":2}}])
    );
    // An opt-in path for the Java reader interoperability test. No files in regular tests.
    if let Some(path) = std::env::var_os("PRESETS_FIXTURE") {
        std::fs::write(path, bytes).unwrap();
    }
}

#[test]
fn captures_states_ads_and_recolorables() {
    let mut ads = item(50, "ads_background", 4);
    ads.state = 2;
    let color = item(55, "lamp_recolorable", 4);
    let mut details = Details::default();
    for (id, values) in [
        (
            50,
            vec![("imageUrl", "example.invalid/art"), ("offsetZ", "7")],
        ),
        (55, vec![("r", "255"), ("g", "0"), ("b", "5")]),
    ] {
        details.insert(
            id,
            crate::details::Detail {
                id,
                usage_policy: 1,
                values: values
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
            },
        );
    }
    let mut l = Layout::new(vec![color, ads], &details).unwrap();
    l.set_base(2.0);
    let bytes = l.encode().unwrap();
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["furni"][1]["state"], "0");
    assert_eq!(v["adsBackgrounds"][0]["offsetZ"], "7");
    assert_eq!(v["recolorables"][0]["red"], "255");
    if let Some(path) = std::env::var_os("PRESETS_SPECIAL") {
        std::fs::write(path, bytes).unwrap();
    }
}

#[test]
fn names_are_safe_and_preserve_existing_files() {
    for raw in ["CON", "a:b*?", "☼", "../test.json", "NUL", "LPT3", "a name"] {
        assert!(plugins::files::is_name(&file_name(raw, 4, &[]).unwrap()))
    }
    assert_eq!(
        file_name("", 44, &["ROOM-44.json".into(), "room-44-2.json".into()]).unwrap(),
        "room-44-3.json"
    );
}

#[test]
fn waits_for_complete_variable_list_and_matching_editor() {
    let mut job = Export::new(1, table());
    let now = Duration::from_secs(3);
    assert!(job.layout.encode().is_err());
    assert_eq!(job.step(now, |_| Some(2.0)).unwrap(), Step::Wait);
    assert_eq!(job.step(now, |_| None).unwrap(), Step::Variables);
    for last in [false, true] {
        assert!(!job.receive(Incoming::WiredAllVariablesDiffs, &variables(last).body, now));
        assert_eq!(
            job.step(now, |_| None).unwrap(),
            if last { Step::Open(601) } else { Step::Wait }
        );
    }
    assert!(!job.receive(Incoming::WiredFurniAddon, &addon(600).body, now));
    assert!(!job.receive(Incoming::WiredFurniTrigger, &addon(601).body, now));
    assert!(!job.receive(Incoming::WiredFurniAddon, &[1, 2], now));
    assert!(job.receive(Incoming::WiredFurniAddon, &addon(601).body, now));
    assert!(!job.receive(Incoming::WiredFurniAddon, &addon(601).body, now));
    assert_eq!(job.step(now, |_| None).unwrap(), Step::Save);
}

#[test]
fn timeout_pauses_without_saving_and_can_retry_same_box() {
    let mut job = Export::new(1, table());
    let zero = Duration::ZERO;
    job.step(zero, |_| Some(0.0)).unwrap();
    job.step(zero, |_| None).unwrap();
    job.receive(
        Incoming::WiredAllVariablesDiffs,
        &variables(true).body,
        zero,
    );
    for t in [0, 4, 8] {
        assert_eq!(
            job.step(Duration::from_secs(t), |_| None).unwrap(),
            Step::Open(601)
        );
    }
    let fail = job.step(Duration::from_secs(12), |_| None).unwrap_err();
    assert!(fail.contains("601") && fail.contains("wf_xtra_or_eval"));
    job.paused = Some(fail);
    assert_eq!(
        job.step(Duration::from_secs(20), |_| None).unwrap(),
        Step::Wait
    );
    assert!(job.layout.encode().is_err());
    job.retry();
    assert_eq!(
        job.step(Duration::from_secs(21), |_| None).unwrap(),
        Step::Open(601)
    );
}

#[test]
fn export_can_skip_one_or_all_unreadable_wired_settings_and_keep_the_boxes() {
    for automatic in [false, true] {
        let mut c = builder(vec![
            item(601, "wf_xtra_or_eval", 6),
            item(602, "wf_xtra_or_eval", 7),
            item(202, "lamp", 8),
        ]);
        c.open(EasyBuild::PANEL)
            .tab("Presets")
            .click("nav_save")
            .click("Save whole room");
        c.open(EasyBuild::PANEL).click("Save");
        c.wait(Duration::from_secs(1));
        c.happens(variables(true));
        c.wait(Duration::from_secs(14));
        assert!(c.plugin().latest.is_empty());
        let first = c.plugin().job.as_ref().unwrap().layout.next().unwrap().live;
        if automatic {
            c.open(EasyBuild::PANEL).toggle("Always skip errors");
        } else {
            c.open(EasyBuild::PANEL).click("Skip");
        }
        c.wait(Duration::from_secs(1));
        assert!(!c.happens(addon(first)).is_cancelled());
        let second = c.plugin().job.as_ref().unwrap().layout.next().unwrap().live;
        assert_ne!(first, second);
        if automatic {
            c.wait(Duration::from_secs(14));
        } else {
            assert!(c.happens(addon(second)).is_cancelled());
            c.wait(Duration::from_secs(1));
        }
        let result: serde_json::Value = serde_json::from_slice(&c.plugin().latest).unwrap();
        assert_eq!(result["furni"].as_array().unwrap().len(), 3);
        assert_eq!(
            result["wired"]["addons"].as_array().unwrap().len(),
            usize::from(!automatic)
        );
        assert!(c.plugin().status.contains(if automatic {
            "2 WIRED configurations skipped"
        } else {
            "1 WIRED configuration skipped"
        }));
        c.open(EasyBuild::PANEL)
            .tab("Presets")
            .click("nav_save")
            .click("Save whole room");
        c.open(EasyBuild::PANEL).click("Save");
        c.wait(Duration::from_secs(1));
        assert!(!c.plugin().job.as_ref().unwrap().always_skip);
    }
}

#[test]
fn window_controls_work_in_sdk_and_leave_room_cancels() {
    let mut c = Client::with(EasyBuild::default());
    c.when(|| Furniture.class_named("wf_xtra_or_eval"), None);
    c.when(|| Wired.can_edit(), true);
    c.when(
        || Furniture.all(),
        vec![item(601, "wf_xtra_or_eval", 9), item(202, "lamp", 6)],
    );
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL)
        .write("Preset name", "OR test")
        .click("Save");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    assert!(!c.happens(variables(true)).is_cancelled());
    c.wait(Duration::from_millis(400));
    assert!(c.did(|| Outgoing::Open.send(601)));
    assert!(!c.happens(addon(602)).is_cancelled());
    assert!(c.happens(addon(601)).is_cancelled());
    c.wait(Duration::from_secs(1));
    assert_eq!(c.plugin().last, "OR-test.json");
    let text = String::from_utf8(c.plugin().latest.clone()).unwrap();
    assert!(
        c.done()
            .iter()
            .any(|call| call.starts_with("Storage.write_bytes(\"OR-test.json\","))
    );
    c.open(EasyBuild::PANEL).click("Copy JSON");
    assert!(c.did(|| Clipboard.write(&text)));
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(1));
    c.happens(RoomLeft { id: 1 });
    assert!(c.plugin().job.is_none());
    assert!(!c.happens(addon(601)).is_cancelled());
}

#[test]
fn whole_room_ignores_an_unfinished_area_selection() {
    let mut c = builder(vec![item(1, "lamp", 1), item(2, "chair", 8)]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    c.click_tile((1, 1));
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    let result: serde_json::Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(result["furni"].as_array().unwrap().len(), 2);
    assert!(!c.click_tile((2, 8)).is_cancelled());
    assert!(!c.open(EasyBuild::PANEL).shows("Use just this tile"));
}

#[test]
fn no_editor_rights_means_no_requests() {
    let mut c = Client::with(EasyBuild::default());
    c.when(|| Furniture.class_named("wf_xtra_or_eval"), None);
    c.when(|| Wired.can_edit(), false);
    c.when(|| Furniture.all(), vec![item(1, "lamp", 3)]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(3));
    assert!(c.plugin().job.is_none() && c.plugin().snapshot.is_none());
    assert!(c.plugin().last.is_empty());
    assert!(Storage.names().is_empty());
    assert!(!c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
}

#[test]
fn malformed_variable_chunk_invalidates_the_entire_response() {
    let mut job = Export::new(1, table());
    let now = Duration::from_secs(8);
    job.step(now, |_| Some(0.0)).unwrap();
    assert_eq!(job.step(now, |_| None).unwrap(), Step::Variables);
    let kind = Incoming::WiredAllVariablesDiffs;
    job.receive(kind, &variables(false).body, now);
    job.receive(kind, &[1, 2], now);
    job.receive(kind, &variables(true).body, now);
    assert_eq!(job.step(now, |_| None).unwrap(), Step::Wait);
    let later = now + Duration::from_secs(4);
    assert_eq!(job.step(later, |_| None).unwrap(), Step::Variables);
    job.receive(kind, &variables(true).body, later);
    assert_eq!(job.step(later, |_| None).unwrap(), Step::Open(601));
}

#[test]
fn furniture_only_saves_without_network_and_keeps_old_files() {
    let mut c = Client::with(EasyBuild::default());
    c.when(|| Furniture.class_named("wf_xtra_or_eval"), None);
    c.when(|| Wired.can_edit(), true);
    c.when(|| Furniture.all(), vec![item(1, "lamp", 1)]);
    for expected in ["Test.json", "Test-2.json"] {
        c.open(EasyBuild::PANEL)
            .tab("Presets")
            .click("nav_save")
            .click("Save whole room");
        c.open(EasyBuild::PANEL)
            .write("Preset name", "Test")
            .click("Save");
        c.wait(Duration::from_secs(2));
        assert_eq!(c.plugin().last, expected);
        assert!(
            c.plugin()
                .status
                .starts_with(&format!("Saved {expected} (1 item)."))
        );
    }
    assert!(!c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    assert!(!c.did(|| Outgoing::Open.send(1)));
}

fn builder(items: Vec<Furni>) -> Client<EasyBuild> {
    let mut c = Client::with(EasyBuild::default());
    c.when(|| Furniture.class_named("wf_xtra_or_eval"), None);
    c.when(|| Wired.can_edit(), true);
    c.when(|| Furniture.all(), items);
    c
}

#[test]
fn settings_picks_do_not_choose_copy_corners_and_copy_can_ignore_filters() {
    let panel = EasyBuild::PANEL;
    let lamp = item(1, "lamp", 1);
    let mut c = builder(vec![lamp.clone(), item(2, "chair", 2)]);
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area")
        .click("Settings")
        .click("Pick to include");
    assert!(
        c.happens(Click::new(
            Target::Furni(lamp),
            Some((1, 8).into()),
            Held::default()
        ))
        .is_cancelled()
    );
    assert!(c.plugin().settings_picker.pick.is_some());
    c.open(panel).click("Done");
    assert!(c.plugin().settings_picker.pick.is_none());
    c.click_tile((1, 8));
    c.click_tile((2, 8));
    c.open(panel).click("Save selection");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    let json: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(json["furni"].as_array().unwrap().len(), 1);
    c.open(panel)
        .click("Settings")
        .toggle("Save")
        .click("Done")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    let json: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(json["furni"].as_array().unwrap().len(), 2);
    assert_eq!(c.plugin().class_filter.include, "lamp");
}

#[test]
fn shared_class_filter_applies_to_room_and_area_before_wired_setup() {
    let panel = EasyBuild::PANEL;
    let mut c = builder(vec![
        item(1, "lamp", 1),
        item(2, "chair", 2),
        item(3, "wf_xtra_or_eval", 3),
    ]);
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .click("Settings")
        .click("Edit names")
        .write("Include only", "LAMP, wf_*")
        .write("Exclude", "wf_xtra_*")
        .click("Done")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    let copied = |c: &Client<EasyBuild>| {
        let json: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
        assert_eq!(json["furni"].as_array().unwrap().len(), 1);
        assert_eq!(json["furni"][0]["className"], "lamp");
    };
    copied(&c);
    assert!(!c.did(|| Outgoing::Open.send(3)));
    crate::tests::save_area(&mut c, (1, 8), (3, 8));
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    assert!(c.plugin().last.is_empty());
    copied(&c);
    let previous = c.plugin().latest.clone();
    crate::tests::save_area(&mut c, (2, 8), (3, 8));
    assert!(c.plugin().save_request.is_none());
    assert!(!c.open(panel).shows("Save selection"));
    c.wait(Duration::from_secs(2));
    assert_eq!(c.plugin().latest, previous);
    assert!(c.plugin().snapshot.is_none() && c.plugin().job.is_none());
}

#[test]
fn advanced_rate_spaces_wired_reads_without_delaying_floor_scans() {
    let mut c = builder(vec![item(601, "wf_xtra_or_eval", 9)]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Settings")
        .click("Advanced")
        .slide("Step delay (ms)", 800)
        .click("Done")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    // Local indexing and the floor scan take two normal 200 ms ticks.
    c.wait(Duration::from_millis(1199));
    assert!(!c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    c.wait(Duration::from_millis(1));
    assert!(c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    c.happens(variables(true));
    c.wait(Duration::from_millis(799));
    assert!(!c.did(|| Outgoing::Open.send(601)));
    c.wait(Duration::from_millis(1));
    assert!(c.did(|| Outgoing::Open.send(601)));
}

#[test]
fn new_recolor_ui_copy_json_uses_live_color_without_packet_details() {
    let block = "bc_block_1_recolorable";
    let mut c = builder(vec![item(81, block, 1)]);
    c.room_is_mine();
    c.has_furni(block);
    c.when(
        || Furniture.color(FurniId::from(81)),
        Some(Color::rgb(146, 209, 61)),
    );
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    c.click_tile((1, 8));
    c.open(panel)
        .click("Use just this tile")
        .click("Save selection");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    assert!(c.open(panel).shows("No file saved"));
    c.open(panel).click("Copy JSON");
    let text = String::from_utf8(c.plugin().latest.clone()).unwrap();
    assert!(c.did(|| Clipboard.write(&text)));
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        value["recolorables"],
        serde_json::json!([
            {"furniId":1, "red":"146", "green":"209", "blue":"61"}
        ])
    );
}

#[test]
fn area_without_a_name_replaces_last_copy_but_never_creates_a_file() {
    let mut c = builder(vec![item(1, "lamp", 1), item(2, "chair", 2)]);
    c.room_is_mine();
    c.has_furni("lamp");
    c.has_furni("tile_stackmagic");
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL)
        .write("Preset name", "room-1")
        .click("Save");
    c.wait(Duration::from_secs(2));
    assert_eq!(c.plugin().last, "room-1.json");
    let whole = c.plugin().latest.clone();
    assert_eq!(Storage.read_bytes("room-1.json").unwrap(), whole);
    c.forget();
    c.open(panel).pick("Multi-select", "Area");
    c.click_tile((1, 8));
    c.open(panel)
        .click("Use just this tile")
        .click("Save selection");
    c.open(EasyBuild::PANEL)
        .write("Preset name", "   ")
        .click("Save");
    c.wait(Duration::from_secs(2));
    assert!(!c.done().iter().any(|s| s.contains("Storage.write_bytes")));
    assert!(c.plugin().last.is_empty());
    assert_eq!(Storage.names(), ["room-1.json"]);
    assert_eq!(Storage.read_bytes("room-1.json").unwrap(), whole);
    let text = String::from_utf8(c.plugin().latest.clone()).unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["furni"].as_array().unwrap().len(), 1);
    assert_eq!(value["furni"][0]["className"], "lamp");
    assert!(c.open(panel).shows("No file saved"));
    c.open(panel).click("Copy JSON");
    assert!(c.did(|| Clipboard.write(&text)));
    c.open(panel)
        .tab("Presets")
        .click("nav_library")
        .click("Last copy");
    // No BC response in this room. Allow time for inventory fallback.
    c.wait(Duration::from_secs(8));
    c.open(panel).click("Advanced information");
    assert!(c.open(panel).shows("1 tile, 1 item"));
    assert!(!c.done().iter().any(|s| s.contains("place_at")));
}

#[test]
fn named_areas_save_files_but_unnamed_copies_do_not() {
    let mut c = builder(vec![item(1, "lamp", 1)]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    c.click_tile((1, 8));
    c.click_tile((3, 8));
    c.open(EasyBuild::PANEL).click("Save selection");
    c.open(EasyBuild::PANEL)
        .write("Preset name", "Lamp group")
        .click("Save");
    c.wait(Duration::from_secs(2));
    assert_eq!(c.plugin().last, "Lamp-group.json");
    assert_eq!(
        Storage.read_bytes("Lamp-group.json").as_ref(),
        Some(&c.plugin().latest)
    );
    c.forget();
    crate::tests::save_area(&mut c, (1, 8), (1, 8));
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    assert!(c.plugin().last.is_empty());
    assert!(!c.plugin().latest.is_empty());
    assert!(!c.done().iter().any(|s| s.contains("Storage.write_bytes")));
    assert_eq!(Storage.names(), ["Lamp-group.json"]);
}

#[test]
fn picker_includes_corners_and_stacks_and_only_captures_two_clicks() {
    let mut far = item(905, "lamp", 9);
    far.tile = Some((9, 9).into());
    let mut c = builder(vec![
        item(601, "wf_xtra_or_eval", 9),
        item(202, "lamp", 6),
        item(602, "wf_xtra_or_eval", 10),
        item(204, "chair", 9),
        far,
    ]);
    assert!(!c.click_tile((0, 0)).is_cancelled());
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    assert!(
        !c.happens(Click::new(Target::Window, None, Held::default()))
            .is_cancelled()
    );
    assert!(c.click_tile((9, 8)).is_cancelled());
    assert!(c.click_tile((6, 7)).is_cancelled());
    assert!(!c.click_tile((3, 4)).is_cancelled());
    let picked = Area::between((6, 7).into(), (9, 8).into());
    assert!(c.open(EasyBuild::PANEL).shows(&picked.label()));
    c.open(EasyBuild::PANEL).click("Save selection");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(1));
    assert!(c.plugin().job.is_some());
    assert!(!c.happens(variables(true)).is_cancelled());
    c.wait(Duration::from_millis(400));
    assert!(c.did(|| Outgoing::Open.send(601)));
    assert!(!c.did(|| Outgoing::Open.send(602)));
    assert!(c.happens(addon(601)).is_cancelled());
    c.wait(Duration::from_secs(1));
    let v: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(v["furni"].as_array().unwrap().len(), 3);
    assert_eq!(v["furni"][0]["location"], json!({"x":0,"y":1,"z":2.5}));
    assert_eq!(v["wired"]["addons"][0]["items"], json!([1]));
}

#[test]
fn single_tile_uses_furni_anchor_and_skips_adjacent_stack() {
    let lamp = item(5, "lamp", 8);
    let mut c = builder(vec![lamp.clone(), item(6, "chair", 8), item(7, "lamp", 9)]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    assert!(
        c.happens(Click::new(
            Target::Furni(lamp),
            Some((9, 8).into()),
            Held::default()
        ))
        .is_cancelled()
    );
    c.open(EasyBuild::PANEL)
        .click("Use just this tile")
        .click("Save selection");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    let v: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(v["furni"].as_array().unwrap().len(), 2);
    assert_eq!(v["furni"][1]["className"], "chair");
    assert!(!c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
}

#[test]
fn area_selection_preserves_blank_margin_and_ignores_outside_additions() {
    let mut c = builder(vec![item(10, "lamp", 6), item(12, "lamp", 9)]);
    crate::tests::save_area(&mut c, (8, 9), (4, 3));
    c.open(EasyBuild::PANEL).click("Save");
    c.happens(FurniAdded {
        furni: item(15, "chair", 10),
    });
    c.wait(Duration::from_secs(2));
    let v: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(v["furni"].as_array().unwrap().len(), 1);
    assert_eq!(v["furni"][0]["location"], json!({"x":2,"y":5,"z":2.5}));
    crate::tests::save_area(&mut c, (4, 3), (8, 9));
    c.open(EasyBuild::PANEL).click("Save");
    c.happens(FurniRemoved {
        furni: item(10, "lamp", 6),
    });
    assert!(c.plugin().snapshot.is_none());
}

#[test]
fn invalid_or_empty_selection_cannot_start_a_full_room_export() {
    let mut c = builder(vec![item(10, "lamp", 6)]);
    let info = Room.info().unwrap();
    for tile in [(-1, 0), (12, 12)] {
        assert!(
            Area::between((0, 0).into(), tile.into())
                .validate(&info)
                .is_err()
        );
    }
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    c.click_tile((1, 1));
    c.click_tile((1, 2));
    assert!(!c.open(EasyBuild::PANEL).shows("Save selection"));
    assert!(c.plugin().save_request.is_none());
    assert!(c.plugin().snapshot.is_none() && c.plugin().job.is_none());
    assert!(c.plugin().latest.is_empty());
}

#[test]
fn escaping_reselecting_and_leaving_clear_the_picker() {
    let mut c = builder(vec![item(1, "lamp", 1)]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    assert!(c.click_tile((2, 2)).is_cancelled());
    c.press(Key::Escape);
    assert!(!c.click_tile((3, 4)).is_cancelled());
    c.open(EasyBuild::PANEL).pick("Multi-select", "Area");
    assert!(c.click_tile((2, 2)).is_cancelled());
    assert!(c.click_tile((4, 5)).is_cancelled());
    assert!(!c.click_tile((1, 1)).is_cancelled());
    c.open(EasyBuild::PANEL).pick("Multi-select", "Area");
    assert!(
        c.open(EasyBuild::PANEL)
            .shows("Click the first corner of the area.")
    );
    c.happens(RoomLeft { id: 1 });
    assert!(!c.open(EasyBuild::PANEL).shows("Save selection"));
    assert!(!c.click_tile((3, 4)).is_cancelled());
}

#[test]
fn area_remaps_both_lists_and_snapshot_targets_from_the_same_origin() {
    let a = Area::between((9, 9).into(), (3, 7).into());
    let items = vec![
        item(901, "lamp", 2),
        item(202, "lamp", 6),
        item(500, "wf_act_match_to_sshot", 9),
    ];
    let mut index = Index::new(items, Some(a)).unwrap();
    assert!(index.process(&Details::default()).unwrap());
    let mut job = Export::new(1, index.layout);
    let mut scanned = vec![];
    job.step(Duration::ZERO, |t| {
        scanned.push(t);
        Some(if t == a.min { 1.0 } else { 2.0 })
    })
    .unwrap();
    assert_eq!(scanned.len(), 21);
    assert!(scanned.iter().all(|t| a.contains(*t)));
    job.layout
        .add(Definition {
            id: 500,
            items: vec![901, 202],
            second_items: vec![202, 901],
            config: "901,1,0,2,8,200;202,2,4,6,9,250;".into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(job.layout.omitted_links, 2);
    assert_eq!(job.layout.omitted_bindings, 1);
    let v: Value = serde_json::from_slice(&job.layout.encode().unwrap()).unwrap();
    let row = &v["wired"]["effects"][0];
    assert_eq!(row["items"], json!([1]));
    assert_eq!(row["secondItems"], json!([1]));
    assert_eq!(
        v["bindings"],
        json!([{"furniId":1,"wiredId":2,"state":"2","rotation":4,"altitude":150,"location":{"x":3,"y":2}}])
    );
    assert_eq!(v["furni"][0]["location"], json!({"x":3,"y":1,"z":1.5}));
}

#[test]
fn overlay_is_bounded_even_for_large_rooms() {
    for side in [0, 1, 19, 20, 99, 1023] {
        let mut overlay = Overlay::default();
        Area::between((0, 0).into(), (side, side).into()).draw(&mut overlay);
        let count = overlay.into_marks().len();
        assert!((1..=498).contains(&count));
    }
}

#[test]
fn no_rights_are_needed_for_an_area_or_filter_that_excludes_wired() {
    let mut c = builder(vec![item(601, "wf_xtra_or_eval", 9), item(202, "lamp", 6)]);
    let panel = EasyBuild::PANEL;
    c.when(|| Wired.can_edit(), false);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    c.click_tile((5, 7));
    c.click_tile((7, 9));
    c.open(panel).click("Save selection");
    c.open(EasyBuild::PANEL)
        .write("Preset name", "Corner")
        .click("Save");
    c.wait(Duration::from_secs(2));
    assert_eq!(c.plugin().last, "Corner.json");
    let v: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(v["furni"][0]["location"], json!({"x":1,"y":1,"z":2.5}));
    c.open(panel)
        .click("Settings")
        .click("Edit names")
        .write("Exclude", "wf_*")
        .click("Done")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    assert!(c.plugin().last.is_empty());
    assert!(!c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    assert!(!c.did(|| Outgoing::Open.send(601)));
}

#[test]
fn restricted_whole_room_and_area_save_only_the_chosen_physical_furniture() {
    for room in [true, false] {
        for keep in [true, false] {
            let panel = EasyBuild::PANEL;
            let mut c = builder(vec![
                item(601, "wf_xtra_or_eval", 3),
                item(202, "lamp", 6),
                item(91, "wf_act_change_var_val", 7),
                item(92, "wf_var_user", 8),
                item(93, "wf_cnd_match_snapshot", 9),
                item(94, "wf_slc_furni_picks", 10),
                item(95, "wf_trg_says_something", 11),
                item(96, "chair", 11),
                item(97, "wf_storage_furni1", 10),
                item(98, "wf_label", 9),
                item(99, "wf_contract_trade", 8),
            ]);
            c.when(|| Wired.can_edit(), false);
            if room {
                c.open(panel)
                    .tab("Presets")
                    .click("nav_save")
                    .click("Save whole room");
                c.open(EasyBuild::PANEL)
                    .write("Preset name", "Mixed")
                    .click("Save");
            } else {
                crate::tests::save_area(&mut c, (1, 7), (11, 9));
                c.open(EasyBuild::PANEL).click("Save");
            }
            c.wait(Duration::from_secs(3));
            assert!(c.is_open(panel));
            assert!(c.open(panel).shows("WIRED inspection required"));
            assert!(c.plugin().latest.is_empty() && Storage.names().is_empty());
            c.open(panel).click(if keep {
                "Save anyway"
            } else {
                "Don't save WIREDs"
            });
            c.wait(Duration::from_secs(2));
            assert!(!c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
            assert!(!c.did(|| Outgoing::Open.send(601)));
            assert_eq!(c.plugin().last, if room { "Mixed.json" } else { "" });
            assert_eq!(Storage.names().len(), usize::from(room));
            let v: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
            assert_eq!(v["wired"], json!(preset::WiredRows::default()));
            assert_eq!(v["bindings"], json!([]));
            let furni = v["furni"].as_array().unwrap();
            assert_eq!(furni.len(), if keep { 11 } else { 2 });
            if keep {
                assert_eq!(furni[0]["className"], "wf_xtra_or_eval");
                assert_eq!(furni[0]["rotation"], 4);
                assert_eq!(
                    furni[0]["location"],
                    if room {
                        json!({"x":0,"y":0,"z":2.5})
                    } else {
                        json!({"x":2,"y":1,"z":2.5})
                    }
                );
                assert!(c.plugin().status.contains("6 WIRED configurations skipped"));
            } else {
                assert_eq!(furni[0]["className"], "lamp");
                assert_eq!(furni[0]["location"]["x"], if room { 0 } else { 5 });
                assert_eq!(furni[1]["className"], "chair");
                assert_eq!(furni[1]["id"], 2);
                assert!(c.plugin().status.contains("Left out 9 WIRED items"));
            }
            let p: preset::Preset = serde_json::from_slice(&c.plugin().latest).unwrap();
            plan::build(&p).unwrap();
        }
    }
}

#[test]
fn wired_only_disables_empty_save_and_cancel_or_room_exit_preserves_previous_copy() {
    let panel = EasyBuild::PANEL;
    let mut c = builder(vec![item(601, "wf_xtra_or_eval", 9), item(202, "lamp", 6)]);
    c.when(|| Wired.can_edit(), false);
    crate::tests::save_area(&mut c, (6, 8), (6, 8));
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(2));
    let before = c.plugin().latest.clone();
    assert!(!before.is_empty());
    for leave in [false, true] {
        crate::tests::save_area(&mut c, (9, 8), (9, 8));
        c.open(EasyBuild::PANEL).click("Save");
        c.wait(Duration::from_secs(1));
        assert!(!c.open(panel).is_enabled("Don't save WIREDs"));
        assert!(c.open(panel).is_enabled("Save anyway"));
        if leave {
            c.happens(RoomLeft { id: 1 });
        } else {
            c.open(panel).click("Cancel");
        }
        assert!(c.plugin().job.is_none());
        assert_eq!(c.plugin().latest, before);
        assert!(Storage.names().is_empty());
    }
}

#[test]
fn losing_edit_rights_discards_saved_settings_and_ignores_late_replies() {
    let mut c = builder(vec![
        item(601, "wf_xtra_or_eval", 9),
        item(602, "wf_xtra_or_eval", 10),
        item(202, "lamp", 6),
    ]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    c.wait(Duration::from_secs(1));
    c.happens(variables(true));
    c.wait(Duration::from_millis(400));
    assert!(c.happens(addon(601)).is_cancelled());
    c.wait(Duration::from_millis(400));
    assert!(c.did(|| Outgoing::Open.send(602)));
    c.when(|| Wired.can_edit(), false);
    c.wait(Duration::from_millis(400));
    assert!(!c.happens(addon(602)).is_cancelled());
    c.open(EasyBuild::PANEL).click("Save anyway");
    c.wait(Duration::from_secs(2));
    let v: Value = serde_json::from_slice(&c.plugin().latest).unwrap();
    assert_eq!(v["wired"], json!(preset::WiredRows::default()));
    assert_eq!(v["furni"].as_array().unwrap().len(), 3);
    assert!(c.plugin().status.contains("2 WIRED configurations skipped"));
}

#[test]
fn removing_boxes_reindexes_appearance_rows_and_rechecks_floor_base() {
    let mut details = Details::default();
    for (id, values) in [
        (7, vec![("imageUrl", "image")]),
        (9, vec![("r", "8"), ("g", "2"), ("b", "4")]),
    ] {
        details.insert(
            id,
            crate::details::Detail {
                id,
                usage_policy: 1,
                values: values
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
            },
        );
    }
    let layout = Layout::new(
        vec![
            item(6, "wf_var_user", 2),
            item(7, "ads_background", 3),
            item(8, "wf_xtra_or_eval", 4),
            item(9, "lamp_recolorable", 5),
        ],
        &details,
    )
    .unwrap();
    let mut job = Export::new(1, layout);
    let now = Duration::from_secs(1);
    job.step(now, |_| Some(1.)).unwrap();
    job.ask_about_wired();
    job.without_settings(false);
    job.step(now, |t| {
        assert!(t.x >= 3);
        Some(2.)
    })
    .unwrap();
    assert_eq!(job.step(now, |_| None).unwrap(), Step::Save);
    let v: Value = serde_json::from_slice(&job.layout.encode().unwrap()).unwrap();
    assert_eq!(v["adsBackgrounds"][0]["furniId"], 1);
    assert_eq!(v["recolorables"][0]["furniId"], 2);
    assert_eq!(v["furni"][1]["location"], json!({"x":2,"y":0,"z":0.5}));
}

#[test]
fn copy_tracker_ui_shows_the_remaining_filtered_items_and_cancel() {
    let items = (1..=390).map(|id| item(id, "lamp", 6)).collect();
    let mut index = Index::new(items, None).unwrap();
    assert!(!index.process(&Details::default()).unwrap());
    let mut c = Client::with(EasyBuild {
        snapshot: Some((1, Snapshot::Indexing(Box::new(index)))),
        ..Default::default()
    });
    let panel = EasyBuild::PANEL;
    let story = c.open(panel).story();
    assert!(
        story.contains("Furniture") && story.contains("384 / 390") && story.contains("6 left"),
        "{story}"
    );
    c.open(panel).click("Cancel copy");
    assert!(c.plugin().snapshot.is_none());
}

#[test]
fn copy_tracker_ui_switches_from_floor_to_wired_counts() {
    let mut job = Export::new(1, table());
    let now = Duration::ZERO;
    job.step(now, |_| Some(2.)).unwrap();
    let mut c = Client::with(EasyBuild {
        job: Some(job),
        ..Default::default()
    });
    let view = c.open(EasyBuild::PANEL).story();
    assert!(
        view.contains("WIRED")
            && view.contains("1 left")
            && view.contains("Reading room variables"),
        "{view}"
    );
}

#[test]
fn copy_tracker_ui_omits_empty_wired_progress() {
    let layout = Layout::new(vec![item(1, "lamp", 6)], &Details::default()).unwrap();
    let mut job = Export::new(1, layout);
    job.step(Duration::ZERO, |_| Some(0.)).unwrap();
    let mut c = Client::with(EasyBuild {
        job: Some(job),
        ..Default::default()
    });
    let view = c.open(EasyBuild::PANEL).story();
    assert!(
        view.contains("Finishing copy") && !view.contains("0 / 0"),
        "{view}"
    );
}

#[test]
fn idle_has_no_wakeups_and_saves_can_wake_repeatedly() {
    let f = item(11, "lamp", 1);
    let mut c = builder(vec![f.clone()]);
    for pass in 0..3 {
        assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
        let last = c.plugin().last_advance;
        c.wait(Duration::from_secs(120));
        c.happens(FurniChanged { furni: f.clone() });
        c.happens(FurniMoved {
            furni: f.clone(),
            from: f.tile,
        });
        assert_eq!(last, c.plugin().last_advance);
        c.command(":ezbuilder");
        c.open(EasyBuild::PANEL).tab("Presets").click("nav_save");
        assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
        if pass == 1 {
            c.open(EasyBuild::PANEL).click("Save whole room");
        } else {
            c.open(EasyBuild::PANEL)
                .tab("Presets")
                .click("nav_save")
                .click("Save whole room");
        }
        assert!(c.plugin().timer.is_stopped());
        c.open(EasyBuild::PANEL).click("Save");
        assert!(c.plugin().timer.is_running());
        c.close(EasyBuild::PANEL);
        c.wait(Duration::from_secs(4));
        assert!(!c.plugin().latest.is_empty() && c.plugin().job.is_none());
        assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
    }
}

#[test]
fn pickers_expire_without_job_polling_and_abort_cancels_both_timers() {
    let mut c = builder(vec![item(1, "lamp", 1)]);
    c.room_is_mine();
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_running());
    c.close(EasyBuild::PANEL);
    c.wait(Duration::from_secs(3));
    assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
    assert!(!c.click_tile((1, 8)).is_cancelled());
    c.open(EasyBuild::PANEL)
        .tab("Build tools")
        .click("nav_move")
        .click("Quick move");
    assert!(c.plugin().expiry.is_running());
    c.command(":abort");
    assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).click("Save");
    assert!(c.plugin().timer.is_running());
    c.command(":abort");
    c.wait(Duration::from_secs(3));
    assert!(c.plugin().latest.is_empty());
    assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
}

#[test]
fn preset_name_prompt_can_cancel_or_keep_a_whole_room_temporary() {
    let mut c = builder(vec![item(1, "lamp", 1)]);
    let name = EasyBuild::PANEL;
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    assert!(c.open(name).shows("Save preset"));
    assert!(!c.did(|| Outgoing::GetRoomEntryTile.send(())));
    c.open(name).write("Preset name", "First").click("Save");
    c.wait(Duration::from_secs(2));
    assert!(c.plugin().save_request.is_none());
    let old = c.plugin().latest.clone();
    assert_eq!(Storage.read_bytes("First.json").unwrap(), old);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    assert!(c.open(name).shows("Save preset"));
    assert_eq!(c.open(name).value("Preset name"), "");
    c.open(name)
        .write("Preset name", "Never save")
        .click("Cancel");
    c.wait(Duration::from_secs(2));
    assert!(c.plugin().save_request.is_none());
    assert_eq!(c.plugin().latest, old);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(name).write("Preset name", "   ").click("Save");
    c.wait(Duration::from_secs(2));
    assert!(c.plugin().last.is_empty());
    assert!(!c.plugin().latest.is_empty());
    assert_eq!(Storage.names(), ["First.json"]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.happens(RoomLeft { id: 1 });
    assert!(c.plugin().save_request.is_none());
}

#[test]
fn reopening_with_an_alias_preserves_the_name_until_escape() {
    let mut c = builder(vec![item(1, "lamp", 1)]);
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(panel).write("Preset name", "Draft");
    c.command(":ez");
    assert!(!c.is_open(panel));
    c.command(":easybuilder");
    assert_eq!(c.open(panel).value("Preset name"), "Draft");
    c.press(Key::Escape);
    assert!(c.open(panel).shows("Save whole room"));
    assert!(c.plugin().save_request.is_none() && Storage.names().is_empty());
}

#[test]
fn changing_the_selection_during_naming_requires_review() {
    let mut c = builder(vec![item(1, "lamp", 1), item(2, "chair", 2)]);
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    c.click_tile((1, 8));
    c.click_tile((2, 8));
    c.open(panel).click("Save selection");
    assert!(c.open(EasyBuild::PANEL).shows("Preset name"));
    c.wait(Duration::from_secs(8));
    c.open(EasyBuild::SELECTED_ITEMS)
        .click_slot(1)
        .click("Deselect");
    c.open(EasyBuild::PANEL)
        .write("Preset name", "Changed")
        .click("Save");
    assert!(c.plugin().snapshot.is_none() && Storage.names().is_empty());
    assert!(c.plugin().status.contains("selection changed"));
}

#[test]
fn abort_clears_the_name_prompt_and_preserves_saved_files() {
    let mut c = builder(vec![item(1, "lamp", 1)]);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_save")
        .click("Save whole room");
    c.open(EasyBuild::PANEL).write("Preset name", "Abandoned");
    c.command(":abort");
    assert!(!c.open(EasyBuild::PANEL).shows("Preset name"));
    assert!(c.plugin().save_request.is_none());
    c.wait(Duration::from_secs(5));
    assert!(Storage.names().is_empty() && c.plugin().latest.is_empty());
}

pub(crate) fn save_area(c: &mut Client<EasyBuild>, a: (i32, i32), b: (i32, i32)) {
    let panel = EasyBuild::PANEL;
    c.command(":abort");
    c.open(panel)
        .tab("Presets")
        .click("nav_save")
        .pick("Multi-select", "Area");
    c.click_tile(a);
    c.click_tile(b);
    if c.open(panel).shows("Use just this tile") {
        c.open(panel).click("Use just this tile");
    }
    if c.open(panel).shows("Save selection") {
        c.open(panel).click("Save selection");
    }
}
