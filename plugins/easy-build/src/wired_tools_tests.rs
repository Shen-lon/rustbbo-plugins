//! Drive the real tabs, permission events, timer and room overlays together.
use super::*;
use plugins::overlay::{Anchor, Drawing};

const TAB: &str = "WIRED tools";
const ALL: &str = "Show all connections *";
const SELECT: &str = "Link WIRED to its selection";
const VARIABLE: &str = "Link WIRED to variable box";
const REVERSE: &str = "Link furni to WIRED *";
const TICK: Duration = Duration::from_millis(400);
const ADDON: &str = "wf_xtra_or_eval";

fn visitor(items: Vec<Furni>) -> Client<EasyBuild> {
    let mut c = builder(items);
    c.change_room(|room| room.rights = RoomRights::Visitor);
    c.when(|| Wired.can_edit(), false);
    c.when(|| Camera.zoom(), Zoom::Normal);
    c.when(|| Camera.is_mirrored(), false);
    c
}

fn permission(read: bool) -> PacketIn {
    PacketIn::new(Incoming::WiredPermissions, vec![0, u8::from(read)])
}

fn start(items: Vec<Furni>, toggle: &str) -> Client<EasyBuild> {
    let mut c = visitor(items);
    c.happens(permission(true));
    c.open(EasyBuild::PANEL).tab(TAB).toggle(toggle);
    c
}

fn point(c: &mut Client<EasyBuild>, target: &Furni) {
    c.happens(Hover {
        target: Target::Furni(target.clone()),
    });
}

fn lines(c: &mut Client<EasyBuild>, from: FurniId) -> Vec<FurniId> {
    let mut ids = c
        .drawn()
        .iter()
        .filter_map(|m| match (&m.at, &m.drawing) {
            (
                Anchor::Furni(start),
                Drawing::Line {
                    to: Anchor::Furni(end),
                    ..
                },
            ) if *start == from => Some(*end),
            _ => None,
        })
        .collect::<Vec<_>>();
    ids.sort();
    ids
}

fn opens(c: &Client<EasyBuild>) -> usize {
    c.done()
        .iter()
        .filter(|s| s.starts_with("Packets.send(Open,"))
        .count()
}

fn definition(id: i32, variable: Option<&str>, ids: Vec<&str>) -> PacketIn {
    let mut body = Vec::new();
    (
        5,
        vec![202, 202, id],
        vec![203, -202],
        300,
        id,
        variable.unwrap_or(""),
    )
        .write(&mut body);
    (0, ids, 0, 0, 1, true).write(&mut body);
    (0, 0, 0, 0, false, 0, 0).write(&mut body);
    PacketIn::new(
        if variable.is_some() {
            Incoming::WiredFurniVariable
        } else {
            Incoming::WiredFurniAddon
        },
        body,
    )
}

#[test]
fn forward_links_read_once_deduplicate_both_lists_and_stop_when_idle() {
    let box_a = item(601, ADDON, 9);
    let mut c = start(vec![box_a.clone(), item(602, ADDON, 10)], SELECT);
    assert!(c.plugin().timer.is_stopped());
    point(&mut c, &box_a);
    c.wait(TICK);
    assert!(c.did(|| Outgoing::Open.send(601)));
    assert!(!c.did(|| Outgoing::Open.send(602)));
    assert!(!c.happens(addon(602)).is_cancelled());
    assert!(c.happens(definition(601, None, vec![])).is_cancelled());
    c.wait(TICK);
    let wall = FurniId {
        number: 202,
        on_wall: true,
    };
    assert_eq!(lines(&mut c, box_a.id), [202.into(), wall, 203.into()]);
    c.happens(Hover {
        target: Target::Nothing,
    });
    assert!(lines(&mut c, box_a.id).is_empty());
    point(&mut c, &box_a);
    c.wait(TICK);
    assert!(c.plugin().timer.is_stopped());
    assert_eq!(opens(&c), 1, "{:?}", c.done());
    c.happens(FurniRemoved {
        furni: item(202, "lamp", 1),
    });
    assert_eq!(lines(&mut c, box_a.id), [wall, 203.into()]);
}

