use super::*;
use crate::preset::{Location, Place, Preset};
use crate::supply::{Options, Source, Stock, Supply};
use plugins::packets::Write;
use plugins::prelude::{FurniClass, Furniture, OwnedFurni};
use plugins::testing::Client;

#[test]
fn catalog_notice_ui_retains_pages_until_manual_refresh_and_stays_on_one_hotel() {
    use crate::EasyBuild;
    use plugins::prelude::{Hotel, HotelName, Storage};
    let mut c = Client::with(EasyBuild {
        source: "Prefer Builders' Club".into(),
        ..Default::default()
    });
    c.room_is_mine();
    let mut seed = Club::default();
    seed.cache.status();
    seed.cache.page(12, vec![]);
    seed.cache.save();
    let key = "bc-v2-Com.cache";
    let saved = Storage.read_bytes(key).unwrap();
    let panel = EasyBuild::PANEL;
    c.open(panel).click("Settings");
    let notice = "A catalog update was announced.";
    assert!(!c.open(panel).story().contains(notice));
    c.happens(event(Incoming::CatalogPublished, (true, "updated")));
    assert!(c.open(panel).story().contains(notice));
    assert_eq!(Storage.read_bytes(key), Some(saved));
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
    c.when(|| Hotel.name(), Some(HotelName::Fr));
    assert!(!c.open(panel).story().contains(notice));
    c.when(|| Hotel.name(), Some(HotelName::Com));
    assert!(c.open(panel).story().contains(notice));
    c.open(panel).click("Refresh BC catalog");
    assert!(!c.open(panel).story().contains(notice));
    assert!(Storage.read_bytes(key).is_none());
}

fn event(name: Incoming, fields: impl Write) -> PacketIn {
    let mut bytes = vec![];
    fields.write(&mut bytes);
    PacketIn::new(name, bytes)
}

fn index(kind: &str) -> PacketIn {
    let mut body = vec![];
    (false, 0, -1, "root", "", 0, 4).write(&mut body);
    (false, 0, 6, "hidden", "", vec![2], 0).write(&mut body);
    (true, 0, 7, "front", "", 0, 0).write(&mut body);
    (true, 0, 8, "floor", "", vec![3, 4], 0).write(&mut body);
    (true, 0, 8, "duplicate", "", vec![3, 4], 0).write(&mut body);
    (false, kind).write(&mut body);
    PacketIn::new(Incoming::CatalogIndex, body)
}

fn page(id: i32, kind: &str) -> PacketIn {
    let mut body = vec![];
    (id, kind, "default_3x3", vec!["image"], vec!["caption"], 11).write(&mut body);
    for n in 1..=11 {
        let code = if n == 10 { "chair" } else { "chair*4" };
        (
            n,
            code,
            n == 1,
            i32::from(n == 2),
            i32::from(n == 3),
            5,
            i32::from(n == 4),
            false,
        )
            .write(&mut body);
        let products = if n == 5 { 2 } else { 1 };
        products.write(&mut body);
        for _ in 0..products {
            if n == 6 {
                ("b", "badge").write(&mut body);
                continue;
            }
            let product = if n == 7 { "i" } else { "s" };
            let quantity = if n == 8 { 2 } else { 1 };
            (product, 301, "variant", quantity, n == 9).write(&mut body);
            if n == 9 {
                (100, 50).write(&mut body);
            }
        }
        (0, false, false, "").write(&mut body);
    }
    (-1, false).write(&mut body);
    PacketIn::new(Incoming::CatalogPage, body)
}

