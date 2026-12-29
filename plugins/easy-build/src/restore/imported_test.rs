//! Imported fields keep the source room and add-on even if a local ID collides.
use super::*;
use crate::{EasyBuild, plan};
use plugins::packets::Write;
use plugins::testing::Client;
use serde_json::json;

fn build() -> (Preset, Recipe) {
    let mut preset: Preset = serde_json::from_value(json!({
        "furni":[
            {"id":1,"className":"wf_var_reference","location":{"x":0,"y":0}},
            {"id":2,"className":"wf_xtra_text_output_variable","location":{"x":1,"y":0}},
            {"id":3,"className":"wf_xtra_var_import","location":{"x":0,"y":0,"z":1.2}},
            {"id":4,"className":"wf_act_change_var_val","location":{"x":2,"y":0}},
            {"id":5,"className":"wf_var_reference","location":{"x":3,"y":0}},
            {"id":6,"className":"wf_xtra_var_import","location":{"x":3,"y":0,"z":1.2}}
        ],
        "wired":{
            "variables_map":{"points":"100101","class":"100102"},
            "variables":[
                {"wiredId":1,"config":"points","variableIds":["100201"]},
                {"wiredId":5,"config":"class","variableIds":["100202"]}
            ],
            "addons":[
                {"wiredId":2,"variableIds":["s100101-r90000001-2147400101-1\t1","s100101-r90000001-2147400101-0"]},
                {"wiredId":3,"options":[1,1,1]},
                {"wiredId":6,"options":[1,1,1]}
            ],
            "effects":[{"wiredId":4,"variableIds":["s100102-r90000001-2147400102-0","s100102-r90000001-2147400102-1"]}]
        }
    })).unwrap();
    let recipe = prepare(&mut preset);
    (preset, recipe)
}

fn prepare(p: &mut Preset) -> Recipe {
    let plan = plan::build(p).unwrap();
    let recipe = Recipe::new(p, plan).unwrap();
    recipe.validate_writes(p).unwrap();
    recipe
}

fn chunk(last: bool, rows: &[(&str, i32, &str)]) -> PacketIn {
    let mut packet = PacketIn::new(Incoming::WiredAllVariablesDiffs, vec![]);
    packet.write((33_i32, last, 0_i32, rows.len() as i32));
    for &(id, kind, name) in rows {
        (42_i32, id, kind, name).write(&mut packet.body);
        (20_i32, 1_i32).write(&mut packet.body);
        packet.body.extend_from_slice(&[0_u8; 10]);
    }
    packet
}

const FIELDS: [&str; 4] = [
    "s81-r90000001-2147400101-1",
    "s81-r90000001-2147400101-0",
    "s92-r90000001-2147400102-0",
    "s92-r90000001-2147400102-1",
];

#[test]
fn import_addons_precede_refresh_and_both_consumers_use_the_exact_catalog_fields() {
    let _client = Client::with(EasyBuild::default());
    let (p, recipe) = build();
    let mut run = Run::new((2, 2).into(), 0., None, None);
    run.live = (1..=6).map(|id| (id, 9000 + id)).collect();
    run.cursor = p.furni.len();
    for (id, expected) in [(1, "100201"), (5, "100202"), (3, ""), (6, "")] {
        run.tick(&p, &recipe, &[]).unwrap();
        let Task::Write(w) = &run.task else {
            panic!("Expected declaration or import")
        };
        assert_eq!(&w.bytes[..4], &(9000_i32 + id).to_be_bytes());
        if !expected.is_empty() {
            assert!(
                w.bytes
                    .windows(expected.len())
                    .any(|b| b == expected.as_bytes())
            );
        }
        run.receive(&PacketIn::new(Incoming::WiredSaveSuccess, vec![]));
        run.tick(&p, &recipe, &[]).unwrap();
    }
    run.tick(&p, &recipe, &[]).unwrap();
    assert!(matches!(run.task, Task::Read(_)));
    run.receive(&chunk(false, &[("81", 0, "points"), ("92", 0, "class")]));
    assert!(!run.tick(&p, &recipe, &[]).unwrap());
    run.receive(&chunk(
        true,
        &[
            ("s81-r90000001-2147400101-1\t0", 1, "a"),
            (FIELDS[1], 1, "b"),
            (FIELDS[2], 1, "c"),
            (FIELDS[3], 1, "d"),
        ],
    ));
    run.tick(&p, &recipe, &[]).unwrap();
    for (id, expected) in [
        (9002_i32, ["s81-r90000001-2147400101-1\t1", FIELDS[1]]),
        (9004, [FIELDS[2], FIELDS[3]]),
    ] {
        run.tick(&p, &recipe, &[]).unwrap();
        let Task::Write(w) = &run.task else {
            panic!("Expected consumer")
        };
        assert_eq!(&w.bytes[..4], &id.to_be_bytes());
        for value in expected {
            assert!(w.bytes.windows(value.len()).any(|b| b == value.as_bytes()));
        }
        run.receive(&PacketIn::new(Incoming::WiredSaveSuccess, vec![]));
        run.tick(&p, &recipe, &[]).unwrap();
    }
    assert_eq!(run.saved, 6);
}

