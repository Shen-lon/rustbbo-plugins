use super::*;
#[path = "adaptive_tests.rs"]
mod adaptive_tests;
#[path = "import_tests_153.rs"]
mod room_features;
use plugins::api::Scenery;
use plugins::overlay::Drawing;
use plugins::testing::Client;
use serde_json::{Value, json};

#[path = "partial_tests.rs"]
mod partial_tests;
#[path = "placement_recovery_tests.rs"]
mod placement_recovery_tests;
#[path = "repeat_tests.rs"]
mod repeat_tests;
#[path = "trigger_tests.rs"]
mod trigger_tests;

pub(crate) fn room(json: Value, classes: &[&str]) -> Client<EasyBuild> {
    // Most fixtures exercise placement without a helper. The default spare
    // and existing-tile paths have separate end-to-end cases.
    let mut c = Client::with(EasyBuild {
        // These fixtures supply furniture from inventory.
        source: "Inventory only".into(),
        stacking: supply::NATURAL.into(),
        // These rooms only supply the small helper. Defaults are tested separately.
        stack_size: "1 × 1".into(),
        ..Default::default()
    });
    c.room_is_mine();
    c.when(|| Hotel.text("invalid_furni_source_count"), None);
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
    for code in
        classes
            .iter()
            .copied()
            .chain(["lamp", "chair", "poster", crate::staging::CONDITION])
    {
        c.when(|| Furniture.class_named(code), None);
    }
    mock_preview(&mut c, &json, (3, 4), 0.0);
    c.when(|| Clipboard.read(), Some(json.to_string()));
    c.when(
        || Inventory.furni(),
        classes
            .iter()
            .enumerate()
            .map(|(i, name)| owned(-(i as i32) - 1, name))
            .collect(),
    );
    c
}

pub(crate) fn owned(id: i32, code: &str) -> OwnedFurni {
    OwnedFurni {
        id,
        class: FurniClass {
            code: code.into(),
            width: 1,
            length: 1,
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(crate) fn placed(c: &mut Client<EasyBuild>, owned: OwnedFurni, id: i32, tile: (i32, i32)) {
    let f = Furni {
        id: id.into(),
        tile: Some(tile.into()),
        owner_id: 42,
        class: owned.class.clone(),
        ..Default::default()
    };
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.happens(FurniAdded { furni: f });
    c.happens(FurniGone { furni: owned });
}

fn lamp() -> Value {
    json!({"furni":[{"id":1,"className":"lamp","rotation":0,"location":{"x":0,"y":0,"z":0}}]})
}

fn load(c: &mut Client<EasyBuild>) {
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_library")
        .click("From clipboard");
    c.wait(Duration::from_secs(3));
}

// The SDK mock treats show() as a question. Give the expected initial ghost
// an ID, then check changes and removals against that exact ID.
fn given_lamp(
    c: &mut Client<EasyBuild>,
    id: u32,
    tile: (i32, i32),
    dir: Direction,
    state: i32,
    z: f32,
) -> Ghost {
    let ghost = Ghost::new("lamp", tile)
        .direction(dir)
        .state(state)
        .height(z);
    c.when(|| ghost.clone().paint(cyan(78)).show(), GhostId(id));
    ghost
}

pub(crate) fn mock_preview(c: &mut Client<EasyBuild>, json: &Value, origin: (i32, i32), base: f32) {
    let Ok(items) = serde_json::from_value::<Vec<preset::Place>>(json["furni"].clone()) else {
        return;
    };
    for item in &items {
        c.when(|| Furniture.class_named(&item.class_name), None);
    }
    if !crate::preview::use_ghosts(&items, Default::default()) {
        return;
    }
    for (i, item) in items.iter().enumerate() {
        let Some(&direction) = Direction::ALL.get(item.rotation as usize) else {
            continue;
        };
        let tile = (origin.0 + item.location.x, origin.1 + item.location.y);
        let ghost = Ghost::new(&item.class_name, tile)
            .direction(direction)
            .state(item.preview_state())
            .height(base + item.location.z)
            .paint(cyan(78));
        c.when(|| ghost.show(), GhostId(1000 + i as u32));
    }
}

fn changes(c: &Client<EasyBuild>) -> usize {
    c.done()
        .iter()
        .filter(|v| v.contains("Scenery.change_ghost("))
        .count()
}

fn removals(c: &Client<EasyBuild>) -> usize {
    assert!(!c.did(|| Scenery.remove_ghosts()));
    c.done()
        .iter()
        .filter(|v| v.contains("Scenery.remove_ghost("))
        .count()
}

fn cyan(percent: u8) -> Paint {
    Paint::new()
        .opacity(percent)
        .outline(Color::rgb(73, 226, 243))
}

fn changed(c: &Client<EasyBuild>, id: u32, ghost: &Ghost, paint: Paint) -> bool {
    c.did(|| GhostId(id).change(&ghost.clone().paint(paint)))
}

fn no_live_changes(c: &Client<EasyBuild>) {
    preview_only(c, 0);
}

fn preview_only(c: &Client<EasyBuild>, expected_queries: usize) {
    assert_eq!(
        c.done()
            .iter()
            .filter(|v| v.contains("Packets.send"))
            .count(),
        expected_queries
    );
    assert!(!c.done().iter().any(|v| v.contains("place_at")
        || v.contains("Chat.say")
        || v.contains("Furniture.move_to")));
}

#[test]
fn g_preset_json_from_clipboard_opens_a_preview_without_placing() {
    let preset = json!({
        "furni": [{"id":1, "name":"lamp[0]", "className":"lamp", "rotation":0,
            "location":{"x":0,"y":0,"z":0.0}}],
        "wired":{"effects":[],"conditions":[],"triggers":[],"selectors":[],
            "addons":[],"variables":[],"variables_map":{}},
        "bindings":[]
    });
    let mut c = room(preset, &["lamp"]);
    assert!(c.plugin().importing.is_none());
    load(&mut c);
    assert!(c.plugin().importing.is_some());
    assert!(c.open(EasyBuild::PANEL).shows("Paste preview"));
    no_live_changes(&c);
}

#[test]
fn rate_setting_is_hidden_resettable_and_preserves_the_original_default() {
    let panel = EasyBuild::PANEL;
    let mut c = room(lamp(), &["lamp"]);
    assert_eq!(c.plugin().step_ms, 200);
    let main = c.open(panel).click("Settings").story();
    assert!(main.contains("Advanced") && !main.contains("Step delay"));
    let page = c.open(panel).click("Advanced").story();
    assert!(
        page.contains("know what you're doing") && page.contains("Step delay"),
        "{page}"
    );
    c.open(panel).slide("Step delay (ms)", 600).click("Done");
    assert_eq!(c.plugin().step_ms, 600);
    assert!(
        !c.open(panel)
            .click("Settings")
            .story()
            .contains("Step delay")
    );
    c.open(panel)
        .click("Advanced")
        .click("Reset to default")
        .click("Back to settings");
    assert_eq!(c.plugin().step_ms, 200);
    assert!(c.open(panel).shows("Furniture source"));
}

#[test]
fn large_inventory_binds_each_copy_only_after_the_previous_receipt() {
    let save = json!({"furni":[
        {"id":1,"className":"lamp","location":{"x":0,"y":0}},
        {"id":2,"className":"lamp","location":{"x":1,"y":0}}
    ]});
    let mut c = room(save, &[]);
    let first = owned(-21, "lamp");
    let second = owned(-55, "lamp");
    c.when(
        || Inventory.kinds(),
        vec![
            OwnedKind {
                class: first.class.clone(),
                count: 2,
            },
            OwnedKind {
                class: owned(-22, "other").class,
                count: 18000,
            },
        ],
    );
    c.when(|| Inventory.find("lamp"), Some(first.clone()));
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.open(EasyBuild::PANEL).click("Paste here");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(first.id, (3, 4))));
    c.when(|| Inventory.find("lamp"), Some(second.clone()));
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| Inventory.place_at(second.id, (4, 4))));
    placed(&mut c, first, 171, (3, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(second.id, (4, 4))));
    placed(&mut c, second, 172, (4, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.open(EasyBuild::PANEL).story().contains("2 placed"));
}

#[test]
fn grouped_stock_protects_forced_quantities_and_reserves_a_real_spare() {
    use crate::supply::{Options, Source, Stock, Supply};
    let mut c = room(lamp(), &[]);
    let lamp = owned(-21, "lamp");
    let tile = owned(-25, "tile_stackmagic");
    let p: preset::Preset = serde_json::from_value(json!({"furni":[
        {"id":1,"className":"lamp","location":{"x":0,"y":0}},
        {"id":2,"className":"lamp","location":{"x":1,"y":0}}
    ]}))
    .unwrap();
    c.when(
        || Inventory.kinds(),
        vec![
            OwnedKind {
                class: tile.class.clone(),
                count: 1,
            },
            OwnedKind {
                class: lamp.class.clone(),
                count: 1,
            },
            OwnedKind {
                class: owned(-22, "other").class,
                count: 18000,
            },
        ],
    );
    c.when(|| Inventory.find("tile_stackmagic"), Some(tile.clone()));
    let options = Options::from_settings("Prefer Builders' Club", "Drop a spare", "1 × 1");
    let mut stock = Stock::count(&p, options);
    stock.forced.insert("lamp".into());
    assert!(
        stock
            .inventory(Source::PreferClub, Duration::ZERO, Duration::ZERO)
            .unwrap()
            .unwrap()
            .is_empty()
    );
    let club = crate::club::Club::default();
    assert!(stock.allocate(&p, options, &club).unwrap().forced_missing);
    c.when(|| Inventory.count("lamp"), 2);
    assert!(stock.recount(&lamp));
    assert!(stock.recount(&lamp));
    let cart = stock.allocate(&p, options, &club).unwrap();
    assert_eq!(cart.own_count, 3);
    assert_eq!(stock.tools(&cart).get(&tile.id), Some(&tile));
    assert!(matches!(cart.spare,Some(Supply::Owned(ref f)) if f.id == tile.id));
    c.when(|| Inventory.find("lamp"), Some(owned(-91, "wrong_type")));
    assert!(
        cart.items[0]
            .start(&p.furni[0], (3, 4).into(), 0., None)
            .is_err()
    );
}

#[test]
fn paste_progress_shows_the_hotel_name_and_eta_without_ids_and_respects_the_rate() {
    let panel = EasyBuild::PANEL;
    for delay in [100, 200, 800] {
        let mut c = room(lamp(), &["lamp"]);
        c.open(panel)
            .click("Settings")
            .click("Advanced")
            .slide("Step delay (ms)", delay)
            .click("Done");
        load(&mut c);
        c.click_tile((3, 4));
        c.wait(Duration::from_secs(1));
        c.open(panel).click("Paste here");
        c.when(
            || Furniture.class_named("lamp"),
            Some(FurniClass {
                code: "lamp".into(),
                name: "Lámpara".into(),
                ..Default::default()
            }),
        );
        let progress = c.open(panel).story();
        assert!(
            progress.contains("Stop pasting") && progress.contains("Progress"),
            "{progress}"
        );
        assert!(
            progress.contains("Lámpara")
                && progress.contains("ETA --:--")
                && !progress.contains("room ID")
                && !progress.contains("Clipboard"),
            "{progress}"
        );
        c.wait(Duration::from_millis(delay as u64 - 1));
        assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
        c.wait(Duration::from_millis(1));
        assert!(c.did(|| Inventory.place_at(-1, (3, 4))), "delay {delay}");
        c.wait(Duration::from_secs(1));
        let pending = c.open(panel).story();
        assert!(
            pending.contains("Lámpara") && !pending.contains("room ID"),
            "{pending}"
        );
        assert_eq!(
            c.done().iter().filter(|s| s.contains("place_at")).count(),
            1
        );
    }
}

#[test]
fn pinned_ghost_style_controls_refresh_labels_and_do_not_recreate_furniture() {
    let mut c = room(lamp(), &["lamp"]);
    c.when(|| Pointer.tile(), Some((3, 4).into()));
    c.when(|| Room.floor_height((3, 4)), Some(2.5));
    let g501 = given_lamp(&mut c, 501, (3, 4), Direction::North, 0, 2.5);
    load(&mut c);
    assert!(c.click_tile((3, 4)).is_cancelled());
    c.wait(Duration::from_secs(1));
    given_lamp(&mut c, 502, (3, 4), Direction::North, 0, 2.5);
    c.open(EasyBuild::PANEL)
        .click("Preview options")
        .toggle("Show heights");
    assert!(c.draws("2.5"));
    c.forget();
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .toggle("Show ghosts");
    c.wait(Duration::from_secs(1));
    assert!(changed(&c, 501, &g501, Paint::new().hide()));
    assert!(!c.draws("2.5"));
    assert!(c.draws("Start (3, 4)"));
    c.open(EasyBuild::PANEL).toggle("Show ghosts");
    assert!(changed(&c, 501, &g501, cyan(78)));
    assert!(c.draws("2.5"));
    c.open(EasyBuild::PANEL).slide("Opacity (%)", 35);
    assert!(changed(&c, 501, &g501, cyan(35)));
    c.open(EasyBuild::PANEL).slide("Opacity (%)", 0);
    assert!(!c.draws("2.5"));
    c.open(EasyBuild::PANEL)
        .toggle("Cyan highlight")
        .slide("Opacity (%)", 65);
    assert!(changed(&c, 501, &g501, Paint::new().opacity(65)));
    assert!(c.draws("2.5"));
    c.open(EasyBuild::PANEL)
        .toggle("Cyan highlight")
        .slide("Opacity (%)", 78);
    assert!(changed(&c, 501, &g501, cyan(78)));
    c.wait(Duration::from_secs(2));
    // Both the highlight toggle and opacity slider repaint immediately.
    assert_eq!(changes(&c), 8);
    assert_eq!(removals(&c), 0);
    assert!(!changed(&c, 502, &g501, cyan(78)));
    no_live_changes(&c);
}

#[test]
fn hovering_another_floor_updates_the_same_ids_and_preserves_layer_offsets() {
    let mut c = room(
        json!({"furni":[
            {"id":1,"className":"lamp","location":{"x":0,"y":0,"z":0}},
            {"id":2,"className":"lamp","location":{"x":0,"y":0,"z":1}}
        ]}),
        &["lamp", "lamp"],
    );
    c.when(|| Pointer.tile(), Some((3, 4).into()));
    load(&mut c);
    assert!(c.draws("Start (3, 4)"));
    c.forget();
    c.when(|| Pointer.tile(), Some((4, 4).into()));
    c.when(|| Room.floor_height((4, 4)), Some(2.5));
    c.wait(Duration::from_secs(2));
    assert!(c.draws("Start (4, 4)"));
    for (id, z) in [(1000, 2.5), (1001, 3.5)] {
        let expected = Ghost::new("lamp", (4, 4))
            .direction(Direction::North)
            .height(z);
        assert!(changed(&c, id, &expected, cyan(78)));
    }
    assert_eq!(changes(&c), 2);
    assert_eq!(removals(&c), 0);
    no_live_changes(&c);
}

