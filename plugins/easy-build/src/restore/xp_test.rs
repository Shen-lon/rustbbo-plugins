//! A legacy six-piece example with two generated fields from one time add-on.
use super::*;
use crate::{
    EasyBuild, plan,
    preset::{Details, Layout},
};
use plugins::testing::Client;

const XP: &str = r#"{"furni":[{"id":1,"className":"wf_var_user","name":"wf_var_user[0]","rotation":0,"location":{"x":0,"y":0,"z":0.0}},
{"id":2,"className":"wf_xtra_var_lvlup_system","name":"wf_xtra_var_lvlup_system[0]","rotation":0,"location":{"x":0,"y":0,"z":1.2}},
{"id":3,"className":"wf_xtra_var_time_util","name":"wf_xtra_var_time_util[0]","rotation":0,"location":{"x":0,"y":0,"z":1.95}},
{"id":4,"className":"wf_xtra_text_output_variable","name":"wf_xtra_text_output_variable[0]","rotation":0,"location":{"x":1,"y":0,"z":0.0}},
{"id":5,"className":"wf_act_change_var_val","name":"wf_act_change_var_val[0]","rotation":0,"location":{"x":2,"y":0,"z":0.0}},
{"id":6,"className":"wf_xtra_text_output_variable","name":"wf_xtra_text_output_variable[1]","rotation":0,"location":{"x":3,"y":0,"z":0.0}}],
"wired":{"effects":[{"wiredId":5,"config":"","items":[],"secondItems":[],"options":[1,0,0,0,10,-10,0],"variableIds":["s100401-2147400103-1","0"],"furniSources":[0,200],"userSources":[0,200],"delay":0}],"conditions":[],"triggers":[],"selectors":[],
"addons":[{"wiredId":2,"config":"","items":[],"secondItems":[],"options":[2,1,100,50,0],"variableIds":[],"furniSources":[],"userSources":[]},
{"wiredId":3,"config":"","items":[],"secondItems":[],"options":[4,1],"variableIds":[],"furniSources":[],"userSources":[]},
{"wiredId":4,"config":"a","items":[],"secondItems":[],"options":[0,1,0],"variableIds":["s100401-2147400104-2\t1"],"furniSources":[100],"userSources":[0]},
{"wiredId":6,"config":"a","items":[],"secondItems":[],"options":[0,1,0],"variableIds":["s100401-2147400104-0\t1"],"furniSources":[100],"userSources":[0]}],
"variables":[{"wiredId":1,"config":"test","items":[],"secondItems":[],"options":[0,1],"variableIds":[],"furniSources":[],"userSources":[],"variableId":"100401"}],"variables_map":{"test":"100401"}},"bindings":[]}"#;

fn plan_for(p: &mut Preset) -> Recipe {
    let plan = plan::build(p).unwrap();
    let recipe = Recipe::new(p, plan).unwrap();
    recipe.validate_writes(p).unwrap();
    recipe
}

#[test]
fn xp_and_time_use_the_new_addon_ids_in_the_actual_updates() {
    let _client = Client::with(EasyBuild::default());
    let mut preset: Preset = serde_json::from_str(XP).unwrap();
    // Consumers can precede their sources in the captured add-on list.
    preset.wired.addons.rotate_right(2);
    let recipe = plan_for(&mut preset);
    assert_eq!(recipe.sources[&2147400103], 2);
    assert_eq!(recipe.sources[&2147400104], 3);
    let mut run = Run::new((2, 2).into(), 0., None, None);
    // Start at the first WIRED operation with six confirmed placements.
    run.cursor = preset.furni.len();
    run.live = (1..=6).map(|id| (id, 9000 + id)).collect();
    let mut sent = vec![];
    while run.cursor < recipe.steps.len() {
        let cursor = run.cursor;
        run.tick(&preset, &recipe, &[]).unwrap();
        match &run.task {
            Task::Write(w) => {
                assert!(matches!(w.ack, Ack::Waiting(_)));
                let id = i32::from_be_bytes(w.bytes[..4].try_into().unwrap());
                sent.push(id);
                if id == 9002 {
                    let ints: Vec<i32> = w.bytes[4..24]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .copied()
                        .map(i32::from_be_bytes)
                        .collect();
                    assert_eq!(ints, [4, 2, 1, 100, 50]);
                }
                let expected = match id {
                    9004 => Some("s722-9003-2\t1"),
                    9005 => Some("s722-9002-1"),
                    9006 => Some("s722-9003-0\t1"),
                    _ => None,
                };
                if let Some(value) = expected {
                    assert!(w.bytes.windows(value.len()).any(|b| b == value.as_bytes()));
                    assert!(!w.bytes.windows(6).any(|b| b == b"100401"));
                }
                run.receive(&PacketIn::new(Incoming::WiredSaveSuccess, vec![]));
            }
            Task::Read(_) => {
                assert_eq!(sent, [9001, 9002, 9003]);
                let mut packet = PacketIn::new(Incoming::WiredAllVariablesDiffs, vec![]);
                packet.write(((33_i32, true, 0_i32, 1_i32), (42_i32, "722", 0_i32, "test")));
                packet.body.extend_from_slice(&1_i32.to_be_bytes());
                packet.body.extend_from_slice(&1_i32.to_be_bytes());
                packet.body.extend_from_slice(&[0_u8; 10]);
                run.receive(&packet);
            }
            _ => panic!("Expected WIRED or catalog operation"),
        }
        run.tick(&preset, &recipe, &[]).unwrap();
        assert_eq!(run.cursor, cursor + 1);
    }
    assert_eq!(sent, [9001, 9002, 9003, 9004, 9006, 9005]);
    assert_eq!(run.saved, 6);
}

