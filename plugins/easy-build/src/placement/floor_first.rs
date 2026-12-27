//! These classes must land on empty floor before any helper or overlay.
use super::*;

pub(crate) fn floor_first(code: &str) -> bool {
    matches!(
        code,
        "bw_water_2"
            | "bw_water_1"
            | "hween_c15_sdwater"
            | "val15_water"
            | "jungle_c16_watertile"
            | "jungle_c16_watertrap"
            | "thai_c21_crystalwater"
            | "bw_nt_water_2"
            | "hween10_pond"
            | "sunsetcafe_c20_shallow"
            | "val13_water"
            | "hc_rllr"
            | "sf_roller"
            | "room_info15_roller"
            | "hblooza14_track"
            | "hblooza14_track_crr"
            | "hblooza14_track_crl"
            | "easter_c20_rapids"
            | "hween12_track_crl"
            | "hween12_track"
            | "fball_gate"
            | "es_tile"
            | "bb_patch1"
            | "es_skating_ice"
            | "snowb_slope"
            | "val11_floor"
            | "easter11_grasspatch"
            | "hole"
            | "hole2"
            | "hole1x1"
            | "hole3"
            | "hole4"
            | "hole1x1test"
            | "pet_breeding_bear"
            | "pet_breeding_terrier"
            | "pet_breeding_dog"
            | "pet_breeding_pig"
            | "pet_breeding_cat"
    )
}

pub(super) fn check_bare_floor(
    class: &str,
    tile: Tile,
    size: (i32, i32),
    height: f32,
) -> Result<(), String> {
    let (w, h) = size;
    if Furniture.all().iter().any(|f| overlaps(f, tile, size)) {
        return Err(format!(
            "Clear the floor at ({}, {}) for {}.",
            tile.x, tile.y, class
        ));
    }
    for x in tile.x..tile.x + w {
        for y in tile.y..tile.y + h {
            let at = Tile { x, y };
            if !Room.floor_height(at).is_some_and(|z| at_height(z, height))
                || !Room.height(at).is_some_and(|z| at_height(z, height))
                || !Furniture.near(at, 0).is_empty()
            {
                return Err(format!(
                    "{} needs clear floor at ({x}, {y}), Z {:.2}.",
                    class, height
                ));
            }
        }
    }
    Ok(())
}
