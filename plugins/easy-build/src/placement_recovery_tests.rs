use super::*;

const REMEMBER: &str = "Remember my choice for this paste";

fn paused(mode: &str, count: i32, force: bool) -> Client<EasyBuild> {
    let lamps = (0..count)
        .map(|x| json!({"id":x+1,"className":"lamp","location":{"x":x,"y":0}}))
        .collect::<Vec<_>>();
    let save = json!({"furni":lamps});
    let mut c = room(save, &["lamp"]);
    let mut lamp = owned(-1, "lamp");
    lamp.class.name = "Reading lamp".into();
    let force_label = format!("{} × {count}", lamp.class.name);
    c.builders_lend("lamp");
    c.when(|| Furniture.class_named("lamp"), Some(lamp.class.clone()));
    c.when(|| Inventory.find("lamp"), Some(lamp));
    c.when(|| Inventory.is_loaded(Belongings::Furni), true);
    load(&mut c);
    if mode != "Inventory only" {
        c.open(EasyBuild::PANEL).pick("Furniture source", mode);
        c.wait(Duration::from_secs(8));
    }
    if force {
        c.open(EasyBuild::PANEL)
            .click("Force inventory by type")
            .toggle(&force_label)
            .click("Done");
        c.wait(Duration::from_secs(2));
    }
    assert!(
        c.click_tile((3, 4)).is_cancelled(),
        "{}",
        c.open(EasyBuild::PANEL).story()
    );
    c.wait(Duration::from_secs(1));
    c.open(EasyBuild::PANEL).click("Paste here");
    c.wait(Duration::from_secs(11));
    let story = c.open(EasyBuild::PANEL).story();
    for label in [
        "Retry",
        "Skip",
        "Stop pasting",
        REMEMBER,
        "Reading lamp (lamp)",
        "(3, 4)",
        "Z 0.00",
    ] {
        assert!(story.contains(label), "{label} missing from {story}");
    }
    c
}

#[test]
fn fallback_buttons_respect_exclusive_modes_and_forced_classes() {
    for (mode, force) in [
        ("Inventory only", false),
        ("Builders' Club only", false),
        ("Prefer Builders' Club", true),
    ] {
        let mut c = paused(mode, 1, force);
        let story = c.open(EasyBuild::PANEL).story();
        assert!(
            !story.contains("Use inventory") && !story.contains("Use Builders' Club"),
            "{story}"
        );
    }
}

#[test]
fn preferred_inventory_failure_offers_one_club_drop_then_confirms_it() {
    let mut c = paused("Prefer inventory", 1, false);
    assert!(!c.open(EasyBuild::PANEL).shows("Use inventory"));
    c.open(EasyBuild::PANEL).click("Use Builders' Club");
    c.wait(Duration::from_secs(3));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("place_lent_at"))
            .count(),
        1,
        "{}",
        c.open(EasyBuild::PANEL).story()
    );
    let f = Furni {
        id: (i32::MAX - 71).into(),
        class: owned(-1, "lamp").class,
        tile: Some((3, 4).into()),
        ..Default::default()
    };
    c.when(|| Furniture.with_id(f.id), Some(f.clone()));
    c.happens(FurniAdded { furni: f });
    c.wait(Duration::from_secs(2));
    assert!(
        c.open(EasyBuild::PANEL).shows("Paste complete"),
        "{}",
        c.open(EasyBuild::PANEL).story()
    );
}

#[test]
fn preferred_bc_failure_can_use_inventory_after_a_final_recheck() {
    let mut c = paused("Prefer Builders' Club", 1, false);
    assert!(!c.open(EasyBuild::PANEL).shows("Use Builders' Club"));
    c.open(EasyBuild::PANEL).click("Use inventory");
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
    c.wait(Duration::from_secs(2));
    assert!(
        c.did(|| Inventory.place_at(-1, (3, 4))),
        "{}",
        c.open(EasyBuild::PANEL).story()
    );
    placed(&mut c, owned(-1, "lamp"), 72, (3, 4));
    c.wait(Duration::from_secs(2));
    assert!(
        c.open(EasyBuild::PANEL).shows("Paste complete"),
        "{}",
        c.open(EasyBuild::PANEL).story()
    );
}

#[test]
fn remembering_skip_keeps_trying_the_preferred_source_for_later_items() {
    let mut c = paused("Prefer Builders' Club", 2, false);
    c.open(EasyBuild::PANEL).toggle(REMEMBER).click("Skip");
    c.wait(Duration::from_secs(12));
    let story = c.open(EasyBuild::PANEL).story();
    assert!(!story.contains(REMEMBER), "{story}");
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("place_lent_at"))
            .count(),
        2,
        "{story}"
    );
}

#[test]
fn remembered_retry_cannot_spin_or_send_a_second_request() {
    let mut c = paused("Prefer Builders' Club", 1, false);
    c.open(EasyBuild::PANEL).toggle(REMEMBER).click("Retry");
    c.wait(Duration::from_secs(14));
    assert!(c.open(EasyBuild::PANEL).shows("Retry"));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("place_lent_at"))
            .count(),
        1
    );
}

#[test]
fn remembered_inventory_switch_rechecks_stock_and_never_changes_the_preference() {
    let mut c = paused("Prefer Builders' Club", 2, false);
    c.open(EasyBuild::PANEL)
        .toggle(REMEMBER)
        .click("Use inventory");
    c.wait(Duration::from_secs(3));
    assert!(c.did(|| Inventory.place_at(-1, (3, 4))));
    c.when(|| Inventory.find("lamp"), Some(owned(-2, "lamp")));
    c.when(|| Inventory.furni(), vec![owned(-2, "lamp")]);
    placed(&mut c, owned(-1, "lamp"), 72, (3, 4));
    c.wait(Duration::from_secs(10));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("place_lent_at"))
            .count(),
        2
    );
    assert!(
        c.did(|| Inventory.place_at(-2, (4, 4))),
        "{}",
        c.open(EasyBuild::PANEL).story()
    );
    placed(&mut c, owned(-2, "lamp"), 73, (4, 4));
    c.wait(Duration::from_secs(2));
    assert!(c.open(EasyBuild::PANEL).shows("Paste complete"));
    assert_eq!(c.plugin().source, "Inventory only"); // original global setting
}

#[test]
fn lost_stock_at_the_switch_does_not_repeat_the_initial_loan() {
    let mut c = paused("Prefer Builders' Club", 1, false);
    c.when(|| Inventory.find("lamp"), None);
    c.when(|| Inventory.furni(), vec![]);
    c.open(EasyBuild::PANEL)
        .toggle(REMEMBER)
        .click("Use inventory");
    let story = c.open(EasyBuild::PANEL).story();
    assert!(story.contains("No spare copy in inventory"), "{story}");
    assert!(!c.open(EasyBuild::PANEL).is_on(REMEMBER));
    c.open(EasyBuild::PANEL).click("Retry");
    c.wait(Duration::from_secs(7));
    assert_eq!(
        c.done()
            .iter()
            .filter(|s| s.contains("place_lent_at"))
            .count(),
        1
    );
    assert!(!c.did(|| Inventory.place_at(-1, (3, 4))));
}