#[test]
fn wired_inspect_can_be_switched_off_in_settings_during_a_preview() {
    let panel = EasyBuild::PANEL;
    let mut c = room(lamp(), &["lamp"]);
    c.open(panel)
        .click("Settings")
        .toggle("WIRED Inspect")
        .click("Done");
    load(&mut c);
    assert!(c.plugin().importing.as_ref().unwrap().wired_states);
    c.open(panel)
        .click("Settings")
        .toggle("WIRED Inspect")
        .click("Done");
    assert!(!c.plugin().importing.as_ref().unwrap().wired_states);
    no_live_changes(&c);
}

#[test]
fn native_preview_uses_lowest_floor_saved_rotation_and_state_even_under_a_stack() {
    let mut c = room(
        json!({"furni":[
            {"id":1,"className":"lamp","rotation":2,"state":"3","location":{"x":1,"y":0,"z":1.25}},
            {"id":2,"className":"lamp","rotation":6,"state":"1","location":{"x":1,"y":0,"z":3.5}}
        ]}),
        &["lamp", "lamp"],
    );
    c.when(|| Pointer.tile(), Some((3, 4).into()));
    c.when(|| Room.floor_height((3, 4)), Some(2.0));
    c.when(|| Room.floor_height((4, 4)), Some(3.0));
    c.when(|| Room.height((4, 4)), Some(6.0));
    let g401 = given_lamp(&mut c, 401, (4, 4), Direction::East, 3, 3.25);
    let g402 = given_lamp(&mut c, 402, (4, 4), Direction::West, 1, 5.5);
    load(&mut c);
    assert!(
        !c.drawn()
            .iter()
            .any(|m| matches!(m.drawing, Drawing::Image(_)))
    );
    assert!(!c.draws("3.25"));
    c.open(EasyBuild::PANEL)
        .click("Preview options")
        .toggle("Show heights");
    assert!(c.draws("3.25") && c.draws("5.5"));
    let offsets = |c: &mut Client<EasyBuild>| {
        c.drawn()
            .into_iter()
            .filter(|m| {
                m.at == Anchor::Tile((4, 4).into()) && matches!(m.drawing, Drawing::Text { .. })
            })
            .map(|m| m.down)
            .collect::<Vec<_>>()
    };
    assert_eq!(offsets(&mut c), [29, 101]);
    c.when(|| Camera.zoom(), Zoom::Half);
    assert_eq!(offsets(&mut c), [21, 57]);
    c.when(|| Camera.is_mirrored(), true);
    assert_eq!(offsets(&mut c), [5, -31]);
    assert!(c.click_tile((3, 4)).is_cancelled());
    c.wait(Duration::from_secs(1));
    assert_eq!(changes(&c), 0);
    assert!(
        !c.done()
            .iter()
            .any(|v| v.contains("place_at") || v.contains("Packets.send"))
    );
    c.open(EasyBuild::PANEL).toggle("Flat preview");
    c.wait(Duration::from_millis(400));
    assert_eq!(removals(&c), 0);
    let lamp = Ghost::new("lamp", (4, 4));
    assert!(changed(
        &c,
        401,
        &lamp.clone().direction(Direction::East).state(3),
        cyan(78)
    ));
    assert!(changed(
        &c,
        402,
        &lamp.direction(Direction::West).state(1),
        cyan(78)
    ));
    assert!(!c.draws("3.25"));
    c.forget();
    c.open(EasyBuild::PANEL).toggle("Flat preview");
    c.wait(Duration::from_millis(400));
    assert!(changed(&c, 401, &g401, cyan(78)));
    assert!(changed(&c, 402, &g402, cyan(78)));
    c.forget();
    c.press(Key::Escape);
    assert_eq!(removals(&c), 2);
}

#[test]
fn close_layers_keep_their_saved_height_and_share_one_label() {
    let mut c = room(
        json!({"furni":[
            {"id":1,"className":"lamp","location":{"x":0,"y":0,"z":0}},
            {"id":2,"className":"lamp","location":{"x":0,"y":0,"z":0.1}}
        ]}),
        &["lamp", "lamp"],
    );
    c.when(|| Pointer.tile(), Some((1, 1).into()));
    c.when(|| Room.height((1, 1)), Some(0.0));
    given_lamp(&mut c, 301, (1, 1), Direction::North, 0, 0.0);
    given_lamp(&mut c, 302, (1, 1), Direction::North, 0, 0.1);
    load(&mut c);
    c.open(EasyBuild::PANEL)
        .click("Preview options")
        .toggle("Show heights");
    let at = Anchor::Tile((1, 1).into());
    assert_eq!(
        c.drawn()
            .iter()
            .filter(|m| m.at == at && matches!(m.drawing, Drawing::Text { .. }))
            .count(),
        1
    );
    c.forget();
    assert_eq!(removals(&c), 0);
    c.press(Key::Escape);
    assert!(c.did(|| GhostId(301).remove()) && c.did(|| GhostId(302).remove()));
    assert_eq!(changes(&c), 0);
}

#[test]
fn ghost_limit_ui_legacy_settings_and_boundaries() {
    let old: style::Style =
        serde_json::from_value(json!({"visible":true,"opacity":42,"cyan":false})).unwrap();
    assert_eq!(old.limit(), 5000);
    let item:preset::Place=serde_json::from_value(json!({"id":1,"className":"lamp","rotation":2,"state":"3","location":{"x":1,"y":0,"z":0.0}})).unwrap();
    let items = vec![item; 5001];
    assert!(preview::use_ghosts(&items[..5000], old));
    assert!(!preview::use_ghosts(&items, old));
    // Draw the full batch with a pinned floor. Only the local ghost API is used.
    let mut host = Client::with(EasyBuild::default());
    host.room_is_mine();
    let mut layout = items[..5000].to_vec();
    for (i, p) in layout.iter_mut().enumerate() {
        p.location.x = (i % 80) as i32;
        p.location.y = (i / 80) as i32;
    }
    let mut shown = preview::Ghosts::default();
    shown.show(
        (0, 0).into(),
        &preset::Preset {
            furni: layout,
            ..Default::default()
        },
        &supply::Cart::default(),
        preview::Elevation {
            floor: Some(0.),
            ..Default::default()
        },
        style::Style::default(),
    );
    assert_eq!(
        host.done()
            .iter()
            .filter(|v| v.contains("Scenery.place_ghost("))
            .count(),
        5000
    );
    drop(host);
    let mut c = room(json!({"furni":[]}), &[]);
    c.command(":ezbuilder");
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .slide("Ghost limit", 201)
        .click("Done");
    let style = c.plugin().ghost_style;
    assert!(preview::use_ghosts(&items[..201], style));
    assert!(!preview::use_ghosts(&items[..202], style));
}

#[test]
fn ghost_limit_counts_stacked_items_and_accepts_more_than_200() {
    for (count, expected) in [(199, 199), (200, 200), (201, 201)] {
        let rows: Vec<_> = (1..=count)
            .map(|id| {
                json!({
                    "id":id,"className":"lamp","rotation":2,"state":"3",
                    "location":{"x":1,"y":0,"z":(id-1) as f32 * 0.1}
                })
            })
            .collect();
        let mut c = room(json!({"furni":rows}), &vec!["lamp"; count]);
        c.when(|| Pointer.tile(), Some((3, 4).into()));
        c.when(|| Room.height((4, 4)), Some(0.0));
        load(&mut c);
        assert_eq!(
            c.open(EasyBuild::PANEL).shows("Preview options"),
            count <= 5000
        );
        c.wait(Duration::from_secs(2));
        c.open(EasyBuild::PANEL)
            .click("Settings")
            .slide("Opacity (%)", 40)
            .click("Done");
        let drawn = changes(&c);
        assert_eq!(drawn, expected, "rendered count for {count} items");
        assert!(c.draws("Start (3, 4)"));
        assert!(c.click_tile((3, 4)).is_cancelled());
        c.wait(Duration::from_secs(1));
        assert_eq!(changes(&c), expected);
        c.press(Key::Escape);
        assert!(!c.draws("Start"));
        assert_eq!(removals(&c), expected);
        assert!(!c.done().iter().any(|v| v.contains("place_at")));
    }
}

#[test]
fn typed_coordinates_preview_and_editing_clears_the_old_destination() {
    let mut c = room(lamp(), &["lamp"]);
    given_lamp(&mut c, 801, (5, 2), Direction::North, 0, 0.0);
    load(&mut c);
    c.open(EasyBuild::PANEL)
        .write("X", "5")
        .write("Y", "2")
        .click("Preview here");
    c.wait(Duration::from_secs(1));
    assert!(c.draws("Start (5, 2)"));
    let ready = c.open(EasyBuild::PANEL).story();
    assert!(ready.contains("Paste here"), "{ready}");
    c.open(EasyBuild::PANEL)
        .write("X", "-1")
        .click("Preview here");
    let error = c.open(EasyBuild::PANEL).story();
    assert!(
        error.contains("whole numbers") && !error.contains("Paste here"),
        "{error}"
    );
    assert!(c.did(|| GhostId(801).remove()));
    given_lamp(&mut c, 804, (0, 0), Direction::North, 0, 0.0);
    c.open(EasyBuild::PANEL)
        .write("X", "0")
        .write("Y", "0")
        .click("Preview here");
    c.wait(Duration::from_secs(1));
    assert!(c.draws("Start (0, 0)"));
    assert!(c.open(EasyBuild::PANEL).shows("Starting tile (0, 0)"));
    assert!(!c.did(|| Inventory.place_at(-1, (0, 0))));
    c.forget();
    c.open(EasyBuild::PANEL).click("Paste here");
    assert!(c.question().is_none());
    assert!(c.did(|| GhostId(804).remove()));
    c.when(|| Room.height((0, 0)), Some(0.0));
    c.wait(Duration::from_millis(400));
    assert!(c.did(|| Inventory.place_at(-1, (0, 0))));
}

#[test]
fn library_and_clipboard_previews_can_move_and_expire() {
    let mut c = room(lamp(), &["lamp"]);
    c.when(|| Storage.names(), vec!["saved.json".to_owned()]);
    c.when(
        || Storage.read_bytes("saved.json"),
        Some(lamp().to_string().into_bytes()),
    );
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_library")
        .click("saved.json");
    c.wait(Duration::from_secs(3));
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(4));
    assert!(c.draws("Start (3, 4)"));
    given_lamp(&mut c, 802, (7, 2), Direction::North, 0, 0.0);
    c.open(EasyBuild::PANEL).click("Change location");
    c.click_tile((7, 2));
    c.wait(Duration::from_secs(1));
    assert!(c.draws("Start (7, 2)"));
    c.forget();
    c.open(EasyBuild::PANEL).click("Back");
    assert!(c.did(|| GhostId(802).remove()));
    given_lamp(&mut c, 805, (2, 3), Direction::North, 0, 0.0);
    load(&mut c);
    c.click_tile((2, 3));
    c.wait(Duration::from_secs(3));
    assert!(c.draws("Start (2, 3)"));
    c.forget();
    c.wait(Duration::from_secs(121));
    assert!(c.did(|| GhostId(805).remove()));
    assert!(!c.draws("Start"));
    assert!(!c.done().iter().any(|call| call.contains("place_at")));
}

#[test]
fn ghost_preview_clears_on_invalid_hover_refresh_and_room_exit() {
    let mut c = room(lamp(), &["lamp"]);
    c.when(|| Pointer.tile(), Some((1, 1).into()));
    given_lamp(&mut c, 803, (1, 1), Direction::North, 0, 0.0);
    load(&mut c);
    c.forget();
    c.when(|| Pointer.tile(), Some((2, 2).into()));
    c.when(|| Room.floor_height((2, 2)), None);
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| GhostId(803).remove()));
    assert_eq!(changes(&c), 0);
    c.when(|| Pointer.tile(), Some((1, 1).into()));
    c.wait(Duration::from_secs(1));
    c.forget();
    c.open(EasyBuild::PANEL)
        .pick("Furniture source", "Prefer inventory");
    assert_eq!(c.plugin().source, "Inventory only");
    assert!(c.did(|| GhostId(803).remove()));
    c.wait(Duration::from_secs(2));
    c.forget();
    c.happens(RoomLeft { id: 1 });
    assert!(c.did(|| GhostId(803).remove()));
}

#[test]
fn preview_coordinates_reject_invalid_tiles() {
    assert_eq!(preview::tile("0", "3").unwrap(), (0, 3).into());
    for (x, y) in [
        ("-1", "4"),
        ("1", ""),
        ("1", "4 6"),
        ("(2", "4"),
        ("7", "3,2"),
        ("999999", "3"),
    ] {
        assert!(preview::tile(x, y).is_err());
    }
}

#[test]
fn copy_paste_defaults_and_folder_navigation() {
    let mut c = Client::with(EasyBuild::default());
    c.room_is_mine();
    c.when(|| Wired.can_edit(), true);
    c.when(|| Camera.zoom(), Zoom::Normal);
    c.when(|| Camera.is_mirrored(), false);
    assert_eq!(c.plugin().source, "Prefer Builders' Club");
    assert_eq!(c.plugin().stacking, "Automatic");
    assert_eq!(c.plugin().stack_size, "4 × 4");
    assert!(c.plugin().library.keep_links);
    c.when(
        || Inventory.furni(),
        vec![owned(-1, "lamp"), owned(-2, "tile_stackmagic")],
    );
    c.when(
        || Storage.names(),
        vec![
            "Zoo.json".into(),
            "Base.JSON".into(),
            "bc-v1-Com.cache".into(),
            "readme.txt".into(),
        ],
    );
    c.when(
        || Storage.read_bytes("Base.JSON"),
        Some(lamp().to_string().into_bytes()),
    );
    mock_preview(&mut c, &lamp(), (3, 4), 0.0);
    let story = c
        .open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_library")
        .story();
    assert!(
        story.find("Base.JSON").unwrap() < story.find("Zoo.json").unwrap(),
        "{story}"
    );
    let (list, description) = story.split_once("Keep outside links").unwrap();
    assert!(description.contains("*Applicable if you export and import in the same room."));
    for unwanted in ["bc-v1", "readme", "preset", "Import", "Export", "•"] {
        assert!(!list.contains(unwanted), "{story}");
    }
    c.open(EasyBuild::PANEL).click("Base.JSON");
    // The default checks BC first, then falls back to our inventory.
    c.wait(Duration::from_secs(8));
    assert!(!c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
    assert!(c.click_tile((3, 4)).is_cancelled());
    c.wait(Duration::from_secs(1));
    c.open(EasyBuild::PANEL).click("Advanced information");
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("No stack tile needed") && story.contains("Paste here"),
        "{story}"
    );
    assert!(!story.contains("Choose stack tile spot"));
    preview_only(&c, 0);
    c.open(EasyBuild::PANEL).click("Back");
    c.when(
        || Storage.names(),
        (0..10)
            .map(|i| format!("area-{i}.json"))
            .collect::<Vec<_>>(),
    );
    let story = c
        .open(EasyBuild::PANEL)
        .click("Refresh list")
        .write("Find a save", "AREA-3")
        .story();
    assert!(
        story.contains("area-3.json") && !story.contains("area-5.json"),
        "{story}"
    );
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", supply::NATURAL);
    assert!(!c.open(EasyBuild::PANEL).shows("Stack tile size"));
}

