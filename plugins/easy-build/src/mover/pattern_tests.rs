use super::*;

#[test]
fn protected_samples_omit_state_in_both_modes_beside_an_editable_sample() {
    let mut old = lamp(1, 2, 2, 0.);
    old.state = 1;
    let mut fixed = lamp(2, 7, 8, 0.);
    fixed.class.code = "cine_tile".into();
    fixed.state = 4;
    let editable = lamp(3, 8, 8, 0.);
    let mut c = room(&[old.clone(), fixed.clone(), editable.clone()]);
    for f in [&fixed, &editable] {
        c.when(|| Furniture.color(f.id), None);
    }
    let details = crate::preset::Details::from([
        (
            2,
            crate::details::Detail {
                id: 2,
                usage_policy: 0,
                ..Default::default()
            },
        ),
        (
            3,
            crate::details::Detail {
                id: 3,
                usage_policy: 1,
                ..Default::default()
            },
        ),
    ]);
    start(&mut c);
    pick(&mut c, &old);
    let panel = EasyBuild::PANEL;
    c.open(panel).click("nav_replace").click("Pick area");
    c.click_tile((7, 8));
    c.click_tile((8, 8));
    for expected in ["1", "0"] {
        let job = c.plugin().mover.replacement(&details).unwrap();
        let data: serde_json::Value = serde_json::from_slice(&job.bytes).unwrap();
        let pieces = data["furni"].as_array().unwrap();
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0]["className"], "cine_tile");
        assert!(pieces[0].get("state").is_none());
        assert_eq!(pieces[1]["state"], expected);
        c.open(panel).toggle("Force original state");
    }
}