#[test]
fn only_matching_free_single_floor_offer_in_the_warehouse_is_used() {
    let client = Client::with(crate::EasyBuild::default());
    let mut club = Club::default();
    club.begin(BTreeSet::from(["chair*4".to_owned()]));
    assert!(!club.step(Duration::ZERO).unwrap());
    assert!(client.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    assert!(client.did(|| Outgoing::GetCatalogIndex.send("BUILDERS_CLUB")));
    club.receive(&index("NORMAL"));
    assert!(matches!(club.scan, Scan::Index(_)));
    club.receive(&index(WAREHOUSE));
    assert_eq!(club.total, 2);
    assert!(!club.step(Duration::ZERO).unwrap());
    assert!(client.did(|| Outgoing::GetCatalogPage.send((8, -1, "BUILDERS_CLUB"))));
    club.receive(&page(7, WAREHOUSE));
    club.receive(&page(8, "NORMAL"));
    assert!(matches!(club.scan, Scan::Page(8, _)));
    club.receive(&page(8, WAREHOUSE));
    assert!(club.step(Duration::ZERO).unwrap());
    assert_eq!(
        club.offer("chair*4"),
        Some(&Offer {
            page_id: 8,
            offer_id: 11,
            class: "chair*4".into(),
            extra: "variant".into(),
        })
    );
    assert!(club.offer("chair").is_none());
}

#[test]
fn repeat_paste_uses_saved_offers_and_charges_the_confirmed_loan_once() {
    use crate::EasyBuild;
    use plugins::prelude::{Camera, Cancel, Furni, FurniAdded, Wired, Zoom};
    let json =
        serde_json::json!({"furni":[{"id":1,"className":"chair*4","location":{"x":0,"y":0}}]});
    let mut c = Client::with(EasyBuild {
        source: "Builders' Club only".into(),
        stacking: crate::supply::NATURAL.into(),
        latest: json.to_string().into_bytes(),
        ..Default::default()
    });
    c.room_is_mine();
    c.when(|| Wired.can_edit(), true);
    c.when(|| Camera.zoom(), Zoom::Normal);
    c.when(|| Camera.is_mirrored(), false);
    let class = FurniClass {
        code: "chair*4".to_owned(),
        width: 1,
        length: 1,
        ..Default::default()
    };
    c.when(|| Furniture.class_named("chair*4"), Some(class.clone()));
    crate::import_tests::mock_preview(&mut c, &json, (3, 4), 0.);
    let tick = Duration::from_secs(1);
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_library")
        .click("Last copy");
    c.wait(Duration::from_secs(3));
    assert!(c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
    c.happens(event(Incoming::BuildersClubSubscriptionStatus, (10, 10, 0)));
    c.happens(event(Incoming::BuildersClubFurniCount, 8));
    c.happens(index(WAREHOUSE));
    c.wait(tick);
    c.happens(page(8, WAREHOUSE));
    c.wait(tick);
    assert!(c.click_tile((3, 4)).is_cancelled());
    c.wait(tick);
    c.open(EasyBuild::PANEL).click("Paste here");
    assert!(c.question().is_none());
    c.wait(tick);
    assert!(c.did(|| Outgoing::BuildersClubPlaceRoomItem.send((8, 11, "variant", 3, 4, 0, false))));
    let chair = Furni {
        id: (i32::MAX - 100).into(),
        class,
        tile: Some((3, 4).into()),
        ..Default::default()
    };
    c.when(|| Furniture.with_id(chair.id), Some(chair.clone()));
    c.happens(event(Incoming::BuildersClubFurniCount, 9));
    c.happens(FurniAdded { furni: chair });
    c.wait(tick);
    let story = c.open(EasyBuild::PANEL).story();
    assert!(story.contains("Paste complete"), "{story}");
    assert_eq!(c.plugin().club.remaining(), Some(1));
    c.open(EasyBuild::PANEL).click("Back");
    c.forget();
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_library")
        .click("Last copy");
    c.open(EasyBuild::PANEL).click("Advanced information");
    let story = c.open(EasyBuild::PANEL).story();
    assert!(
        story.contains("Paste preview") && story.contains("1 from BC"),
        "{story}"
    );
    assert!(!c.done().iter().any(|s| s.contains("Packets.send")));
    c.happens(event(Incoming::BuildersClubFurniCount, 10));
    c.click_tile((3, 4));
    c.wait(tick);
    c.open(EasyBuild::PANEL).click("Paste here");
    c.wait(tick);
    assert!(c.open(EasyBuild::PANEL).shows("capacity changed"));
    assert!(!c.done().iter().any(|s| s.contains("Packets.send")));
}

#[test]
fn short_lived_usage_is_retired_by_a_new_loan_and_expires() {
    let mut c = Client::with(crate::EasyBuild::default());
    let mut club = Club {
        count: Some(4),
        limit: Some(9),
        ..Default::default()
    };
    let codes = BTreeSet::from(["chair*4".to_owned()]);
    club.begin(codes.clone());
    club.step(Duration::ZERO).unwrap();
    club.receive(&event(Incoming::BuildersClubFurniCount, 4));
    club.receive(&index(WAREHOUSE));
    club.step(Duration::ZERO).unwrap();
    club.receive(&page(8, WAREHOUSE));
    assert!(club.step(Duration::ZERO).unwrap());
    let estimate = club.start_loans(2);
    club.cancel();
    assert!(!club.reuse(&codes));
    club.finished_loans(estimate);
    assert_eq!(club.remaining(), Some(3));
    assert!(club.reuse(&codes));
    club.cancel();
    c.wait(REPEAT + Duration::from_secs(1));
    assert!(!club.reuse(&codes));
}

#[test]
fn cached_offers_survive_cancel_and_restart_but_capacity_is_live_and_hotels_are_separate() {
    use plugins::prelude::{Clock, Hotel, HotelName};
    let mut c = Client::with(crate::EasyBuild::default());
    let mut club = Club::default();
    let chair = || BTreeSet::from(["chair*4".to_owned()]);
    let now = Clock.seconds();
    club.begin(chair());
    club.step(Duration::ZERO).unwrap();
    club.receive(&index(WAREHOUSE));
    club.step(Duration::ZERO).unwrap();
    club.receive(&page(8, WAREHOUSE));
    assert!(club.step(Duration::ZERO).unwrap());
    club.cancel();
    for restart in [false, true] {
        if restart {
            club = Club::default();
        }
        c.forget();
        club.begin(chair());
        assert_eq!(club.offer("chair*4").unwrap().offer_id, 11);
        assert!(!club.step(Duration::ZERO).unwrap());
        assert!(c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
        assert!(!c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
        club.receive(&event(Incoming::BuildersClubFurniCount, 8));
        assert!(club.step(Duration::from_secs(1)).unwrap());
        assert!(!c.done().iter().any(|line| line.contains("GetCatalogPage")));
    }
    c.when(|| Hotel.name(), Some(HotelName::Fr));
    club.begin(chair());
    assert!(club.offer("chair*4").is_none());
    c.when(|| Hotel.name(), Some(HotelName::Com));
    club.begin(chair());
    assert!(club.offer("chair*4").is_some());
    c.when(|| Clock.seconds(), now + 30 * 24 * 3600);
    club.begin(chair());
    assert!(club.offer("chair*4").is_some());
    c.when(|| Clock.seconds(), now);
    club.invalidate();
    let mut next = Club::default();
    next.begin(chair());
    assert!(next.offer("chair*4").is_none());
}

#[test]
fn only_complete_misses_are_kept_until_manual_refresh() {
    use plugins::prelude::Clock;
    let mut c = Client::with(crate::EasyBuild::default());
    let mut club = Club::default();
    let codes = || BTreeSet::from(["unknown".into()]);
    let current = Clock.seconds();
    club.begin(codes());
    club.cache.finish(&club.wanted, false);
    club.begin(codes());
    assert_eq!(club.wanted, codes());
    club.cache.finish(&club.wanted, true);
    club.begin(codes());
    assert!(club.wanted.is_empty());
    assert!(club.offers.is_empty());
    c.when(|| Clock.seconds(), current + 30 * 24 * 3600);
    club.begin(codes());
    assert!(club.wanted.is_empty());
    club.invalidate();
    club.begin(codes());
    assert_eq!(club.wanted, codes());
}

#[test]
fn legacy_hits_survive_upgrade_and_bad_page_data_triggers_a_fresh_lookup() {
    use plugins::prelude::{Clock, Storage};
    let c = Client::with(crate::EasyBuild::default());
    let old = serde_json::json!({"chair*4":{"checked":Clock.seconds(),"offer":{"page_id":8,"offer_id":11,"class":"chair*4","extra":"variant"}}});
    assert!(Storage.write_bytes("bc-v1-Com.cache", &serde_json::to_vec(&old).unwrap()));
    assert!(Storage.write_bytes("bc-v2-Com.cache", &[255u8]));
    let mut club = Club::default();
    club.begin(BTreeSet::from(["chair*4".to_owned(), "lamp".to_owned()]));
    assert_eq!(club.offer("chair*4").unwrap().offer_id, 11);
    assert!(club.offer("lamp").is_none());
    club.step(Duration::ZERO).unwrap();
    assert!(c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
    club.invalidate();
    assert!(Storage.read_bytes("bc-v1-Com.cache").is_none());
    assert!(Storage.read_bytes("bc-v2-Com.cache").is_none());
}

#[test]
fn warehouse_sized_file_reloads_without_a_page_request() {
    use plugins::prelude::Storage;
    let c = Client::with(crate::EasyBuild::default());
    let mut seed = Club::default();
    seed.begin(BTreeSet::from(["tile_stackmagic4x4".into()]));
    let rows: Vec<_> = include_str!("../warehouse.tsv").lines().collect();
    for (page, lines) in rows.chunks(40).enumerate() {
        let products = lines
            .iter()
            .map(|line| {
                let mut fields = line.split('\t');
                Product {
                    label: fields.next().unwrap().into(),
                    type_id: fields.next().unwrap().parse().unwrap(),
                    offer_id: fields.next().unwrap().parse().unwrap(),
                    free: true,
                    extra: String::new(),
                }
            })
            .collect();
        seed.cache.page(page as i32 + 1, products);
    }
    seed.cancel();
    let bytes = Storage.read_bytes("bc-v2-Com.cache").unwrap();
    assert!(bytes.len() < 512 * 1024);
    let mut next = Club::default();
    next.begin(BTreeSet::from([
        "tile_stackmagic4x4".into(),
        "wf_trg_ui_input".into(),
    ]));
    assert_eq!(next.offer("tile_stackmagic4x4").unwrap().offer_id, 23863);
    assert_eq!(next.offer("wf_trg_ui_input").unwrap().offer_id, 35666);
    next.step(Duration::ZERO).unwrap();
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
}

#[test]
fn another_paste_uses_other_products_from_the_page_even_after_restart() {
    use plugins::prelude::Storage;
    let mut c = Client::with(crate::EasyBuild::default());
    let mut first = Club::default();
    first.begin(BTreeSet::from(["chair*4".to_owned()]));
    first.step(Duration::ZERO).unwrap();
    first.receive(&index(WAREHOUSE));
    first.step(Duration::ZERO).unwrap();
    first.receive(&page(8, WAREHOUSE));
    assert!(first.step(Duration::ZERO).unwrap());
    assert!(first.offer("chair").is_none());
    assert!(Storage.read_bytes("bc-v2-Com.cache").is_some());
    c.forget();
    let mut next = Club::default();
    next.begin(BTreeSet::from(["chair".into()]));
    assert_eq!(next.offer("chair").unwrap().offer_id, 10);
    next.step(Duration::ZERO).unwrap();
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
    assert!(c.did(|| Outgoing::BuildersClubQueryFurniCount.send(())));
    assert!(!c.done().iter().any(|s| s.contains("GetCatalogPage")));
}

#[test]
fn an_interrupted_scan_keeps_valid_pages_but_retries_unvisited_pages() {
    let mut c = Client::with(crate::EasyBuild::default());
    let mut first = Club::default();
    let missing = || BTreeSet::from(["unknown".into()]);
    first.begin(missing());
    first.step(Duration::ZERO).unwrap();
    first.receive(&index(WAREHOUSE));
    first.step(Duration::ZERO).unwrap();
    first.receive(&page(8, WAREHOUSE));
    first.cancel();
    c.forget();
    let mut next = Club::default();
    next.begin(missing());
    next.step(Duration::ZERO).unwrap();
    assert!(c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
    next.receive(&index(WAREHOUSE));
    next.step(Duration::ZERO).unwrap();
    assert!(!c.did(|| Outgoing::GetCatalogPage.send((8, -1, WAREHOUSE))));
    assert!(c.did(|| Outgoing::GetCatalogPage.send((7, -1, WAREHOUSE))));
    next.receive(&page(7, WAREHOUSE));
    assert!(next.step(Duration::ZERO).unwrap());
    c.forget();
    let mut repeat = Club::default();
    repeat.begin(missing());
    repeat.step(Duration::ZERO).unwrap();
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
    assert!(!c.done().iter().any(|s| s.contains("GetCatalogPage")));
}

#[test]
fn check_again_ignores_saved_misses_and_sends_a_fresh_catalog_request() {
    use crate::EasyBuild;
    use plugins::prelude::{Camera, Storage, Wired, Zoom};
    let json =
        serde_json::json!({"furni":[{"id":1,"className":"missing","location":{"x":0,"y":0}}]});
    let mut c = Client::with(EasyBuild {
        source: "Builders' Club only".into(),
        stacking: crate::supply::NATURAL.into(),
        latest: json.to_string().into_bytes(),
        ..Default::default()
    });
    c.room_is_mine();
    c.when(|| Wired.can_edit(), true);
    c.when(|| Camera.zoom(), Zoom::Normal);
    c.when(|| Camera.is_mirrored(), false);
    c.when(|| Furniture.class_named("missing"), None);
    let mut seed = Club::default();
    seed.begin(BTreeSet::from(["missing".into()]));
    seed.cache.finish(&seed.wanted, true);
    assert!(Storage.read_bytes("bc-v2-Com.cache").is_some());
    c.open(EasyBuild::PANEL)
        .tab("Presets")
        .click("nav_library")
        .click("Last copy");
    c.wait(Duration::from_secs(5));
    assert!(!c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
    c.open(EasyBuild::PANEL).click("Check again");
    c.wait(Duration::from_secs(2));
    assert!(c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)));
    assert!(Storage.read_bytes("bc-v2-Com.cache").is_none());
}

#[test]
fn numeric_product_wins_over_labels_and_shared_offer_numbers() {
    let wanted = BTreeSet::from([
        "xmas_c16_fireplace".into(),
        "xmas_c16_sofa".into(),
        "wf_trg_ui_input".into(),
    ]);
    let lookup = Lookup::for_classes(&wanted);
    assert_eq!(lookup.hints, BTreeSet::from([19074, 35666]));
    let mut bytes = vec![];
    ("default_3x3", 0, 0, 4).write(&mut bytes);
    for (offer, kind, credits, label) in [
        (35666, 12104, 0, "wf_trg_ui_input"), // unrelated product using the expected label
        (19074, 9248, 0, "xmas_c16_fireplace"), // ambiguous offer, only the sofa
        (99999, 19688, 5, "wf_trg_ui_input"), // priced offer with wrong BC id
        (35666, 19688, 5, "warehouse.wired.001"), // same BC and type IDs
    ] {
        (offer, label, false, credits, 0, 0, 0, false).write(&mut bytes);
        1_i32.write(&mut bytes);
        ("s", kind, "extra", 1, false).write(&mut bytes);
        (0, false, false, "").write(&mut bytes);
    }
    (-1, false).write(&mut bytes);
    let matches: Vec<_> = Bytes(&bytes)
        .products()
        .unwrap()
        .iter()
        .filter_map(|p| p.match_offer(4, &wanted, &lookup))
        .collect();
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0].class, "xmas_c16_sofa");
    assert_eq!(matches[1].class, "wf_trg_ui_input");
    assert_eq!(matches[1].offer_id, 35666);
    assert_eq!(matches[1].extra, "extra");
}

#[test]
fn targeted_pages_come_first_and_capacity_is_refreshed_for_a_new_scan() {
    let all = warehouse_pages(&index(WAREHOUSE).body, &BTreeSet::from([2])).unwrap();
    assert_eq!(all, [6, 8, 7]);
    let client = Client::with(crate::EasyBuild::default());
    let mut club = Club {
        count: Some(5),
        limit: Some(5),
        ..Default::default()
    };
    assert_eq!(club.remaining(), Some(0));
    club.begin(BTreeSet::from(["wf_act_change_var_val".into()]));
    assert_eq!(club.remaining(), None);
    club.step(Duration::ZERO).unwrap();
    club.receive(&event(Incoming::BuildersClubFurniCount, 5));
    club.receive(&index(WAREHOUSE));
    club.step(Duration::ZERO).unwrap();
    assert!(client.did(|| Outgoing::GetCatalogPage.send((8, -1, "BUILDERS_CLUB"))));
}

#[test]
fn membership_capacity_uses_the_current_limit_and_handles_unavailability() {
    let mut club = Club::default();
    club.receive(&event(Incoming::BuildersClubFurniCount, 15));
    assert_eq!(club.remaining(), None);
    club.receive(&event(
        Incoming::BuildersClubSubscriptionStatus,
        (3600, 20, 200, 7200),
    ));
    assert_eq!(club.remaining(), Some(5));
    for count in [20, 21, -1] {
        club.receive(&event(Incoming::BuildersClubFurniCount, count));
        assert_eq!(club.remaining(), Some(0));
    }
}

#[test]
fn malformed_catalog_or_timeout_never_assigns_a_loan() {
    assert!(warehouse_pages(&index(WAREHOUSE).body[..10], &BTreeSet::new()).is_none());
    let mut club = Club {
        scan: Scan::Page(8, WAIT),
        wanted: BTreeSet::from(["chair*4".into()]),
        ..Default::default()
    };
    let mut malformed = page(8, WAREHOUSE);
    malformed.body.pop();
    club.receive(&malformed);
    assert!(club.step(Duration::ZERO).is_err());
    assert!(club.offers.is_empty());
    club.scan = Scan::Page(8, WAIT);
    assert!(club.step(WAIT).is_err());
    club.cancel();
    club.receive(&page(8, WAREHOUSE));
    assert!(club.offers.is_empty());
}

fn stock_fixture(
    codes: &[&str],
    capacity: i32,
) -> (Client<crate::EasyBuild>, Club, Preset, Vec<OwnedFurni>) {
    let mut client = Client::with(crate::EasyBuild::default());
    let mut club = Club {
        count: Some(5),
        limit: Some(5 + capacity),
        ..Default::default()
    };
    let mut preset = Preset::default();
    let mut inventory = Vec::new();
    for (index, &code) in codes.iter().enumerate() {
        client.builders_lend(code);
        let id = index as i32 + 1;
        let class = FurniClass {
            code: code.into(),
            ..Default::default()
        };
        client.when(|| Furniture.class_named(code), Some(class.clone()));
        club.offers.insert(
            code.into(),
            Offer {
                page_id: 8,
                offer_id: id + 50,
                class: code.into(),
                extra: String::new(),
            },
        );
        preset.furni.push(Place {
            id,
            class_name: code.into(),
            name: String::new(),
            rotation: 0,
            location: Location {
                x: id - 1,
                y: 0,
                z: 0.0,
            },
            state: None,
        });
        inventory.push(OwnedFurni {
            id: -id,
            class,
            ..Default::default()
        });
    }
    (client, club, preset, inventory)
}

#[test]
fn group_admin_paste_keeps_its_confirmed_bc_spare_until_done() {
    use crate::{
        EasyBuild,
        import_tests::{owned, placed, room},
    };
    use plugins::prelude::*;
    let panel = EasyBuild::PANEL;
    let code = "tile_stackmagic";
    let lamp = serde_json::json!({"furni":[{"id":1,"className":"lamp","location":{"x":0,"y":0}}]});
    let mut c = room(lamp, &["lamp"]);
    c.change_room(|r| {
        r.rights = RoomRights::Admin;
        r.owner = "Another builder".into();
    });
    c.builders_lend(code);
    c.when(|| Room.tiles(), vec![(1, 1).into()]);
    c.when(|| Room.height((1, 1)), Some(0.));
    let mut seed = super::Club::default();
    seed.cache.status();
    seed.cache.page(
        8,
        vec![Product {
            type_id: 5103,
            offer_id: 17911,
            label: code.into(),
            extra: String::new(),
            free: true,
        }],
    );
    seed.cache.save();
    c.open(panel)
        .click("Settings")
        .pick("Furniture source", "Prefer inventory")
        .pick("Stacking", "Drop a spare")
        .click("Done");
    c.open(panel)
        .tab("Presets")
        .click("nav_library")
        .click("From clipboard");
    let tick = Duration::from_secs(1);
    c.wait(Duration::from_secs(3));
    c.happens(event(Incoming::BuildersClubSubscriptionStatus, (10, 10, 0)));
    c.happens(event(Incoming::BuildersClubFurniCount, 1));
    c.wait(tick);
    assert!(
        c.click_tile((3, 4)).is_cancelled(),
        "{}",
        c.open(panel).story()
    );
    c.wait(tick);
    c.open(panel).click("Paste here");
    c.wait(tick);
    assert!(
        c.did(|| Inventory.place_lent_at(
            code,
            (1, 1),
            FurniLook {
                direction: Some(Direction::North),
                ..Default::default()
            }
        )),
        "{}",
        c.open(panel).story()
    );
    let spare = Furni {
        id: (i32::MAX - 90).into(),
        owner_id: 7,
        tile: Some((1, 1).into()),
        class: owned(-2, code).class,
        ..Default::default()
    };
    c.when(|| Furniture.with_id(spare.id), Some(spare.clone()));
    c.happens(FurniAdded {
        furni: spare.clone(),
    });
    c.wait(tick);
    assert!(
        !c.did(|| Furniture.pick_up(spare.id)),
        "{}",
        c.open(panel).story()
    );
    assert!(
        c.did(|| Inventory.place_at(-1, (3, 4))),
        "{}",
        c.open(panel).story()
    );
    placed(&mut c, owned(-1, "lamp"), 91, (3, 4));
    c.wait(tick);
    assert!(c.did(|| Furniture.pick_up(spare.id)));
    assert!(!c.did(|| Furniture.pick_up(91.into())));
}

#[test]
fn cached_bc_tile_requires_a_live_loan_before_sending_a_drop() {
    use plugins::prelude::*;
    let code = "tile_stackmagic4x4";
    let (mut c, club, _, items) = stock_fixture(&[code], 1);
    c.room_is_mine();
    c.when(|| Inventory.is_lent(code), false);
    c.when(|| Inventory.furni(), items);
    let pad = Tile::from((1, 1));
    let offer = Supply::Club(club.offer(code).unwrap().clone());
    for setting in ["Prefer Builders' Club", "Builders' Club only"] {
        let opts = Options::from_settings(setting, "Drop a spare", "4 × 4");
        let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
        let result = kit.prepare_drop(
            &Room.info().unwrap(),
            pad,
            None,
            Some(pad),
            Some(&offer),
            |_| false,
        );
        if setting == "Prefer Builders' Club" {
            assert!(matches!(result.unwrap().0.supply, Supply::Owned(_)));
        } else {
            assert!(result.err().unwrap().contains("BC cannot lend"));
        }
    }
    assert!(
        !c.done()
            .iter()
            .any(|s| s.contains("place_lent_at") || s.contains("BuildersClubPlaceRoomItem"))
    );
}

#[test]
fn missing_tile_rechecks_the_room_and_uses_the_preferred_source_once() {
    use plugins::prelude::*;
    let four = "tile_stackmagic4x4";
    for (setting, bc) in [
        ("Builders' Club only", true),
        ("Prefer Builders' Club", true),
        ("Prefer inventory", false),
        ("Inventory only", false),
    ] {
        let (mut c, club, _, items) = stock_fixture(&[four], 1);
        c.room_is_mine();
        c.when(
            || Me.about(),
            Some(Myself {
                id: 42,
                ..Default::default()
            }),
        );
        c.when(|| Inventory.furni(), items.clone());
        let pad = Tile::from((1, 1));
        let opts = Options::from_settings(setting, "Drop a spare", "4 × 4");
        let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
        let original = kit
            .choose(&Room.info().unwrap(), pad, None, Some(pad), None, |_| false)
            .unwrap();
        assert_eq!(matches!(original.supply, Supply::Club(_)), bc);
        let tile = Furni {
            id: if bc { 2147418140.into() } else { 81.into() },
            owner_id: 42,
            tile: Some(pad),
            class: items[0].class.clone(),
            ..Default::default()
        };
        kit.track(&tile);
        c.when(|| Furniture.with_id(tile.id), None);
        assert!(kit.recover(&tile, |_| false).unwrap());
        c.wait(Duration::from_millis(200));
        c.when(|| Furniture.with_id(tile.id), Some(tile.clone()));
        assert!(!kit.recover(&tile, |_| false).unwrap());
        assert!(!kit.busy());
        c.when(|| Furniture.with_id(tile.id), None);
        assert!(kit.recover(&tile, |_| false).unwrap());
        c.wait(Duration::from_secs(1));
        assert!(kit.recover(&tile, |_| false).unwrap());
        assert!(kit.busy());
        for _ in 0..3 {
            assert!(!kit.recover(&tile, |_| false).unwrap());
            assert!(kit.poll(false).unwrap().is_none());
        }
        assert_eq!(c.did(|| Inventory.place_at(-1, pad)), !bc);
        assert_eq!(
            c.did(|| Inventory.place_lent_at(
                four,
                (1, 1),
                FurniLook {
                    direction: Some(Direction::North),
                    ..Default::default()
                }
            )),
            bc
        );
        assert_eq!(
            c.done()
                .iter()
                .filter(|s| s.contains("Inventory.place_at")
                    || s.contains("Inventory.place_lent_at")
                    || s.contains("BuildersClubPlaceRoomItem"))
                .count(),
            1
        );
        let replacement = Furni {
            id: if bc { 2147418141.into() } else { 82.into() },
            ..tile.clone()
        };
        c.when(
            || Furniture.with_id(replacement.id),
            Some(replacement.clone()),
        );
        kit.added(&replacement);
        if !bc {
            kit.gone(&items[0]);
        }
        let next = kit.poll(false).unwrap().unwrap();
        assert_eq!(next.id, replacement.id);
        assert!(!kit.recover(&next, |_| false).unwrap());
    }
}

#[test]
fn both_spare_drops_obey_the_source_even_with_a_conflicting_cart_choice() {
    use plugins::prelude::*;
    let four = "tile_stackmagic4x4";
    let two = "tile_stackmagic2";
    for (setting, bc) in [
        ("Inventory only", false),
        ("Prefer inventory", false),
        ("Prefer Builders' Club", true),
        ("Builders' Club only", true),
    ] {
        let (mut c, club, _, mut items) = stock_fixture(&[four, two], 2);
        c.room_is_mine();
        c.when(
            || Me.about(),
            Some(Myself {
                id: 42,
                ..Default::default()
            }),
        );
        items[0].id = -1;
        items[1].id = -2;
        c.when(|| Inventory.furni(), items.clone());
        let home = Tile { x: 1, y: 1 };
        let info = Room.info().unwrap();
        let opts = Options::from_settings(setting, "Drop a spare", "4 × 4");
        let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
        let wrong = if bc {
            Supply::Owned(items[0].clone())
        } else {
            Supply::Club(club.offer(four).unwrap().clone())
        };
        let first = kit
            .choose(&info, home, None, Some(home), Some(&wrong), |_| false)
            .unwrap();
        assert_eq!(first.code, four);
        first.start().unwrap().step(Clock.open_for()).unwrap();
        assert_eq!(c.did(|| Inventory.place_at(-1, home)), !bc, "{setting}");
        assert_eq!(
            c.did(|| Inventory.place_lent_at(
                four,
                (1, 1),
                FurniLook {
                    direction: Some(Direction::North),
                    ..Default::default()
                }
            )),
            bc,
            "{setting}"
        );
        let f = Furni {
            id: 81.into(),
            tile: Some(home),
            owner_id: 42,
            class: items[0].class.clone(),
            ..Default::default()
        };
        c.when(
            || Furniture.with_id(f.id),
            Some(Furni {
                tile: Some((5, 5).into()),
                ..f.clone()
            }),
        );
        let t = crate::stacker::Landing {
            at: (7, 7).into(),
            size: (1, 1),
            exclude: None,
        };
        for p in [(6, 7), (7, 6), (9, 7), (7, 9)] {
            c.when(|| Room.floor_height(p), None);
        }
        assert!(kit.request(&f, t).unwrap());
        kit.poll(false).unwrap();
        assert_eq!(c.did(|| Inventory.place_at(-2, home)), !bc, "{setting}");
        assert_eq!(
            c.did(|| Inventory.place_lent_at(
                two,
                (1, 1),
                FurniLook {
                    direction: Some(Direction::North),
                    ..Default::default()
                }
            )),
            bc,
            "{setting}"
        );
        assert!(!c.did(|| Furniture.pick_up(f.id)));
    }
}

#[test]
fn preferred_size_wins_and_club_loans_are_not_reused() {
    use plugins::prelude::*;
    let four = "tile_stackmagic4x4";
    let two = "tile_stackmagic2";
    for prefer_owned in [true, false] {
        let (mut c, club, _, mut inventory) = stock_fixture(&[four, two], 1);
        c.room_is_mine();
        c.when(
            || Me.about(),
            Some(Myself {
                id: 42,
                ..Default::default()
            }),
        );
        let mut small = inventory.pop().unwrap();
        small.id = -2;
        c.when(|| Inventory.furni(), vec![small.clone()]);
        let home = Tile { x: 1, y: 1 };
        let info = Room.info().unwrap();
        let pref = if prefer_owned {
            "Prefer inventory"
        } else {
            "Prefer Builders' Club"
        };
        let opts = Options::from_settings(pref, "Drop a spare", "4 × 4");
        let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
        let primary = Supply::Club(club.offer(four).unwrap().clone());
        let first = kit
            .choose(&info, home, None, Some(home), Some(&primary), |_| false)
            .unwrap();
        assert_eq!(first.code, four);
        assert!(matches!(first.supply, Supply::Club(_)));
        let big = Furni {
            id: (i32::MAX - 100).into(),
            tile: Some(home),
            owner_id: 42,
            class: inventory[0].class.clone(),
            ..Default::default()
        };
        c.when(
            || Furniture.with_id(big.id),
            Some(Furni {
                tile: Some((5, 5).into()),
                ..big.clone()
            }),
        );
        for p in [(6, 7), (7, 6), (9, 7), (7, 9)] {
            c.when(|| Room.floor_height(p), None);
        }
        let t = crate::stacker::Landing {
            at: (7, 7).into(),
            size: (1, 1),
            exclude: None,
        };
        assert!(kit.request(&big, t).unwrap());
        kit.poll(false).unwrap();
        assert!(c.did(|| Inventory.place_at(-2, home)));
        assert!(!c.did(|| Furniture.pick_up(big.id)));
    }
}

#[test]
fn optional_smaller_tiles_respect_loan_limits_and_never_steal_reserved_inventory() {
    use plugins::prelude::{Inventory, Room, Tile};
    let (mut client, club, _, items) = stock_fixture(&["tile_stackmagic4x4", "tile_stackmagic"], 1);
    client.room_is_mine();
    client.when(|| Inventory.furni(), items.clone());
    let info = Room.info().unwrap();
    let at = Tile { x: 1, y: 1 };
    let target = crate::stacker::Landing {
        at: (6, 6).into(),
        size: (1, 1),
        exclude: None,
    };
    for t in [(5, 6), (6, 5), (7, 6), (6, 7)] {
        client.when(|| Room.floor_height(t), None);
    }
    let opts = Options::from_settings("Builders' Club only", "Drop a spare", "4 × 4");
    let mut kit = crate::stacker::Kit::new(opts, &club, &[]);
    let chosen = kit
        .choose(&info, at, Some(target), Some(at), None, |_| false)
        .unwrap();
    assert_eq!(chosen.code, "tile_stackmagic");
    assert!(matches!(chosen.supply, Supply::Club(_)));
    let loan = Supply::Club(club.offer("tile_stackmagic").unwrap().clone());
    let mut full = crate::stacker::Kit::new(opts, &club, &[loan]);
    assert!(
        full.choose(&info, at, Some(target), Some(at), None, |_| false)
            .is_none()
    );
    let owned = Options::from_settings("Inventory only", "Drop a spare", "4 × 4");
    let reserved = items.into_iter().map(Supply::Owned).collect::<Vec<_>>();
    let mut kit = crate::stacker::Kit::new(owned, &club, &reserved);
    assert!(
        kit.choose(&info, at, Some(target), Some(at), None, |_| false)
            .is_none()
    );
}

#[test]
fn partial_club_allocation_prioritizes_layout_items_over_the_spare_and_keeps_source_limits() {
    let (_client, mut club, mut preset, inventory) =
        stock_fixture(&["wf_act_toggle_state", "tile_stackmagic"], 1);
    // The helper is requested separately from the contents of the save.
    preset.furni.pop();
    let mut duplicate = preset.furni[0].clone();
    duplicate.id = 42;
    preset.furni.push(duplicate);
    let options = Options::from_settings("Builders' Club only", "Drop a spare", "1 × 1");
    let mut stock = Stock::count(&preset, options);
    stock.add(inventory);
    let failed = stock.allocate(&preset, options, &club).unwrap();
    assert!(failed.spare_missing && failed.items.is_empty());
    assert_eq!(failed.unavailable, BTreeSet::from([42]));
    assert_eq!(failed.capacity_shortage, 2);
    preset.furni.pop();
    let natural = Options::from_settings("Builders' Club only", "Don't use a stack tile", "1 × 1");
    stock.needed = Stock::count(&preset, natural).needed;
    let partial = stock.allocate(&preset, natural, &club).unwrap();
    assert_eq!((partial.club_count, partial.own_count), (1, 0));
    club.count = club.limit;
    let changed = stock.allocate(&preset, natural, &club).unwrap();
    assert_eq!(changed.unavailable, BTreeSet::from([1]));
}

#[test]
fn all_four_source_settings_apply_preferences_and_respect_exclusive_modes() {
    let (_client, mut club, preset, inventory) = stock_fixture(&["chair", "lamp"], 2);
    for (label, mode, prefer_loans) in [
        ("Inventory only", Source::Owned, false),
        ("Prefer inventory", Source::PreferOwned, false),
        ("Prefer Builders' Club", Source::PreferClub, true),
        ("Builders' Club only", Source::Club, true),
    ] {
        let options = Options::from_settings(label, "Natural stacking", "1 × 1");
        assert_eq!(options.source, mode);
        let mut stock = Stock::count(&preset, options);
        stock.add(inventory.clone());
        assert_eq!(stock.wanted(mode).len(), if prefer_loans { 2 } else { 0 });
        let cart = stock.allocate(&preset, options, &club).unwrap();
        assert!(cart.missing.is_empty() && cart.spare.is_none());
        assert_eq!(
            (cart.own_count, cart.club_count),
            if prefer_loans { (0, 2) } else { (2, 0) }
        );
    }
    // Now a chair is only available from inventory and the lamp only from BC.
    club.offers.remove("chair");
    for source in [
        Source::Owned,
        Source::PreferOwned,
        Source::PreferClub,
        Source::Club,
    ] {
        let options = Options {
            source,
            ..Default::default()
        };
        let mut stock = Stock::count(&preset, options);
        stock.add(vec![inventory[0].clone()]);
        if source == Source::PreferOwned {
            assert_eq!(stock.wanted(source), BTreeSet::from(["lamp".into()]));
        }
        let cart = stock.allocate(&preset, options, &club).unwrap();
        match source {
            Source::Owned => assert_eq!(cart.missing, ["1 × lamp"]),
            Source::Club => assert_eq!(cart.missing, ["1 × chair"]),
            Source::PreferOwned | Source::PreferClub => {
                assert!(cart.missing.is_empty());
                assert!(matches!(
                    cart.items.as_slice(),
                    [Supply::Owned(_), Supply::Club(_)]
                ));
            }
        }
    }
}

#[test]
fn reserve_the_last_loan_for_a_missing_stack_tile_before_optional_loans() {
    let (_client, mut club, preset, inventory) = stock_fixture(&["chair", "tile_stackmagic"], 1);
    let options = Options::from_settings("Prefer Builders' Club", "Drop a spare", "1 × 1");
    let mut stock = Stock::count(&preset, options);
    assert_eq!(stock.needed["tile_stackmagic"], 2);
    stock.add(inventory.clone());
    let cart = stock.allocate(&preset, options, &club).unwrap();
    assert!(cart.missing.is_empty());
    assert_eq!((cart.own_count, cart.club_count), (2, 1));
    assert!(matches!(cart.items[0], Supply::Owned(_)));
    let tile = |s: &Supply| match s {
        Supply::ByKind(_) => panic!("a small inventory must reserve the original ID"),
        Supply::Owned(item) => {
            assert_eq!(item.id, -2);
            false
        }
        Supply::Club(offer) => {
            assert_eq!(offer.class, "tile_stackmagic");
            true
        }
    };
    assert_ne!(tile(&cart.items[1]), tile(cart.spare.as_ref().unwrap()));
    // Losing that last slot must block the whole import. A duplicate
    // inventory row cannot supply the spare and the preset item twice.
    club.count = club.limit;
    let mut stock = Stock::count(&preset, options);
    let mut rows = inventory.clone();
    rows.push(inventory[1].clone());
    stock.add(rows);
    let cart = stock.allocate(&preset, options, &club).unwrap();
    assert_eq!(cart.missing, ["1 × 1 stack tile"]);
    assert!(cart.spare_missing);
    assert_eq!(cart.capacity_shortage, 1);
    assert!(cart.items.is_empty() && cart.spare.is_none());
    let options = Options::from_settings("Prefer Builders' Club", "Choose in room", "1 × 1");
    let mut stock = Stock::count(&preset, options);
    stock.add(inventory);
    let cart = stock.allocate(&preset, options, &club).unwrap();
    assert!(cart.missing.is_empty() && cart.spare.is_none());
    assert_eq!((cart.own_count, cart.club_count), (2, 0));
}

#[test]
fn replace_prefers_bc_with_an_identical_inventory_copy_and_shows_actual_source() {
    use crate::EasyBuild;
    use plugins::prelude::*;
    let p = EasyBuild::PANEL;
    let mut c = plugins::testing::Client::with(EasyBuild {
        stacking: crate::supply::NATURAL.into(),
        ..Default::default()
    });
    c.room_is_mine();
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
    let class = FurniClass {
        code: "chair*4".into(),
        width: 1,
        length: 1,
        ..Default::default()
    };
    let old = Furni {
        id: 44.into(),
        owner_id: 42,
        class: FurniClass {
            code: "stool".into(),
            width: 1,
            length: 1,
            ..Default::default()
        },
        tile: Some((3, 4).into()),
        ..Default::default()
    };
    let sample = Furni {
        id: 45.into(),
        class: class.clone(),
        owner_id: 42,
        tile: Some((7, 8).into()),
        ..Default::default()
    };
    c.when(|| Furniture.class_named("chair*4"), Some(class.clone()));
    c.when(
        || Inventory.furni(),
        vec![OwnedFurni {
            id: -7,
            class: class.clone(),
            ..Default::default()
        }],
    );
    c.when(|| Furniture.all(), vec![old.clone(), sample.clone()]);
    for f in [&old, &sample] {
        c.when(|| Furniture.with_id(f.id), Some(f.clone()));
        c.when(|| Furniture.color(f.id), None);
    }
    let json =
        serde_json::json!({"furni":[{"id":1,"className":"chair*4","location":{"x":0,"y":0}}]});
    crate::import_tests::mock_preview(&mut c, &json, (3, 4), 0.);
    // A fresh install must choose BC even without opening Settings first.
    assert_eq!(c.plugin().source, "Prefer Builders' Club");
    assert_eq!(Source::default(), Source::PreferClub);
    assert_eq!(Source::parse(""), Source::PreferClub);
    c.command(":ezbuilder");
    c.open(p).pick("Multi-select", "Items");
    c.happens(Click::new(
        Target::Furni(old.clone()),
        old.tile,
        Held::default(),
    ));
    c.open(p).click("Expand tools").click("nav_replace");
    assert!(c.open(p).shows("Source · Prefer Builders' Club"));
    c.happens(Click::new(
        Target::Furni(sample.clone()),
        sample.tile,
        Held::default(),
    ));
    c.open(p).story();
    let tick = Duration::from_secs(1);
    for _ in 0..3 {
        c.wait(tick);
        c.open(p).story();
    }
    assert!(
        c.did(|| Outgoing::GetCatalogIndex.send(WAREHOUSE)),
        "{}",
        c.open(p).story()
    );
    c.happens(event(Incoming::BuildersClubSubscriptionStatus, (10, 10, 0)));
    c.happens(event(Incoming::BuildersClubFurniCount, 8));
    c.happens(index(WAREHOUSE));
    c.wait(tick);
    c.open(p).story();
    c.happens(page(8, WAREHOUSE));
    c.wait(tick);
    c.open(p).story();
    c.wait(tick);
    c.open(p).click("Advanced information");
    assert!(
        c.open(p).shows("1 from BC, 0 from inventory"),
        "{}",
        c.open(p).story()
    );
    c.open(p).click("Replace & pick up originals");
    c.wait(tick);
    assert!(c.did(|| Outgoing::BuildersClubPlaceRoomItem.send((8, 11, "variant", 3, 4, 0, false))));
    assert!(!c.did(|| Inventory.place_at(-7, (3, 4))));
    assert_eq!(c.plugin().source, "Prefer Builders' Club");
}

#[test]
fn unused_helper_loan_goes_to_the_preferred_bc_replacement() {
    let (_c, club, mut p, mut inventory) = stock_fixture(&["lamp", "tile_stackmagic4x4"], 1);
    p.furni.pop();
    inventory.pop();
    let options = Options::from_settings("Prefer Builders' Club", "Automatic", "4 × 4");
    let mut stock = Stock::count(&p, options);
    stock.add(inventory);
    let mut cart = stock.allocate(&p, options, &club).unwrap();
    assert!(matches!(cart.spare, Some(Supply::Club(_))));
    assert!(matches!(cart.items[0], Supply::Owned(_)));
    cart.release_unused_loan(&club);
    assert!(cart.spare.is_none());
    assert!(matches!(cart.items[0], Supply::Club(_)));
    assert_eq!((cart.own_count, cart.permanent_loans()), (0, 1));
}

#[test]
fn prefer_inventory_uses_only_one_loan_for_two_lamps_with_one_owned() {
    let (_c, club, p, mut inventory) = stock_fixture(&["lamp", "lamp"], 2);
    inventory.pop();
    let options = Options::from_settings("Prefer inventory", "Natural stacking", "4 × 4");
    let mut stock = Stock::count(&p, options);
    stock.add(inventory);
    let cart = stock.allocate(&p, options, &club).unwrap();
    assert_eq!((cart.own_count, cart.permanent_loans()), (1, 1));
    assert_eq!(cart.items.len(), 2);
    assert!(
        cart.items
            .iter()
            .any(|f| matches!(f, Supply::Owned(item) if item.id == -1))
    );
    assert!(cart.items.iter().any(|f| matches!(f, Supply::Club(_))));
}

#[path = "pattern_test.rs"]
mod pattern_test;

#[test]
fn forced_types_keep_inventory_when_bc_is_available_and_capacity_changes() {
    for mode in ["Prefer Builders' Club", "Builders' Club only"] {
        let (_c, club, mut p, items) =
            stock_fixture(&["lamp", "lamp", "chair", "tile_stackmagic4x4"], 10);
        p.furni.pop();
        let options = Options::from_settings(mode, "Automatic", "4 × 4");
        let mut stock = Stock::count(&p, options);
        stock.forced.insert("lamp".into());
        stock.add(items.clone());
        assert!(!stock.wanted_with_tools(options).contains("lamp"));
        let mut cart = stock.allocate(&p, options, &club).unwrap();
        assert!(matches!(cart.spare, Some(Supply::Club(_))));
        cart.release_unused_loan(&club);
        assert!(matches!(
            cart.items.as_slice(),
            [Supply::Owned(_), Supply::Owned(_), Supply::Club(_)]
        ));
        assert_eq!((cart.own_count, cart.permanent_loans()), (2, 1));
        let mut missing = Stock::count(&p, options);
        missing.forced.insert("lamp".into());
        missing.add(items[1..].to_vec());
        let cart = missing.allocate(&p, options, &club).unwrap();
        assert!(cart.forced_missing && cart.items.is_empty() && cart.unavailable.is_empty());
    }
}

#[test]
fn forced_saved_stack_tile_and_spare_have_separate_sources() {
    let code = "tile_stackmagic4x4";
    for mode in ["Prefer Builders' Club", "Builders' Club only"] {
        let (_c, club, p, items) = stock_fixture(&[code], 1);
        let options = Options::from_settings(mode, "Drop a spare", "4 × 4");
        let mut stock = Stock::count(&p, options);
        stock.forced.insert(code.into());
        stock.add(items);
        let cart = stock.allocate(&p, options, &club).unwrap();
        assert!(matches!(cart.items.as_slice(), [Supply::Owned(_)]));
        assert!(matches!(cart.spare, Some(Supply::Club(_))));
    }
}