#[test]
fn explicitly_selected_inventory_only_survives_restart() {
    let mut c = Client::with(EasyBuild::default());
    c.room_is_mine();
    assert_eq!(c.plugin().source, "Prefer Builders' Club");
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Furniture source", "Inventory only")
        .click("Done");
    c.restart();
    assert_eq!(c.plugin().source, "Inventory only");
}

#[test]
fn settings_persist_on_restart() {
    let mut c = room(lamp(), &["lamp", "tile_stackmagic2"]);
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .slide("Opacity (%)", 47)
        .toggle("Cyan highlight")
        .pick("Furniture source", "Prefer inventory")
        .pick("Stacking", "Drop a spare")
        .pick("Stack tile size", "2 × 2")
        .click("Done");
    c.restart();
    assert_eq!(
        c.plugin().ghost_style.paint(),
        Some(Paint::new().opacity(47))
    );
    assert_eq!(c.plugin().stack_size, "2 × 2");
    assert_eq!(c.plugin().source, "Prefer inventory");
    assert_eq!(c.plugin().stacking, "Drop a spare");
}

#[test]
fn preset_navigation_opens_save_and_library_without_a_job() {
    let mut c = room(lamp(), &["lamp"]);
    for (button, label) in [
        ("nav_library", "Keep outside links"),
        ("nav_save", "Save whole room"),
        ("nav_library", "Your saves"),
    ] {
        c.open(EasyBuild::PANEL).tab("Presets").click(button);
        assert!(c.open(EasyBuild::PANEL).shows(label), "{button}");
    }
}

#[test]
fn missing_spare_alternatives_only_change_the_current_paste() {
    for (alternative, next) in [
        ("No tile this time", "Paste here"),
        ("Use room tile", "Select stack tile"),
    ] {
        let mut c = room(lamp(), &["lamp"]);
        c.open(EasyBuild::PANEL)
            .click("Settings")
            .pick("Stacking", "Drop a spare")
            .click("Done");
        load(&mut c);
        c.open(EasyBuild::PANEL).click(alternative);
        c.wait(Duration::from_secs(3));
        assert!(c.click_tile((3, 4)).is_cancelled());
        c.wait(Duration::from_secs(1));
        let story = c.open(EasyBuild::PANEL).story();
        assert!(story.contains(next), "{story}");
        assert_eq!(c.plugin().stacking, "Drop a spare");
        assert!(!c.done().iter().any(|s| s.contains("place_at")));
    }
}

#[test]
fn inventory_only_never_asks_bc_even_with_a_spare_or_after_refresh() {
    let mut c = room(lamp(), &[]);
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", "Drop a spare")
        .pick("Stack tile size", "4 × 4")
        .click("Done");
    load(&mut c);
    let before = c.open(EasyBuild::PANEL).story();
    assert!(before.contains("1 × lamp") && before.contains("4 × 4 stack tile"));
    assert!(!before.contains("tile_stackmagic"));
    c.when(|| Inventory.furni(), vec![owned(-40, "lamp")]);
    c.open(EasyBuild::PANEL).click("Check again");
    c.wait(Duration::from_secs(3));
    c.open(EasyBuild::PANEL).click("Advanced information");
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("No spare 4 × 4 stack tile") && story.contains("1 from inventory"),
        "{story}"
    );
    assert!(!story.contains("1 × lamp"), "{story}");
    assert!(!c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
    assert!(!c.done().iter().any(|call| call.contains("Packets.send")));
}

#[test]
fn switching_from_club_to_inventory_ignores_late_usage_replies() {
    let mut c = room(lamp(), &[]);
    c.builders_lend("lamp");
    c.when(
        || Furniture.class_named("lamp"),
        Some(owned(-1, "lamp").class),
    );
    load(&mut c);
    c.forget();
    c.when(|| Inventory.is_loaded(Belongings::Furni), false);
    c.open(EasyBuild::PANEL)
        .pick("Furniture source", "Builders' Club only");
    c.wait(Duration::from_secs(2));
    assert!(c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
    c.forget();
    c.when(|| Inventory.is_loaded(Belongings::Furni), true);
    c.open(EasyBuild::PANEL)
        .pick("Furniture source", "Inventory only");
    let mut packet = PacketIn::new(Incoming::BuildersClubFurniCount, vec![]);
    packet.write(12_i32);
    c.happens(packet);
    c.wait(Duration::from_secs(9));
    c.open(EasyBuild::PANEL).click("Check again");
    c.wait(Duration::from_secs(2));
    assert!(!c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
    assert!(!c.did(|| Outgoing::GetCatalogPage.send((27, -1_i32, "BUILDERS_CLUB"))));
    assert!(!c.done().iter().any(|call| call.contains("Packets.send")));
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("Using inventory only") && !story.contains("timed out"),
        "{story}"
    );
    c.open(EasyBuild::PANEL)
        .pick("Furniture source", "Prefer inventory");
    c.wait(Duration::from_secs(2));
    assert!(c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
}

#[test]
fn unavailable_loan_falls_back_to_inventory_only_when_permitted() {
    for (mode, fallback) in [
        ("Prefer Builders' Club", true),
        ("Builders' Club only", false),
    ] {
        let mut c = room(lamp(), &["lamp"]);
        c.open(EasyBuild::PANEL)
            .click("Settings")
            .pick("Furniture source", mode)
            .click("Done");
        load(&mut c);
        c.wait(Duration::from_secs(8));
        assert_eq!(c.click_tile((3, 4)).is_cancelled(), fallback, "{mode}");
        c.wait(Duration::from_secs(1));
        let story = c.open(EasyBuild::PANEL).story();
        assert_eq!(story.contains("Paste here"), fallback, "{story}");
        assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    }
}

#[test]
fn snapshot_offsets_can_extend_beyond_the_preset_but_must_land_in_the_room() {
    let fixture = json!({
        "furni":[
            {"id":1,"className":"lamp","location":{"x":0,"y":0}},
            {"id":2,"className":"wf_act_match_to_sshot","location":{"x":1,"y":0}}
        ],
        "wired":{"effects":[{"wiredId":2,"items":[1]}]},
        "bindings":[{"wiredId":2,"furniId":1,"location":{"x":-2,"y":0}}]
    });
    let mut c = room(fixture.clone(), &["lamp", "wf_act_match_to_sshot"]);
    mock_preview(&mut c, &fixture, (2, 2), 0.0);
    load(&mut c);
    assert!(c.click_tile((1, 2)).is_cancelled());
    c.wait(Duration::from_secs(1));
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("Snapshot position") && !story.contains("Paste here"),
        "{story}"
    );
    assert!(c.click_tile((2, 2)).is_cancelled());
    c.wait(Duration::from_secs(1));
    assert!(c.open(EasyBuild::PANEL).story().contains("Paste here"));
}

#[test]
fn all_six_stack_tile_sizes_use_the_corresponding_item() {
    let expected = [(1, 1), (2, 1), (2, 2), (4, 4), (6, 6), (8, 8)];
    for ((label, code), size) in supply::SIZES.into_iter().zip(expected) {
        let opts = supply::Options::from_settings("Inventory only", "Drop a spare", label);
        assert_eq!(opts.spare(), Some(code));
        assert_eq!(placement::stack_size(code), Some(size));
        assert_eq!(opts.stack_label(), label);
    }
}

#[test]
fn paste_reuses_the_tile_across_heights_and_positions_and_returns_once() {
    let panel = EasyBuild::PANEL;
    let tick = Duration::from_secs(1);
    for stop in [false, true] {
        let preset = json!({"furni":[
            {"id":1,"className":"lamp","location":{"x":0,"y":0,"z":1}},
            {"id":2,"className":"lamp","location":{"x":0,"y":0,"z":1.5}},
            {"id":3,"className":"lamp","location":{"x":1,"y":0,"z":2}}
        ]});
        let mut c = room(preset, &["lamp", "lamp", "lamp"]);
        let home = (1, 1);
        let a = (3, 4);
        let b = (4, 4);
        let mut tile = Furni {
            id: 77.into(),
            tile: Some(home.into()),
            owner_id: 42,
            height: 0.25,
            class: owned(-7, "tile_stackmagic").class,
            ..Default::default()
        };
        let id = tile.id;
        c.when(|| Furniture.with_id(id), Some(tile.clone()));
        for at in [a, b] {
            c.when(|| Room.height(at), Some(0.));
        }
        c.open(panel)
            .click("Settings")
            .pick("Stacking", "Use a stack tile in the room")
            .click("Done");
        load(&mut c);
        c.click_tile(a);
        c.wait(tick);
        c.happens(Click::new(
            Target::Furni(tile.clone()),
            Some(home.into()),
            Held::default(),
        ));
        c.open(panel).click("Paste here");
        c.wait(tick);
        for (i, (dest, cm)) in [(a, 100), (a, 150), (b, 200)].into_iter().enumerate() {
            let strip = i as i32 - 3;
            if tile.tile != Some(dest.into()) {
                assert!(
                    c.did(|| Furniture.move_to(id, dest, Direction::North)),
                    "{}",
                    c.open(panel).story()
                );
                tile.tile = Some(dest.into());
                c.when(|| Furniture.with_id(id), Some(tile.clone()));
                c.wait(tick);
            }
            assert!(!c.did(|| Furniture.move_to(id, home, Direction::North)));
            assert!(c.did(|| Outgoing::SetCustomStackingHeight.send((77i32, cm))));
            assert!(!c.did(|| Inventory.place_at(strip, dest)));
            tile.height = cm as f32 / 100.;
            c.when(|| Furniture.with_id(id), Some(tile.clone()));
            c.wait(tick);
            assert!(
                c.did(|| Inventory.place_at(strip, dest)),
                "{}",
                c.open(panel).story()
            );
            let f = Furni {
                id: (100 + i as i32).into(),
                tile: Some(dest.into()),
                height: tile.height,
                owner_id: 42,
                class: owned(strip, "lamp").class,
                ..Default::default()
            };
            c.when(|| Furniture.with_id(f.id), Some(f.clone()));
            c.happens(FurniAdded { furni: f });
            c.happens(FurniGone {
                furni: owned(strip, "lamp"),
            });
            if stop {
                // Stop during the handoff, before the next task is created.
                c.wait(Duration::from_millis(200));
                assert!(!c.did(|| Furniture.move_to(id, home, Direction::North)));
                c.open(panel).click("Stop pasting");
                break;
            }
            c.wait(tick);
        }
        assert!(c.did(|| Furniture.move_to(id, home, Direction::North)));
        tile.tile = Some(home.into());
        c.when(|| Furniture.with_id(id), Some(tile.clone()));
        c.wait(tick);
        assert!(c.did(|| Outgoing::SetCustomStackingHeight.send((77i32, 25i32))));
        tile.height = 0.25;
        c.when(|| Furniture.with_id(id), Some(tile));
        c.wait(tick);
        assert!(c.open(panel).shows(if stop {
            "Paste stopped"
        } else {
            "Paste complete"
        }));
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("Furniture.move_to"))
                .count(),
            if stop { 2 } else { 3 }
        );
        assert_eq!(
            c.done().iter().filter(|s| s.contains("place_at")).count(),
            if stop { 1 } else { 3 }
        );
        assert!(!c.did(|| Furniture.pick_up(id)));
    }
}

#[test]
fn spare_uses_a_separate_inventory_id_and_is_returned() {
    let mut c = room(lamp(), &["lamp", "tile_stackmagic2"]);
    mock_preview(&mut c, &lamp(), (5, 5), 0.0);
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", "Drop a spare")
        .pick("Stack tile size", "2 × 2")
        .click("Done");
    for x in 0..=7 {
        for y in 0..=7 {
            c.when(|| Room.height((x, y)), Some(0.0))
        }
    }
    c.when(
        || Room.tiles(),
        vec![(1, 1).into(), (1, 2).into(), (2, 1).into(), (2, 2).into()],
    );
    load(&mut c);
    assert!(c.click_tile((5, 5)).is_cancelled());
    c.wait(Duration::from_secs(1));
    c.open(EasyBuild::PANEL).click("Advanced information");
    assert!(c.open(EasyBuild::PANEL).shows("Stack tile at (1, 1)"));
    c.open(EasyBuild::PANEL).click("Paste here");
    assert!(!c.did(|| Inventory.place_at(-2, (1, 1))));
    assert!(c.question().is_none());
    c.wait(Duration::from_millis(400));
    assert!(c.did(|| Inventory.place_at(-2, (1, 1))));
    placed(&mut c, owned(-2, "tile_stackmagic2"), 81, (1, 1));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (5, 5))));
    placed(&mut c, owned(-1, "lamp"), 91, (5, 5));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(81.into())));
    assert!(!c.did(|| Furniture.pick_up(91.into())));
}

#[test]
fn shortages_and_empty_files_do_not_place_items() {
    for fixture in [lamp(), json!({"furni":[]})] {
        let mut c = room(fixture, &[]);
        load(&mut c);
        assert!(!c.click_tile((3, 4)).is_cancelled());
        assert!(
            !c.done()
                .iter()
                .any(|call| call.contains("place_at") || call.contains("Packets.send"))
        );
    }
}

#[test]
fn each_rejected_wired_save_requires_its_own_decision() {
    let code = "wf_act_toggle_state";
    let mut c = room(
        json!({
            "furni":(1..=4).map(|id| json!({"id":id,"className":code,"location":{"x":id-1,"y":0}})).collect::<Vec<_>>(),
            "wired":{"effects":(1..=4).map(|id| json!({"wiredId":id})).collect::<Vec<_>>()}
        }),
        &[code; 4],
    );
    let tick = Duration::from_secs(1);
    for x in 3..7 {
        c.when(|| Room.height((x, 4)), Some(0.0));
    }
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(tick);
    c.open(EasyBuild::PANEL).click("Paste here");
    assert!(c.question().is_none());
    for i in 0..4 {
        c.wait(tick);
        assert!(c.did(|| Inventory.place_at(-4 + i, (3 + i, 4))));
        placed(&mut c, owned(-4 + i, code), 8701 + i, (3 + i, 4));
    }
    c.wait(tick);
    for i in 0..3 {
        let mut reject = PacketIn::new(Incoming::WiredValidationError, vec![]);
        reject.write(("invalid_furni_source_count", 0_i32));
        c.happens(reject);
        c.wait(tick);
        assert!(c.is_open(EasyBuild::PANEL));
        let story = c.open(EasyBuild::PANEL).story();
        assert!(
            story.contains("Check the number of furniture sources")
                && story.contains(&format!("({}, 4)", 3 + i))
                && !story.contains("invalid_furni_source_count"),
            "{story}"
        );
        assert!(!story.contains("Always skip errors"));
        c.open(EasyBuild::PANEL).click("Skip");
        c.wait(tick);
    }
    c.happens(PacketIn::new(Incoming::WiredSaveSuccess, vec![]));
    c.wait(tick);
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("4 placed")
            && story.contains("1 WIRED saved")
            && story.contains("3 skipped"),
        "{story}"
    );
    for name in ["place_at", "UpdateAction"] {
        assert_eq!(c.done().iter().filter(|v| v.contains(name)).count(), 4);
    }
}