#[test]
fn reverse_reuses_forward_cache_tracks_removals_and_stops_on_abort() {
    let a = item(601, ADDON, 0);
    let b = item(602, ADDON, 1);
    let lamp = item(202, "lamp", 2);
    let mut c = start(vec![a.clone(), b.clone(), lamp.clone()], SELECT);
    point(&mut c, &a);
    c.wait(TICK);
    assert!(c.happens(addon(601)).is_cancelled());
    c.open(EasyBuild::PANEL).toggle(REVERSE);
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Outgoing::Open.send(602)));
    assert!(c.happens(addon(602)).is_cancelled());
    point(&mut c, &lamp);
    c.wait(TICK);
    assert_eq!(lines(&mut c, lamp.id), [a.id, b.id]);
    assert!(c.plugin().timer.is_stopped());
    assert_eq!(opens(&c), 2);
    c.happens(FurniRemoved { furni: a });
    assert_eq!(lines(&mut c, lamp.id), [b.id]);
    c.happens(FurniAdded {
        furni: item(603, ADDON, 6),
    });
    c.wait(TICK);
    assert!(c.did(|| Outgoing::Open.send(603)));
    c.command(":abort");
    assert!(c.plugin().timer.is_stopped());
    assert!(!c.happens(addon(603)).is_cancelled());
    assert!(lines(&mut c, lamp.id).is_empty());
}

#[test]
fn variable_links_wait_for_catalog_and_only_inspect_declarations() {
    let a = item(601, ADDON, 0);
    let v = item(603, "wf_var_user", 1);
    let mut c = start(vec![a.clone(), item(602, ADDON, 2), v.clone()], VARIABLE);
    point(&mut c, &a);
    c.wait(TICK);
    assert!(
        c.happens(definition(
            601,
            None,
            vec!["s85-r10-72-1\t2", "s85-7-0", "0", "~12"]
        ))
        .is_cancelled()
    );
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Outgoing::WiredGetAllVariablesDiffs.send(0i32)));
    assert!(c.did(|| Outgoing::Open.send(603)));
    assert!(!c.did(|| Outgoing::Open.send(602)));
    assert!(
        c.happens(definition(603, Some("score"), vec![]))
            .is_cancelled()
    );
    let mut part = PacketIn::new(Incoming::WiredAllVariablesDiffs, vec![]);
    part.write((33_i32, false, 0_i32, 1_i32));
    (42_i32, "85", 0_i32, "score", 10_i32, 1_i32).write(&mut part.body);
    part.body.extend_from_slice(&[0_u8; 10]);
    assert!(!c.happens(part).is_cancelled());
    assert!(lines(&mut c, a.id).is_empty());
    assert!(!c.happens(variables(true)).is_cancelled());
    assert_eq!(lines(&mut c, a.id), [v.id]);
    c.wait(TICK);
    assert!(c.plugin().timer.is_stopped());
    c.happens(permission(false));
    assert!(lines(&mut c, a.id).is_empty());
    assert!(
        c.open(EasyBuild::PANEL)
            .shows("You need WIRED inspection rights in this room.")
    );
}