#[test]
fn replace_four_bc_blocks_preserves_the_sample_in_area_and_item_modes() {
    // In room coordinates north, east, west, south are the four corners.
    let mut tile = lamp(1, 2, 3, 1.25);
    tile.class.width = 2;
    tile.class.length = 2;
    tile.direction = Direction::West;
    tile.state = 7;
    let red = Color::rgb(255, 0, 0);
    let blue = Color::rgb(0, 0, 255);
    let green = Color::rgb(0, 255, 0);
    let colors = [red, Color::WHITE, Color::WHITE, blue];
    let dirs = [
        Direction::North,
        Direction::East,
        Direction::West,
        Direction::South,
    ];
    let mut items = vec![tile.clone()];
    for (i, &dir) in dirs.iter().enumerate() {
        let n = i as i32;
        let mut f = lamp(i32::MAX - 30 - n, 9 + n % 2, 10 + n / 2, 4.);
        f.class.code = "bc_block_1_recolorable".into();
        f.direction = dir;
        f.state = n;
        items.push(f);
    }
    let samples = &items[1..];
    let mut c = room(&items);
    c.when(
        || Furniture.states("bc_block_1_recolorable"),
        (0..=7).collect(),
    );
    c.when(|| Wired.can_edit(), true);
    c.when(|| Inventory.furni(), vec![]);
    c.when(|| Furniture.color(tile.id), Some(green));
    c.when(
        || Furniture.class_named(&samples[0].class.code),
        Some(samples[0].class.clone()),
    );
    let mut expected = Vec::new();
    for (i, f) in samples.iter().enumerate() {
        c.when(|| Furniture.color(f.id), Some(colors[i]));
        c.when(
            || Furniture.palette(f.id),
            vec![green, red, blue, Color::WHITE],
        );
        let n = i as i32;
        let ghost = Ghost::new(&f.class.code, (2 + n % 2, 3 + n / 2))
            .direction(dirs[i])
            .state(n)
            .height(1.25)
            .tint(colors[i])
            .paint(crate::style::Style::default().paint().unwrap());
        c.when(|| ghost.show(), GhostId(400 + i as u32));
        expected.push(ghost);
    }
    let panel = EasyBuild::PANEL;
    start(&mut c);
    pick(&mut c, &tile);
    c.open(panel)
        .click("Expand tools")
        .click("nav_replace")
        .click("Pick area");
    // Drag backwards with empty margins on all sides.
    c.click_tile((12, 13));
    c.click_tile((7, 8));
    assert!(c.open(panel).shows("Anchor (9, 10)"));
    let job = c.plugin().mover.replacement(&c.plugin().data).unwrap();
    assert_eq!(job.origin, tile.tile.unwrap());
    let data: crate::preset::Preset = serde_json::from_slice(&job.bytes).unwrap();
    assert_eq!(data.furni.len(), 4);
    assert_eq!(data.recolorables.len(), 4);
    for (i, f) in data.furni.iter().enumerate() {
        let n = i as i32;
        assert_eq!(
            (f.location.x, f.location.y, f.location.z),
            (n % 2, n / 2, 1.25)
        );
        assert_eq!(f.rotation, dirs[i] as u8);
        assert_eq!(f.state.as_deref(), Some("7"));
        assert_eq!(data.recolorables[i]["furniId"], f.id);
        assert_eq!(
            crate::placement::saved_rgb(&data.recolorables[i]).unwrap(),
            crate::colors::channels(colors[i])
        );
    }
    c.open(panel).click("Clear pattern").click("Pick items");
    for i in [3, 0, 2, 1] {
        pick(&mut c, &samples[i]);
    }
    assert_eq!(
        c.plugin()
            .mover
            .replacement(&c.plugin().data)
            .unwrap()
            .bytes,
        job.bytes
    );
    c.open(panel).toggle("Force original state");
    let other = c.plugin().mover.replacement(&c.plugin().data).unwrap();
    let data: crate::preset::Preset = serde_json::from_slice(&other.bytes).unwrap();
    assert_eq!(
        data.furni
            .iter()
            .map(|f| f.preview_state())
            .collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    c.open(panel).click("Preview replacements");
    c.wait(Duration::from_secs(2));
    // The test SDK returns IDs only for the exact initial ghost calls.
    // Repainting those IDs also checks that changing opacity preserves the tint.
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .slide("Opacity (%)", 65)
        .click("Done");
    for (i, ghost) in expected.iter().enumerate() {
        let id = GhostId(400 + i as u32);
        assert!(
            c.did(|| id.change(&ghost.clone().opacity(65))),
            "Missing {ghost:?}"
        );
    }
    assert!(!c.did(|| Furniture.pick_up(tile.id)));
    c.open(panel).click("Edit replacement");
    assert_eq!(
        c.plugin()
            .mover
            .replacement(&c.plugin().data)
            .unwrap()
            .bytes,
        other.bytes
    );
}

#[test]
fn replace_sparse_pattern_reanchors_when_a_piece_is_removed() {
    let items = [lamp(1, 1, 1, 3.), lamp(2, 8, 6, 2.5), lamp(3, 6, 8, 2.)];
    let mut c = room(&items);
    for f in &items {
        c.when(|| Furniture.color(f.id), None);
    }
    start(&mut c);
    let panel = EasyBuild::PANEL;
    c.open(panel)
        .tab("Build tools")
        .click("nav_replace")
        .toggle("Whole room")
        .click("Pick original type");
    pick(&mut c, &items[0]);
    c.open(panel).click("Pick items");
    pick(&mut c, &items[1]);
    pick(&mut c, &items[2]);
    // The corner (6,6) is empty. Neither same-type sample is an original.
    let job = c.plugin().mover.replacement(&c.plugin().data).unwrap();
    assert_eq!(job.originals, [items[0].clone()]);
    assert_eq!(job.origin, (1, 1).into());
    let data: crate::preset::Preset = serde_json::from_slice(&job.bytes).unwrap();
    assert_eq!(
        data.furni
            .iter()
            .map(|f| (f.location.x, f.location.y, f.location.z))
            .collect::<Vec<_>>(),
        [(2, 0, 3.5), (0, 2, 3.)]
    );
    pick(&mut c, &items[2]);
    let job = c.plugin().mover.replacement(&c.plugin().data).unwrap();
    let data: crate::preset::Preset = serde_json::from_slice(&job.bytes).unwrap();
    let at = &data.furni[0].location;
    assert_eq!((at.x, at.y, at.z), (0, 0, 3.));
}

#[test]
fn replace_one_example_can_use_the_samples_state_before_the_first_click() {
    let mut original = lamp(1, 2, 3, 1.);
    original.direction = Direction::South;
    original.state = 7;
    let mut sample = lamp(2, 10, 9, 2.);
    sample.class.code = "bc_block_1_recolorable".into();
    sample.direction = Direction::East;
    sample.state = 2;
    let mut c = room(&[original.clone(), sample.clone()]);
    let blue = Color::rgb(0, 0, 255);
    c.when(|| Furniture.color(sample.id), Some(blue));
    c.when(
        || Furniture.class_named(&sample.class.code),
        Some(sample.class.clone()),
    );
    c.when(|| Inventory.furni(), vec![]);
    c.when(|| Wired.can_edit(), true);
    let ghost = Ghost::new(&sample.class.code, (2, 3))
        .direction(Direction::East)
        .height(1.)
        .state(2)
        .tint(blue)
        .paint(crate::style::Style::default().paint().unwrap());
    c.when(|| ghost.show(), GhostId(701));
    start(&mut c);
    pick(&mut c, &original);
    c.open(EasyBuild::PANEL)
        .click("Expand tools")
        .click("nav_replace")
        .toggle("Force original state");
    pick(&mut c, &sample);
    c.open(EasyBuild::PANEL).story();
    c.wait(Duration::from_secs(2));
    c.open(EasyBuild::PANEL)
        .click("Settings")
        .slide("Opacity (%)", 65)
        .click("Done");
    assert!(c.did(|| GhostId(701).change(&ghost.clone().opacity(65))));
    assert!(!c.did(|| Furniture.pick_up(original.id)));
}