#[test]
fn skipped_drop_does_not_bind_a_late_id_to_another_copy_or_a_wired_selection() {
    let code = "wf_act_toggle_state";
    let mut c = room(
        json!({
            "furni":[
                {"id":1,"className":"lamp","location":{"x":0,"y":0}},
                {"id":2,"className":"lamp","location":{"x":0,"y":0}},
                {"id":3,"className":code,"location":{"x":1,"y":0}}
            ],
            "wired":{"effects":[{"wiredId":3,"items":[1]}]}
        }),
        &["lamp", "lamp", code],
    );
    let tick = Duration::from_secs(1);
    c.when(|| Room.height((3, 4)), Some(0.0));
    c.when(|| Room.height((4, 4)), Some(0.0));
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(tick);
    c.open(EasyBuild::PANEL).click("Paste here");
    assert!(c.question().is_none());
    c.wait(Duration::from_secs(20));
    assert!(c.did(|| Inventory.place_at(-2, (3, 4))));
    c.open(EasyBuild::PANEL)
        .toggle("Remember my choice for this paste")
        .click("Skip");
    c.wait(tick);
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    assert!(c.did(|| Inventory.place_at(-3, (4, 4))));
    placed(&mut c, owned(-2, "lamp"), 8410, (3, 4));
    placed(&mut c, owned(-3, code), 8411, (4, 4));
    c.wait(tick);
    assert!(c.is_open(EasyBuild::PANEL));
    c.open(EasyBuild::PANEL).click("Skip");
    c.wait(tick);
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("1 placed") && story.contains("3 skipped"),
        "{story}"
    );
    assert!(!c.done().iter().any(|v| v.contains("UpdateAction")));
}

fn awaiting_variable_save(var: &str) -> Client<EasyBuild> {
    let fx = "wf_act_change_var_val";
    let mut c = room(
        json!({"furni":[
        {"id":2,"className":fx,"location":{"x":1,"y":0}},
        {"id":1,"className":var,"location":{"x":0,"y":0}}],
        "wired":{"variables":[{"wiredId":1,"config":"points","variableId":"54"}],
                 "effects":[{"wiredId":2,"variableIds":["54"]}],"variables_map":{"points":"54"}}}),
        &[fx, var],
    );
    c.when(|| Room.height((3, 4)), Some(0.0));
    c.when(|| Room.height((4, 4)), Some(0.0));
    load(&mut c);
    assert!(c.click_tile((3, 4)).is_cancelled());
    c.wait(Duration::from_secs(1));
    c.open(EasyBuild::PANEL).click("Paste here");
    assert!(c.question().is_none());
    c.wait(Duration::from_millis(400));
    placed(&mut c, owned(-2, var), 71330, (3, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (4, 4))));
    assert!(!c.done().iter().any(|call| call.contains("UpdateVariable")));
    placed(&mut c, owned(-1, fx), 71331, (4, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.done().iter().any(|call| call.contains("UpdateVariable")));
    c
}

#[test]
fn rejected_wired_shows_box_tile_and_hotel_reason_in_chat_and_panel() {
    let mut c = awaiting_variable_save("wf_var_user");
    let key = "wiredfurni.error.variables.name_length";
    c.when(
        || Hotel.text(key),
        Some("Choose a name of at most %LENGTH% characters.".into()),
    );
    let mut reject = PacketIn::new(Incoming::WiredValidationError, vec![]);
    reject.write((key, vec![("length", "40")]));
    c.happens(reject);
    c.wait(Duration::from_secs(2));
    let reason = "User variable at (3, 4) · ‘points’. Choose a name of at most 40 characters.";
    let story = c.open(EasyBuild::PANEL).story();
    assert!(story.contains(reason), "{story}");
    assert!(!story.contains("wiredfurni.") && !story.contains("wf_var_"));
    assert!(c.did(|| Chat.notice(format!("Paste paused. {reason}"))));
    c.open(EasyBuild::PANEL).click("Show error code");
    assert!(c.open(EasyBuild::PANEL).story().contains(key));
    c.open(EasyBuild::PANEL).click("Hide error code");
    assert!(!c.open(EasyBuild::PANEL).story().contains(key));
    c.open(EasyBuild::PANEL).click("Skip");
    assert!(c.did(|| Chat.notice(format!("Skipped. {reason}"))));
}

#[test]
fn rejected_wired_retry_shows_the_new_setting_even_without_hotel_text() {
    let mut c = awaiting_variable_save("wf_var_room");
    for key in [
        "wiredfurni.error.variables.permanent_limit",
        "wiredfurni.error.variables.name_syntax",
    ] {
        c.when(|| Hotel.text(key), None);
        let mut reject = PacketIn::new(Incoming::WiredValidationError, vec![]);
        reject.write((key, 0_i32));
        c.happens(reject);
        c.wait(Duration::from_secs(2));
        let story = c.open(EasyBuild::PANEL).story();
        let reason = if key.ends_with("limit") {
            "The room has reached its limit for permanent variables of this type."
        } else {
            assert!(!story.contains("permanent variables"), "{story}");
            "Use only letters, numbers and underscores in the variable name."
        };
        let message = format!("Room variable at (3, 4) · ‘points’. {reason}");
        assert!(story.contains(&message), "{story}");
        assert!(c.did(|| Chat.notice(format!("Paste paused. {message}"))));
        c.open(EasyBuild::PANEL).click("Retry");
        c.wait(Duration::from_secs(1));
    }
}

fn rejected_variable_save() -> Client<EasyBuild> {
    let mut c = awaiting_variable_save("wf_var_user");
    let mut reject = PacketIn::new(Incoming::WiredValidationError, Vec::new());
    reject.write(("invalid_furni_source_count", 0_i32));
    c.happens(reject);
    c.wait(Duration::from_secs(2));
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("User variable at (3, 4)")
            && story.contains("Check the number of furniture sources")
            && !story.contains("wf_var_user"),
        "{story}"
    );
    assert!(!c.done().iter().any(|call| call.contains("UpdateAction")));
    c
}

fn duplicate_variable() -> Client<EasyBuild> {
    let mut c = awaiting_variable_save("wf_var_room");
    c.open(EasyBuild::PANEL).toggle("Always skip errors");
    let mut reject = PacketIn::new(Incoming::WiredValidationError, vec![]);
    reject.write(("wiredfurni.error.variables.name_uniq", 0_i32));
    c.happens(reject);
    c.wait(Duration::from_secs(1));
    let story = c.open(EasyBuild::PANEL).story();
    for label in [
        "Variable name already exists",
        "points",
        "Room variable",
        "Skip linked WIREDs",
        "Stop pasting",
    ] {
        assert!(story.contains(label), "{story}");
    }
    assert!(c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    assert!(
        !story.contains("Use existing variable") && !story.contains("name_uniq"),
        "{story}"
    );
    c
}

fn variable_list(last: bool, rows: &[(&str, &str, i32)]) -> PacketIn {
    use plugins::packets::Write;
    let mut packet = PacketIn::new(Incoming::WiredAllVariablesDiffs, vec![]);
    packet.write((38_i32, last, 0_i32, rows.len() as i32));
    for &(id, name, target) in rows {
        (42_i32, id, 0_i32, name, 0_i32, target).write(&mut packet.body);
        packet.body.extend_from_slice(&[0_u8; 10]);
    }
    packet
}

#[test]
fn duplicate_variable_waits_for_a_complete_exact_match_then_reuses_the_room_id() {
    let mut c = duplicate_variable();
    let tick = Duration::from_secs(1);
    let matching = [("777", "points", -10)];
    c.happens(variable_list(false, &matching));
    assert!(
        !c.open(EasyBuild::PANEL)
            .story()
            .contains("Use existing variable")
    );
    c.happens(variable_list(true, &[]));
    c.close(EasyBuild::PANEL);
    c.wait(Duration::from_secs(30));
    assert!(c.plugin().timer.is_stopped());
    c.command(":ez");
    c.open(EasyBuild::PANEL).click("Use existing variable");
    c.wait(tick);
    assert!(!c.done().iter().any(|call| call.contains("UpdateAction")));
    c.happens(variable_list(true, &matching));
    c.wait(tick);
    assert!(
        c.did(|| Outgoing::UpdateAction
            .send(((71331, 0, "", Vec::<i32>::new()), (0, 0, 0, 1, "777", 0)))),
        "{:?}",
        c.done()
    );
    c.happens(PacketIn::new(Incoming::WiredSaveSuccess, vec![]));
    c.wait(tick);
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("1 WIRED saved") && story.contains("1 reused"),
        "{story}"
    );
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("UpdateVariable"))
            .count(),
        1
    );
    assert_eq!(
        c.done().iter().filter(|s| s.contains("place_at")).count(),
        2
    );
}

#[test]
fn duplicate_variable_skip_needs_no_more_prompts_for_its_effect() {
    let mut c = duplicate_variable();
    c.happens(variable_list(true, &[("777", "points", -10)]));
    c.open(EasyBuild::PANEL).click("Skip linked WIREDs");
    c.wait(Duration::from_secs(2));
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("2 placed") && story.contains("2 skipped"),
        "{story}"
    );
    assert!(!c.done().iter().any(|s| s.contains("UpdateAction")));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("UpdateVariable"))
            .count(),
        1
    );
}

#[test]
fn duplicate_name_rejects_wrong_class_case_and_ambiguous_matches() {
    for rows in [
        vec![("777", "points", 1)],
        vec![("777", "Points", -10)],
        vec![("777", "points", -10), ("778", "points", -10)],
        vec![("777", "points", 42)],
        vec![],
    ] {
        let mut c = duplicate_variable();
        c.happens(variable_list(true, &rows));
        let story = c.open(EasyBuild::PANEL).story();
        assert!(
            !story.contains("Use existing variable") && story.contains("exact same name and type"),
            "{story}"
        );
        c.open(EasyBuild::PANEL).click("Check again");
        c.happens(variable_list(true, &[("778", "points", -10)]));
        assert!(
            c.open(EasyBuild::PANEL)
                .story()
                .contains("Use existing variable")
        );
        c.open(EasyBuild::PANEL).click("Stop pasting");
        c.wait(Duration::from_secs(1));
        assert!(!c.done().iter().any(|s| s.contains("UpdateAction")));
    }
}

#[test]
fn another_variable_taking_the_name_after_approval_needs_a_new_decision() {
    let mut c = duplicate_variable();
    c.happens(variable_list(true, &[("777", "points", -10)]));
    c.open(EasyBuild::PANEL).click("Use existing variable");
    c.wait(Duration::from_secs(1));
    c.happens(variable_list(true, &[("778", "points", -10)]));
    c.wait(Duration::from_secs(1));
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("Use existing variable") && story.contains("Skip linked WIREDs"),
        "{story}"
    );
    c.open(EasyBuild::PANEL).click("Skip linked WIREDs");
    c.wait(Duration::from_secs(2));
    assert!(!c.done().iter().any(|s| s.contains("UpdateAction")));
    assert!(c.open(EasyBuild::PANEL).story().contains("2 skipped"));
}

#[test]
fn missing_variable_catalog_allows_skip_and_recheck_without_another_declaration() {
    let mut c = duplicate_variable();
    c.wait(Duration::from_secs(10));
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("Check again")
            && story.contains("Skip linked WIREDs")
            && !story.contains("Use existing variable"),
        "{story}"
    );
    c.open(EasyBuild::PANEL).click("Check again");
    c.happens(PacketIn::new(Incoming::WiredAllVariablesDiffs, vec![]));
    c.open(EasyBuild::PANEL).click("Skip linked WIREDs");
    c.wait(Duration::from_secs(1));
    assert!(c.open(EasyBuild::PANEL).story().contains("2 skipped"));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("UpdateVariable"))
            .count(),
        1
    );
}

#[test]
fn continuing_past_a_removed_variable_skips_its_write_and_dependent_effect() {
    let mut c = rejected_variable_save();
    let f = Furni {
        id: 71330.into(),
        tile: Some((3, 4).into()),
        class: owned(-2, "wf_var_user").class,
        ..Default::default()
    };
    c.when(|| Furniture.with_id(f.id), None);
    c.happens(FurniRemoved { furni: f });
    c.close(EasyBuild::PANEL);
    c.wait(Duration::from_secs(30));
    assert!(c.plugin().timer.is_stopped());
    c.command(":ez");
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("wf_var_user") && story.contains("71330") && story.contains("Continue"),
        "{story}"
    );
    c.open(EasyBuild::PANEL).click("Continue");
    assert!(c.plugin().timer.is_running());
    c.wait(Duration::from_secs(2));
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("1 placed") && story.contains("3 skipped"),
        "{story}"
    );
    assert_eq!(
        c.done()
            .iter()
            .filter(|call| call.contains("UpdateVariable"))
            .count(),
        1
    );
    assert!(!c.done().iter().any(|call| call.contains("UpdateAction") || call.contains("WiredGetAllVariablesDiffs")));
}

#[test]
fn rejected_variable_save_never_configures_the_placed_effect() {
    let mut c = rejected_variable_save();
    assert!(c.is_open(EasyBuild::PANEL));
    let dialog = c.open(EasyBuild::PANEL).story();
    assert!(
        dialog.contains("User variable at (3, 4)")
            && dialog.contains("Retry")
            && dialog.contains("Check the number of furniture sources")
    );
    c.close(EasyBuild::PANEL);
    assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
    c.wait(Duration::from_secs(180));
    assert!(!c.is_open(EasyBuild::PANEL));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("UpdateVariable"))
            .count(),
        1
    );
    assert!(!c.done().iter().any(|s| s.contains("UpdateAction")));
    c.command(":ezbuilder");
    c.open(EasyBuild::PANEL).click("Retry");
    assert!(c.plugin().timer.is_running());
    c.wait(Duration::from_secs(1));
    assert_eq!(
        c.done()
            .iter()
            .filter(|call| call.contains("UpdateVariable"))
            .count(),
        2
    );
    assert_eq!(
        c.done()
            .iter()
            .filter(|call| call.contains("place_at"))
            .count(),
        2
    );
    c.happens(RoomLeft { id: 1 });
    assert!(c.plugin().importing.is_none());
}