#[test]
fn read_only_access_is_confirmed_before_opening_and_cleared_on_exit() {
    let a = item(601, ADDON, 2);
    let mut c = visitor(vec![a.clone()]);
    let panel = c.open(EasyBuild::PANEL).tab(TAB).story();
    assert!(
        panel.contains(SELECT) && panel.contains(VARIABLE) && panel.contains(REVERSE),
        "{panel}"
    );
    assert!(c.did(|| Wired.ask_variables()));
    point(&mut c, &a);
    c.wait(TICK);
    assert!(!c.did(|| Outgoing::Open.send(601)));
    c.happens(WiredVariables { variables: vec![] });
    c.open(EasyBuild::PANEL).toggle(SELECT);
    point(&mut c, &a);
    c.wait(TICK);
    assert!(c.did(|| Outgoing::Open.send(601)));
    c.happens(permission(false));
    assert!(!c.happens(addon(601)).is_cancelled());
    c.happens(WiredVariables { variables: vec![] });
    assert_eq!(c.plugin().wired_read, Some(false));
    c.happens(RoomLeft { id: 1 });
    assert_eq!(c.plugin().wired_read, None);
    assert!(lines(&mut c, a.id).is_empty());
}

#[test]
fn manual_editors_are_not_swallowed_and_new_edits_invalidate_links() {
    let a = item(601, ADDON, 0);
    let mut c = start(vec![a.clone()], SELECT);
    point(&mut c, &a);
    c.wait(TICK);
    let mut open = PacketOut::new(Outgoing::Open, vec![]);
    open.write(601i32);
    // The host observes the plugin's own outgoing packet first.
    assert!(!c.happens(open.clone()).is_cancelled());
    assert!(!c.happens(open).is_cancelled());
    assert!(!c.happens(addon(601)).is_cancelled());
    assert_eq!(lines(&mut c, a.id), [202.into()]);
    let mut update = PacketOut::new(Outgoing::UpdateAddon, vec![]);
    update.write(601i32);
    c.happens(update);
    c.happens(PacketIn::new(Incoming::WiredSaveSuccess, vec![]));
    assert!(lines(&mut c, a.id).is_empty());
    c.wait(TICK);
    assert!(c.happens(definition(601, None, vec![])).is_cancelled());
    assert_eq!(lines(&mut c, a.id).len(), 3);
}

#[test]
fn stopping_reverse_and_late_replies_do_not_start_more_requests() {
    let mut c = start(vec![item(601, ADDON, 1), item(602, ADDON, 2)], REVERSE);
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Outgoing::Open.send(601)));
    c.open(EasyBuild::PANEL).toggle(REVERSE);
    assert!(c.happens(addon(601)).is_cancelled());
    c.wait(Duration::from_secs(1));
    assert!(!c.did(|| Outgoing::Open.send(602)));
    assert!(c.plugin().timer.is_stopped());
    c.open(EasyBuild::PANEL).toggle(REVERSE);
    c.wait(Duration::from_secs(6));
    assert!(c.plugin().timer.is_stopped());
    assert!(c.open(EasyBuild::PANEL).shows("Retry missing boxes"));
    c.open(EasyBuild::PANEL).click("Retry missing boxes");
    c.wait(TICK);
    assert!(c.happens(addon(602)).is_cancelled());
}

#[test]
fn own_open_is_not_a_manual_window_and_unrelated_reads_can_overlap() {
    let a = item(601, ADDON, 0);
    let b = item(602, ADDON, 1);
    let mut c = start(vec![a.clone(), b.clone()], REVERSE);
    c.wait(Duration::from_secs(1));
    for id in [601i32, 602] {
        let mut open = PacketOut::new(Outgoing::Open, vec![]);
        open.write(id);
        assert!(!c.happens(open).is_cancelled());
    }
    assert!(!c.happens(addon(602)).is_cancelled());
    assert!(c.happens(addon(601)).is_cancelled());
    c.wait(TICK);
    assert_eq!(opens(&c), 1);
    let lamp = item(202, "lamp", 3);
    point(&mut c, &lamp);
    assert_eq!(lines(&mut c, lamp.id), [a.id, b.id]);
    c.open(EasyBuild::PANEL).click("Refresh links");
    c.wait(Duration::from_secs(1));
    assert_eq!(opens(&c), 2);
    assert!(lines(&mut c, lamp.id).is_empty());
}