#[test]
fn reject_wrong_room_missing_parent_and_field_then_resolve_on_retry() {
    let mut c = Client::with(EasyBuild::default());
    c.when(
        || Furniture.class_named("wf_xtra_text_output_variable"),
        None,
    );
    let (p, recipe) = build();
    let mut catalog = Catalog {
        map: decode::Parents::from([(
            "class".into(),
            BTreeMap::from([("92".into(), "wf_var_reference")]),
        )]),
        subvariables: FIELDS[1..].iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let mut map = Variables::new();
    let resolve = |catalog: &Catalog, map: &mut Variables| {
        recipe.resolve(
            &p,
            catalog,
            map,
            &BTreeSet::new(),
            &Ids::new(),
            &BTreeSet::new(),
        )
    };
    let error = resolve(&catalog, &mut map).unwrap_err();
    assert_eq!(error.wired_id, Some(2));
    let why = recipe.link_message(&p, (0, 0).into(), error.wired_id, &error.message);
    assert!(why.contains("points") && why.contains("Variable placeholder"));
    catalog.map.insert(
        "points".into(),
        BTreeMap::from([("81".into(), "wf_var_reference")]),
    );
    catalog.subvariables.extend([
        "s81-r123-2147400101-1".into(),
        "s81-2147400101-1".into(),
        "s81-r90000001-999-1".into(),
    ]);
    let error = resolve(&catalog, &mut map).unwrap_err();
    assert_eq!(error.wired_id, Some(2));
    let why = recipe.link_message(&p, (0, 0).into(), error.wired_id, &error.message);
    assert!(
        why.contains("points")
            && why.contains("Import variable")
            && why.contains("Variable placeholder")
    );
    assert!(save::remap_variable(&p.wired.addons[0].variable_ids[0], &map).is_err());
    catalog.subvariables.insert(FIELDS[0].into());
    resolve(&catalog, &mut map).unwrap();
    assert_eq!(
        map[&p.wired.addons[0].variable_ids[0]],
        format!("{}\t1", FIELDS[0])
    );
}

#[test]
fn local_creator_can_share_an_external_id_even_in_a_partial_paste() {
    let (mut p, _) = build();
    p.furni.push(
        serde_json::from_value(json!({
            "id":7,"className":"wf_xtra_var_lvlup_system","location":{"x":0,"y":0,"z":2}
        }))
        .unwrap(),
    );
    p.wired.addons.push(
        serde_json::from_value(json!({
            "wiredId":7,"sourceFurniId":2147400101,"options":[2,1,100,50,0]
        }))
        .unwrap(),
    );
    p.wired.effects[0]
        .variable_ids
        .push("s100101-2147400101-1".into());
    let recipe = prepare(&mut p);
    let catalog = Catalog {
        map: decode::Parents::from([
            (
                "points".into(),
                BTreeMap::from([("81".into(), "wf_var_reference")]),
            ),
            (
                "class".into(),
                BTreeMap::from([("92".into(), "wf_var_reference")]),
            ),
        ]),
        subvariables: FIELDS.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let mut map = Variables::new();
    recipe
        .resolve(
            &p,
            &catalog,
            &mut map,
            &BTreeSet::new(),
            &Ids::from([(7, 123)]),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(map["s100101-2147400101-1"], "s81-123-1");
    assert_eq!(
        map[&p.wired.addons[0].variable_ids[0]],
        format!("{}\t1", FIELDS[0])
    );
    let (partial, skipped) = recipe.available(&p, &BTreeSet::from([7]));
    assert_eq!(skipped, 1);
    assert!(partial.wired.effects.is_empty());
    assert_eq!(partial.wired.addons[0].wired_id, 2);
}