#[test]
fn skipped_variable_cannot_retarget_an_effect_to_an_existing_same_name_variable() {
    let mut c = rejected_variable_save();
    let tick = Duration::from_secs(1);
    c.open(EasyBuild::PANEL).click("Skip");
    c.wait(tick);
    assert!(c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    let mut diff = PacketIn::new(Incoming::WiredAllVariablesDiffs, vec![]);
    diff.write((
        (33_i32, true, 0_i32, 1_i32),
        (42_i32, "777", 0_i32, "points"),
    ));
    diff.body.extend_from_slice(&[0_u8; 18]);
    assert_eq!(
        decode::variable_map(&diff.body).unwrap().variables["points"]["777"],
        "wf_var_furni"
    );
    c.happens(diff);
    c.wait(tick);
    // One choice skips the linked effect. The refresh is not a third WIRED.
    c.open(EasyBuild::PANEL).click("Skip");
    c.wait(tick);
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("2 placed") && story.contains("2 skipped"),
        "{story}"
    );
    assert!(!c.done().iter().any(|v| v.contains("UpdateAction")));
}

#[test]
fn unconfirmed_paste_releases_its_ghosts_and_clicks_when_switching_to_move() {
    let mut c = room(lamp(), &["lamp"]);
    c.when(|| Pointer.tile(), Some((3, 4).into()));
    given_lamp(&mut c, 905, (3, 4), Direction::North, 0, 0.);
    load(&mut c);
    c.command(":ezbuilder");
    assert!(c.plugin().importing.is_some());
    c.open(EasyBuild::PANEL)
        .tab("Build tools")
        .click("nav_move");
    assert!(c.did(|| GhostId(905).remove()));
    assert!(c.plugin().importing.is_none());
    assert!(c.open(EasyBuild::PANEL).shows("Multi-select"));
    no_live_changes(&c);
}

#[test]
fn menu_reopens_confirmed_paste_progress() {
    let mut c = room(lamp(), &["lamp"]);
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.open(EasyBuild::PANEL).click("Paste here");
    assert!(c.question().is_none());
    c.close(EasyBuild::PANEL);
    c.command(":ezbuilder");
    assert!(!c.plugin().mover.capturing());
    assert!(c.is_open(EasyBuild::PANEL));
    assert!(c.plugin().importing.as_ref().unwrap().placing());
    assert!(c.open(EasyBuild::PANEL).shows("Pasting"));
    c.command(":abort");
    c.forget();
    c.wait(Duration::from_secs(5));
    assert!(c.plugin().importing.is_none());
    assert!(c.plugin().timer.is_stopped() && c.plugin().expiry.is_stopped());
    no_live_changes(&c);
}

#[test]
fn paste_done_only_borrows_a_matching_room_tile_and_keeps_the_destination() {
    let mut c = room(lamp(), &["lamp"]);
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .click("Settings")
        .pick("Stacking", supply::SPARE)
        .click("Done");
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.open(panel).click("Paste here");
    let mut tile = Furni {
        id: 88.into(),
        owner_id: 42,
        tile: Some((2, 3).into()),
        class: owned(-2, "tile_stackmagic2").class,
        ..Default::default()
    };
    c.when(|| Furniture.all(), vec![tile.clone()]);
    c.open(panel).click("Done");
    assert!(c.open(panel).shows("No usable tile"));
    c.open(panel).pick("Stack tile size", "2 × 2").click("Done");
    assert!(c.open(panel).shows("No usable tile")); // corner covers the paste
    no_live_changes(&c);
    tile.tile = Some((6, 6).into());
    c.when(|| Furniture.all(), vec![tile.clone()]);
    c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
    c.open(panel).click("Done");
    assert_eq!(c.plugin().stack_size, "2 × 2");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
    placed(&mut c, owned(-1, "lamp"), 91, (3, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.open(panel).shows("Paste complete"));
    assert!(!c.did(|| Furniture.pick_up(tile.id)));
    assert_eq!(
        c.done().iter().filter(|s| s.contains("place_at")).count(),
        1
    );
}

#[test]
fn unconfirmed_spare_never_resends_on_done_or_picks_up_a_late_room_tile() {
    let mut c = room(lamp(), &["lamp", "tile_stackmagic"]);
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .click("Settings")
        .pick("Stacking", supply::SPARE)
        .click("Done");
    c.when(|| Room.tiles(), vec![(5, 5).into()]);
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.open(panel).click("Paste here");
    c.wait(Duration::from_secs(20));
    assert!(c.did(|| Inventory.place_at(-2, (5, 5))));
    c.open(panel).click("Done");
    assert!(c.open(panel).shows("No usable tile"));
    c.open(panel).click("Abort");
    placed(&mut c, owned(-2, "tile_stackmagic"), 88, (5, 5));
    c.wait(Duration::from_secs(2));
    assert_eq!(
        c.done().iter().filter(|s| s.contains("place_at")).count(),
        1
    );
    assert!(!c.did(|| Furniture.pick_up(88.into())));
}

#[test]
fn stopping_paste_during_drop_waits_for_receipt_and_cleans_up_only_the_spare() {
    let mut c = room(lamp(), &["lamp", "tile_stackmagic"]);
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .click("Settings")
        .pick("Stacking", supply::SPARE)
        .click("Done");
    c.when(|| Room.tiles(), vec![(5, 5).into()]);
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.open(panel).click("Paste here");
    c.wait(Duration::from_millis(300));
    assert!(c.did(|| Inventory.place_at(-2, (5, 5))));
    c.open(panel).click("Stop pasting");
    placed(&mut c, owned(-2, "tile_stackmagic"), 88, (5, 5));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(88.into())));
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    c.when(|| Furniture.with_id(88.into()), None);
    c.wait(Duration::from_secs(1));
    assert!(c.open(panel).shows("Paste stopped"));
}

#[test]
fn stopping_paste_during_a_state_move_returns_the_item_without_toggling_it() {
    let mut save = lamp();
    save["furni"][0]["state"] = json!("2");
    let mut c = room(save, &["lamp"]);
    let panel = EasyBuild::PANEL;
    let tick = Duration::from_millis(300);
    let home = (3, 4);
    let work = (7, 7);
    c.when(|| Room.tiles(), vec![work.into()]);
    load(&mut c);
    c.click_tile(home);
    c.wait(Duration::from_secs(1));
    c.open(panel).click("Paste here");
    c.wait(tick);
    assert!(c.did(|| Inventory.place_at(-1, work)));
    let id = FurniId::from(89);
    c.open(panel).click("Stop pasting");
    assert!(c.open(panel).shows("Stopping safely"));
    placed(&mut c, owned(-1, "lamp"), 89, work);
    c.wait(tick);
    let mut f = Furni {
        id,
        tile: Some(work.into()),
        owner_id: 42,
        class: owned(-1, "lamp").class,
        ..Default::default()
    };
    c.when(|| Furniture.with_id(id), Some(f.clone()));
    c.wait(tick);
    assert!(c.did(|| Furniture.move_to(id, home, Direction::North)));
    assert!(!c.did(|| Furniture.use_it(id)));
    assert!(!c.open(panel).shows("Paste stopped"));
    f.tile = Some(home.into());
    c.when(|| Furniture.with_id(id), Some(f.clone()));
    c.wait(tick);
    assert!(c.open(panel).shows("Paste stopped"));
    assert_eq!(
        c.done().iter().filter(|s| s.contains("place_at")).count(),
        1
    );
}

#[test]
fn no_free_spot_pauses_non_default_before_drop_and_retry_drops_once() {
    for state in [0, 1] {
        let mut save = lamp();
        save["furni"][0]["state"] = json!(state.to_string());
        let mut c = room(save, &["lamp"]);
        let panel = EasyBuild::PANEL;
        let home = (3, 4);
        c.when(|| Room.tiles(), vec![home.into()]);
        load(&mut c);
        c.click_tile(home);
        c.wait(Duration::from_secs(1));
        c.open(panel).click("Paste here");
        c.wait(Duration::from_millis(300));
        if state == 0 {
            placed(&mut c, owned(-1, "lamp"), 91, home);
        } else {
            assert!(!c.did(|| Inventory.place_at(-1, home)));
        }
        c.wait(Duration::from_secs(1));
        assert!(!c.did(|| Furniture.use_it(91.into())));
        assert!(!c.done().iter().any(|s| s.contains("Furniture.move_to")));
        if state == 0 {
            assert!(c.open(panel).shows("Paste complete"));
        } else {
            assert!(c.open(panel).shows("Clear a level 1 × 1 spot"));
            c.when(|| Room.tiles(), vec![(2, 2).into()]);
            c.open(panel).click("Retry");
            c.wait(Duration::from_millis(300));
            assert!(c.did(|| Inventory.place_at(-1, (2, 2))));
            assert_eq!(
                c.done().iter().filter(|s| s.contains("place_at")).count(),
                1
            );
        }
    }
}

fn selected_lamp() -> (Client<EasyBuild>, Furni) {
    let mut c = room(lamp(), &["lamp"]);
    c.has_furni("lamp");
    let f = Furni {
        id: 44.into(),
        owner_id: 42,
        class: owned(-7, "lamp").class,
        tile: Some((7, 8).into()),
        ..Default::default()
    };
    c.when(|| Furniture.all(), vec![f.clone()]);
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.when(|| Furniture.color(f.id), None);
    let p = EasyBuild::PANEL;
    c.open(p)
        .click("Settings")
        .pick("Stacking", "Automatic")
        .click("Done");
    c.command(":ezbuilder");
    c.open(p).pick("Multi-select", "Items");
    c.happens(Click::new(
        Target::Furni(f.clone()),
        f.tile,
        Held::default(),
    ));
    (c, f)
}

// The SDK's press() only delivers key-down. Finish a tap with the
// same key-up event that the desktop client sends.
fn tap(c: &mut Client<EasyBuild>, key: Key) {
    c.press(key);
    c.happens(plugins::events::KeyRelease { key });
}

#[test]
fn holding_arrows_and_height_only_repeats_until_release_or_cancel() {
    let (mut c, _) = selected_lamp();
    let p = EasyBuild::PANEL;
    c.open(p).click("Duplicate");
    c.wait(Duration::from_secs(5));
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.press(Key::Right);
    c.wait(Duration::from_millis(250));
    assert_eq!(c.open(p).value("X"), "4");
    c.wait(Duration::from_millis(370));
    let x = c.open(p).value("X");
    assert!(x.parse::<i32>().unwrap() >= 6, "{x}");
    c.happens(plugins::events::KeyRelease { key: Key::Right });
    c.wait(Duration::from_secs(1));
    assert_eq!(c.open(p).value("X"), x);
    c.press(Key::PageUp);
    c.wait(Duration::from_millis(600));
    let z = c.open(p).value("Z offset");
    assert!(z.parse::<f32>().unwrap() > 0.01);
    c.happens(plugins::events::KeyRelease { key: Key::F6 });
    c.wait(Duration::from_secs(1));
    assert_eq!(c.open(p).value("Z offset"), z);
    c.press(Key::Down);
    c.press(Key::Escape);
    c.wait(Duration::from_secs(1));
    assert!(c.plugin().held_nudge.is_none());
    assert!(!c.plugin().can_nudge(false));
    no_live_changes(&c);
}

#[test]
fn arrows_cross_floor_gaps_without_confirming_an_invalid_or_stale_position() {
    let mut c = room(lamp(), &["lamp"]);
    c.when(|| Room.floor_height((4, 4)), None);
    given_lamp(&mut c, 905, (5, 4), Direction::North, 0, 0.);
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    tap(&mut c, Key::Right);
    c.wait(Duration::from_secs(1));
    let invalid = c.open(EasyBuild::PANEL).story();
    assert!(
        invalid.contains("No floor at (4, 4)") && !invalid.contains("Paste here"),
        "{invalid}"
    );
    assert!(c.did(|| GhostId(1000).remove()));
    tap(&mut c, Key::Right);
    c.wait(Duration::from_secs(1));
    let valid = c.open(EasyBuild::PANEL).story();
    assert!(
        valid.contains("Starting tile (5, 4)") && valid.contains("Paste here"),
        "{valid}"
    );
    c.command(":abort");
    assert!(!c.plugin().can_nudge(false));
    no_live_changes(&c);
}

#[test]
fn paste_keys_pin_hover_and_recheck_the_floor_without_moving_room_items() {
    let mut c = room(lamp(), &["lamp"]);
    let p = EasyBuild::PANEL;
    c.when(|| Pointer.tile(), Some((3, 4).into()));
    c.when(|| Room.floor_height((4, 3)), Some(2.));
    c.when(|| Room.height((4, 3)), Some(2.));
    load(&mut c);
    assert!(c.plugin().can_nudge(false) && !c.plugin().can_nudge(true));
    tap(&mut c, Key::Right);
    tap(&mut c, Key::Up);
    c.wait(Duration::from_secs(1));
    assert!(c.open(p).shows("Starting tile (4, 3)"));
    let ghost = Ghost::new("lamp", (4, 3))
        .direction(Direction::North)
        .height(2.);
    assert!(changed(&c, 1000, &ghost, cyan(78)));
    c.open(p).click("Settings");
    assert!(!c.plugin().can_nudge(false));
    tap(&mut c, Key::Down);
    c.press(Key::Escape);
    assert!(c.open(p).shows("Starting tile (4, 3)"));
    no_live_changes(&c);
    c.open(p).click("Paste here");
    assert!(!c.plugin().can_nudge(false));
    c.wait(Duration::from_secs(1));
    assert!(
        c.did(|| Inventory.place_at(-1, (4, 3))),
        "{}",
        c.open(p).story()
    );
}

#[test]
fn one_page_up_uses_a_helper_and_sends_one_centimetre_before_the_drop() {
    let mut c = room(lamp(), &["lamp", "tile_stackmagic"]);
    let p = EasyBuild::PANEL;
    let tick = Duration::from_secs(1);
    c.when(|| Room.tiles(), vec![(1, 1).into()]);
    c.open(p)
        .click("Settings")
        .pick("Stacking", "Automatic")
        .click("Done");
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(tick);
    c.open(p).click("Advanced information");
    assert!(c.open(p).shows("No stack tile needed"));
    tap(&mut c, Key::PageUp);
    c.wait(tick);
    assert_eq!(c.open(p).value("Z offset"), "0.01");
    let raised = Ghost::new("lamp", (3, 4))
        .direction(Direction::North)
        .height(0.01);
    assert!(changed(&c, 1000, &raised, cyan(78)));
    assert!(!c.open(p).shows("No stack tile needed"));
    tap(&mut c, Key::PageDown);
    assert!(c.open(p).shows("No stack tile needed"));
    tap(&mut c, Key::PageUp);
    no_live_changes(&c);
    c.open(p).click("Paste here");
    c.wait(tick);
    assert!(
        c.did(|| Inventory.place_at(-2, (1, 1))),
        "{}",
        c.open(p).story()
    );
    placed(&mut c, owned(-2, "tile_stackmagic"), 81, (1, 1));
    c.wait(tick);
    let mut tile = Furniture.with_id(81.into()).unwrap();
    tile.tile = Some((3, 4).into());
    c.when(|| Furniture.with_id(81.into()), Some(tile.clone()));
    c.wait(tick);
    assert!(
        c.did(|| Outgoing::SetCustomStackingHeight.send((81i32, 1i32))),
        "{}",
        c.open(p).story()
    );
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    tile.height = 0.01;
    c.when(|| Furniture.with_id(81.into()), Some(tile));
    c.wait(tick);
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
}