#[test]
fn only_the_latest_hover_is_queued_and_the_wired_tab_does_not_capture_clicks() {
    let a = item(601, ADDON, 0);
    let b = item(602, ADDON, 1);
    let mut c = start(vec![a.clone(), b.clone()], SELECT);
    point(&mut c, &a);
    point(&mut c, &b);
    c.wait(TICK);
    assert!(!c.did(|| Outgoing::Open.send(601)));
    assert!(c.did(|| Outgoing::Open.send(602)));
    assert!(!c.click_tile((5, 6)).is_cancelled());
    assert!(
        !c.happens(PacketIn::new(Incoming::WiredFurniAddon, vec![0]))
            .is_cancelled()
    );
    assert!(c.happens(addon(602)).is_cancelled());
    c.wait(TICK);
    c.happens(RoomLeft { id: 1 });
    c.happens(permission(true));
    c.open(EasyBuild::PANEL).tab(TAB).toggle(SELECT);
    point(&mut c, &b);
    assert!(lines(&mut c, b.id).is_empty());
    c.wait(TICK);
    assert_eq!(opens(&c), 2);
}

#[test]
fn reverse_scan_is_single_flight_and_renders_all_matching_boxes() {
    let mut c = start(
        (1..=12).map(|id| item(600 + id, ADDON, id)).collect(),
        REVERSE,
    );
    c.wait(Duration::from_secs(2));
    assert_eq!(opens(&c), 1);
    for id in 601..=612 {
        assert!(c.happens(addon(id)).is_cancelled());
        c.wait(TICK);
    }
    let lamp = item(202, "lamp", 1);
    for _ in 0..3 {
        point(&mut c, &lamp);
        assert_eq!(lines(&mut c, lamp.id).len(), 12);
        c.wait(TICK);
    }
    assert_eq!(opens(&c), 12);
    assert!(c.plugin().timer.is_stopped());
    // Change the next room snapshot without sending an add event. Re-enabling
    // reverse links should reuse the roster until the player requests a refresh.
    c.when(|| Furniture.all(), vec![item(699, ADDON, 0)]);
    c.open(EasyBuild::PANEL).toggle(REVERSE);
    c.open(EasyBuild::PANEL).toggle(REVERSE);
    c.wait(Duration::from_secs(1));
    assert_eq!(opens(&c), 12);
    c.open(EasyBuild::PANEL).click("Refresh links");
    c.wait(Duration::from_secs(1));
    assert!(c.did(|| Outgoing::Open.send(699)));
}

#[test]
fn variable_links_choose_only_the_local_alias_and_reject_duplicate_declarations() {
    let source = item(601, ADDON, 0);
    let alias = item(602, "wf_var_reference", 1);
    let other = item(603, "wf_var_user", 2);
    let mut c = start(vec![source.clone(), alias.clone(), other.clone()], VARIABLE);
    point(&mut c, &source);
    c.wait(TICK);
    assert!(c.happens(definition(601, None, vec!["85"])).is_cancelled());
    c.wait(Duration::from_secs(1));
    let mut catalog = PacketIn::new(Incoming::WiredAllVariablesDiffs, vec![]);
    catalog.write((33_i32, true, 0_i32, 2_i32));
    for (id, availability) in [("85", 20_i32), ("99", 10_i32)] {
        (42_i32, id, 0_i32, "score", availability, 1_i32).write(&mut catalog.body);
        catalog.body.extend_from_slice(&[0_u8; 10]);
    }
    let _ = c.happens(catalog.clone());
    assert!(
        c.happens(definition(602, Some("score"), vec!["99"]))
            .is_cancelled()
    );
    c.wait(TICK);
    assert!(
        c.happens(definition(603, Some("score"), vec![]))
            .is_cancelled()
    );
    assert_eq!(lines(&mut c, source.id), [alias.id]);
    point(&mut c, &alias);
    assert!(lines(&mut c, alias.id).is_empty());
    point(&mut c, &source);
    c.happens(FurniAdded {
        furni: item(604, "wf_var_reference", 3),
    });
    c.wait(Duration::from_secs(1));
    let _ = c.happens(catalog);
    assert!(
        c.happens(definition(604, Some("score"), vec!["99"]))
            .is_cancelled()
    );
    assert!(lines(&mut c, source.id).is_empty());
}