#[test]
fn new_exports_record_the_creator_and_reload_it_without_guessing_from_masks() {
    let _client = Client::with(EasyBuild::default());
    let mut layout = Layout::new(
        vec![Furni {
            id: 8801.into(),
            tile: Some((3, 4).into()),
            class: FurniClass {
                code: "wf_xtra_var_lvlup_system".into(),
                ..Default::default()
            },
            ..Default::default()
        }],
        &Details::default(),
    )
    .unwrap();
    layout
        .add(decode::Definition {
            id: 8801,
            options: vec![2, 1, 100, 50, 0],
            ..Default::default()
        })
        .unwrap();
    let mut reloaded: Preset = serde_json::from_slice(&layout.encode().unwrap()).unwrap();
    let recipe = plan_for(&mut reloaded);
    assert_eq!(recipe.sources[&8801], reloaded.furni[0].id);
    assert_eq!(reloaded.wired.addons[0].options, [2, 1, 100, 50, 0]);
}

#[test]
fn missing_xp_creator_never_retargets_its_consumer() {
    let _c = Client::with(crate::EasyBuild::default());
    let mut p: Preset = serde_json::from_str(XP).unwrap();
    let recipe = plan_for(&mut p);
    let (partial, count) = recipe.available(&p, &BTreeSet::from([2]));
    assert_eq!(count, 1);
    assert!(partial.wired.effects.is_empty());
    assert_eq!(partial.wired.addons.len(), 3);
    let catalog = Catalog {
        map: decode::Parents::from([(
            "test".into(),
            BTreeMap::from([("84".into(), "wf_var_user")]),
        )]),
        ..Default::default()
    };
    let mut map = Variables::new();
    let failure = recipe
        .resolve(
            &p,
            &catalog,
            &mut map,
            &BTreeSet::new(),
            &Ids::from([(3, 9100)]),
            &BTreeSet::new(),
        )
        .unwrap_err();
    assert!(failure.message.contains("field") && failure.message.contains("test"));
    assert!(save::remap_variable(&p.wired.effects[0].variable_ids[0], &map).is_err());
}

#[test]
fn xp_copy_round_trip_handles_overlapping_masks_and_separate_pastes() {
    let _client = Client::with(EasyBuild::default());
    let p: Preset = serde_json::from_str(XP).unwrap();
    let live = [0, 201, 2147400103, 2147400104, 204, 205, 206];
    let furniture = p
        .furni
        .iter()
        .map(|f| Furni {
            id: live[f.id as usize].into(),
            class: FurniClass {
                code: f.class_name.clone(),
                ..Default::default()
            },
            tile: Some((f.location.x + 1, f.location.y + 1).into()),
            height: f.location.z,
            ..Default::default()
        })
        .collect();
    let mut layout = Layout::new(furniture, &Details::default()).unwrap();
    layout.variables().insert("test".into(), "100401".into());
    while let Some(b) = layout.next() {
        let saved = live.iter().position(|&id| id == b.live).unwrap() as i32;
        let row = p
            .wired
            .rows(b.kind)
            .iter()
            .find(|r| r.wired_id == saved)
            .unwrap();
        let mut options = row.options.clone();
        if saved == 2 || saved == 3 {
            options[0] = 7;
        }
        layout
            .add(decode::Definition {
                id: b.live,
                options,
                config: row.config.clone(),
                variable_id: row.variable_id.clone().unwrap_or_default(),
                variable_ids: row.variable_ids.clone(),
                furni_sources: row.furni_sources.clone(),
                user_sources: row.user_sources.clone(),
                ..Default::default()
            })
            .unwrap();
    }
    let mut captured: Preset = serde_json::from_slice(&layout.encode().unwrap()).unwrap();
    let recipe = plan_for(&mut captured);
    let mut map = Variables::new();
    for (variable, xp, time) in [("705", 3001, 3002), ("911", 4001, 4002)] {
        let catalog = Catalog {
            map: decode::Parents::from([(
                "test".into(),
                BTreeMap::from([(variable.into(), "wf_var_user")]),
            )]),
            ..Default::default()
        };
        let configured = Ids::from([
            (recipe.sources[&2147400103], xp),
            (recipe.sources[&2147400104], time),
        ]);
        recipe
            .resolve(
                &captured,
                &catalog,
                &mut map,
                &BTreeSet::new(),
                &configured,
                &BTreeSet::new(),
            )
            .unwrap();
        assert_eq!(map["s100401-2147400103-1"], format!("s{variable}-{xp}-1"));
        assert_eq!(
            map["s100401-2147400104-2\t1"],
            format!("s{variable}-{time}-2\t1")
        );
        assert_eq!(
            map["s100401-2147400104-0\t1"],
            format!("s{variable}-{time}-0\t1")
        );
    }
}