#[test]
fn duplicate_roller_and_lamp_share_xy_but_only_the_lamp_gets_the_z_offset() {
    let (mut c, lamp) = selected_lamp();
    let roller = Furni {
        id: 45.into(),
        owner_id: 42,
        tile: Some((8, 8).into()),
        class: owned(-2, "hc_rllr").class,
        ..Default::default()
    };
    c.has_furni("hc_rllr");
    c.when(
        || Inventory.furni(),
        vec![owned(-1, "lamp"), owned(-2, "hc_rllr")],
    );
    c.when(|| Furniture.all(), vec![lamp.clone(), roller.clone()]);
    c.when(|| Furniture.with_id(roller.id), Some(roller.clone()));
    c.when(|| Furniture.color(roller.id), None);
    c.happens(Click::new(
        Target::Furni(roller.clone()),
        roller.tile,
        Held::default(),
    ));
    let p = EasyBuild::PANEL;
    c.open(p).click("Duplicate");
    c.wait(Duration::from_secs(5));
    let roller_ghost = Ghost::new("hc_rllr", (4, 4))
        .direction(Direction::North)
        .height(0.);
    c.when(|| roller_ghost.clone().paint(cyan(78)).show(), GhostId(771));
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.plugin().can_nudge(true), "{}", c.open(p).story());
    c.forget();
    tap(&mut c, Key::PageUp);
    c.wait(Duration::from_secs(1));
    let raised = Ghost::new("lamp", (3, 4))
        .direction(Direction::North)
        .height(0.01);
    assert!(changed(&c, 1000, &raised, cyan(78)));
    assert_eq!(changes(&c), 1);
    tap(&mut c, Key::Right);
    c.wait(Duration::from_secs(1));
    let moved_roller = Ghost::new("hc_rllr", (5, 4))
        .direction(Direction::North)
        .height(0.);
    assert!(changed(&c, 771, &moved_roller, cyan(78)));
    assert!(c.plugin().latest.is_empty());
    no_live_changes(&c);
}

#[test]
fn duplicate_uses_the_same_axes_keys_and_offset_after_rotation() {
    let (mut c, original) = selected_lamp();
    let p = EasyBuild::PANEL;
    let tick = Duration::from_secs(1);
    c.when(
        || Furniture.shape("lamp"),
        Some(FurniShape {
            height: 1.,
            directions: Direction::ALL.to_vec(),
        }),
    );
    c.open(p).click("Duplicate");
    c.wait(Duration::from_secs(5));
    c.click_tile((3, 4));
    c.wait(tick);
    assert!(c.plugin().can_nudge(true));
    let image = |c: &mut Client<EasyBuild>, name: &str| {
        c.drawn()
            .into_iter()
            .any(|mark| matches!(mark.drawing, Drawing::Image(img) if img.file()==name))
    };
    for file in ["key-x.png", "key-y.png", "key-z.png"] {
        assert!(image(&mut c, file), "{file}");
    }
    // Click a handle, follow just that axis and click again to pin.
    c.click_tile((5, 4));
    assert!(image(&mut c, "key-x-down.png"));
    assert!(!c.open(p).shows("Paste here"));
    c.when(|| Pointer.tile(), Some((7, 6).into()));
    c.wait(tick);
    assert!(c.open(p).shows("Starting tile (5, 4)"));
    c.click_tile((7, 6));
    c.click_tile((5, 6));
    c.click_tile((4, 7));
    c.wait(tick);
    assert!(c.open(p).shows("Starting tile (5, 5)"));
    c.click_tile((3, 3));
    c.click_tile((2, 2));
    assert_eq!(c.open(p).value("Z offset"), "1.00");
    tap(&mut c, Key::Left);
    tap(&mut c, Key::Down);
    tap(&mut c, Key::PageDown);
    c.wait(tick);
    given_lamp(&mut c, 902, (4, 6), Direction::East, 0, 0.99);
    c.open(p).click("Turn right");
    c.wait(tick);
    assert!(c.open(p).shows("Starting tile (4, 6)"));
    assert_eq!(c.open(p).value("Z offset"), "0.99");
    assert!(c.open(p).shows("Paste here"));
    no_live_changes(&c);
    c.press(Key::Escape);
    assert!(c.did(|| GhostId(902).remove()));
    assert!(!c.plugin().can_nudge(false));
    assert!(c.plugin().latest.is_empty() && !c.did(|| Furniture.pick_up(original.id)));
}

#[test]
fn typed_paste_lift_preserves_relative_heights_and_never_changes_the_saved_copy() {
    let mut c = room(
        json!({"furni":[
            {"id":1,"className":"lamp","location":{"x":0,"y":0,"z":1}},
            {"id":2,"className":"lamp","location":{"x":0,"y":0,"z":2.5}}
        ]}),
        &["lamp", "lamp"],
    );
    let p = EasyBuild::PANEL;
    c.open(p)
        .click("Settings")
        .pick("Stacking", "Automatic")
        .click("Done");
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.open(p).write("Z offset", "-0,25");
    c.wait(Duration::from_secs(1));
    for (id, z) in [(1000, 0.75), (1001, 2.25)] {
        let ghost = Ghost::new("lamp", (3, 4))
            .direction(Direction::North)
            .height(z);
        assert!(changed(&c, id, &ghost, cyan(78)));
    }
    for invalid in ["-", "0.001", "-1.01", "78", "81"] {
        c.open(p).write("Z offset", invalid);
        assert!(!c.open(p).shows("Paste here"), "{invalid}");
    }
    c.open(p).write("Z offset", "-1");
    assert!(c.open(p).shows("Paste here"));
    c.open(p).click("Back");
    load(&mut c);
    assert_eq!(c.open(p).value("Z offset"), "0.00");
    no_live_changes(&c);
}

#[test]
fn duplicate_from_edit_in_three_clicks_without_replacing_last_copy() {
    let (mut c, f) = selected_lamp();
    let p = EasyBuild::PANEL;
    c.open(p).click("Duplicate");
    c.wait(Duration::from_secs(5));
    assert!(c.open(p).shows("Paste preview"), "{}", c.open(p).story());
    assert!(c.plugin().latest.is_empty());
    assert!(c.click_tile((3, 4)).is_cancelled());
    c.wait(Duration::from_secs(1));
    no_live_changes(&c);
    c.open(p).click("Paste here");
    c.wait(Duration::from_secs(1));
    assert!(
        c.did(|| Inventory.place_at(-1, (3, 4))),
        "{}",
        c.open(p).story()
    );
    placed(&mut c, owned(-1, "lamp"), 55, (3, 4));
    c.wait(Duration::from_secs(3));
    assert!(c.open(p).shows("Paste again"), "{}", c.open(p).story());
    assert!(!c.did(|| Furniture.pick_up(f.id)));
}

#[test]
fn rotation_on_duplicate_before_pinning_only_turns_the_new_item() {
    let (mut c, f) = selected_lamp();
    let p = EasyBuild::PANEL;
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
    given_lamp(&mut c, 901, (3, 4), Direction::West, 0, 0.);
    c.open(p).click("Duplicate");
    c.wait(Duration::from_secs(5));
    c.open(p).click("Turn left");
    assert!(c.open(p).shows("270°"));
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    no_live_changes(&c);
    c.open(p).click("Paste here");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| GhostId(901).remove()));
    assert!(
        c.did(|| Outgoing::PlaceObject.send("-1 3 4 6".to_string())),
        "{}",
        c.open(p).story()
    );
    assert!(c.plugin().latest.is_empty());
    assert!(!c.did(|| Furniture.pick_up(f.id)));
}

#[test]
fn rotation_on_pinned_paste_rebuilds_ghosts_and_places_the_turned_layout() {
    let save = json!({"furni":[
        {"id":1,"className":"lamp","location":{"x":0,"y":1}},
        {"id":2,"className":"bench","location":{"x":1,"y":0}}
    ]});
    let mut c = room(save, &[]);
    let mut bench = owned(-2, "bench");
    bench.class.width = 3;
    c.when(|| Inventory.furni(), vec![owned(-1, "lamp"), bench]);
    given_lamp(&mut c, 951, (3, 4), Direction::East, 0, 0.);
    c.when(
        || {
            Ghost::new("bench", (4, 5))
                .direction(Direction::East)
                .height(0.)
                .paint(cyan(78))
                .show()
        },
        GhostId(952),
    );
    let p = EasyBuild::PANEL;
    load(&mut c);
    c.open(p).click("Advanced information");
    assert!(c.open(p).shows("4 × 2 tiles"));
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.open(p).click("Turn right");
    assert!(c.did(|| GhostId(1000).remove()));
    c.wait(Duration::from_secs(1));
    let panel = c.open(p).story();
    assert!(
        panel.contains("90°")
            && panel.contains("2 × 4 tiles")
            && panel.contains("Starting tile (3, 4)"),
        "{panel}"
    );
    no_live_changes(&c);
    c.open(p).click("Paste here");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| GhostId(951).remove()) && c.did(|| GhostId(952).remove()));
    assert!(
        c.did(|| Outgoing::PlaceObject.send("-1 3 4 2".to_string())),
        "{}",
        c.open(p).story()
    );
}

#[test]
fn rotation_rechecks_oversized_footprints_and_keeps_cached_preset_unturned() {
    let mut c = room(lamp(), &[]);
    let mut rug = owned(-1, "lamp");
    rug.class.width = 3;
    c.when(|| Inventory.furni(), vec![rug]);
    c.when(|| Room.floor_height((3, 6)), None);
    let p = EasyBuild::PANEL;
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.open(p).shows("Paste here"));
    c.open(p).click("Turn right");
    c.wait(Duration::from_secs(1));
    let story = c.open(p).story();
    assert!(
        story.contains("No floor at (3, 6)") && !story.contains("Paste here"),
        "{story}"
    );
    c.open(p).click("Back");
    assert!(c.plugin().prepared.is_some());
    load(&mut c);
    c.open(p).click("Advanced information");
    let fresh = c.open(p).story();
    assert!(
        fresh.contains("3 × 1 tiles") && !fresh.contains("90°"),
        "{fresh}"
    );
    no_live_changes(&c);
}

fn replacement_preview(old_id: i32, owner_id: i32) -> (Client<EasyBuild>, Furni, Furni) {
    preview_replacing(old_id, owner_id, None)
}

fn preview_replacing(
    old_id: i32,
    owner_id: i32,
    extra: Option<&Furni>,
) -> (Client<EasyBuild>, Furni, Furni) {
    replacing_on(old_id, owner_id, extra, |c, _| {
        c.happens(stack_map(&[]));
    })
}

fn stack_map(blocked: &[(usize, usize)]) -> PacketIn {
    let mut body = [16u32.to_be_bytes(), 256u32.to_be_bytes()].concat();
    body.resize(8 + 512, 0);
    for &(x, y) in blocked {
        body[8 + 2 * (16 * y + x)] = 0x40;
    }
    PacketIn::new(Incoming::HeightMap, body)
}

pub(crate) fn object_policy(id: i32, policy: i32) -> PacketIn {
    use plugins::packets::Write;
    let mut body = Vec::new();
    (id, 3844, 7, 8, 0, "0.0", "0.0").write(&mut body);
    (-1, 0, "0", -1, policy, 42, "").write(&mut body);
    PacketIn::new(Incoming::ObjectAdd, body)
}

fn replacing_on(
    old_id: i32,
    owner_id: i32,
    extra: Option<&Furni>,
    setup: impl FnOnce(&mut Client<EasyBuild>, &mut Vec<Furni>),
) -> (Client<EasyBuild>, Furni, Furni) {
    let mut c = room(
        lamp(),
        if extra.is_some() {
            &["lamp", "lamp"]
        } else {
            &["lamp"]
        },
    );
    if extra.is_some() {
        given_lamp(&mut c, 1001, (4, 4), Direction::North, 0, 0.);
        c.when(|| Room.height((4, 4)), Some(0.));
    }
    c.has_furni("lamp");
    c.when(|| Furniture.states("lamp"), vec![0, 1]);
    let old = Furni {
        id: old_id.into(),
        owner_id,
        class: owned(-7, "stool").class,
        tile: Some((3, 4).into()),
        ..Default::default()
    };
    let sample = Furni {
        id: 45.into(),
        owner_id: 42,
        class: owned(-8, "lamp").class,
        tile: Some((7, 8).into()),
        ..Default::default()
    };
    let mut all: Vec<_> = [&old, &sample].into_iter().chain(extra).cloned().collect();
    setup(&mut c, &mut all);
    let old = all[0].clone();
    let sample = all[1].clone();
    c.when(|| Furniture.all(), all.clone());
    for f in &all {
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.when(|| Furniture.color(f.id), None);
    }
    let p = EasyBuild::PANEL;
    c.open(p)
        .click("Settings")
        .pick("Stacking", "Automatic")
        .click("Done");
    c.command(":ezbuilder");
    c.open(p).pick("Multi-select", "Items");
    c.happens(Click::new(
        Target::Furni(old.clone()),
        old.tile,
        Held::default(),
    ));
    if let Some(other) = extra {
        c.happens(Click::new(
            Target::Furni(other.clone()),
            other.tile,
            Held::default(),
        ));
    }
    c.open(p).click("Expand tools").click("nav_replace");
    assert!(c.open(p).shows("Click one example"));
    c.happens(Click::new(
        Target::Furni(sample.clone()),
        sample.tile,
        Held::default(),
    ));
    c.open(p).story();
    c.wait(Duration::from_secs(3));
    no_live_changes(&c);
    assert!(c.open(p).shows("Place only"), "{}", c.open(p).story());
    assert!(c.open(p).shows("Pickup is permanent"));
    assert!(!c.open(p).shows("Turn right"));
    assert!(c.open(p).shows("Replace & pick up originals"));
    (c, old, sample)
}