fn selecting(id: i32, targets: Vec<i32>) -> PacketIn {
    let mut body = Vec::new();
    (targets.len() as i32, targets, 0, 300, id, "").write(&mut body);
    (vec![1, 0, 0], 0, 0, 0, 1, true).write(&mut body);
    (0, 0, 0, 0, false, 0, 0).write(&mut body);
    PacketIn::new(Incoming::WiredFurniAddon, body)
}

#[test]
fn the_client_selection_wins_until_the_player_deselects_or_switches_items() {
    let mut c = start(vec![], SELECT);
    let first = c.room_has(ADDON);
    let second = c.room_has(ADDON);
    assert!(!c.click(&first).is_cancelled());
    c.wait(TICK);
    assert!(c.happens(addon(first.id.number)).is_cancelled());
    point(&mut c, &second);
    c.wait(TICK);
    assert_eq!(lines(&mut c, first.id), [202.into()]);
    assert_eq!(opens(&c), 1);
    assert!(c.plugin().timer.is_stopped());
    assert!(!c.click(&second).is_cancelled());
    c.wait(TICK);
    assert!(c.happens(addon(second.id.number)).is_cancelled());
    c.happens(Hover {
        target: Target::Nothing,
    });
    assert_eq!(lines(&mut c, second.id), [202.into()]);
    assert!(!c.click_tile((7, 8)).is_cancelled());
    c.wait(TICK);
    assert!(lines(&mut c, second.id).is_empty());
    point(&mut c, &first);
    assert_eq!(lines(&mut c, first.id), [202.into()]);
    assert_eq!(opens(&c), 2);
}

#[test]
fn show_all_needs_no_hover_and_reuses_the_same_scan_for_reverse_links() {
    let a = item(601, ADDON, 0);
    let b = item(602, ADDON, 1);
    let lamp = item(202, "lamp", 2);
    let mut c = start(vec![a.clone(), b.clone(), lamp.clone()], ALL);
    c.wait(Duration::from_secs(1));
    assert!(
        c.happens(selecting(601, vec![601, 602, 202, 202]))
            .is_cancelled()
    );
    c.wait(TICK);
    assert!(c.happens(selecting(602, vec![601, 202])).is_cancelled());
    c.wait(TICK);
    assert!(c.plugin().timer.is_stopped());
    assert_eq!(lines(&mut c, a.id), [lamp.id, b.id]);
    assert_eq!(lines(&mut c, b.id), [lamp.id]);
    point(&mut c, &lamp);
    assert_eq!(c.drawn().len(), 3);
    c.open(EasyBuild::PANEL).toggle(REVERSE);
    c.open(EasyBuild::PANEL).toggle(ALL);
    c.wait(TICK);
    assert_eq!(lines(&mut c, lamp.id), [a.id, b.id]);
    assert_eq!(opens(&c), 2);
}

#[test]
fn show_all_includes_variables_and_clears_the_highlights_on_revocation() {
    let a = item(601, ADDON, 0);
    let variable = item(602, "wf_var_user", 1);
    let mut c = start(vec![a.clone(), variable.clone()], ALL);
    c.wait(Duration::from_secs(1));
    assert!(c.happens(definition(601, None, vec!["85"])).is_cancelled());
    c.wait(Duration::from_secs(1));
    let mut catalog = PacketIn::new(Incoming::WiredAllVariablesDiffs, vec![]);
    catalog.write((33_i32, true, 0_i32, 1_i32));
    (42_i32, "85", 0_i32, "score", 10_i32, 1_i32).write(&mut catalog.body);
    catalog.body.extend_from_slice(&[0_u8; 10]);
    let _ = c.happens(catalog);
    assert!(
        c.happens(definition(602, Some("score"), vec![]))
            .is_cancelled()
    );
    assert!(lines(&mut c, a.id).contains(&variable.id));
    let gold = crate::mover::selection_paint(Color::rgb(255, 197, 50));
    assert!(c.did(|| Things::OneFurni(variable.id).paint(&gold)));
    c.forget();
    c.happens(permission(false));
    assert!(c.did(|| Scenery.clean_all()));
    assert!(c.drawn().is_empty());
}

