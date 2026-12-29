//! Existing room dependencies that are outside a copied rectangle.
use super::*;
use crate::{
    EasyBuild,
    area::Area,
    export::{Export, Step},
    plan,
    preset::{Details, Index},
    reader::Reader,
};
use plugins::packets::Write;
use plugins::testing::Client;
use serde_json::json;

const SOURCE: i32 = 2147400101;
const FIELD: &str = "s100301-2147400101-1";
const XP: &str = "wf_xtra_var_lvlup_system";
const OUTPUT: &str = "wf_xtra_text_output_variable";

fn link_client() -> Client<EasyBuild> {
    let mut c = Client::with(EasyBuild::default());
    for code in [
        OUTPUT,
        XP,
        "wf_var_room",
        "wf_cnd_var_val_match",
        "wf_xtra_filter_users_by_var",
    ] {
        c.when(|| Furniture.class_named(code), None);
    }
    c
}

fn piece(id: i32, code: &str, x: i32) -> Furni {
    Furni {
        id: id.into(),
        tile: Some((x, 2).into()),
        class: FurniClass {
            code: code.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn chunk(last: bool, rows: &[(&str, &str, i32, i32)]) -> PacketIn {
    let mut packet = PacketIn::new(Incoming::WiredAllVariablesDiffs, vec![]);
    packet.write((38_i32, last, 0_i32, rows.len() as i32));
    for &(id, name, availability, target) in rows {
        (
            42_i32,
            id,
            i32::from(id.starts_with('s')),
            name,
            availability,
            target,
        )
            .write(&mut packet.body);
        packet.body.extend_from_slice(&[0_u8; 10]);
    }
    packet
}

fn prepare(mut p: Preset) -> (Preset, Recipe) {
    let plan = plan::build(&p).unwrap();
    let recipe = Recipe::new(&mut p, plan).unwrap();
    recipe.validate_writes(&p).unwrap();
    (p, recipe)
}

fn sample(typed: bool) -> (Preset, Recipe) {
    let mut p: Preset = serde_json::from_value(json!({
        "furni":[{"id":8,"className":OUTPUT,"location":{"x":0,"y":0}}],
        "wired":{"variables_map":{"var2":"100301"}, "addons":[{"wiredId":8, "variableIds":[FIELD]}]}
    }))
    .unwrap();
    if typed {
        p.wired.variable_links = Some(crate::preset::VariableLinks {
            room_id: 10,
            classes: Variables::from([("100301".into(), "wf_var_user".into())]),
            creators: BTreeMap::from([(SOURCE, XP.into())]),
        });
    }
    prepare(p)
}

fn catalog(room: i32, rows: &[(&str, &str, i32, i32)]) -> Catalog {
    let mut current = Catalog {
        room: Some(room),
        ..Default::default()
    };
    current.receive(&chunk(true, rows).body);
    assert!(current.done);
    current
}

fn check(
    (p, recipe): &(Preset, Recipe),
    current: &Catalog,
) -> Result<(Variables, BTreeSet<String>), String> {
    let mut map = Variables::from([("stale".into(), "999".into())]);
    let result = recipe.resolve(
        p,
        current,
        &mut map,
        &BTreeSet::new(),
        &Ids::new(),
        &BTreeSet::new(),
    );
    if result.is_err() {
        assert!(map.is_empty());
    }
    result
        .map(|notices| (map, notices))
        .map_err(|error| recipe.link_message(p, (1, 1).into(), error.wired_id, &error.message))
}

#[test]
fn old_var2_output_uses_the_unique_local_field_after_switching_rooms() {
    let _c = link_client();
    let preset = sample(false);
    let current = catalog(
        20,
        &[
            ("72", "var2", 10, 1),
            ("s72-r88-100-1", "remote", 1, 1),
            ("s72-200-11", "other index", 1, 1),
            ("s721-300-1", "other parent", 1, 1),
            ("s72-400-1", "xp", 1, 1),
        ],
    );
    let (map, notes) = check(&preset, &current).unwrap();
    assert_eq!(map[FIELD], "s72-400-1");
    assert_eq!(notes.len(), 1);
    assert!(notes.first().unwrap().contains("var2"));
    let other = catalog(30, &[("74", "var2", 10, 1), ("s74-700-1", "xp", 1, 1)]);
    assert_eq!(check(&preset, &other).unwrap().0[FIELD], "s74-700-1");
    let original = catalog(
        10,
        &[("100301", "var2", 10, 1), ("s100301-700-1", "xp", 1, 1)],
    );
    assert!(check(&preset, &original).unwrap_err().contains("picked up"));
}

#[test]
fn same_room_requires_original_variable_and_creator_then_retry_works() {
    let mut c = link_client();
    let preset = sample(true);
    let wrong_parent = catalog(10, &[("72", "var2", 10, 1), ("s72-400-1", "xp", 1, 1)]);
    let why = check(&preset, &wrong_parent).unwrap_err();
    assert!(why.contains("picked up") && why.contains("User variable") && why.contains("var2"));
    let wrong_box = catalog(
        10,
        &[("100301", "var2", 10, 1), ("s100301-400-1", "xp", 1, 1)],
    );
    let why = check(&preset, &wrong_box).unwrap_err();
    assert!(!why.contains("2147400101") && !why.contains("wf_"));
    for phrase in [
        "Level up system",
        "var2",
        "(1, 1)",
        "Variable placeholder",
        "picked up",
    ] {
        assert!(why.contains(phrase), "{why}");
    }
    c.when(
        || Furniture.with_id(SOURCE.into()),
        Some(piece(SOURCE, XP, 5)),
    );
    let fixed = catalog(10, &[("100301", "var2", 10, 1), (FIELD, "xp", 1, 1)]);
    let (map, notes) = check(&preset, &fixed).unwrap();
    assert_eq!(map[FIELD], FIELD);
    assert!(notes.is_empty());
}

#[test]
fn retry_fetches_a_fresh_catalog_before_placing_or_sending_an_output() {
    let mut c = link_client();
    c.change_room(|r| r.id = 10);
    let (p, recipe) = sample(true);
    let mut run = Run::new((2, 2).into(), 0., None, None);
    run.tick(&p, &recipe, &[]).unwrap();
    run.receive(&chunk(true, &[("100301", "var2", 10, 1)]));
    let error = run.tick(&p, &recipe, &[]).unwrap_err();
    assert!(error.contains("picked up"));
    run.paused = Some(error);
    assert!(run.variables.is_empty() && run.live.is_empty());
    assert_eq!((run.saved, run.cursor), (0, 0));
    run.retry();
    run.tick(&p, &recipe, &[]).unwrap();
    assert!(matches!(run.task, Task::Read(_)));
    c.when(
        || Furniture.with_id(SOURCE.into()),
        Some(piece(SOURCE, XP, 5)),
    );
    run.receive(&chunk(
        true,
        &[("100301", "var2", 10, 1), (FIELD, "xp", 1, 1)],
    ));
    run.tick(&p, &recipe, &[]).unwrap();
    assert_eq!(run.variables[FIELD], FIELD);
    assert_eq!(run.cursor, 1);
    assert!(run.live.is_empty());
    assert!(!c.done().iter().any(|s| s.contains("Linking to it instead")));
}

#[test]
fn copied_reference_and_existing_variable_use_different_creators_in_one_paste() {
    let _c = link_client();
    let (p, recipe) = prepare(
        serde_json::from_value(json!({
            "furni":[
                {"id":1,"className":"wf_var_reference","location":{"x":0,"y":0}},
                {"id":2,"className":"wf_xtra_var_time_util","location":{"x":0,"y":0,"z":1.2}},
                {"id":6,"className":OUTPUT,"location":{"x":2,"y":1}},
                {"id":8,"className":OUTPUT,"location":{"x":2,"y":2}}
            ],
            "wired":{
                "variables_map":{"alias":"51","var2":"100301"},
                "variables":[{"wiredId":1,"config":"alias","variableIds":["98"]}],
                "addons":[{"wiredId":2,"sourceFurniId":43,"options":[4,2]},
                    {"wiredId":6,"variableIds":["s51-43-2\t2"]},
                    {"wiredId":8,"variableIds":[FIELD]}]
            }
        }))
        .unwrap(),
    );
    let current = catalog(
        99,
        &[
            ("77", "alias", 20, 1),
            ("72", "var2", 10, 1),
            ("s72-400-1", "xp", 1, 1),
        ],
    );
    let mut map = Variables::new();
    let notes = recipe
        .resolve(
            &p,
            &current,
            &mut map,
            &BTreeSet::new(),
            &Ids::from([(2, 303)]),
            &BTreeSet::new(),
        )
        .unwrap();
    assert_eq!(map["s51-43-2\t2"], "s77-303-2\t2");
    assert_eq!(map[FIELD], "s72-400-1");
    assert!(!map.contains_key("98"));
    assert_eq!(notes.len(), 1);
}

#[test]
fn wrong_type_or_ambiguous_creator_never_redirects_var2() {
    let mut c = link_client();
    let preset = sample(true);
    for (availability, target) in [(10, 0), (10, -10), (10, -20), (20, 1), (10, 100)] {
        let wrong = catalog(
            11,
            &[
                ("72", "var2", availability, target),
                ("s72-400-1", "xp", 0, 1),
            ],
        );
        assert!(
            check(&preset, &wrong)
                .unwrap_err()
                .contains("User variable")
        );
    }
    let different = catalog(11, &[("72", "Var2", 10, 1), ("s72-400-1", "xp", 0, 1)]);
    assert!(check(&preset, &different).is_err());
    let duplicate = catalog(11, &[("72", "var2", 10, 1), ("73", "var2", 10, 1)]);
    assert!(check(&preset, &duplicate).unwrap_err().contains("unique"));
    let creators = catalog(
        11,
        &[
            ("72", "var2", 10, 1),
            ("s72-400-1", "xp", 0, 1),
            ("s72-401-1", "other", 0, 1),
        ],
    );
    assert!(check(&sample(false), &creators).is_err());
    for id in [400, 401] {
        c.when(|| Furniture.with_id(id.into()), Some(piece(id, XP, 5)));
    }
    assert!(check(&preset, &creators).unwrap_err().contains("Multiple"));
    c.when(
        || Furniture.with_id(400.into()),
        Some(piece(400, "wf_xtra_var_time_util", 5)),
    );
    assert_eq!(check(&preset, &creators).unwrap().0[FIELD], "s72-401-1");
}

#[test]
fn copy_outside_creator_then_paste_across_rooms_sends_one_notice_and_the_live_field() {
    let mut c = link_client();
    c.change_room(|r| r.id = 20);
    let mut selection = Index::with_outside(
        vec![piece(18, OUTPUT, 1), piece(SOURCE, XP, 3)],
        Some(Area::between((1, 2).into(), (1, 2).into())),
        Some(10),
    )
    .unwrap();
    while !selection.process(&Details::default()).unwrap() {}
    let mut job = Export::new(10, selection.layout);
    let now = Duration::from_secs(2);
    assert_eq!(job.step(now, |_| Some(0.)).unwrap(), Step::Wait);
    assert_eq!(job.step(now, |_| None).unwrap(), Step::Variables);
    let vars = chunk(
        true,
        &[("100301", "var2", 10, 1), ("100302", "unused", 10, 0)],
    );
    job.receive(vars.name, &vars.body, now);
    assert_eq!(job.step(now, |_| None).unwrap(), Step::Open(18));
    job.layout
        .add(decode::Definition {
            id: 18,
            variable_ids: vec![format!("{FIELD}\t2"), FIELD.into()],
            ..Default::default()
        })
        .unwrap();
    assert_eq!(job.step(now, |_| None).unwrap(), Step::Save);
    let mut reader = Reader::new(job.layout.encode().unwrap()).unwrap();
    while !reader.batch().unwrap() {}
    let (p, recipe) = prepare(reader.preset);
    let identity = p.wired.variable_links.as_ref().unwrap();
    assert_eq!(identity.room_id, 10);
    assert_eq!(identity.classes.len(), 1);
    assert_eq!(identity.classes["100301"], "wf_var_user");
    assert_eq!(identity.creators[&SOURCE], XP);

    let mut run = Run::new((2, 2).into(), 0., None, None);
    c.when(|| Furniture.with_id(400.into()), Some(piece(400, XP, 5)));
    run.tick(&p, &recipe, &[]).unwrap();
    run.receive(&chunk(
        false,
        &[("72", "var2", 10, 1), ("s72-400-1\t0", "xp", 1, 1)],
    ));
    assert!(!run.tick(&p, &recipe, &[]).unwrap());
    assert!(run.variables.is_empty());
    run.receive(&chunk(
        true,
        &[("73", "var2", 10, 0), ("s73-600-1", "other", 1, 0)],
    ));
    run.tick(&p, &recipe, &[]).unwrap();
    assert_eq!(run.variables[FIELD], "s72-400-1");
    assert_eq!(run.variables[&format!("{FIELD}\t2")], "s72-400-1\t2");
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("same name and type") && s.contains("var2"))
            .count(),
        1
    );
    assert!(!c.is_open(EasyBuild::PANEL));
    assert!(matches!(recipe.steps[run.cursor], Op::Place(_)));
    run.live.insert(p.furni[0].id, 999);
    run.cursor += 1;
    run.tick(&p, &recipe, &[]).unwrap();
    let Task::Write(w) = run.task else {
        panic!("Expected output")
    };
    let expected = b"s72-400-1\t2";
    assert!(w.bytes.windows(expected.len()).any(|b| b == expected));
    assert!(!w.bytes.windows(6).any(|b| b == b"100301"));
}

#[test]
fn removed_room_variable_skips_only_its_consumers_and_never_uses_a_namesake() {
    let _c = link_client();
    let (p, recipe) = prepare(
        serde_json::from_value(json!({
            "furni":[
                {"id":1,"className":"wf_var_room","location":{"x":0,"y":0}},
                {"id":2,"className":OUTPUT,"location":{"x":1,"y":0}},
                {"id":3,"className":OUTPUT,"location":{"x":2,"y":0}},
                {"id":4,"className":"lamp","location":{"x":3,"y":0}},
                {"id":5,"className":"wf_act_call_stacks","location":{"x":4,"y":0}}
            ],
            "wired":{
                "variables":[{"wiredId":1,"config":"points"}],
                "variables_map":{"points":"51","other":"52"},
                "addons":[{"wiredId":2,"variableIds":["51"]},{"wiredId":3,"variableIds":["52"]}],
                "effects":[{"wiredId":5,"items":[4]}]
            }
        }))
        .unwrap(),
    );
    let mut run = Run::new((1, 1).into(), 0., None, None);
    run.cursor = recipe
        .steps
        .iter()
        .position(|op| matches!(op, Op::Save(Kind::Variable, _)))
        .unwrap();
    for (saved, id, code) in [(1, 100, "wf_var_room"), (4, 400, "lamp")] {
        run.live.insert(saved, id);
        run.confirmed.insert(id, saved);
        let f = piece(id, code, 0);
        run.removed(&f);
        run.removed(&f);
    }
    run.retry();
    assert!(run.lost_item() && !run.can_skip());
    run.continue_without_removed(&p, &recipe);
    assert_eq!(run.skipped, 2);
    assert!(run.paused.is_none());
    assert_eq!(run.removals.blocked, BTreeSet::from([1, 2, 5]));
    assert!(!run.tick(&p, &recipe, &[]).unwrap());
    assert_eq!(run.skipped, 3);
    assert!(matches!(recipe.steps[run.cursor], Op::Refresh));
    run.task = Task::Read(catalog(1, &[("55", "points", 0, 1), ("56", "other", 0, 1)]));
    run.tick(&p, &recipe, &[]).unwrap();
    assert_eq!(run.variables, Variables::from([("52".into(), "56".into())]));
}

#[test]
fn removal_during_a_snapshot_never_sends_the_staged_write() {
    let mut c = link_client();
    let (p, recipe) = prepare(
        serde_json::from_value(json!({
            "furni":[
                {"id":1,"className":"lamp","location":{"x":0,"y":0}},
                {"id":2,"className":"wf_act_match_to_sshot","location":{"x":1,"y":0}}
            ],
            "wired":{"effects":[{"wiredId":2,"items":[1]}]},
            "bindings":[{"wiredId":2,"furniId":1,"rotation":2}]
        }))
        .unwrap(),
    );
    let mut run = Run::new((1, 1).into(), 0., None, None);
    run.cursor = recipe.steps.len() - 1;
    run.confirmed = Ids::from([(100, 1), (200, 2)]);
    run.live = Ids::from([(1, 100), (2, 200)]);
    let lamp = piece(100, "lamp", 1);
    c.when(|| Furniture.with_id(lamp.id), Some(lamp.clone()));
    assert!(!run.tick(&p, &recipe, &[]).unwrap());
    assert!(matches!(&run.task, Task::Write(w) if matches!(w.ack, Ack::Staging)));
    c.when(|| Furniture.with_id(lamp.id), None);
    run.removed(&lamp);
    run.continue_without_removed(&p, &recipe);
    assert!(run.tick(&p, &recipe, &[]).unwrap());
    assert_eq!(run.skipped, 2);
    assert!(!c.done().iter().any(|s| s.contains("UpdateAction")));
}

#[test]
fn skipping_a_duplicate_excludes_subvariables_and_preserves_unrelated_settings() {
    let _c = link_client();
    let (p, recipe) = prepare(
        serde_json::from_value(json!({
            "furni":[
                {"id":1,"className":"wf_var_room","location":{"x":0,"y":0}},
                {"id":2,"className":OUTPUT,"location":{"x":1,"y":0}},
                {"id":3,"className":OUTPUT,"location":{"x":2,"y":0}},
                {"id":4,"className":"wf_act_change_var_val","location":{"x":3,"y":0}}
            ],
            "wired":{
                "variables":[{"wiredId":1,"config":"points"}],
                "variables_map":{"points":"100301","other":"52"},
                "addons":[{"wiredId":2,"variableIds":[FIELD]},{"wiredId":3,"variableIds":["52"]}],
                "effects":[{"wiredId":4,"variableIds":["52","100301"]}]
            }
        }))
        .unwrap(),
    );
    let mut run = Run::new((1, 1).into(), 0., None, None);
    run.cursor = recipe
        .steps
        .iter()
        .position(|op| matches!(op, Op::Save(Kind::Variable, _)))
        .unwrap();
    run.task = Task::Read(catalog(1, &[("55", "points", 0, 1)]));
    run.paused = Some(run.conflicts.pause(&p, &recipe, 0));
    run.choose_variable(&p, &recipe, VariableAction::Reuse);
    assert!(run.paused.is_some());
    run.choose_variable(&p, &recipe, VariableAction::Skip);
    assert_eq!(run.removals.blocked, BTreeSet::from([1, 2, 4]));
    assert_eq!(run.skipped, 1);
    assert!(matches!(recipe.steps[run.cursor], Op::Refresh));
    run.task = Task::Read(catalog(1, &[("55", "points", 0, 1), ("56", "other", 0, 1)]));
    run.tick(&p, &recipe, &[]).unwrap();
    assert_eq!(run.variables, Variables::from([("52".into(), "56".into())]));
}

// A missing external context must not erase the mappings of unrelated user
// variables, regardless of which WIRED is visited first.
fn mixed_links() -> (Preset, Recipe) {
    prepare(serde_json::from_value(json!({
        "furni":[
            {"id":1,"className":"wf_var_user","location":{"x":0,"y":0}},
            {"id":2,"className":"wf_cnd_var_val_match","location":{"x":1,"y":0}},
            {"id":3,"className":"wf_cnd_var_val_match","location":{"x":1,"y":1}},
            {"id":4,"className":"wf_xtra_filter_users_by_var","location":{"x":2,"y":0}},
            {"id":5,"className":"wf_act_call_stacks","location":{"x":3,"y":0}}
        ],
        "wired":{
            "variables":[{"wiredId":1,"config":"score","variableId":"51"}],
            "variables_map":{"score":"51","round":"52"},
            "variableLinks":{"roomId":10,"classes":{"51":"wf_var_user","52":"wf_var_context"}},
            "conditions":[{"wiredId":2,"variableIds":["52"]},{"wiredId":3,"variableIds":["51","52"]}],
            "addons":[{"wiredId":4,"variableIds":["51","0"]}],
            "effects":[{"wiredId":5,"variableIds":["0","-1"]}]
        }
    })).unwrap())
}

fn at_refresh(recipe: &Recipe, catalog: Catalog) -> Run {
    let mut run = Run::new((1, 1).into(), 0., None, None);
    run.cursor = recipe
        .steps
        .iter()
        .position(|op| matches!(op, Op::Refresh))
        .unwrap();
    run.task = Task::Read(catalog);
    run
}

#[test]
fn skip_missing_context_keeps_the_user_filter_and_skips_only_its_two_conditions() {
    let _c = link_client();
    let (p, mut recipe) = mixed_links();
    for _ in 0..2 {
        let mut run = at_refresh(&recipe, catalog(20, &[("704", "score", 10, 1)]));
        run.conflicts.reused.insert(0, "704".to_owned());
        let refresh = run.cursor;
        run.variables.insert("52".into(), "stale".into());
        let error = run.tick(&p, &recipe, &[]).unwrap_err();
        assert!(error.contains("round"));
        assert!(run.variables.is_empty());
        run.paused = Some(error);
        assert!(run.skip(&p, &recipe));
        assert_eq!(run.cursor, refresh);
        assert_eq!(run.removals.blocked, BTreeSet::from([2, 3]));
        assert!(matches!(run.task, Task::Read(_)));
        run.tick(&p, &recipe, &[]).unwrap();
        assert_eq!(
            run.variables,
            Variables::from([("51".into(), "704".into())])
        );
        assert_eq!(run.skipped, 0);
        run.live.insert(4, 1004);
        run.cursor = recipe
            .steps
            .iter()
            .position(|op| matches!(op, Op::Save(Kind::Addon, 0)))
            .unwrap();
        run.tick(&p, &recipe, &[]).unwrap();
        let Task::Write(w) = &run.task else {
            panic!("Expected a linked filter")
        };
        assert!(w.bytes.windows(3).any(|s| s == b"704"));
        run.task = Task::Idle;
        for i in [0, 1] {
            run.cursor = recipe
                .steps
                .iter()
                .position(|op| matches!(op,Op::Save(Kind::Condition,j) if *j==i))
                .unwrap();
            run.tick(&p, &recipe, &[]).unwrap();
            assert!(matches!(run.task, Task::Idle));
        }
        assert_eq!(run.skipped, 2);
        recipe.steps[refresh + 1..].reverse();
    }
}

#[test]
fn skip_unavailable_catalog_never_uses_an_incomplete_chunk_or_blocks_builtins() {
    let _c = link_client();
    let (p, recipe) = mixed_links();
    let mut reply = catalog(20, &[("704", "score", 10, 1)]);
    reply.done = false;
    reply.error = Some("incomplete".into());
    let mut run = at_refresh(&recipe, reply);
    let pos = run.cursor;
    run.paused = Some(run.tick(&p, &recipe, &[]).unwrap_err());
    assert!(run.skip(&p, &recipe));
    assert_eq!(run.cursor, pos + 1);
    assert_eq!(run.removals.blocked, BTreeSet::from([2, 3, 4]));
    assert!(run.variables.is_empty());
}

#[test]
fn skip_missing_field_preserves_parent_and_distinct_siblings() {
    let _c = link_client();
    let (p, recipe) = prepare(
        serde_json::from_value(json!({
            "furni":[
                {"id":1,"className":OUTPUT,"location":{"x":0,"y":0}},
                {"id":2,"className":OUTPUT,"location":{"x":1,"y":0}},
                {"id":3,"className":OUTPUT,"location":{"x":2,"y":0}},
                {"id":4,"className":OUTPUT,"location":{"x":3,"y":0}}
            ],
            "wired":{"variables_map":{"score":"51"},"addons":[
                {"wiredId":1,"variableIds":["s51-r10-88-1\t2"]},
                {"wiredId":2,"variableIds":["s51-r10-88-1\t0"]},
                {"wiredId":3,"variableIds":["s51-r10-88-2\t1"]},
                {"wiredId":4,"variableIds":["51"]}
            ]}
        }))
        .unwrap(),
    );
    let mut run = at_refresh(
        &recipe,
        catalog(
            20,
            &[("704", "score", 10, 1), ("s704-r10-88-2", "level", 1, 1)],
        ),
    );
    run.paused = Some(run.tick(&p, &recipe, &[]).unwrap_err());
    assert!(run.skip(&p, &recipe));
    assert_eq!(run.removals.blocked, BTreeSet::from([1, 2]));
    run.tick(&p, &recipe, &[]).unwrap();
    assert_eq!(run.variables["51"], "704");
    assert_eq!(run.variables["s51-r10-88-2\t1"], "s704-r10-88-2\t1");
}

#[test]
fn link_failures_and_skip_notices_name_the_variable_and_locate_the_box() {
    let mut c = link_client();
    let (p, recipe) = mixed_links();
    let code = "wf_cnd_var_val_match";
    let class = FurniClass {
        code: code.into(),
        name: "Compare values".into(),
        ..Default::default()
    };
    c.when(|| Furniture.class_named(code), Some(class.clone()));
    let mut run = at_refresh(&recipe, catalog(20, &[("704", "score", 10, 1)]));
    run.origin = (7, 8).into();
    let error = run.tick(&p, &recipe, &[]).unwrap_err();
    assert!(
        error.contains("‘round’ (Context variable)")
            && error.contains("Compare values at (8,")
            && error.contains("retry"),
        "{error}"
    );
    for raw in ["wf_", "WIRED #", "room ID", "704"] {
        assert!(!error.contains(raw), "{error}");
    }
    run.paused = Some(error);
    assert!(run.variable_skip_hint().unwrap().contains("only WIREDs"));
    assert!(run.skip(&p, &recipe));
    assert!(
        c.done()
            .iter()
            .any(|call| call.contains("Skipped 2 WIREDs linked to ‘round’."))
    );
    assert!(
        !c.done()
            .iter()
            .any(|call| call.contains("Refreshing variable IDs"))
    );
}

#[test]
fn missing_mapping_at_write_uses_the_saved_name_and_tile_instead_of_ids() {
    let _c = link_client();
    let (p, recipe) = mixed_links();
    let mut run = Run::new((5, 6).into(), 0., None, None);
    run.live.insert(4, 1004);
    run.cursor = recipe
        .steps
        .iter()
        .position(|op| matches!(op, Op::Save(Kind::Addon, 0)))
        .unwrap();
    let why = run.tick(&p, &recipe, &[]).unwrap_err();
    assert!(
        why.contains("‘score’") && why.contains("Users with highest/lowest variable at (7, 6)"),
        "{why}"
    );
    assert!(!why.contains("51") && !why.contains("1004") && !why.contains("wf_"));
}

#[test]
fn placeholder_rejection_distinguishes_blank_and_named_fields_on_one_tile() {
    let mut c = link_client();
    let (p, recipe) = prepare(
        serde_json::from_value(json!({
            "furni":[
                {"id":1,"className":OUTPUT,"location":{"x":0,"y":0}},
                {"id":2,"className":OUTPUT,"location":{"x":0,"y":0,"z":1.0}}
            ],
            "wired":{"addons":[
                {"wiredId":1,"config":"","variableIds":["0"]},
                {"wiredId":2,"config":"amount\tdelimiter","variableIds":["52"]}
            ],"variables_map":{"points":"52"}}
        }))
        .unwrap(),
    );
    let mut run = Run::new((6, 8).into(), 0., None, None);
    run.live = Ids::from([(1, 100), (2, 200)]);
    run.variables.insert("52".into(), "90".into());
    run.cursor = recipe.steps.len() - 2;
    for key in [
        "wiredfurni.error.placeholder.name_length",
        "wiredfurni.error.placeholder.delimiter_empty",
    ] {
        c.when(|| Hotel.text(key), None);
        run.tick(&p, &recipe, &[]).unwrap();
        let mut packet = PacketIn::new(Incoming::WiredValidationError, vec![]);
        packet.write((key, 0_i32));
        run.receive(&packet);
        let why = run.tick(&p, &recipe, &[]).unwrap_err();
        assert!(
            why.contains("Variable placeholder at (6, 8)") && !why.contains("wiredfurni"),
            "{why}"
        );
        if run.skipped == 0 {
            assert!(
                why.contains("blank placeholder name") && why.contains("Skip"),
                "{why}"
            );
        } else {
            assert!(
                why.contains("$amount")
                    && why.contains("‘points’")
                    && why.contains("separator")
                    && !why.contains("delimiter"),
                "{why}"
            );
        }
        run.paused = Some(why);
        assert!(run.skip(&p, &recipe));
        assert!(run.error_code.is_none());
    }
    assert_eq!(run.skipped, 2);
}