#[test]
fn protected_cine_tile_replaces_a_state_one_item_without_a_toggle_or_work_spot() {
    for metadata in [true, false] {
        let (mut c, old, sample) = replacing_on(44, 42, None, |c, all| {
            all[0].state = 1;
            let tile = owned(-1, "cine_tile");
            all[1].class = tile.class.clone();
            c.when(
                || Furniture.class_named("cine_tile"),
                Some(tile.class.clone()),
            );
            c.when(|| Inventory.furni(), vec![tile]);
            if metadata {
                // Pictures of multiple states do not grant permission to toggle.
                c.when(|| Furniture.states("cine_tile"), vec![0, 1]);
                c.happens(object_policy(45, 0));
                assert!(!c.plugin().mover.details[&45].allows_use());
            }
            c.when(|| Room.tiles(), vec![]);
            c.happens(stack_map(&[]));
            let layout =
                json!({"furni":[{"id":1,"className":"cine_tile","location":{"x":0,"y":0}}]});
            mock_preview(c, &layout, (3, 4), 0.);
        });
        let panel = EasyBuild::PANEL;
        c.open(panel).click("Replace & pick up originals");
        c.wait(Duration::from_secs(1));
        assert!(
            c.did(|| Inventory.place_at(-1, (3, 4))),
            "{}",
            c.open(panel).story()
        );
        assert!(!c.did(|| Furniture.pick_up(old.id)));
        placed(&mut c, owned(-1, "cine_tile"), 55, (3, 4));
        let new = Furniture.with_id(55.into()).unwrap();
        c.when(|| Furniture.all(), vec![old.clone(), sample, new.clone()]);
        c.wait(Duration::from_secs(1));
        assert!(!c.did(|| Furniture.use_it(new.id)));
        assert!(
            c.did(|| Furniture.pick_up(old.id)),
            "{}",
            c.open(panel).story()
        );
        assert!(!c.did(|| Furniture.pick_up(new.id)));
    }
}

#[test]
fn newly_placed_protected_piece_returns_from_staging_before_pickup() {
    // The piece uses the spot vacated by the helper to change state.
    let work = (1, 1);
    let (mut c, old, sample) = replacing_on(44, 42, None, |c, all| {
        all[0].state = 1;
        c.happens(object_policy(45, 1));
        c.when(
            || Inventory.furni(),
            vec![owned(-1, "lamp"), owned(-2, "tile_stackmagic")],
        );
        c.when(|| Room.tiles(), vec![work.into()]);
        c.happens(stack_map(&[]));
    });
    let panel = EasyBuild::PANEL;
    c.open(panel).click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-2, work)));
    placed(&mut c, owned(-2, "tile_stackmagic"), 81, work);
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.move_to(81.into(), (3, 4), Direction::North)));
    let mut helper = Furniture.with_id(81.into()).unwrap();
    helper.tile = old.tile;
    c.when(|| Furniture.with_id(helper.id), Some(helper.clone()));
    c.wait(Duration::from_secs(1));
    assert!(
        c.did(|| Inventory.place_at(-1, work)),
        "{}",
        c.open(panel).story()
    );
    // The sample allowed use. Only the new room object reports protection.
    c.happens(object_policy(55, 0));
    placed(&mut c, owned(-1, "lamp"), 55, work);
    let mut new = Furniture.with_id(55.into()).unwrap();
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| Furniture.use_it(new.id)));
    assert!(
        c.did(|| Furniture.move_to(new.id, (3, 4), Direction::North)),
        "{}",
        c.open(panel).story()
    );
    assert!(!c.did(|| Furniture.pick_up(old.id)));
    new.tile = old.tile;
    c.when(|| Furniture.with_id(new.id), Some(new.clone()));
    c.when(|| Furniture.all(), vec![old.clone(), sample, new.clone()]);
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.move_to(helper.id, work, Direction::North)));
    helper.tile = Some(work.into());
    c.when(|| Furniture.with_id(helper.id), Some(helper.clone()));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(helper.id)));
    c.when(|| Furniture.with_id(helper.id), None);
    c.happens(FurniRemoved { furni: helper });
    c.wait(Duration::from_secs(2));
    assert!(!c.did(|| Furniture.use_it(new.id)));
    assert!(
        c.did(|| Furniture.pick_up(old.id)),
        "{}",
        c.open(panel).story()
    );
}

#[test]
fn replace_picks_up_a_roller_before_placing_only_after_the_room_confirms() {
    let p = EasyBuild::PANEL;
    for (id, owner) in [(44, 42), (i32::MAX - 15, 0)] {
        let (mut c, old, sample) = replacing_on(id, owner, None, |c, all| {
            all[0].class = owned(-7, "hc_rllr").class;
            c.happens(stack_map(&[]));
        });
        assert!(c.open(p).shows("each unstackable original"));
        c.open(p).click("Replace & pick up originals");
        c.close(p);
        c.wait(Duration::from_secs(2));
        assert!(c.did(|| Furniture.pick_up(old.id)));
        assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
        c.when(|| Furniture.with_id(old.id), None);
        c.when(|| Furniture.all(), vec![sample.clone()]);
        c.wait(Duration::from_secs(1));
        assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
        placed(&mut c, owned(-1, "lamp"), 55, (3, 4));
        let new = Furniture.with_id(55.into()).unwrap();
        c.when(|| Furniture.all(), vec![sample, new]);
        c.wait(Duration::from_secs(2));
        assert!(c.plugin().importing.is_none());
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("Furniture.pick_up("))
                .count(),
            1
        );
    }
}

#[test]
fn replace_place_only_never_precollects_a_roller() {
    let (mut c, old, _) = replacing_on(44, 42, None, |c, all| {
        all[0].class = owned(-7, "sf_roller").class;
        c.happens(stack_map(&[]));
    });
    c.open(EasyBuild::PANEL).click("Place only");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
    placed(&mut c, owned(-1, "lamp"), 55, (3, 4));
    c.wait(Duration::from_secs(2));
    assert!(!c.did(|| Furniture.pick_up(old.id)));
    assert!(c.open(EasyBuild::PANEL).shows("Pick up 1 original"));
}

#[test]
fn group_admin_can_replace_a_club_roller_but_must_wait_for_its_return() {
    let (mut c, old, _) = replacing_on(i32::MAX - 51, 100, None, |c, all| {
        c.change_room(|r| r.rights = RoomRights::Admin);
        all[0].class = owned(-7, "sf_roller").class;
        c.happens(stack_map(&[]));
    });
    c.open(EasyBuild::PANEL)
        .click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| old.pick_up()));
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    c.when(|| Furniture.with_id(old.id), None);
    c.when(|| Furniture.all(), Vec::new());
    c.happens(FurniRemoved { furni: old });
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
}

#[test]
fn replace_checks_ownership_and_rechecks_the_exact_roller_before_pickup() {
    for owner in [42, 100] {
        let (mut c, mut old, _) = replacing_on(44, owner, None, |c, all| {
            all[0].class = owned(-7, "sf_roller").class;
            c.happens(stack_map(&[]));
        });
        c.open(EasyBuild::PANEL)
            .click("Replace & pick up originals");
        old.tile = Some((9, 9).into());
        c.when(|| Furniture.with_id(old.id), Some(old.clone()));
        c.wait(Duration::from_secs(2));
        no_live_changes(&c);
    }
}

#[test]
fn replace_never_repeats_a_timed_out_pickup_or_drops_on_an_unconfirmed_tile() {
    let (mut c, old, _) = replacing_on(44, 42, None, |c, all| {
        all[0].class = owned(-7, "hc_rllr").class;
        c.happens(stack_map(&[]));
    });
    let p = EasyBuild::PANEL;
    c.open(p).click("Replace & pick up originals");
    c.wait(Duration::from_secs(10));
    assert!(
        c.open(p).shows("Pickup of hc_rllr"),
        "{}",
        c.open(p).story()
    );
    c.open(p).click("Retry");
    c.wait(Duration::from_secs(1));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Furniture.pick_up("))
            .count(),
        1
    );
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    c.when(|| Furniture.with_id(old.id), None);
    c.open(p).click("Retry");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
}

#[test]
fn abort_while_waiting_for_roller_pickup_cancels_the_replacement() {
    let (mut c, old, _) = replacing_on(44, 42, None, |c, all| {
        all[0].class = owned(-7, "hc_rllr").class;
        c.happens(stack_map(&[]));
    });
    c.open(EasyBuild::PANEL)
        .click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(old.id)));
    c.command(":abort");
    c.when(|| Furniture.with_id(old.id), None);
    c.wait(Duration::from_secs(2));
    assert!(c.plugin().importing.is_none());
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    assert!(c.plugin().timer.is_stopped());
}

#[test]
fn water_originals_await_verification_like_other_stackable_pieces() {
    let (mut c, old, _) = replacing_on(44, 42, None, |c, all| {
        all[0].class = owned(-7, "bw_water_2").class;
        c.happens(stack_map(&[]));
    });
    let p = EasyBuild::PANEL;
    assert!(!c.open(p).shows("each unstackable original"));
    c.open(p).click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
    assert!(!c.did(|| Furniture.pick_up(old.id)));
}

#[test]
fn mixed_replacement_waits_for_receipts_before_collecting_the_normal_original() {
    let second = Furni {
        id: 46.into(),
        owner_id: 42,
        tile: Some((4, 4).into()),
        class: owned(-7, "stool").class,
        ..Default::default()
    };
    let (mut c, roller, sample) = replacing_on(44, 42, Some(&second), |c, all| {
        all[0].class = owned(-8, "hc_rllr").class;
        c.happens(stack_map(&[]));
    });
    c.open(EasyBuild::PANEL)
        .click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(roller.id)));
    assert!(!c.did(|| Inventory.place_at(-2, (3, 4))));
    c.when(|| Furniture.with_id(roller.id), None);
    let mut live = vec![sample, second.clone()];
    c.when(|| Furniture.all(), live.clone());
    for (inv, id, tile) in [(-2, 55, (3, 4)), (-1, 56, (4, 4))] {
        c.wait(Duration::from_secs(1));
        assert!(!c.did(|| Furniture.pick_up(second.id)));
        assert!(c.did(|| Inventory.place_at(inv, tile)));
        placed(&mut c, owned(inv, "lamp"), id, tile);
        live.push(Furniture.with_id(id.into()).unwrap());
        c.when(|| Furniture.all(), live.clone());
    }
    c.wait(Duration::from_secs(2));
    assert!(
        c.did(|| Furniture.pick_up(second.id)),
        "{}",
        c.open(EasyBuild::PANEL).story()
    );
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Furniture.pick_up("))
            .count(),
        2
    );
}

#[test]
fn replace_timeout_releases_clicks_and_resumes_with_a_manual_stack_tile() {
    let (mut c, old, sample) = replacing_on(44, 42, None, |c, _| {
        c.when(
            || Inventory.furni(),
            vec![owned(-1, "lamp"), owned(-2, "tile_stackmagic")],
        );
        c.when(|| Room.tiles(), vec![(1, 1).into()]);
        c.happens(stack_map(&[(3, 4)]));
    });
    let p = EasyBuild::PANEL;
    c.open(p).click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-2, (1, 1))));
    c.wait(Duration::from_secs(9));
    assert!(
        c.open(p).shows("No inventory stack tile was confirmed"),
        "{}",
        c.open(p).story()
    );
    assert!(!c.click_tile((1, 1)).is_cancelled());
    let manual = Furni {
        id: 88.into(),
        owner_id: 42,
        tile: Some((1, 1).into()),
        class: owned(-3, "tile_stackmagic").class,
        ..Default::default()
    };
    c.when(|| Furniture.all(), vec![old, sample, manual.clone()]);
    c.when(|| Furniture.with_id(manual.id), Some(manual.clone()));
    c.happens(FurniAdded {
        furni: manual.clone(),
    });
    c.open(p).pick("Stack tile size", "1 × 1").click("Done");
    c.wait(Duration::from_secs(1));
    assert!(
        c.did(|| Furniture.move_to(manual.id, (3, 4), Direction::North)),
        "{}",
        c.open(p).story()
    );
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Inventory.place_at"))
            .count(),
        1
    );
}

#[test]
fn soft_blocker_at_same_height_gets_a_helper_before_replacing() {
    let (mut c, original, _) = replacing_on(44, 42, None, |c, all| {
        all.push(Furni {
            id: 46.into(),
            owner_id: 42,
            tile: Some((3, 4).into()),
            class: owned(-9, "soft_rug").class,
            ..Default::default()
        });
        c.when(
            || Inventory.furni(),
            vec![owned(-1, "lamp"), owned(-2, "tile_stackmagic")],
        );
        c.when(|| Room.tiles(), vec![(1, 1).into()]);
        c.happens(stack_map(&[(3, 4)]));
    });
    let p = EasyBuild::PANEL;
    c.open(p).click("Advanced information");
    assert!(
        c.open(p).shows("Stack tile at (1, 1)"),
        "{}",
        c.open(p).story()
    );
    c.open(p).click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Inventory.place_at(-2, (1, 1))));
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    placed(&mut c, owned(-2, "tile_stackmagic"), 81, (1, 1));
    c.wait(Duration::from_secs(1));
    assert!(
        c.did(|| Furniture.move_to(81.into(), (3, 4), Direction::North)),
        "{}",
        c.open(p).story()
    );
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    let mut helper = Furniture.with_id(81.into()).unwrap();
    helper.tile = Some((3, 4).into());
    c.when(|| Furniture.with_id(81.into()), Some(helper));
    c.wait(Duration::from_secs(1));
    assert!(
        c.did(|| Inventory.place_at(-1, (3, 4))),
        "{}",
        c.open(p).story()
    );
    assert!(!c.did(|| Furniture.pick_up(original.id)));
    assert!(!c.did(|| Furniture.pick_up(46.into())));
    placed(&mut c, owned(-1, "lamp"), 55, (3, 4));
    let mut all = Furniture.all();
    all.push(Furniture.with_id(55.into()).unwrap());
    c.when(|| Furniture.all(), all);
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.move_to(81.into(), (1, 1), Direction::North)));
    let mut returned = Furniture.with_id(81.into()).unwrap();
    returned.tile = Some((1, 1).into());
    c.when(|| Furniture.with_id(81.into()), Some(returned.clone()));
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(81.into())));
    c.when(|| Furniture.with_id(81.into()), None);
    c.happens(FurniRemoved { furni: returned });
    c.wait(Duration::from_secs(2));
    assert!(
        c.did(|| Furniture.pick_up(original.id)),
        "{}",
        c.open(p).story()
    );
    assert!(!c.did(|| Furniture.pick_up(46.into())));
    assert!(!c.did(|| Furniture.pick_up(55.into())));
}