#[test]
fn centered_links_use_shape_and_zoom_without_counting_altitude_twice() {
    let mut source = item(601, ADDON, 0);
    source.height = 65.5;
    let mut lamp = item(202, "lamp", 2);
    lamp.height = 0.0;
    let mut c = start(vec![source.clone(), lamp.clone()], SELECT);
    c.when(|| Furniture.with_id(lamp.id), Some(lamp.clone()));
    c.when(
        || Furniture.shape("lamp"),
        Some(FurniShape {
            height: 2.,
            ..Default::default()
        }),
    );
    point(&mut c, &source);
    c.wait(TICK);
    assert!(c.happens(addon(601)).is_cancelled());
    let line = c.drawn().pop().unwrap();
    // The projected centers are 32 and 48 px below the sprite tops.
    assert_eq!(line.down, 40);
    let blue = crate::mover::selection_paint(Color::rgb(38, 207, 255));
    assert!(c.did(|| Things::OneFurni(lamp.id).paint(&blue)));
    assert!(c.did(|| Things::OneFurni(source.id).paint(&blue)));
    c.forget();
    c.when(|| Camera.zoom(), Zoom::Half);
    assert_eq!(c.drawn()[0].down, 20);
    assert!(!c.did(|| Things::OneFurni(lamp.id).paint(&blue)));
    c.happens(Hover {
        target: Target::Nothing,
    });
    assert!(c.drawn().is_empty());
    assert!(c.did(|| Scenery.clean_all()));
}

#[test]
fn page_controls_reach_connections_beyond_the_host_overlay_limit() {
    let a = item(601, ADDON, 1);
    let mut c = start(vec![a.clone()], ALL);
    c.wait(Duration::from_secs(1));
    assert!(
        c.happens(selecting(601, (1..=503).collect()))
            .is_cancelled()
    );
    assert_eq!(lines(&mut c, a.id).len(), 500);
    c.open(EasyBuild::PANEL).click("Next links");
    assert_eq!(lines(&mut c, a.id), [501.into(), 502.into(), 503.into()]);
    c.open(EasyBuild::PANEL).click("Previous links");
    assert_eq!(lines(&mut c, a.id).len(), 500);
    assert_eq!(opens(&c), 1);
    c.command(":abort");
    assert!(c.drawn().is_empty());
}

#[test]
fn disabling_room_wide_links_stops_new_reads_and_releases_scenery_before_build_tools() {
    let a = item(601, ADDON, 0);
    let b = item(602, ADDON, 1);
    let mut c = start(vec![a.clone(), b.clone()], ALL);
    c.wait(Duration::from_secs(1));
    assert!(c.happens(addon(601)).is_cancelled());
    assert_eq!(lines(&mut c, a.id), [202.into()]);
    c.open(EasyBuild::PANEL).toggle(ALL);
    c.wait(Duration::from_secs(1));
    assert_eq!(opens(&c), 1);
    assert!(c.plugin().timer.is_stopped());
    assert!(c.did(|| Scenery.clean_all()));
    c.open(EasyBuild::PANEL).toggle(SELECT);
    point(&mut c, &a);
    assert_eq!(lines(&mut c, a.id), [202.into()]);
    c.forget();
    c.open(EasyBuild::PANEL).tab("Build tools");
    assert!(c.did(|| Scenery.clean_all()));
    assert!(!c.did(|| Outgoing::Open.send(602)));
}
