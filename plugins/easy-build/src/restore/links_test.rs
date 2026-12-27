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
    let result = recipe.resolve(p, current, &mut map, &BTreeSet::new(), &Ids::new());
    if result.is_err() {
        assert!(map.is_empty());
    }
    result.map(|notices| (map, notices))
}

#[test]
fn old_var2_output_uses_the_unique_local_field_after_switching_rooms() {
    let _c = Client::with(EasyBuild::default());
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
    let mut c = Client::with(EasyBuild::default());
    let preset = sample(true);
    let wrong_parent = catalog(10, &[("72", "var2", 10, 1), ("s72-400-1", "xp", 1, 1)]);
    let why = check(&preset, &wrong_parent).unwrap_err();
    assert!(why.contains("picked up") && why.contains("wf_var_user") && why.contains("var2"));
    let wrong_box = catalog(
        10,
        &[("100301", "var2", 10, 1), ("s100301-400-1", "xp", 1, 1)],
    );
    let why = check(&preset, &wrong_box).unwrap_err();
    for phrase in [XP, "var2", "WIRED #8", OUTPUT, "picked up", "2147400101"] {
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
    let mut c = Client::with(EasyBuild::default());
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
    let _c = Client::with(EasyBuild::default());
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
        )
        .unwrap();
    assert_eq!(map["s51-43-2\t2"], "s77-303-2\t2");
    assert_eq!(map[FIELD], "s72-400-1");
    assert!(!map.contains_key("98"));
    assert_eq!(notes.len(), 1);
}

#[test]
fn wrong_type_or_ambiguous_creator_never_redirects_var2() {
    let mut c = Client::with(EasyBuild::default());
    let preset = sample(true);
    for (availability, target) in [(10, 0), (10, -10), (10, -20), (20, 1), (10, 100)] {
        let wrong = catalog(
            11,
            &[
                ("72", "var2", availability, target),
                ("s72-400-1", "xp", 0, 1),
            ],
        );
        assert!(check(&preset, &wrong).unwrap_err().contains("wf_var_user"));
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
    let mut c = Client::with(EasyBuild::default());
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
    assert!(!c.is_open(EasyBuild::PASTE_ISSUE));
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