#[test]
fn soft_blocker_update_before_or_after_confirmation_precedes_any_drop() {
    for after_confirm in [false, true] {
        let mut c = room(lamp(), &["lamp", "tile_stackmagic"]);
        let p = EasyBuild::PANEL;
        c.when(|| Room.tiles(), vec![(1, 1).into()]);
        c.open(p)
            .click("Settings")
            .pick("Stacking", "Automatic")
            .click("Done");
        if after_confirm {
            c.happens(stack_map(&[]));
        }
        load(&mut c);
        c.click_tile((3, 4));
        c.wait(Duration::from_secs(1));
        c.open(p).click("Advanced information");
        assert!(c.open(p).shows("No stack tile needed"));
        let update = || PacketIn::new(Incoming::HeightMapUpdate, vec![1, 3, 4, 0x40, 0]);
        if !after_confirm {
            c.happens(update());
        }
        c.open(p).click("Paste here");
        if after_confirm {
            c.happens(update());
        }
        c.wait(Duration::from_secs(1));
        assert!(
            c.did(|| Inventory.place_at(-2, (1, 1))),
            "{}",
            c.open(p).story()
        );
        placed(&mut c, owned(-2, "tile_stackmagic"), 81, (1, 1));
        c.wait(Duration::from_secs(1));
        // The numeric height and furniture list alone both look like bare floor.
        assert!(
            c.did(|| Furniture.move_to(81.into(), (3, 4), Direction::North)),
            "{}",
            c.open(p).story()
        );
        assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    }
}

#[test]
fn soft_blocker_without_a_map_uses_overhangs_and_ignores_unrelated_furniture() {
    let mut c = room(lamp(), &["lamp", "tile_stackmagic"]);
    let p = EasyBuild::PANEL;
    let mut rug = owned(-3, "thin_rug").class;
    rug.length = 2;
    c.when(
        || Furniture.all(),
        vec![Furni {
            id: 21.into(),
            tile: Some((2, 4).into()),
            direction: Direction::East,
            class: rug,
            ..Default::default()
        }],
    );
    c.when(|| Room.tiles(), vec![(1, 1).into()]);
    c.open(p)
        .click("Settings")
        .pick("Stacking", "Automatic")
        .click("Done");
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    c.open(p).click("Advanced information");
    assert!(c.open(p).shows("Stack tile at (1, 1)"));
    c.click_tile((4, 4));
    c.wait(Duration::from_secs(1));
    assert!(c.open(p).shows("No stack tile needed"));
    no_live_changes(&c);
}

#[test]
fn soft_blocker_on_far_end_of_a_turned_paste_requires_a_stack_tile() {
    let mut save = lamp();
    save["furni"][0]["rotation"] = json!(2);
    let mut c = room(save, &[]);
    let mut bench = owned(-1, "lamp");
    bench.class.width = 3;
    c.when(
        || Inventory.furni(),
        vec![bench, owned(-2, "tile_stackmagic4x4")],
    );
    c.happens(stack_map(&[(3, 6)]));
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .pick("Stacking", "Automatic")
        .pick("Stack tile size", "4 × 4")
        .click("Done");
    load(&mut c);
    c.click_tile((3, 4));
    c.wait(Duration::from_secs(1));
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        !story.contains("No stack tile needed") && story.contains("Paste here"),
        "{story}"
    );
    no_live_changes(&c);
}

#[test]
fn replace_in_three_clicks_collects_only_the_verified_original_even_with_panel_closed() {
    for (id, owner) in [(44, 42), (i32::MAX - 15, 0)] {
        let (mut c, old, sample) = replacement_preview(id, owner);
        let p = EasyBuild::PANEL;
        c.open(p).click("Replace & pick up originals");
        c.close(p);
        c.wait(Duration::from_secs(1));
        assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
        assert!(!c.did(|| Furniture.pick_up(old.id)));
        placed(&mut c, owned(-1, "lamp"), 55, (3, 4));
        let new = Furniture.with_id(55.into()).unwrap();
        c.when(
            || Furniture.all(),
            vec![old.clone(), sample.clone(), new.clone()],
        );
        c.wait(Duration::from_secs(3));
        assert!(c.did(|| Furniture.pick_up(old.id)), "{:?}", c.done());
        assert!(!c.did(|| Furniture.pick_up(new.id)));
        assert!(!c.did(|| Furniture.pick_up(sample.id)));
        c.when(|| Furniture.with_id(old.id), None);
        c.wait(Duration::from_secs(1));
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("Furniture.pick_up("))
                .count(),
            1
        );
        assert!(c.plugin().importing.is_none());
        assert!(!c.plugin().mover.running());
    }
}

#[test]
fn automatic_pickup_stops_on_a_changed_original_and_only_user_can_retry() {
    let (mut c, old, sample) = replacement_preview(44, 42);
    let p = EasyBuild::PANEL;
    c.open(p).click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    placed(&mut c, owned(-1, "lamp"), 55, (3, 4));
    let new = Furniture.with_id(55.into()).unwrap();
    let mut moved = old.clone();
    moved.tile = Some((9, 9).into());
    c.when(|| Furniture.all(), vec![moved, sample.clone(), new.clone()]);
    c.wait(Duration::from_secs(3));
    assert!(c.open(p).shows("Originals kept"));
    c.when(|| Furniture.all(), vec![old.clone(), sample, new]);
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| Furniture.pick_up(old.id)));
    c.open(p).click("Pick up 1 original");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(old.id)));
}

#[test]
fn replace_checks_ownership_before_placement() {
    let (mut c, _, _) = replacement_preview(44, 100);
    let p = EasyBuild::PANEL;
    c.open(p).click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    assert!(c.open(p).shows("Use Place only"));
    no_live_changes(&c);
}

#[test]
fn place_only_keeps_originals_and_manual_pickup_rechecks_changes() {
    let (mut c, old, sample) = replacement_preview(44, 42);
    let p = EasyBuild::PANEL;
    c.open(p).click("Place only");
    c.wait(Duration::from_secs(1));
    assert!(
        c.did(|| Inventory.place_at(-1, (3, 4))),
        "{}",
        c.open(p).story()
    );
    placed(&mut c, owned(-1, "lamp"), 55, (3, 4));
    c.wait(Duration::from_secs(3));
    assert!(!c.did(|| Furniture.pick_up(old.id)));
    assert!(
        c.open(p).shows("Pick up 1 original"),
        "{}",
        c.open(p).story()
    );
    // The fourth click explicitly collects originals only after verification.
    assert!(c.open(p).shows("Pickup is permanent"));
    assert!(!c.did(|| Furniture.pick_up(old.id)));
    let new = Furniture.with_id(55.into()).unwrap();
    // A changed replacement must disarm pickup until it matches again.
    let mut changed = new.clone();
    changed.state += 1;
    c.when(
        || Furniture.all(),
        vec![old.clone(), sample.clone(), changed],
    );
    c.open(p).click("Pick up 1 original");
    assert!(!c.did(|| Furniture.pick_up(old.id)));
    c.when(|| Furniture.all(), vec![old.clone(), sample.clone(), new]);
    c.open(p).click("Pick up 1 original");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Furniture.pick_up(old.id)), "{}", c.open(p).story());
    assert!(!c.did(|| Furniture.pick_up(sample.id)));
    c.when(|| Furniture.with_id(old.id), None);
    c.wait(Duration::from_secs(1));
    assert!(!c.plugin().mover.running());
}

#[test]
fn array_uses_the_same_preview_without_writing_to_the_room() {
    let mut c = room(lamp(), &["lamp"; 4]);
    c.has_furni("lamp");
    let f = Furni {
        id: 44.into(),
        owner_id: 42,
        class: owned(-7, "lamp").class,
        tile: Some((7, 8).into()),
        ..Default::default()
    };
    c.when(|| Furniture.all(), vec![f.clone()]);
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.when(|| Furniture.color(f.id), None);
    let p = EasyBuild::PANEL;
    c.open(p)
        .click("Settings")
        .pick("Stacking", "Automatic")
        .click("Done");
    c.command(":ezbuilder");
    c.open(p).pick("Multi-select", "Items");
    c.happens(Click::new(
        Target::Furni(f.clone()),
        f.tile,
        Held::default(),
    ));
    for i in 0..4 {
        given_lamp(
            &mut c,
            1000 + i,
            (3 + (i % 2) as i32, 4 + (i / 2) as i32),
            Direction::North,
            0,
            0.,
        );
    }
    c.open(p)
        .click("Expand tools")
        .click("Build a row, grid or staircase")
        .write("Rows", "2")
        .write("Columns", "2")
        .click("Preview grid");
    c.wait(Duration::from_secs(3));
    assert!(c.open(p).shows("Paste preview"), "{}", c.open(p).story());
    no_live_changes(&c);
}

#[test]
fn replace_two_originals_waits_for_both_receipts_and_picks_each_once() {
    replace_two_originals(false);
}

#[test]
fn replace_tolerates_state_changes_during_placement_and_pickup() {
    replace_two_originals(true);
}

fn replace_two_originals(switch_states: bool) {
    let second = Furni {
        id: 46.into(),
        owner_id: 42,
        tile: Some((4, 4).into()),
        class: owned(-7, "stool").class,
        ..Default::default()
    };
    let (mut c, first, sample) = preview_replacing(44, 42, Some(&second));
    let p = EasyBuild::PANEL;
    c.open(p).click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    let mut all = vec![first.clone(), second.clone(), sample];
    for (inv, id, tile) in [(-2, 55, (3, 4)), (-1, 56, (4, 4))] {
        assert!(c.did(|| Inventory.place_at(inv, tile)), "{:?}", c.done());
        assert!(!c.did(|| Furniture.pick_up(first.id)));
        assert!(!c.did(|| Furniture.pick_up(second.id)));
        placed(&mut c, owned(inv, "lamp"), id, tile);
        all.push(Furniture.with_id(id.into()).unwrap());
        if switch_states && id == 55 {
            all[0].state = 1;
            c.when(|| Furniture.with_id(first.id), Some(all[0].clone()));
        }
        c.when(|| Furniture.all(), all.clone());
        c.wait(Duration::from_secs(2));
    }
    for f in [&first, &second] {
        assert!(c.did(|| Furniture.pick_up(f.id)), "{}", c.open(p).story());
        if switch_states && f.id == first.id {
            // The first pickup changes the next original and its verified replacement.
            for id in [second.id, 56.into()] {
                let mut live = Furniture.with_id(id).unwrap();
                live.state += 1;
                c.when(|| Furniture.with_id(id), Some(live));
            }
        }
        c.when(|| Furniture.with_id(f.id), None);
        c.wait(Duration::from_secs(1));
    }
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("Furniture.pick_up("))
            .count(),
        2
    );
    assert!(!c.plugin().mover.running());
}

#[test]
fn confirmed_swap_has_no_history_controls_or_shortcuts() {
    let (mut c, old, sample) = replacement_preview(44, 42);
    let p = EasyBuild::PANEL;
    c.has_furni("stool");
    c.open(p).click("Replace & pick up originals");
    c.wait(Duration::from_secs(1));
    placed(&mut c, owned(-1, "lamp"), 55, (3, 4));
    let new = Furniture.with_id(55.into()).unwrap();
    c.when(|| Furniture.color(new.id), None);
    c.when(
        || Furniture.all(),
        vec![old.clone(), sample.clone(), new.clone()],
    );
    c.wait(Duration::from_secs(2));
    assert!(c.did(|| Furniture.pick_up(old.id)));
    c.when(|| Furniture.with_id(old.id), None);
    c.when(|| Furniture.all(), vec![sample.clone(), new.clone()]);
    c.wait(Duration::from_millis(450));
    assert!(!c.open(p).shows("undo.png") && !c.open(p).shows("redo.png"));
    c.forget();
    for (key, shift) in [(Key::Z, false), (Key::Y, false), (Key::Z, true)] {
        let held = Held {
            ctrl: true,
            shift,
            alt: false,
        };
        assert!(!c.happens(KeyPress::new(key, held)).is_cancelled());
    }
    c.wait(Duration::from_secs(1));
    no_live_changes(&c);
}

#[test]
fn replace_source_override_does_not_change_preference() {
    let (mut c, _, _) = replacement_preview(44, 42);
    let p = EasyBuild::PANEL;
    c.open(p).pick("Furniture source", "Prefer Builders' Club");
    c.wait(Duration::from_secs(2));
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
    assert_eq!(c.plugin().source, "Inventory only");
    c.open(p).click("Edit replacement");
    assert!(c.open(p).shows("Source · Inventory only"));
}

#[test]
fn force_inventory_by_type_blocks_shortages_in_both_bc_modes() {
    let save = json!({"furni":[
        {"id":1,"className":"lamp","location":{"x":0,"y":0}},
        {"id":2,"className":"lamp","location":{"x":1,"y":0}}
    ]});
    let items = save["furni"].as_array().unwrap();
    let lamps = format!(
        "{} × {}",
        items[0]["className"].as_str().unwrap(),
        items.len()
    );
    let panel = EasyBuild::PANEL;
    for mode in ["Prefer Builders' Club", "Builders' Club only"] {
        let mut c = room(save.clone(), &["lamp"]);
        load(&mut c);
        assert!(!c.open(panel).shows("Force inventory by type"));
        c.open(panel).pick("Furniture source", "Prefer inventory");
        c.wait(Duration::from_secs(10));
        assert!(!c.open(panel).shows("Force inventory by type"));
        c.open(panel).pick("Furniture source", mode);
        c.wait(Duration::from_secs(10));
        c.open(panel)
            .click("Force inventory by type")
            .toggle(&lamps)
            .click("Cancel");
        c.open(panel).click("Force inventory by type");
        assert!(!c.open(panel).is_on(&lamps));
        c.open(panel).toggle(&lamps).click("Done");
        c.wait(Duration::from_secs(2));
        let story = c.open(panel).story();
        assert!(
            story.contains("Not enough inventory") && story.contains("lamp · 1 / 2"),
            "{story}"
        );
        assert!(
            !story.contains("Paste the preset anyway") && !story.contains("Paste here"),
            "{story}"
        );
        assert!(!c.click_tile((3, 4)).is_cancelled());
        c.when(
            || Inventory.furni(),
            vec![owned(-1, "lamp"), owned(-2, "lamp")],
        );
        c.open(panel).click("Check again");
        c.wait(Duration::from_secs(2));
        assert!(c.click_tile((3, 4)).is_cancelled());
        c.wait(Duration::from_secs(1));
        c.open(panel).click("Advanced information");
        assert!(c.open(panel).shows("2 from inventory"));
        c.when(|| Inventory.furni(), vec![owned(-1, "lamp")]);
        c.happens(FurniGone {
            furni: owned(-2, "lamp"),
        });
        c.open(panel).click("Paste here");
        c.wait(Duration::from_secs(2));
        assert!(c.open(panel).shows("Not enough inventory"));
        assert!(!c.done().iter().any(|s| s.contains("Inventory.place_at")));
        c.open(panel).pick("Furniture source", "Inventory only");
        c.wait(Duration::from_secs(2));
        assert!(!c.open(panel).shows("Force inventory by type"));
        assert!(c.open(panel).shows("Paste the preset anyway"));
    }
}
